//! Wheel packets stop both when fingers pause and when they lift. Observe the
//! foreground precision touchpad's tip switches without consuming wheel input.
use windows::Win32::{
    Devices::HumanInterfaceDevice::*,
    Foundation::{HANDLE, HWND, LPARAM, LRESULT, WPARAM},
    UI::{
        Input::*,
        Shell::{DefSubclassProc, SetWindowSubclass},
        WindowsAndMessaging::{WM_INPUT, WM_KILLFOCUS, WM_NCDESTROY},
    },
};

const DIGITIZER: u16 = 0x0d;
const TOUCHPAD: u16 = 5;
const FINGER: u16 = 0x22;
const TIP_SWITCH: u16 = 0x42;
const CONTACT_COUNT: u16 = 0x54;

struct Device {
    handle: HANDLE,
    descriptor: Vec<u64>,
    fingers: Vec<u16>,
    remaining: u32,
    touching: bool,
}

impl Device {
    fn open(handle: HANDLE) -> Option<Self> {
        let mut size = 0;
        unsafe {
            GetRawInputDeviceInfoW(Some(handle), RIDI_PREPARSEDDATA, None, &mut size);
            if size == 0 || size > 1024 * 1024 {
                return None;
            }
            let mut descriptor = vec![0u64; (size as usize).div_ceil(8)];
            let ptr = descriptor.as_mut_ptr();
            if GetRawInputDeviceInfoW(
                Some(handle),
                RIDI_PREPARSEDDATA,
                Some(ptr.cast()),
                &mut size,
            ) == u32::MAX
            {
                return None;
            }
            let data = PHIDP_PREPARSED_DATA(ptr as isize);
            let mut caps = HIDP_CAPS::default();
            HidP_GetCaps(data, &mut caps).ok().ok()?;
            if (caps.UsagePage, caps.Usage) != (DIGITIZER, TOUCHPAD) {
                return None;
            }
            let mut count = u32::from(caps.NumberLinkCollectionNodes);
            let mut nodes = vec![HIDP_LINK_COLLECTION_NODE::default(); count as usize];
            HidP_GetLinkCollectionNodes(nodes.as_mut_ptr(), &mut count, data)
                .ok()
                .ok()?;
            let fingers: Vec<_> = nodes
                .iter()
                .enumerate()
                .filter(|(_, n)| (n.LinkUsagePage, n.LinkUsage) == (DIGITIZER, FINGER))
                .map(|(i, _)| i as u16)
                .collect();
            if fingers.is_empty() {
                return None;
            }
            Some(Self {
                handle,
                descriptor,
                fingers,
                remaining: 0,
                touching: false,
            })
        }
    }

    fn report(&mut self, bytes: &mut [u8]) -> Option<bool> {
        let data = PHIDP_PREPARSED_DATA(self.descriptor.as_ptr() as isize);
        let mut count = 0;
        unsafe {
            HidP_GetUsageValue(
                HidP_Input,
                DIGITIZER,
                None,
                CONTACT_COUNT,
                &mut count,
                data,
                bytes,
            )
        }
        .ok()
        .ok()?;
        // A hybrid frame can span multiple reports. Contact count includes
        // fingers reporting a lift, so wait for every tip in this frame.
        if count > 0 {
            self.remaining = count;
            self.touching = false;
        }
        if self.remaining == 0 {
            return None;
        }
        for &link in &self.fingers {
            let mut usages = [0u16; 16];
            let mut len = usages.len() as u32;
            unsafe {
                HidP_GetUsages(
                    HidP_Input,
                    DIGITIZER,
                    Some(link),
                    usages.as_mut_ptr(),
                    &mut len,
                    data,
                    bytes,
                )
            }
            .ok()
            .ok()?;
            self.touching |= usages[..len as usize].contains(&TIP_SWITCH);
            self.remaining -= 1;
            if self.remaining == 0 {
                return Some(self.touching);
            }
        }
        None
    }
}

struct Listener {
    device: Option<Device>,
    buffer: Vec<u64>,
    down: bool,
    notify: Box<dyn Fn(bool)>,
}

impl Listener {
    fn input(&mut self, input: HRAWINPUT) {
        let header = size_of::<RAWINPUTHEADER>() as u32;
        let mut size = 0;
        unsafe {
            GetRawInputData(input, RID_INPUT, None, &mut size, header);
            if size < header + 8 || size > 1024 * 1024 {
                return;
            }
            self.buffer.resize((size as usize).div_ceil(8), 0);
            let ptr = self.buffer.as_mut_ptr();
            if GetRawInputData(input, RID_INPUT, Some(ptr.cast()), &mut size, header) != size {
                return;
            }
            let info = ptr.cast::<RAWINPUTHEADER>().read();
            if info.dwType != RIM_TYPEHID.0 {
                return;
            }
            if self.device.as_ref().map(|d| d.handle) != Some(info.hDevice) {
                self.device = Device::open(info.hDevice);
            }
            let Some(device) = &mut self.device else {
                return;
            };
            // RAWHID has two DWORDs followed by variable-length report bytes.
            let hid = ptr.cast::<u8>().add(header as usize);
            let stride = hid.cast::<u32>().read() as usize;
            let count = hid.add(4).cast::<u32>().read() as usize;
            if stride == 0 || count > (size - header - 8) as usize / stride {
                return;
            }
            let reports = std::slice::from_raw_parts_mut(hid.add(8), stride * count);
            for report in reports.chunks_exact_mut(stride) {
                if let Some(down) = device.report(report) {
                    if self.down != down {
                        self.down = down;
                        (self.notify)(down);
                    }
                }
            }
        }
    }
}

pub fn listen(root: HWND, notify: impl Fn(bool) + 'static) {
    let pad = RAWINPUTDEVICE {
        usUsagePage: DIGITIZER,
        usUsage: TOUCHPAD,
        hwndTarget: root,
        ..Default::default()
    };
    unsafe {
        if RegisterRawInputDevices(&[pad], size_of::<RAWINPUTDEVICE>() as u32).is_err() {
            return;
        }
        let state = Box::new(Listener {
            device: None,
            buffer: Vec::new(),
            down: false,
            notify: Box::new(notify),
        });
        let ptr = Box::into_raw(state);
        if !SetWindowSubclass(root, Some(procedure), 1, ptr as usize).as_bool() {
            drop(Box::from_raw(ptr));
        }
    }
}

unsafe extern "system" fn procedure(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    data: usize,
) -> LRESULT {
    // Owned by this subclass until the top-level window is destroyed.
    let ptr = data as *mut Listener;
    match msg {
        WM_INPUT => (*ptr).input(HRAWINPUT(l.0 as _)),
        WM_KILLFOCUS => (*ptr).down = false,
        WM_NCDESTROY => drop(Box::from_raw(ptr)),
        _ => {}
    }
    DefSubclassProc(hwnd, msg, w, l)
}
