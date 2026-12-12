//! Clip native windows, including the root frame and wry/WebView2 descendants.
//! Regions use physical window coordinates; CSS only describes the desired shape.
use std::cell::{Cell, RefCell};
use windows::Win32::Graphics::DirectComposition::{
    IDCompositionDevice, IDCompositionTarget, IDCompositionVisual,
};
use windows::{
    core::{Error, Result},
    Win32::{
        Foundation::{HWND, POINT, RECT},
        Graphics::Gdi::{
            ALTERNATE, CombineRgn, CreateEllipticRgn, CreatePolygonRgn, CreateRectRgn, CreateRoundRectRgn, DeleteObject,
            SetWindowRgn, HRGN, RGN_DIFF, RGN_OR,
        },
        UI::WindowsAndMessaging::{GetClientRect, GetWindowRect},
    },
};

/// Before SetWindowRgn succeeds, we own the region; afterward USER32 owns it.
struct Region(Option<HRGN>);
impl Region {
    fn new(handle: HRGN) -> Result<Self> {
        if handle.0.is_null() {
            Err(Error::from_thread())
        } else {
            Ok(Self(Some(handle)))
        }
    }
    fn handle(&self) -> HRGN {
        self.0.unwrap()
    }
}
impl Drop for Region {
    fn drop(&mut self) {
        if let Some(handle) = self.0.take() {
            // SAFETY: this handle is owned here and has not been given to USER32.
            unsafe {
                let _ = DeleteObject(handle.into());
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Shape {
    width: i32,
    height: i32,
    radii: [i32; 4],
    // Rounded UI surfaces exposed through this child, in physical local coordinates.
    cutouts: [Option<[i32; 5]>; 2],
}
impl Shape {
    fn new(width: i32, height: i32, corners: [f64; 4], scale: f64) -> Self {
        let limit = width.min(height).max(0) / 2;
        Self {
            width,
            height,
            radii: corners.map(|r| ((r * scale).round() as i32).clamp(0, limit)),
            cutouts: [None; 2],
        }
    }
    fn region(self) -> Result<Region> {
        self.region_for_edges(false)
    }
    fn region_for_edges(self, smooth: bool) -> Result<Region> {
        // SAFETY: all coordinates come from bounded dimensions/radii; temporary
        // GDI handles are cleaned by Region even when an operation fails.
        unsafe {
            let result = Region::new(CreateRectRgn(0, 0, self.width, self.height))?;
            for (corner, r) in self.radii.into_iter().enumerate().filter(|(_, r)| *r > 0) {
                let right = corner == 1 || corner == 2;
                let bottom = corner >= 2;
                let cut = if smooth {
                    // GDI ellipses round asymmetrically. Trace the outer edge
                    // of the partially covered pixels, mirrored on each side.
                    let point = |x, y| POINT {
                        x: if right { self.width - x } else { x },
                        y: if bottom { self.height - y } else { y },
                    };
                    let mut points = vec![point(0, 0)];
                    let mut x = r;
                    for y in 0..r {
                        while x > 0 && edge_alpha(r, r - x, r - y - 1) < 1. {
                            x -= 1;
                        }
                        if x == 0 { break; }
                        points.extend([point(x, y), point(x, y + 1)]);
                    }
                    if points.len() == 1 { continue; }
                    points.push(POINT { x: points[0].x, y: points.last().unwrap().y });
                    Region::new(CreatePolygonRgn(&points, ALTERNATE))?
                } else {
                    let x = if right { self.width - r } else { 0 };
                    let y = if bottom { self.height - r } else { 0 };
                    let ex = if right { self.width - r * 2 } else { 0 };
                    let ey = if bottom { self.height - r * 2 } else { 0 };
                    let cut = Region::new(CreateRectRgn(x, y, x + r, y + r))?;
                    let circle = Region::new(CreateEllipticRgn(ex, ey, ex + r * 2, ey + r * 2))?;
                    if CombineRgn(
                        Some(cut.handle()), Some(cut.handle()), Some(circle.handle()), RGN_DIFF,
                    ).0 == 0 {
                        return Err(Error::from_thread());
                    }
                    cut
                };
                if CombineRgn(
                    Some(result.handle()), Some(result.handle()), Some(cut.handle()), RGN_DIFF,
                ).0 == 0
                {
                    return Err(Error::from_thread());
                }
            }
            for [left, top, right, bottom, radius] in self.cutouts.into_iter().flatten() {
                let cut = Region::new(CreateRoundRectRgn(
                    left,
                    top,
                    right,
                    bottom,
                    radius * 2,
                    radius * 2,
                ))?;
                if CombineRgn(
                    Some(result.handle()),
                    Some(result.handle()),
                    Some(cut.handle()),
                    RGN_DIFF,
                )
                .0 == 0
                {
                    return Err(Error::from_thread());
                }
            }
            Ok(result)
        }
    }
}

// USER32 regions have binary coverage. Leave the boundary pixels in the
// page and composite the card's surface colour above them, including above
// the WebView2 child HWND. Only the tiny corner textures need alpha.
fn edge_alpha(radius: i32, dx: i32, dy: i32) -> f32 {
    let distance = (dx as f32 + 0.5).hypot(dy as f32 + 0.5);
    (distance - radius as f32 + 0.5).clamp(0., 1.)
}

fn corner_pixels(radius: i32, corner: usize, color: [u8; 3]) -> Vec<u8> {
    let [red, green, blue] = color;
    let mut pixels = Vec::with_capacity((radius * radius * 4) as usize);
    for y in 0..radius {
        for x in 0..radius {
            let dx = if matches!(corner, 1 | 2) { x } else { radius - x - 1 };
            let dy = if corner >= 2 { y } else { radius - y - 1 };
            let alpha = edge_alpha(radius, dx, dy);
            pixels.extend([blue, green, red, 255].map(|v| (v as f32 * alpha).round() as u8));
        }
    }
    pixels
}

struct Edges {
    device: IDCompositionDevice,
    _target: IDCompositionTarget,
    visuals: Vec<(usize, IDCompositionVisual)>,
    radii: [i32; 4],
    dark: bool,
}
impl Edges {
    unsafe fn new(hwnd: HWND, radii: [i32; 4], dark: bool) -> Result<Self> {
        let device = crate::resize_surface::composition_device()?;
        let target = device.CreateTargetForHwnd(hwnd, true)?;
        let root = device.CreateVisual()?;
        // The single card paints --separator (8% ink) over --surface.
        // Split panes have a header at the top and no separator around them.
        let (red, green, blue, _) = crate::host::surface_color(dark);
        let mut color = [red, green, blue];
        if radii.iter().all(|r| *r > 0) {
            let ink = if dark { 255. } else { 0. };
            color = color.map(|c| (c as f32 * 0.92 + ink * 0.08).round() as u8);
        }
        let mut visuals = Vec::new();
        for (i, r) in radii.into_iter().enumerate().filter(|(_, r)| *r > 0) {
            let visual = device.CreateVisual()?;
            let pixels = corner_pixels(r, i, color);
            visual.SetContent(&crate::resize_surface::bitmap(
                &device, r as u32, r as u32, Some(&pixels), None,
            )?)?;
            root.AddVisual(&visual, false, None)?;
            visuals.push((i, visual));
        }
        target.SetRoot(&root)?;
        Ok(Self { device, _target: target, visuals, radii, dark })
    }

    unsafe fn position(&self, shape: Shape) -> Result<()> {
        for &(i, ref visual) in &self.visuals {
            let r = self.radii[i];
            if matches!(i, 1 | 2) {
                visual.SetOffsetX2((shape.width - r) as f32)?;
            }
            if i >= 2 {
                visual.SetOffsetY2((shape.height - r) as f32)?;
            }
        }
        self.device.Commit()
    }
}

#[derive(Default)]
pub struct WindowClip {
    last: Cell<Option<Shape>>,
    page_dark: Cell<Option<bool>>,
    edges: RefCell<Option<Edges>>,
}
impl WindowClip {
    pub fn page(dark: bool) -> Self {
        Self { page_dark: Cell::new(Some(dark)), ..Self::default() }
    }
    pub fn set_dark(&self, dark: bool) {
        if self.page_dark.get().is_some() {
            self.page_dark.set(Some(dark));
        }
    }

    fn smooth(&self, hwnd: HWND, shape: Shape, dark: bool) -> Result<()> {
        let mut edges = self.edges.borrow_mut();
        // SAFETY: each page owns a clip for one live HWND on the UI thread.
        unsafe {
            if edges.as_ref().is_none_or(|e| e.radii != shape.radii || e.dark != dark) {
                edges.take();
                *edges = Some(Edges::new(hwnd, shape.radii, dark)?);
            }
            edges.as_ref().unwrap().position(shape)
        }
    }

    /// Fullscreen pages have no card around them.
    pub fn clear(&self, hwnd: HWND) -> Result<()> {
        if self.last.get().is_some() {
            // SAFETY: USER32 releases the installed region. The following bounds
            // update supplies the redraw; clearing the region must not erase it.
            if unsafe { SetWindowRgn(hwnd, None, false) } == 0 {
                return Err(Error::from_thread());
            }
            self.edges.borrow_mut().take();
            self.last.set(None);
        }
        Ok(())
    }
    /// Limit the transparent popup HWND to its actual surfaces. Empty regions
    /// pass input to the browser shell and live pages without hiding controllers.
    pub fn popup(
        hwnd: HWND,
        rects: &[crate::model::Rect],
        cutout: Option<crate::model::Rect>,
        above_peek: &[crate::model::Rect],
        scale: f64,
    ) -> Result<()> {
        // SAFETY: the caller supplies a live WebView HWND and validated logical
        // rectangles. Region owns each GDI handle until USER32 accepts it.
        unsafe {
            let mut region = Region::new(CreateRectRgn(0, 0, 0, 0))?;
            let extend = |rects: &[crate::model::Rect]| -> Result<()> {
                for r in rects {
                    let part = Region::new(CreateRectRgn(
                        (r.x * scale).floor() as i32,
                        (r.y * scale).floor() as i32,
                        ((r.x + r.width) * scale).ceil() as i32,
                        ((r.y + r.height) * scale).ceil() as i32,
                    ))?;
                    if CombineRgn(Some(region.handle()), Some(region.handle()), Some(part.handle()), RGN_OR).0 == 0 {
                        return Err(Error::from_thread());
                    }
                }
                Ok(())
            };
            extend(rects)?;
            if let Some(r) = cutout {
                let radius = (r.corners[0] * scale).round() as i32;
                let part = Region::new(CreateRoundRectRgn(
                    (r.x * scale).round() as i32,
                    (r.y * scale).round() as i32,
                    ((r.x + r.width) * scale).round() as i32,
                    ((r.y + r.height) * scale).round() as i32,
                    radius * 2,
                    radius * 2,
                ))?;
                if CombineRgn(Some(region.handle()), Some(region.handle()), Some(part.handle()), RGN_DIFF).0 == 0 {
                    return Err(Error::from_thread());
                }
            }
            extend(above_peek)?;
            if SetWindowRgn(hwnd, Some(region.handle()), true) == 0 {
                return Err(Error::from_thread());
            }
            region.0.take();
        }
        Ok(())
    }
    /// Root window regions include non-client bounds. Clear the custom region
    /// while maximized so Windows can manage the monitor/work-area edges.
    pub fn apply_window(&self, hwnd: HWND, radius: f64, scale: f64, maximized: bool) -> Result<()> {
        if maximized {
            if self.last.get().is_some() {
                // SAFETY: hwnd belongs to the live winit window; USER32 releases
                // the previous region when it is replaced with NULL.
                if unsafe { SetWindowRgn(hwnd, None, true) } == 0 {
                    return Err(Error::from_thread());
                }
                self.last.set(None);
            }
            return Ok(());
        }
        let mut bounds = RECT::default();
        // SAFETY: the caller supplies its live top-level window HWND.
        unsafe {
            GetWindowRect(hwnd, &mut bounds)?;
        }
        self.apply_shape(
            hwnd,
            Shape::new(
                bounds.right - bounds.left,
                bounds.bottom - bounds.top,
                [radius; 4],
                scale,
            ),
        )
    }

    pub fn apply(&self, hwnd: HWND, corners: [f64; 4], scale: f64) -> Result<()> {
        self.apply_with_cutouts(hwnd, corners, scale, [None; 2])
    }

    pub fn apply_with_cutouts(
        &self,
        hwnd: HWND,
        corners: [f64; 4],
        scale: f64,
        cutouts: [Option<crate::model::Rect>; 2],
    ) -> Result<()> {
        let mut bounds = RECT::default();
        // SAFETY: hwnd is the live borderless child returned by wry, not the root
        // window or a guessed WebView2 implementation detail.
        unsafe {
            GetClientRect(hwnd, &mut bounds)?;
        }
        let mut shape = Shape::new(bounds.right, bounds.bottom, corners, scale);
        shape.cutouts = cutouts.map(|cutout| {
            cutout.map(|r| [
                (r.x * scale).floor() as i32,
                (r.y * scale).floor() as i32,
                ((r.x + r.width) * scale).ceil() as i32,
                ((r.y + r.height) * scale).ceil() as i32,
                (r.corners[0] * scale).round() as i32,
            ])
        });
        self.apply_shape(hwnd, shape)
    }

    fn apply_shape(&self, hwnd: HWND, shape: Shape) -> Result<()> {
        if shape.width <= 0 || shape.height <= 0 {
            return Ok(());
        }
        let dark = self.page_dark.get().filter(|_| shape.radii != [0; 4]);
        if self.last.get() == Some(shape) && self.edges.borrow().as_ref().map(|e| e.dark) == dark {
            return Ok(());
        }
        let mut region = if dark.is_some_and(|d| self.smooth(hwnd, shape, d).is_ok()) {
            shape.region_for_edges(true)?
        } else {
            // Keep the ordinary rounded region if composition is unavailable.
            self.edges.borrow_mut().take();
            shape.region()?
        };
        // SAFETY: ownership transfers only on success. On failure the RAII guard
        // still deletes it; never delete a region installed on a window.
        if unsafe { SetWindowRgn(hwnd, Some(region.handle()), true) } == 0 {
            return Err(Error::from_thread());
        }
        let _ = region.0.take();
        self.last.set(Some(shape));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Graphics::Gdi::PtInRegion;
    fn contains(region: &Region, x: i32, y: i32) -> bool {
        unsafe { PtInRegion(region.handle(), x, y).as_bool() }
    }
    #[test]
    fn page_edges_blend_only_the_arc_and_mirror_at_every_corner() {
        for r in [7, 11, 14] {
            let pixels = corner_pixels(r, 0, [255; 3]);
            assert_eq!(&pixels[..4], &[255; 4]);
            assert_eq!(&pixels[pixels.len() - 4..], &[0; 4]);
            assert!(pixels.chunks_exact(4).any(|p| (1..255).contains(&p[3])));
            for corner in 0..4 {
                let dark = corner_pixels(r, corner, [30, 30, 32]);
                let region = Shape::new(100, 60, [r as f64; 4], 1.)
                    .region_for_edges(true).unwrap();
                for y in 0..r {
                    for x in 0..r {
                        let right = corner == 1 || corner == 2;
                        let bottom = corner >= 2;
                        let u = if right { r - x - 1 } else { x };
                        let v = if bottom { r - y - 1 } else { y };
                        let alpha = pixels[((y * r + x) * 4 + 3) as usize];
                        assert_eq!(dark[((v * r + u) * 4 + 3) as usize], alpha);
                        if alpha < 255 {
                            assert!(contains(&region, if right { 99 - x } else { x },
                                if bottom { 59 - y } else { y }));
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn single_page_clips_all_four_real_gdi_corners() {
        let r = Shape::new(100, 60, [7.; 4], 1.).region().unwrap();
        for (x, y) in [(0, 0), (99, 0), (99, 59), (0, 59)] {
            assert!(!contains(&r, x, y));
        }
        for (x, y) in [(7, 0), (0, 7), (50, 30), (99, 30), (50, 59)] {
            assert!(contains(&r, x, y));
        }
    }
    #[test]
    fn split_headers_and_inner_seams_stay_square() {
        let left = Shape::new(100, 60, [0., 0., 0., 7.], 1.).region().unwrap();
        let right = Shape::new(100, 60, [0., 0., 7., 0.], 1.).region().unwrap();
        assert!(contains(&left, 0, 0) && contains(&left, 99, 59));
        assert!(!contains(&left, 0, 59));
        assert!(contains(&right, 0, 59) && contains(&right, 99, 0));
        assert!(!contains(&right, 99, 59));
    }
    #[test]
    fn scales_for_dpi_and_clamps_small_windows() {
        assert_eq!(Shape::new(100, 60, [7.; 4], 1.5).radii, [11; 4]);
        assert_eq!(Shape::new(8, 6, [7.; 4], 2.).radii, [3; 4]);
    }
    #[test]
    fn preview_cutout_keeps_the_rest_of_each_live_pane_at_every_dpi() {
        for scale in [1., 1.5, 2.] {
            let mut shape =
                Shape::new((400. * scale) as i32, (300. * scale) as i32, [7.; 4], scale);
            shape.cutouts[0] =
                Some([-20, 30, 120, 200, 14].map(|v| (f64::from(v) * scale).round() as i32));
            let region = shape.region().unwrap();
            let point = |x: f64, y: f64| contains(&region, (x * scale) as i32, (y * scale) as i32);
            assert!(!point(20., 60.) && !point(100., 190.));
            assert!(point(200., 60.) && point(20., 240.));
            assert!(!point(0., 0.));
            assert!(point(399., 150.));
        }
    }
    #[test]
    fn installs_and_updates_the_region_on_a_real_hwnd() {
        use windows::{
            core::w,
            Win32::{
                Graphics::Gdi::{EqualRgn, GetWindowRgn},
                UI::WindowsAndMessaging::{
                    CreateWindowExW, DestroyWindow, SetWindowPos, SWP_NOACTIVATE, SWP_NOZORDER,
                    WINDOW_EX_STYLE, WS_POPUP,
                },
            },
        };
        struct TestWindow(HWND);
        impl Drop for TestWindow {
            fn drop(&mut self) {
                unsafe {
                    let _ = DestroyWindow(self.0);
                }
            }
        }
        // A hidden system STATIC window: no desktop input or borrowed app HWNDs.
        let window = TestWindow(unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                w!("STATIC"),
                w!("Era clip test"),
                WS_POPUP,
                0,
                0,
                100,
                60,
                None,
                None,
                None,
                None,
            )
            .unwrap()
        });
        let clip = WindowClip::default();
        for (width, height, corners, scale) in [
            (100, 60, [7.; 4], 1.),
            (160, 80, [0., 0., 0., 7.], 1.5),
            (70, 40, [0.; 4], 1.),
        ] {
            unsafe {
                SetWindowPos(
                    window.0,
                    None,
                    0,
                    0,
                    width,
                    height,
                    SWP_NOACTIVATE | SWP_NOZORDER,
                )
                .unwrap();
            }
            clip.apply(window.0, corners, scale).unwrap();
            let actual = Region::new(unsafe { CreateRectRgn(0, 0, 0, 0) }).unwrap();
            assert_ne!(unsafe { GetWindowRgn(window.0, actual.handle()) }.0, 0);
            let expected = Shape::new(width, height, corners, scale).region().unwrap();
            assert!(unsafe { EqualRgn(actual.handle(), expected.handle()) }.as_bool());
            // Fullscreen removes the old width-dependent region once. Restoring
            // at the same dimensions must recreate it instead of hitting a cache.
            clip.clear(window.0).unwrap();
            clip.clear(window.0).unwrap();
            assert_eq!(unsafe { GetWindowRgn(window.0, actual.handle()) }.0, 0);
            clip.apply(window.0, corners, scale).unwrap();
            assert_ne!(unsafe { GetWindowRgn(window.0, actual.handle()) }.0, 0);
            assert!(unsafe { EqualRgn(actual.handle(), expected.handle()) }.as_bool());
        }
        // Showing and hiding a preview on unchanged bounds must invalidate the cache.
        let cutout = crate::model::Rect {
            x: 10.,
            y: 5.,
            width: 30.,
            height: 25.,
            corners: [6.; 4],
        };
        for cutout in [Some(cutout), None, Some(cutout), None] {
            clip.apply_with_cutouts(window.0, [0.; 4], 1., [cutout, None])
                .unwrap();
            let actual = Region::new(unsafe { CreateRectRgn(0, 0, 0, 0) }).unwrap();
            assert_ne!(unsafe { GetWindowRgn(window.0, actual.handle()) }.0, 0);
            assert_eq!(contains(&actual, 20, 20), cutout.is_none());
            assert!(contains(&actual, 60, 20));
        }
        // The root frame must release its region on maximize and reinstall it
        // on restore, even when the restored dimensions match the cached shape.
        for (scale, maximized) in [
            (1., false),
            (1.5, false),
            (1.5, true),
            (1.5, true),
            (1.5, false),
        ] {
            clip.apply_window(window.0, 12., scale, maximized).unwrap();
            let actual = Region::new(unsafe { CreateRectRgn(0, 0, 0, 0) }).unwrap();
            let kind = unsafe { GetWindowRgn(window.0, actual.handle()) };
            if maximized {
                assert_eq!(kind.0, 0);
            } else {
                assert_ne!(kind.0, 0);
                let expected = Shape::new(70, 40, [12.; 4], scale).region().unwrap();
                assert!(unsafe { EqualRgn(actual.handle(), expected.handle()) }.as_bool());
            }
        }
        // Popup surfaces share one HWND. Their union must leave empty areas
        // transparent and preserve the live Peek input hole at every DPI.
        let surfaces = [
            crate::model::Rect { x: 10., y: 10., width: 60., height: 50., corners: [0.; 4] },
            crate::model::Rect { x: 100., y: 20., width: 30., height: 30., corners: [0.; 4] },
        ];
        let cutout = crate::model::Rect { x: 20., y: 20., width: 30., height: 30., corners: [6.; 4] };
        for scale in [1., 1.5, 2.] {
            for hole in [None, Some(cutout)] {
                WindowClip::popup(window.0, &surfaces, hole, &[], scale).unwrap();
                let actual = Region::new(unsafe { CreateRectRgn(0, 0, 0, 0) }).unwrap();
                assert_ne!(unsafe { GetWindowRgn(window.0, actual.handle()) }.0, 0);
                let point = |x: f64, y: f64| contains(&actual, (x * scale) as i32, (y * scale) as i32);
                assert!(point(15., 15.) && point(110., 30.));
                assert!(!point(80., 30.) && !point(0., 0.));
                assert_eq!(point(30., 30.), hole.is_none());
                assert!(point(20., 20.)); // rounded cutout corner belongs to the popup
            }
            WindowClip::popup(window.0, &[], None, &[], scale).unwrap();
            let empty = Region::new(unsafe { CreateRectRgn(0, 0, 0, 0) }).unwrap();
            assert_ne!(unsafe { GetWindowRgn(window.0, empty.handle()) }.0, 0);
            assert!(!contains(&empty, 15, 15));
        }
    }
}
