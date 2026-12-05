//! A click-through composition surface for the screenshot's trip to its preview.
use std::time::{Duration, Instant};
use windows::{
    core::{w, Result},
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::{
            Direct2D::Common::D2D1_COLOR_F,
            DirectComposition::{
                IDCompositionDevice, IDCompositionEffectGroup, IDCompositionRectangleClip,
                IDCompositionScaleTransform, IDCompositionTarget, IDCompositionVisual,
            },
            Gdi::ClientToScreen,
        },
        UI::{
            Shell::{DefSubclassProc, SetWindowSubclass},
            WindowsAndMessaging::{
                CreateWindowExW, DestroyWindow, GetClientRect, IsIconic, SetWindowPos,
                HTTRANSPARENT, HWND_TOP, SWP_NOACTIVATE, SWP_NOOWNERZORDER, SWP_SHOWWINDOW,
                WM_NCHITTEST, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW,
                WS_EX_TRANSPARENT, WS_POPUP,
            },
        },
    },
};

pub const RIGHT: f64 = 16.0;
pub const BOTTOM: f64 = 52.0;
const CORNER: f64 = 9.0;
const REVEAL: Duration = Duration::from_millis(125);
const FLASH_HOLD: Duration = Duration::from_millis(22);
const TRAVEL: Duration = Duration::from_millis(310);

pub fn card_size([width, height]: [u32; 2]) -> [f64; 2] {
    let (width, height) = (f64::from(width), f64::from(height));
    let scale = (176.0 / width).min(120.0 / height);
    [(width * scale).ceil(), (height * scale).ceil()]
}

struct SurfaceWindow(HWND);
impl Drop for SurfaceWindow {
    fn drop(&mut self) {
        let _ = unsafe { DestroyWindow(self.0) };
    }
}

pub struct Flight {
    _window: SurfaceWindow,
    _target: IDCompositionTarget,
    device: IDCompositionDevice,
    card: IDCompositionVisual,
    image_scale: IDCompositionScaleTransform,
    white_scale: IDCompositionScaleTransform,
    white: IDCompositionEffectGroup,
    clip: IDCompositionRectangleClip,
    owner: HWND,
    owner_rect: [i32; 4],
    from: [i32; 4],
    to: [i32; 4],
    image_size: [u32; 2],
    corner: f32,
    starting_corner: f32,
    started: Instant,
}

pub enum Step {
    Moving(Instant),
    Landed,
    Interrupted,
}

impl Flight {
    pub fn show(owner: HWND, pane: HWND, scale: f64, preview: &crate::capture::Preview, fullscreen: bool) -> Result<Self> {
        let owner_rect = client_rect(owner)?;
        let [x, y, w, h] = client_rect(pane)?;
        let [width, height] = card_size(preview.size).map(|value| (value * scale).round() as i32);
        let to = [
            owner_rect[2] - width - (RIGHT * scale).round() as i32,
            owner_rect[3] - height - (BOTTOM * scale).round() as i32,
            width,
            height,
        ];
        unsafe {
            let window = SurfaceWindow(CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW,
                w!("STATIC"), w!(""), WS_POPUP, 0, 0, 0, 0, Some(owner), None, None, None,
            )?);
            if !SetWindowSubclass(window.0, Some(hit_test), 1, 0).as_bool() {
                return Err(windows::core::Error::from_thread());
            }
            let device = crate::resize_surface::composition_device()?;
            let target = device.CreateTargetForHwnd(window.0, true)?;
            let card = device.CreateVisual()?;
            let image = device.CreateVisual()?;
            let white_image = device.CreateVisual()?;
            let [iw, ih] = preview.size;
            let uploaded = crate::resize_surface::bitmap(&device, iw, ih, Some(&preview.bgra), None)?;
            let white_pixel = crate::resize_surface::bitmap(&device, 1, 1, None, Some(D2D1_COLOR_F { r: 1., g: 1., b: 1., a: 1. }))?;
            let image_scale = device.CreateScaleTransform()?;
            let white_scale = device.CreateScaleTransform()?;
            let white = device.CreateEffectGroup()?;
            let clip = device.CreateRectangleClip()?;
            image.SetContent(&uploaded)?;
            image.SetTransform(&image_scale)?;
            white_image.SetContent(&white_pixel)?;
            white_image.SetTransform(&white_scale)?;
            white_image.SetEffect(&white)?;
            card.AddVisual(&image, false, None::<&IDCompositionVisual>)?;
            card.AddVisual(&white_image, true, Some(&image))?;
            card.SetClip(&clip)?;
            target.SetRoot(&card)?;
            let mut flight = Self {
                _target: target, device, card, image_scale, white_scale, white, clip,
                owner, owner_rect, from: [x - owner_rect[0], y - owner_rect[1], w, h], to,
                corner: (CORNER * scale) as f32,
                starting_corner: if fullscreen { 0. } else { (6. * scale) as f32 },
                image_size: preview.size, started: Instant::now(), _window: window,
            };
            flight.present(Duration::ZERO)?;
            SetWindowPos(flight._window.0, Some(HWND_TOP), owner_rect[0], owner_rect[1], owner_rect[2], owner_rect[3],
                SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_SHOWWINDOW)?;
            flight.started = Instant::now();
            Ok(flight)
        }
    }

    pub fn advance(&self, now: Instant) -> Step {
        if unsafe { IsIconic(self.owner) }.as_bool() || client_rect(self.owner).ok() != Some(self.owner_rect) {
            return Step::Interrupted;
        }
        let elapsed = now.saturating_duration_since(self.started);
        if self.present(elapsed).is_err() {
            return Step::Interrupted;
        }
        let end = self.started + REVEAL + TRAVEL;
        if now < end { Step::Moving((now + Duration::from_millis(15)).min(end)) } else { Step::Landed }
    }

    fn present(&self, elapsed: Duration) -> Result<()> {
        let progress = (elapsed.saturating_sub(REVEAL).as_secs_f32() / TRAVEL.as_secs_f32()).min(1.0);
        let [x, y, w, h] = crate::resize_motion::move_bounds(self.from, self.to, progress);
        let (w, h) = (w.max(1) as f32, h.max(1) as f32);
        let radius = self.starting_corner + (self.corner - self.starting_corner) * progress;
        let reveal = (elapsed.saturating_sub(FLASH_HOLD).as_secs_f32() / (REVEAL - FLASH_HOLD).as_secs_f32()).min(1.0);
        unsafe {
            self.card.SetOffsetX2(x as f32)?;
            self.card.SetOffsetY2(y as f32)?;
            self.image_scale.SetScaleX2(w / self.image_size[0] as f32)?;
            self.image_scale.SetScaleY2(h / self.image_size[1] as f32)?;
            self.white_scale.SetScaleX2(w)?;
            self.white_scale.SetScaleY2(h)?;
            self.white.SetOpacity2(0.86 * (1.0 - reveal).powi(2))?;
            crate::resize_surface::rounded(&self.clip, w, h, [radius; 4], None)?;
            self.device.Commit()
        }
    }
}

fn client_rect(hwnd: HWND) -> Result<[i32; 4]> {
    let mut rect = RECT::default();
    let mut point = POINT::default();
    unsafe {
        GetClientRect(hwnd, &mut rect)?;
        ClientToScreen(hwnd, &mut point).ok()?;
    }
    Ok([point.x, point.y, rect.right, rect.bottom])
}

unsafe extern "system" fn hit_test(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM, _: usize, _: usize) -> LRESULT {
    if message == WM_NCHITTEST {
        return LRESULT(HTTRANSPARENT as isize);
    }
    DefSubclassProc(hwnd, message, wparam, lparam)
}
