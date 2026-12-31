//! Native Windows System Tray icon (left-click opens main window, right-click opens custom graphical popup).

use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

use crate::state::{TrayPage, LOGO_BYTES};

pub const TRAY_WIN_TITLE: &str = "BterNet Tray";
pub const TRAY_WIN_W: f32 = 304.0;
pub const TRAY_WIN_H: f32 = 400.0;

pub fn popup_height_for(page: TrayPage) -> f32 {
    match page {
        TrayPage::Main => TRAY_WIN_H,
        TrayPage::Proxy => 260.0,
        TrayPage::Configs | TrayPage::Dns => 420.0,
    }
}

#[derive(Debug, Clone, Copy)]
pub enum TrayCmd {
    ShowWindow,
    TogglePopup(f64, f64), // physical (x, y) click position
}

/// Builds a crisp, DPI-appropriate RGBA icon of size `size × size` from the real BterNet logo:
/// strips the huge transparent margins of `betrnet-logo.png`, downscales with Lanczos3, and
/// composites it centered onto BterNet's dark-emerald rounded-square badge (`#0C1E15`) so it
/// matches the main app logo cleanly on both dark and light Windows taskbars.
pub fn build_app_icon_rgba(size: u32) -> Option<Vec<u8>> {
    use image::imageops::{crop_imm, resize, FilterType};

    let size = size.clamp(16, 256);
    let src = image::load_from_memory(LOGO_BYTES).ok()?.into_rgba8();
    let (sw, sh) = src.dimensions();

    // Find tight non-transparent bounding box of the logo artwork.
    let mut min_x = sw;
    let mut min_y = sh;
    let mut max_x = 0u32;
    let mut max_y = 0u32;
    for y in 0..sh {
        for x in 0..sw {
            if src.get_pixel(x, y)[3] > 16 {
                if x < min_x {
                    min_x = x;
                }
                if y < min_y {
                    min_y = y;
                }
                if x > max_x {
                    max_x = x;
                }
                if y > max_y {
                    max_y = y;
                }
            }
        }
    }

    let (cx, cy, cw, ch) = if max_x >= min_x && max_y >= min_y {
        (min_x, min_y, max_x - min_x + 1, max_y - min_y + 1)
    } else {
        (0, 0, sw, sh)
    };
    let cropped = crop_imm(&src, cx, cy, cw, ch).to_image();

    // Fit cropped logo cleanly inside ~84% of the rounded-square badge.
    let max_inner = ((size as f32) * 0.84).round().max(1.0);
    let scale = (max_inner / cw as f32).min(max_inner / ch as f32);
    let dw = ((cw as f32) * scale).round().max(1.0) as u32;
    let dh = ((ch as f32) * scale).round().max(1.0) as u32;
    let logo_resized = resize(&cropped, dw, dh, FilterType::Lanczos3);

    // Draw anti-aliased dark emerald rounded-square badge (#0C1E15) with a subtle 1px border (#1E4D36).
    let mut canvas = vec![0u8; (size * size * 4) as usize];
    let s_f = size as f32;
    let half = s_f * 0.5;
    let radius = (s_f * 0.24).max(2.5);
    let inner_half = half - 0.5;
    let border_w = (s_f / 28.0).clamp(0.9, 1.8);

    for y in 0..size {
        for x in 0..size {
            let px = (x as f32 + 0.5 - half).abs();
            let py = (y as f32 + 0.5 - half).abs();
            let qx = (px - (inner_half - radius)).max(0.0);
            let qy = (py - (inner_half - radius)).max(0.0);
            let dist = (qx * qx + qy * qy).sqrt() - radius;

            // Smooth 1px anti-aliased edge coverage.
            let cov = (0.5 - dist).clamp(0.0, 1.0);
            if cov <= 0.0 {
                continue;
            }
            // Subtle rim near the outer border so the badge reads cleanly on dark taskbars too.
            let rim = ((dist + border_w) / border_w).clamp(0.0, 1.0);
            let r = (0x0C as f32 + (0x1E - 0x0C) as f32 * rim).round() as u8;
            let g = (0x1E as f32 + (0x4D - 0x1E) as f32 * rim).round() as u8;
            let b = (0x15 as f32 + (0x36 - 0x15) as f32 * rim).round() as u8;
            let a = (cov * 255.0).round() as u8;

            let idx = ((y * size + x) * 4) as usize;
            canvas[idx] = r;
            canvas[idx + 1] = g;
            canvas[idx + 2] = b;
            canvas[idx + 3] = a;
        }
    }

    // Alpha-composite the resized BN logo centered over the badge.
    let ox = (size.saturating_sub(dw)) / 2;
    let oy = (size.saturating_sub(dh)) / 2;
    for y in 0..dh {
        let ty = oy + y;
        if ty >= size {
            continue;
        }
        for x in 0..dw {
            let tx = ox + x;
            if tx >= size {
                continue;
            }
            let sp = logo_resized.get_pixel(x, y);
            let sa = sp[3] as f32 / 255.0;
            if sa <= 0.0 {
                continue;
            }
            let idx = ((ty * size + tx) * 4) as usize;
            let da = canvas[idx + 3] as f32 / 255.0;
            let out_a = sa + da * (1.0 - sa);
            if out_a > 0.0 {
                for c in 0..3 {
                    let sc = sp[c] as f32;
                    let dc = canvas[idx + c] as f32;
                    let blended = (sc * sa + dc * da * (1.0 - sa)) / out_a;
                    canvas[idx + c] = blended.round().clamp(0.0, 255.0) as u8;
                }
                canvas[idx + 3] = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        }
    }

    Some(canvas)
}

#[cfg(windows)]
fn native_tray_icon_size() -> u32 {
    #[link(name = "user32")]
    extern "system" {
        fn GetSystemMetrics(n_index: i32) -> i32;
    }
    const SM_CXSMICON: i32 = 49;
    let sm = unsafe { GetSystemMetrics(SM_CXSMICON) };
    // Render at the exact physical small-icon size (16/20/24/32px depending on DPI)
    // so Windows does zero lossy GDI downscaling.
    (sm.max(16) as u32).clamp(16, 64)
}

#[cfg(not(windows))]
fn native_tray_icon_size() -> u32 {
    32
}

pub fn init_tray() -> Option<TrayIcon> {
    let icon_size = native_tray_icon_size();
    let rgba = build_app_icon_rgba(icon_size)?;
    let icon = Icon::from_rgba(rgba, icon_size, icon_size).ok()?;

    // No native Win32 menu attached: right-click events open our custom graphical Iced popup.
    let tray = TrayIconBuilder::new()
        .with_tooltip("BterNet")
        .with_icon(icon)
        .build()
        .ok()?;

    Some(tray)
}

pub fn event_to_cmd(ev: TrayIconEvent) -> Option<TrayCmd> {
    match ev {
        TrayIconEvent::Click {
            button: MouseButton::Left,
            button_state: MouseButtonState::Up,
            ..
        } => Some(TrayCmd::ShowWindow),
        TrayIconEvent::Click {
            button: MouseButton::Right,
            button_state: MouseButtonState::Up,
            position,
            ..
        } => Some(TrayCmd::TogglePopup(position.x, position.y)),
        _ => None,
    }
}

pub fn poll_events() -> Vec<TrayCmd> {
    let mut cmds = Vec::new();
    while let Ok(ev) = TrayIconEvent::receiver().try_recv() {
        if let Some(cmd) = event_to_cmd(ev) {
            cmds.push(cmd);
        }
    }
    cmds
}

/// Computes the ideal logical top-left position for the graphical tray popup
/// anchored above the tray icon / cursor and clamped inside the monitor work area.
#[cfg(windows)]
pub fn compute_popup_position(
    logical_w: f32,
    logical_h: f32,
    click_x: f64,
    click_y: f64,
) -> iced::Point {
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Point {
        x: i32,
        y: i32,
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }
    #[repr(C)]
    struct MonitorInfo {
        cb_size: u32,
        rc_monitor: Rect,
        rc_work: Rect,
        dw_flags: u32,
    }
    #[link(name = "user32")]
    extern "system" {
        fn GetCursorPos(lp_point: *mut Point) -> i32;
        fn MonitorFromPoint(pt: Point, dw_flags: u32) -> isize;
        fn GetMonitorInfoW(hmonitor: isize, lpmi: *mut MonitorInfo) -> i32;
        fn GetDpiForSystem() -> u32;
    }

    const MONITOR_DEFAULTTONEAREST: u32 = 2;

    unsafe {
        let mut pt = Point {
            x: click_x.round() as i32,
            y: click_y.round() as i32,
        };
        // Fallback to live cursor position if tray_icon reported (0, 0)
        if pt.x == 0 && pt.y == 0 {
            let _ = GetCursorPos(&mut pt);
        }

        let dpi = GetDpiForSystem().max(96) as f32;
        let scale = dpi / 96.0;
        let phys_w = (logical_w * scale).round() as i32;
        let phys_h = (logical_h * scale).round() as i32;
        let margin = (10.0 * scale).round() as i32;

        let hmon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        if hmon != 0 {
            let mut mi = MonitorInfo {
                cb_size: std::mem::size_of::<MonitorInfo>() as u32,
                rc_monitor: Rect { left: 0, top: 0, right: 0, bottom: 0 },
                rc_work: Rect { left: 0, top: 0, right: 0, bottom: 0 },
                dw_flags: 0,
            };
            if GetMonitorInfoW(hmon, &mut mi) != 0 {
                let work = mi.rc_work;
                let x = (pt.x - phys_w / 2)
                    .max(work.left + margin)
                    .min((work.right - phys_w - margin).max(work.left + margin));

                let y = if pt.y >= work.bottom - (36.0 * scale).round() as i32 {
                    // Bottom taskbar: sit cleanly above the work area bottom edge
                    work.bottom - phys_h - margin
                } else if pt.y - phys_h - margin >= work.top {
                    // Overflow flyout or mid-screen: sit above the cursor
                    pt.y - phys_h - margin
                } else {
                    // Top taskbar: sit below the cursor
                    pt.y + margin
                }
                .max(work.top + margin)
                .min((work.bottom - phys_h - margin).max(work.top + margin));

                return iced::Point::new(x as f32 / scale, y as f32 / scale);
            }
        }

        iced::Point::new(
            ((pt.x - phys_w / 2).max(0)) as f32 / scale,
            ((pt.y - phys_h - margin).max(0)) as f32 / scale,
        )
    }
}

#[cfg(not(windows))]
pub fn compute_popup_position(
    _logical_w: f32,
    _logical_h: f32,
    click_x: f64,
    click_y: f64,
) -> iced::Point {
    iced::Point::new(click_x as f32, click_y as f32)
}

/// Applies Windows 11 DWM rounded corners and WS_EX_TOOLWINDOW (hides from Alt+Tab / taskbar)
/// to the custom tray popup window.
#[cfg(windows)]
pub fn style_tray_popup_window() {
    use std::ffi::c_void;
    #[link(name = "dwmapi")]
    extern "system" {
        fn DwmSetWindowAttribute(
            hwnd: isize,
            dw_attribute: u32,
            pv_attribute: *const c_void,
            cb_attribute: u32,
        ) -> i32;
    }
    #[link(name = "user32")]
    extern "system" {
        fn FindWindowW(lp_class_name: *const u16, lp_window_name: *const u16) -> isize;
        fn GetWindowLongPtrW(hwnd: isize, n_index: i32) -> isize;
        fn SetWindowLongPtrW(hwnd: isize, n_index: i32, dw_new_long: isize) -> isize;
        fn SetForegroundWindow(hwnd: isize) -> i32;
    }
    const GWL_EXSTYLE: i32 = -20;
    const WS_EX_TOOLWINDOW: isize = 0x0000_0080;
    const WS_EX_APPWINDOW: isize = 0x0004_0000;

    let title: Vec<u16> = format!("{TRAY_WIN_TITLE}\0").encode_utf16().collect();
    unsafe {
        let hwnd = FindWindowW(std::ptr::null(), title.as_ptr());
        if hwnd != 0 {
            // DWMWA_WINDOW_CORNER_PREFERENCE = 33, DWMWCP_ROUND = 2
            let pref: u32 = 2;
            let _ = DwmSetWindowAttribute(
                hwnd,
                33,
                (&pref as *const u32).cast::<c_void>(),
                std::mem::size_of::<u32>() as u32,
            );
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let new_ex = (ex | WS_EX_TOOLWINDOW) & !WS_EX_APPWINDOW;
            if new_ex != ex {
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, new_ex);
            }
            let _ = SetForegroundWindow(hwnd);
        }
    }
}

/// Resizes the custom tray popup window while keeping its bottom edge anchored
/// above the Windows taskbar (clamped cleanly inside the monitor work area).
#[cfg(windows)]
pub fn resize_tray_popup_anchored_bottom(logical_w: f32, logical_h: f32) {
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }
    #[repr(C)]
    struct MonitorInfo {
        cb_size: u32,
        rc_monitor: Rect,
        rc_work: Rect,
        dw_flags: u32,
    }
    #[link(name = "user32")]
    extern "system" {
        fn FindWindowW(lp_class_name: *const u16, lp_window_name: *const u16) -> isize;
        fn GetWindowRect(hwnd: isize, lp_rect: *mut Rect) -> i32;
        fn GetDpiForWindow(hwnd: isize) -> u32;
        fn MonitorFromWindow(hwnd: isize, dw_flags: u32) -> isize;
        fn GetMonitorInfoW(hmonitor: isize, lpmi: *mut MonitorInfo) -> i32;
        fn SetWindowPos(
            hwnd: isize,
            hwnd_insert_after: isize,
            x: i32,
            y: i32,
            cx: i32,
            cy: i32,
            u_flags: u32,
        ) -> i32;
    }
    const SWP_NOZORDER: u32 = 0x0004;
    const SWP_NOACTIVATE: u32 = 0x0010;
    const MONITOR_DEFAULTTONEAREST: u32 = 2;

    let title: Vec<u16> = format!("{TRAY_WIN_TITLE}\0").encode_utf16().collect();
    unsafe {
        let hwnd = FindWindowW(std::ptr::null(), title.as_ptr());
        if hwnd == 0 {
            return;
        }
        let mut rect = Rect {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        if GetWindowRect(hwnd, &mut rect) == 0 {
            return;
        }
        let dpi = GetDpiForWindow(hwnd).max(96) as f32;
        let scale = dpi / 96.0;
        let phys_w = (logical_w * scale).round() as i32;
        let phys_h = (logical_h * scale).round() as i32;
        let margin = (10.0 * scale).round() as i32;

        let mut new_y = rect.bottom - phys_h;
        let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        if hmon != 0 {
            let mut mi = MonitorInfo {
                cb_size: std::mem::size_of::<MonitorInfo>() as u32,
                rc_monitor: Rect { left: 0, top: 0, right: 0, bottom: 0 },
                rc_work: Rect { left: 0, top: 0, right: 0, bottom: 0 },
                dw_flags: 0,
            };
            if GetMonitorInfoW(hmon, &mut mi) != 0 {
                let work = mi.rc_work;
                new_y = new_y
                    .max(work.top + margin)
                    .min((work.bottom - phys_h - margin).max(work.top + margin));
            }
        }
        let _ = SetWindowPos(
            hwnd,
            0,
            rect.left,
            new_y,
            phys_w,
            phys_h,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}

#[cfg(not(windows))]
pub fn resize_tray_popup_anchored_bottom(_logical_w: f32, _logical_h: f32) {}
