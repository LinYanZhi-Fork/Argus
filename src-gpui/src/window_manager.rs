//! Window-manager input hooks.
//!
//! The first hook is Alt + wheel: it scales the foreground window around the
//! work area's centre, as winsnap did. The low-level mouse hook lives on its
//! own thread with a message loop; the switches are plain atomics so the
//! settings page can turn them on and off without restarting Argus.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

use argus_app::settings::WindowOptions;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_MENU};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetClassNameW, GetForegroundWindow, GetMessageW, GetWindowRect,
    GetWindowThreadProcessId, IsIconic, IsZoomed, MSG, MSLLHOOKSTRUCT, SetWindowPos,
    SetWindowsHookExW, SWP_NOACTIVATE, SWP_NOZORDER, WH_MOUSE_LL, WM_MOUSEWHEEL,
};

static ALT_WHEEL: AtomicBool = AtomicBool::new(true);
static INSTALLED: OnceLock<()> = OnceLock::new();

/// Applies the switches the settings page has just saved.
pub(crate) fn apply(options: WindowOptions) {
    ALT_WHEEL.store(options.alt_wheel, Ordering::Relaxed);
}

/// Installs the low-level hook once, when a normal (non-test) instance starts.
pub(crate) fn install(options: WindowOptions) {
    apply(options);
    INSTALLED.get_or_init(|| {
        let spawned = thread::Builder::new()
            .name("argus-window-hook".into())
            .spawn(|| unsafe {
                let hook = SetWindowsHookExW(WH_MOUSE_LL, Some(hook_proc), None, 0);
                if hook.is_err() {
                    argus_core::diagnostics::windows_failure(
                        "window manager hook",
                        &windows::core::Error::from_thread(),
                    );
                    return;
                }
                let mut message = MSG::default();
                while GetMessageW(&mut message, None, 0, 0).as_bool() {}
            })
            .is_ok();
        if !spawned {
            log::warn!("window manager hook thread did not start");
        }
    });
}

unsafe extern "system" fn hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        if code >= 0
            && wparam.0 as u32 == WM_MOUSEWHEEL
            && ALT_WHEEL.load(Ordering::Relaxed)
            && alt_down()
        {
            let wheel = &*(lparam.0 as *const MSLLHOOKSTRUCT);
            let delta = (wheel.mouseData >> 16) as u16 as i16;
            if delta != 0 {
                scale_foreground(if delta > 0 { 1.1 } else { 0.9 });
            }
        }
        CallNextHookEx(None, code, wparam, lparam)
    }
}

fn alt_down() -> bool {
    unsafe { (GetAsyncKeyState(VK_MENU.0 as i32) as u16 & 0x8000) != 0 }
}

/// Scales the foreground window, keeping its visible frame centred in the
/// work area and inside it, like winsnap's Alt + wheel.
fn scale_foreground(factor: f64) {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.0.is_null()
            || IsIconic(hwnd).as_bool()
            || IsZoomed(hwnd).as_bool()
            || is_own_window(hwnd)
            || is_shell_window(hwnd)
        {
            return;
        }
        let Some((left, top, right, bottom)) = frame(hwnd) else {
            return;
        };
        let (lo, to, ro, bo) = frame_offsets(hwnd, (left, top, right, bottom));
        let Some(work) = work_area(hwnd) else {
            return;
        };
        let Some((x, y, width, height)) =
            target_frame((left, top, right, bottom), (lo, to, ro, bo), work, factor)
        else {
            return;
        };
        let _ = SetWindowPos(
            hwnd,
            None,
            x,
            y,
            width,
            height,
            SWP_NOACTIVATE | SWP_NOZORDER,
        );
    }
}

/// The frame a window of `frame` should take after scaling its visible part
/// by `factor`, centred in `work`.
fn target_frame(
    frame: (i32, i32, i32, i32),
    offsets: (i32, i32, i32, i32),
    work: RECT,
    factor: f64,
) -> Option<(i32, i32, i32, i32)> {
    let (lo, to, ro, bo) = offsets;
    let visible_width = (frame.2 - frame.0) - lo - ro;
    let visible_height = (frame.3 - frame.1) - to - bo;
    if visible_width <= 0 || visible_height <= 0 {
        return None;
    }
    let work_width = work.right - work.left;
    let work_height = work.bottom - work.top;
    if work_width <= 0 || work_height <= 0 {
        return None;
    }
    let width = ((visible_width as f64) * factor)
        .round()
        .clamp(160., work_width as f64) as i32;
    let height = ((visible_height as f64) * factor)
        .round()
        .clamp(120., work_height as f64) as i32;
    let x = work.left + (work_width - width) / 2 - lo;
    let y = work.top + (work_height - height) / 2 - to;
    Some((x, y, width + lo + ro, height + to + bo))
}

fn frame(hwnd: HWND) -> Option<(i32, i32, i32, i32)> {
    let mut rect = RECT::default();
    unsafe { GetWindowRect(hwnd, &mut rect) }.ok()?;
    (rect.right > rect.left && rect.bottom > rect.top).then_some((
        rect.left,
        rect.top,
        rect.right,
        rect.bottom,
    ))
}

/// The invisible DWM frame around a window's visible bounds.
fn frame_offsets(hwnd: HWND, frame: (i32, i32, i32, i32)) -> (i32, i32, i32, i32) {
    let mut visible = RECT::default();
    let dwm = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&raw mut visible).cast(),
            std::mem::size_of::<RECT>() as u32,
        )
    }
    .is_ok()
        && visible.right > visible.left
        && visible.bottom > visible.top;
    if dwm {
        (
            visible.left - frame.0,
            visible.top - frame.1,
            frame.2 - visible.right,
            frame.3 - visible.bottom,
        )
    } else {
        (0, 0, 0, 0)
    }
}

fn work_area(hwnd: HWND) -> Option<RECT> {
    let monitor = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
    if monitor.is_invalid() {
        return None;
    }
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    unsafe { GetMonitorInfoW(monitor, &mut info) }
        .as_bool()
        .then_some(info.rcWork)
        .filter(|work| work.right > work.left && work.bottom > work.top)
}

fn is_own_window(hwnd: HWND) -> bool {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    pid == std::process::id()
}

fn is_shell_window(hwnd: HWND) -> bool {
    let mut class = [0u16; 64];
    let len = unsafe { GetClassNameW(hwnd, &mut class) };
    if len <= 0 {
        return false;
    }
    let class = String::from_utf16_lossy(&class[..len as usize]);
    matches!(
        class.as_str(),
        "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
    )
}

#[cfg(test)]
mod tests {
    use super::target_frame;
    use windows::Win32::Foundation::RECT;

    const WORK: RECT = RECT {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1080,
    };

    #[test]
    fn wheel_scaling_keeps_the_visible_frame_centred_in_the_work_area() {
        let frame = (100, 100, 900, 700);
        let (x, y, width, height) = target_frame(frame, (0, 0, 0, 0), WORK, 1.1).unwrap();
        assert_eq!((width, height), (880, 660));
        assert_eq!((x, y), (520, 210));
    }

    #[test]
    fn wheel_scaling_never_exceeds_the_work_area() {
        let frame = (100, 100, 900, 700);
        let (x, y, width, height) = target_frame(frame, (0, 0, 0, 0), WORK, 10.).unwrap();
        assert_eq!((x, y, width, height), (0, 0, 1920, 1080));
    }
}
