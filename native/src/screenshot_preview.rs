//! A click-through composition surface for the screenshot's trip to its preview.
use std::time::{Duration, Instant};
use windows::{
    core::{w, Interface, Result},
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::{
            Direct2D::Common::{D2D1_BORDER_MODE_SOFT, D2D1_COLOR_F},
            DirectComposition::{
                IDCompositionDevice, IDCompositionDevice3, IDCompositionEffectGroup,
                IDCompositionGaussianBlurEffect, IDCompositionRectangleClip,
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
const TRAVEL: Duration = Duration::from_millis(365);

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
    scene: IDCompositionVisual,
    shadow: FlightShadow,
    image_scale: IDCompositionScaleTransform,
    white_scale: IDCompositionScaleTransform,
    white: IDCompositionEffectGroup,
    clip: IDCompositionRectangleClip,
    owner: HWND,
    owner_rect: [i32; 4],
    from: [i32; 4],
    to: [i32; 4],
    image_size: [u32; 2],
    dpi_scale: f32,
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
    pub fn show(
        owner: HWND,
        pane: HWND,
        scale: f64,
        preview: &crate::capture::Preview,
        fullscreen: bool,
    ) -> Result<Self> {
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
                w!("STATIC"),
                w!(""),
                WS_POPUP,
                0,
                0,
                0,
                0,
                Some(owner),
                None,
                None,
                None,
            )?);
            if !SetWindowSubclass(window.0, Some(hit_test), 1, 0).as_bool() {
                return Err(windows::core::Error::from_thread());
            }
            let device = crate::resize_surface::composition_device()?;
            let target = device.CreateTargetForHwnd(window.0, true)?;
            let scene = device.CreateVisual()?;
            let card = device.CreateVisual()?;
            let shadow = FlightShadow::new(&device)?;
            let image = device.CreateVisual()?;
            let white_image = device.CreateVisual()?;
            let [iw, ih] = preview.size;
            let uploaded =
                crate::resize_surface::bitmap(&device, iw, ih, Some(&preview.bgra), None)?;
            let white_pixel = crate::resize_surface::bitmap(
                &device,
                1,
                1,
                None,
                Some(D2D1_COLOR_F {
                    r: 1.,
                    g: 1.,
                    b: 1.,
                    a: 1.,
                }),
            )?;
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
            scene.AddVisual(&shadow.root, false, None::<&IDCompositionVisual>)?;
            scene.AddVisual(&card, true, Some(&shadow.root))?;
            target.SetRoot(&scene)?;
            let mut flight = Self {
                _target: target,
                device,
                scene,
                shadow,
                image_scale,
                white_scale,
                white,
                clip,
                owner,
                owner_rect,
                from: [x - owner_rect[0], y - owner_rect[1], w, h],
                to,
                corner: (CORNER * scale) as f32,
                starting_corner: if fullscreen { 0. } else { (6. * scale) as f32 },
                image_size: preview.size,
                dpi_scale: scale as f32,
                started: Instant::now(),
                _window: window,
            };
            flight.present(Duration::ZERO)?;
            SetWindowPos(
                flight._window.0,
                Some(HWND_TOP),
                owner_rect[0],
                owner_rect[1],
                owner_rect[2],
                owner_rect[3],
                SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_SHOWWINDOW,
            )?;
            flight.started = Instant::now();
            Ok(flight)
        }
    }

    pub fn advance(&self, now: Instant) -> Step {
        if unsafe { IsIconic(self.owner) }.as_bool()
            || client_rect(self.owner).ok() != Some(self.owner_rect)
        {
            return Step::Interrupted;
        }
        let elapsed = now.saturating_duration_since(self.started);
        if self.present(elapsed).is_err() {
            return Step::Interrupted;
        }
        let end = self.started + REVEAL + TRAVEL;
        if now < end {
            Step::Moving((now + Duration::from_millis(15)).min(end))
        } else {
            Step::Landed
        }
    }

    fn present(&self, elapsed: Duration) -> Result<()> {
        let time = (elapsed.saturating_sub(REVEAL).as_secs_f32() / TRAVEL.as_secs_f32()).min(1.0);
        let progress = time * time * (3.0 - 2.0 * time);
        let [x, y, w, h] = flight_bounds(self.from, self.to, progress);
        let radius = self.starting_corner + (self.corner - self.starting_corner) * progress;
        let reveal = (elapsed.saturating_sub(FLASH_HOLD).as_secs_f32()
            / (REVEAL - FLASH_HOLD).as_secs_f32())
        .min(1.0);
        unsafe {
            self.scene.SetOffsetX2(x)?;
            self.scene.SetOffsetY2(y)?;
            self.image_scale.SetScaleX2(w / self.image_size[0] as f32)?;
            self.image_scale.SetScaleY2(h / self.image_size[1] as f32)?;
            self.white_scale.SetScaleX2(w)?;
            self.white_scale.SetScaleY2(h)?;
            self.white.SetOpacity2(0.86 * (1.0 - reveal).powi(2))?;
            crate::resize_surface::rounded(&self.clip, w, h, [radius; 4], None)?;
            self.shadow
                .present(w, h, radius, progress, self.dpi_scale)?;
            self.device.Commit()
        }
    }
}

fn flight_bounds(from: [i32; 4], to: [i32; 4], progress: f32) -> [f32; 4] {
    let [x, y, w, h] = from.map(|value| value as f32);
    let [end_x, end_y, end_w, end_h] = to.map(|value| value as f32);
    let blend = |start, end, t| start + (end - start) * t;
    // The image leads with horizontal movement and shrinks early so it
    // clears the page before turning in toward the corner.
    let bend = 0.6 * progress * (1.0 - progress);
    let shrink = 1.0 - (1.0 - progress).powi(2);
    let width = blend(w, end_w, shrink);
    let height = blend(h, end_h, shrink);
    let cx = blend(x + w * 0.5, end_x + end_w * 0.5, progress + bend);
    let cy = blend(y + h * 0.5, end_y + end_h * 0.5, progress - bend);
    [cx - width * 0.5, cy - height * 0.5, width, height]
}

struct FlightShadow {
    root: IDCompositionVisual,
    opacity: IDCompositionEffectGroup,
    blur: IDCompositionGaussianBlurEffect,
    mask: IDCompositionRectangleClip,
    scale: IDCompositionScaleTransform,
}

impl FlightShadow {
    unsafe fn new(device: &IDCompositionDevice) -> Result<Self> {
        use crate::resize_surface::bitmap;

        let root = device.CreateVisual()?;
        let opacity = device.CreateEffectGroup()?;
        root.SetEffect(&opacity)?;

        let softened = device.CreateVisual()?;
        let blur = device
            .cast::<IDCompositionDevice3>()?
            .CreateGaussianBlurEffect()?;
        blur.SetBorderMode(D2D1_BORDER_MODE_SOFT)?;
        softened.SetEffect(&blur)?;
        root.AddVisual(&softened, false, None::<&IDCompositionVisual>)?;

        // Clip the silhouette before blurring so the shadow reaches past
        // the rounded edge of the image.
        let silhouette = device.CreateVisual()?;
        let mask = device.CreateRectangleClip()?;
        silhouette.SetClip(&mask)?;
        softened.AddVisual(&silhouette, false, None::<&IDCompositionVisual>)?;
        let fill = device.CreateVisual()?;
        let scale = device.CreateScaleTransform()?;
        let black = bitmap(
            device,
            1,
            1,
            None,
            Some(D2D1_COLOR_F {
                a: 1.0,
                ..Default::default()
            }),
        )?;
        fill.SetContent(&black)?;
        fill.SetTransform(&scale)?;
        silhouette.AddVisual(&fill, false, None::<&IDCompositionVisual>)?;

        Ok(Self {
            root,
            opacity,
            blur,
            mask,
            scale,
        })
    }

    unsafe fn present(
        &self,
        width: f32,
        height: f32,
        radius: f32,
        progress: f32,
        dpi_scale: f32,
    ) -> Result<()> {
        // Let the shadow spread as the image lifts, then match the preview at rest.
        let lift = 4.0 * progress * (1.0 - progress);
        self.opacity.SetOpacity2(0.27 * (progress * 4.0).min(1.0))?;
        self.root.SetOffsetY2((6.0 + 8.0 * lift) * dpi_scale)?;
        self.blur
            .SetStandardDeviation2((7.0 + 5.0 * lift) * dpi_scale)?;
        self.scale.SetScaleX2(width)?;
        self.scale.SetScaleY2(height)?;
        crate::resize_surface::rounded(&self.mask, width, height, [radius; 4], None)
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

unsafe extern "system" fn hit_test(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    if message == WM_NCHITTEST {
        return LRESULT(HTTRANSPARENT as isize);
    }
    DefSubclassProc(hwnd, message, wparam, lparam)
}

#[cfg(test)]
mod tests {
    use super::flight_bounds;

    #[test]
    fn flight_starts_at_the_pane_and_finishes_at_the_preview() {
        let from = [80, 64, 800, 600];
        let to = [960, 620, 160, 120];
        assert_eq!(flight_bounds(from, to, 0.0), from.map(|value| value as f32));
        assert_eq!(flight_bounds(from, to, 1.0), to.map(|value| value as f32));
    }

    #[test]
    fn flight_curves_toward_the_corner_and_shrinks_early() {
        let [x, y, w, h] = flight_bounds([0, 0, 400, 200], [880, 610, 40, 20], 0.5);
        assert!(x + w * 0.5 > 550.0);
        assert!(y + h * 0.5 < 360.0);
        assert!(w < 220.0);
        assert_eq!(w, h * 2.0);
    }
}
