//! System clipboard writes initiated from the browser chrome.
use windows::{
    core::w,
    Win32::{
        Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND},
        System::{
            DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW, SetClipboardData},
            Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE},
        },
    },
};

const CF_DIB: u32 = 8;
const CF_UNICODETEXT: u32 = 13;

struct ClipboardBlock(HGLOBAL);

impl ClipboardBlock {
    fn new(bytes: &[u8]) -> windows::core::Result<Self> {
        unsafe {
            let block = Self(GlobalAlloc(GMEM_MOVEABLE, bytes.len())?);
            let pointer = GlobalLock(block.0);
            if pointer.is_null() {
                return Err(windows::core::Error::from_thread());
            }
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), pointer.cast(), bytes.len());
            let _ = GlobalUnlock(block.0);
            Ok(block)
        }
    }

    fn set(mut self, format: u32) -> windows::core::Result<()> {
        unsafe { SetClipboardData(format, Some(HANDLE(self.0.0)))?; }
        // Windows owns the block from now on.
        self.0 = HGLOBAL::default();
        Ok(())
    }
}

impl Drop for ClipboardBlock {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            let _ = unsafe { GlobalFree(Some(self.0)) };
        }
    }
}

fn write(owner: HWND, entries: &[(u32, &[u8])]) -> windows::core::Result<()> {
    let blocks = entries.iter().map(|&(format, bytes)| {
        ClipboardBlock::new(bytes).map(|block| (format, block))
    }).collect::<windows::core::Result<Vec<_>>>()?;
    unsafe {
        OpenClipboard(Some(owner))?;
        let result = (|| {
            EmptyClipboard()?;
            blocks.into_iter().try_for_each(|(format, block)| block.set(format))
        })();
        let _ = CloseClipboard();
        result
    }
}

pub fn write_text(owner: HWND, text: &str) -> windows::core::Result<()> {
    let bytes: Vec<_> = text.encode_utf16().chain(std::iter::once(0)).flat_map(u16::to_le_bytes).collect();
    write(owner, &[(CF_UNICODETEXT, &bytes)])
}

pub fn write_screenshot(owner: HWND, png: &[u8], bitmap: &[u8]) -> windows::core::Result<()> {
    let format = unsafe { RegisterClipboardFormatW(w!("PNG")) };
    if format == 0 { return Err(windows::core::Error::from_thread()); }
    write(owner, &[(CF_DIB, bitmap), (format, png)])
}
