//! Window-manager input hooks.
//!
//! Alt + wheel scales the foreground window; Alt + arrows and Alt + digits
//! place it; Alt + left drag moves it and Alt + right drag resizes it from the
//! nearest edge or corner. The low-level hooks live on their own thread with a
//! message loop; the switches are plain atomics so the settings page can turn
//! them on and off without restarting Argus.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Mutex, OnceLock};
use std::thread;
use std::time::Duration;

use argus_app::settings::WindowOptions;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::core::BOOL;
use windows::Win32::Graphics::Dwm::{
    DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_1, VK_2, VK_3, VK_4, VK_5, VK_6, VK_7, VK_8, VK_9, VK_CONTROL, VK_DOWN,
    VK_LEFT, VK_MENU, VK_NUMPAD1, VK_NUMPAD2, VK_NUMPAD3, VK_NUMPAD4, VK_NUMPAD5, VK_NUMPAD6,
    VK_NUMPAD7, VK_NUMPAD8, VK_NUMPAD9, VK_RIGHT, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, EnumWindows, GA_ROOT, GWL_EXSTYLE, GetAncestor, GetClassNameW,
    GetForegroundWindow, GetMessageW, GetWindowLongPtrW, GetWindowRect, IsIconic, IsWindowVisible,
    IsZoomed, KBDLLHOOKSTRUCT, MSG, MSLLHOOKSTRUCT, SetWindowPos, SetWindowsHookExW,
    WH_KEYBOARD_LL, WH_MOUSE_LL, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
    WM_MOUSEWHEEL, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SYSKEYDOWN, SWP_NOACTIVATE, SWP_NOZORDER,
    WS_EX_TOOLWINDOW,
};
use windows::Win32::UI::WindowsAndMessaging::WindowFromPoint;

static ALT_WHEEL: AtomicBool = AtomicBool::new(false);
static ALT_ARROWS: AtomicBool = AtomicBool::new(false);
static ALT_DIGITS: AtomicBool = AtomicBool::new(false);
static DRAG_MOVE: AtomicBool = AtomicBool::new(false);
static DRAG_RESIZE: AtomicBool = AtomicBool::new(false);
static SNAP_SCREEN: AtomicBool = AtomicBool::new(false);
static SNAP_WINDOW: AtomicBool = AtomicBool::new(false);
static ANIMATE: AtomicBool = AtomicBool::new(false);
static INSTALLED: OnceLock<()> = OnceLock::new();
static MOTION: AtomicU64 = AtomicU64::new(0);

/// Applies the switches the settings page has just saved.
pub(crate) fn apply(options: WindowOptions) {
    ALT_WHEEL.store(options.alt_wheel, Ordering::Relaxed);
    ALT_ARROWS.store(options.alt_arrows, Ordering::Relaxed);
    ALT_DIGITS.store(options.alt_digits, Ordering::Relaxed);
    DRAG_MOVE.store(options.drag_move, Ordering::Relaxed);
    DRAG_RESIZE.store(options.drag_resize, Ordering::Relaxed);
    SNAP_SCREEN.store(options.snap_screen, Ordering::Relaxed);
    SNAP_WINDOW.store(options.snap_window, Ordering::Relaxed);
    ANIMATE.store(options.animate, Ordering::Relaxed);
}

/// Installs the low-level hooks once, when a normal (non-test) instance starts.
pub(crate) fn install(options: WindowOptions) {
    apply(options);
    INSTALLED.get_or_init(|| {
        let (sender, receiver) = mpsc::channel();
        let _ = DRAG_TX.set(sender);
        if thread::Builder::new()
            .name("argus-window-drag".into())
            .spawn(move || drag_worker(receiver))
            .is_err()
        {
            log::warn!("window manager drag thread did not start");
        }
        let spawned = thread::Builder::new()
            .name("argus-window-hook".into())
            .spawn(|| unsafe {
                let mouse = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook), None, 0);
                if mouse.is_err() {
                    argus_core::diagnostics::windows_failure(
                        "window manager mouse hook",
                        &windows::core::Error::from_thread(),
                    );
                    return;
                }
                if SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_hook), None, 0).is_err() {
                    argus_core::diagnostics::windows_failure(
                        "window manager keyboard hook",
                        &windows::core::Error::from_thread(),
                    );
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

unsafe extern "system" fn mouse_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        if code >= 0 {
            let message = wparam.0 as u32;
            let mouse = &*(lparam.0 as *const MSLLHOOKSTRUCT);
            match message {
                WM_MOUSEWHEEL
                    if ALT_WHEEL.load(Ordering::Relaxed) && alt_down() =>
                {
                    let delta = (mouse.mouseData >> 16) as u16 as i16;
                    if delta != 0 {
                        scale_foreground(if delta > 0 { 1.1 } else { 0.9 });
                    }
                }
                WM_LBUTTONDOWN if alt_down() && DRAG_MOVE.load(Ordering::Relaxed) => {
                    if begin_drag(mouse.pt, false) {
                        return LRESULT(1);
                    }
                }
                WM_RBUTTONDOWN if alt_down() && DRAG_RESIZE.load(Ordering::Relaxed) => {
                    if begin_drag(mouse.pt, true) {
                        return LRESULT(1);
                    }
                }
                WM_MOUSEMOVE => update_drag(mouse.pt),
                WM_LBUTTONUP | WM_RBUTTONUP => end_drag(Some(mouse.pt)),
                _ => {}
            }
        }
        CallNextHookEx(None, code, wparam, lparam)
    }
}

unsafe extern "system" fn keyboard_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        if code >= 0 {
            let message = wparam.0 as u32;
            if (message == WM_KEYDOWN || message == WM_SYSKEYDOWN)
                && alt_down()
                && !ctrl_down()
            {
                let key = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
                match key.vkCode as u16 {
                    vk if vk == VK_LEFT.0 && ALT_ARROWS.load(Ordering::Relaxed) => {
                        place_edge(0)
                    }
                    vk if vk == VK_RIGHT.0 && ALT_ARROWS.load(Ordering::Relaxed) => {
                        place_edge(1)
                    }
                    vk if vk == VK_UP.0 && ALT_ARROWS.load(Ordering::Relaxed) => place_edge(2),
                    vk if vk == VK_DOWN.0 && ALT_ARROWS.load(Ordering::Relaxed) => place_edge(3),
                    vk if ALT_DIGITS.load(Ordering::Relaxed) => {
                        if let Some(digit) = digit_of(vk) {
                            place_grid(digit);
                        }
                    }
                    _ => {}
                }
            }
        }
        CallNextHookEx(None, code, wparam, lparam)
    }
}

fn alt_down() -> bool {
    key_down(VK_MENU)
}

fn ctrl_down() -> bool {
    key_down(VK_CONTROL)
}

fn key_down(key: windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY) -> bool {
    unsafe { (GetAsyncKeyState(key.0 as i32) as u16 & 0x8000) != 0 }
}

fn digit_of(vk: u16) -> Option<i32> {
    const TOP: [u16; 9] = [
        VK_1.0, VK_2.0, VK_3.0, VK_4.0, VK_5.0, VK_6.0, VK_7.0, VK_8.0, VK_9.0,
    ];
    const PAD: [u16; 9] = [
        VK_NUMPAD1.0,
        VK_NUMPAD2.0,
        VK_NUMPAD3.0,
        VK_NUMPAD4.0,
        VK_NUMPAD5.0,
        VK_NUMPAD6.0,
        VK_NUMPAD7.0,
        VK_NUMPAD8.0,
        VK_NUMPAD9.0,
    ];
    TOP.iter()
        .chain(PAD.iter())
        .position(|key| *key == vk)
        .map(|index| (index % 9) as i32 + 1)
}

/// Scales the foreground window, keeping its visible frame centred in the
/// work area and inside it, like winsnap's Alt + wheel.
fn scale_foreground(factor: f64) {
    let Some(hwnd) = foreground_target() else {
        return;
    };
    let Some((left, top, right, bottom)) = frame(hwnd) else {
        return;
    };
    let offsets = frame_offsets(hwnd, (left, top, right, bottom));
    let Some(work) = work_area(hwnd) else {
        return;
    };
    let Some((x, y, width, height)) =
        target_frame((left, top, right, bottom), offsets, work, factor)
    else {
        return;
    };
    set_frame(hwnd, (x, y, width, height));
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

fn place_edge(direction: i32) {
    let Some(hwnd) = foreground_target() else {
        return;
    };
    let Some((left, top, right, bottom)) = frame(hwnd) else {
        return;
    };
    let offsets = frame_offsets(hwnd, (left, top, right, bottom));
    let Some(work) = work_area(hwnd) else {
        return;
    };
    let Some(target) = edge_frame((left, top, right, bottom), offsets, work, direction) else {
        return;
    };
    animate_to(hwnd, target);
}

fn place_grid(digit: i32) {
    let Some(hwnd) = foreground_target() else {
        return;
    };
    let Some((left, top, right, bottom)) = frame(hwnd) else {
        return;
    };
    let offsets = frame_offsets(hwnd, (left, top, right, bottom));
    let Some(work) = work_area(hwnd) else {
        return;
    };
    let Some(target) = grid_frame((left, top, right, bottom), offsets, work, digit) else {
        return;
    };
    animate_to(hwnd, target);
}

fn edge_frame(
    frame: (i32, i32, i32, i32),
    offsets: (i32, i32, i32, i32),
    work: RECT,
    direction: i32,
) -> Option<(i32, i32, i32, i32)> {
    let (lo, to, ro, bo) = offsets;
    let width = frame.2 - frame.0;
    let height = frame.3 - frame.1;
    if width <= 0 || height <= 0 || work.right <= work.left || work.bottom <= work.top {
        return None;
    }
    let (x, y) = match direction {
        0 => (work.left - lo, frame.1),
        1 => (work.right - width + ro, frame.1),
        2 => (frame.0, work.top - to),
        3 => (frame.0, work.bottom - height + bo),
        _ => return None,
    };
    Some((x, y, width, height))
}

fn grid_frame(
    frame: (i32, i32, i32, i32),
    offsets: (i32, i32, i32, i32),
    work: RECT,
    digit: i32,
) -> Option<(i32, i32, i32, i32)> {
    if !(1..=9).contains(&digit) {
        return None;
    }
    let (lo, to, ro, bo) = offsets;
    let frame_width = frame.2 - frame.0;
    let frame_height = frame.3 - frame.1;
    let visible_width = frame_width - lo - ro;
    let visible_height = frame_height - to - bo;
    let work_width = work.right - work.left;
    let work_height = work.bottom - work.top;
    if visible_width <= 0
        || visible_height <= 0
        || work_width <= 0
        || work_height <= 0
    {
        return None;
    }
    let column = (digit - 1) % 3;
    let row = 2 - (digit - 1) / 3;
    let visible_x = match column {
        0 => work.left,
        1 => work.left + (work_width - visible_width) / 2,
        _ => work.right - visible_width,
    };
    let visible_y = match row {
        0 => work.top,
        1 => work.top + (work_height - visible_height) / 2,
        _ => work.bottom - visible_height,
    };
    Some((visible_x - lo, visible_y - to, frame_width, frame_height))
}

fn foreground_target() -> Option<HWND> {
    unsafe {
        let hwnd = GetForegroundWindow();
        (!hwnd.0.is_null()
            && !IsIconic(hwnd).as_bool()
            && !IsZoomed(hwnd).as_bool()
            && !is_shell_window(hwnd))
        .then_some(hwnd)
    }
}

fn set_frame(hwnd: HWND, frame: (i32, i32, i32, i32)) {
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            None,
            frame.0,
            frame.1,
            frame.2,
            frame.3,
            SWP_NOACTIVATE | SWP_NOZORDER,
        );
    }
}

/// Moves a window to `target`, interpolated over about 160 ms when the
/// placement animation is on. A new placement cancels the old motion.
fn animate_to(hwnd: HWND, target: (i32, i32, i32, i32)) {
    if !ANIMATE.load(Ordering::Relaxed) {
        set_frame(hwnd, target);
        return;
    }
    let Some((left, top, right, bottom)) = frame(hwnd) else {
        set_frame(hwnd, target);
        return;
    };
    let start = (left, top, right - left, bottom - top);
    if start.2 <= 0 || start.3 <= 0 {
        set_frame(hwnd, target);
        return;
    }
    let generation = MOTION.fetch_add(1, Ordering::Relaxed) + 1;
    let raw = hwnd.0 as isize;
    thread::spawn(move || {
        let hwnd = HWND(raw as *mut _);
        for step in 1..=10 {
            if MOTION.load(Ordering::Relaxed) != generation {
                return;
            }
            let t = step as f64 / 10.;
            let frame = (
                lerp(start.0, target.0, t),
                lerp(start.1, target.1, t),
                lerp(start.2, target.2, t),
                lerp(start.3, target.3, t),
            );
            set_frame(hwnd, frame);
            thread::sleep(Duration::from_millis(16));
        }
    });
}

fn lerp(from: i32, to: i32, t: f64) -> i32 {
    (from as f64 + (to - from) as f64 * t).round() as i32
}

#[derive(Clone)]
struct Drag {
    hwnd: isize,
    start_x: i32,
    start_y: i32,
    frame: (i32, i32, i32, i32),
    /// Visible bounds and the DWM frame around them: snapping targets the
    /// part the user sees, not the invisible resize border.
    visible: (i32, i32, i32, i32),
    offsets: (i32, i32, i32, i32),
    resize: u8,
    generation: u64,
    candidates: Vec<(i32, i32, i32, i32)>,
    anchor_x: Option<i32>,
    anchor_y: Option<i32>,
}

enum DragRequest {
    Update { point: POINT, generation: u64 },
}

const LEFT: u8 = 1;
const RIGHT: u8 = 2;
const TOP: u8 = 4;
const BOTTOM: u8 = 8;
const SNAP: i32 = 8;
/// Once snapped, the window stays on the anchor until the pointer moves this
/// far from it; without the hysteresis the next few pixels unsnap and snap
/// again, which looks like snapping "not working".
const SNAP_ESCAPE: i32 = 30;

static DRAG: Mutex<Option<Drag>> = Mutex::new(None);
static DRAG_TX: OnceLock<Sender<DragRequest>> = OnceLock::new();

/// High-polling mice can deliver several moves per millisecond. Resizing from
/// the hook itself blocks input behind the UI's layout and repaint, so moves
/// are coalesced on a worker: it keeps the latest point and applies at most
/// one frame every 8 ms.
const DRAG_INTERVAL: Duration = Duration::from_millis(8);

fn begin_drag(point: POINT, resize: bool) -> bool {
    unsafe {
        let hwnd = WindowFromPoint(point);
        if hwnd.0.is_null() {
            return false;
        }
        let hwnd = GetAncestor(hwnd, GA_ROOT);
        if hwnd.0.is_null()
            || IsIconic(hwnd).as_bool()
            || IsZoomed(hwnd).as_bool()
            || is_shell_window(hwnd)
        {
            return false;
        }
        let Some((left, top, right, bottom)) = frame(hwnd) else {
            return false;
        };
        let visible = visible_bounds(hwnd).unwrap_or((left, top, right, bottom));
        let offsets = (
            visible.0 - left,
            visible.1 - top,
            right - (visible.0 + visible.2),
            bottom - (visible.1 + visible.3),
        );
        let direction = if resize {
            resize_direction(point, (left, top, right, bottom))
        } else {
            0
        };
        let candidates = if direction == 0 && SNAP_WINDOW.load(Ordering::Relaxed) {
            collect_candidates(hwnd)
        } else {
            Vec::new()
        };
        let generation = MOTION.fetch_add(1, Ordering::Relaxed) + 1;
        *DRAG.lock().unwrap() = Some(Drag {
            hwnd: hwnd.0 as isize,
            start_x: point.x,
            start_y: point.y,
            frame: (left, top, right, bottom),
            visible,
            offsets,
            resize: direction,
            generation,
            candidates,
            anchor_x: None,
            anchor_y: None,
        });
        true
    }
}

fn update_drag(point: POINT) {
    if !alt_down() {
        end_drag(None);
        return;
    }
    let generation = DRAG.lock().unwrap().as_ref().map(|drag| drag.generation);
    let Some(generation) = generation else {
        return;
    };
    if let Some(sender) = DRAG_TX.get() {
        let _ = sender.send(DragRequest::Update { point, generation });
    } else if let Some(mut drag) = DRAG.lock().unwrap().clone() {
        apply_drag(point, &mut drag);
    }
}

fn drag_worker(receiver: Receiver<DragRequest>) {
    while let Ok(first) = receiver.recv() {
        let mut latest = first;
        while let Ok(next) = receiver.try_recv() {
            latest = next;
        }
        if let DragRequest::Update { point, generation } = latest {
            let drag = DRAG.lock().unwrap().clone();
            if let Some(mut drag) = drag
                && drag.generation == generation
            {
                apply_drag(point, &mut drag);
                let mut current = DRAG.lock().unwrap();
                if let Some(current) = current.as_mut()
                    && current.generation == generation
                {
                    current.anchor_x = drag.anchor_x;
                    current.anchor_y = drag.anchor_y;
                }
            }
        }
        thread::sleep(DRAG_INTERVAL);
    }
}

fn apply_drag(point: POINT, drag: &mut Drag) {
    let hwnd = HWND(drag.hwnd as *mut _);
    let dx = point.x - drag.start_x;
    let dy = point.y - drag.start_y;
    let (left, top, right, bottom) = drag.frame;
    if drag.resize == 0 {
        let (vx, vy, vw, vh) = drag.visible;
        let (vx, vy) = (vx + dx, vy + dy);
        let mut anchors_x = Vec::new();
        let mut anchors_y = Vec::new();
        if SNAP_SCREEN.load(Ordering::Relaxed)
            && let Some(work) = work_area(hwnd)
        {
            anchors_x.extend([work.left, work.right - vw]);
            anchors_y.extend([work.top, work.bottom - vh]);
        }
        if SNAP_WINDOW.load(Ordering::Relaxed) {
            for (cl, ct, cr, cb) in &drag.candidates {
                if vy <= *cb && *ct <= vy + vh {
                    anchors_x.extend([*cr, *cl - vw, *cl, *cr - vw]);
                }
                if vx <= *cr && *cl <= vx + vw {
                    anchors_y.extend([*cb, *ct - vh, *ct, *cb - vh]);
                }
            }
        }
        let anchor_x = pick_anchor(vx, drag.anchor_x, &anchors_x);
        let anchor_y = pick_anchor(vy, drag.anchor_y, &anchors_y);
        drag.anchor_x = anchor_x;
        drag.anchor_y = anchor_y;
        let target_x = anchor_x.unwrap_or(vx) - drag.offsets.0;
        let target_y = anchor_y.unwrap_or(vy) - drag.offsets.1;
        if target_x != left || target_y != top {
            set_frame(hwnd, (target_x, target_y, right - left, bottom - top));
        }
        return;
    }
    let mut new_left = left;
    let mut new_top = top;
    let mut new_right = right;
    let mut new_bottom = bottom;
    if drag.resize & LEFT != 0 {
        new_left = (left + dx).min(right - 160);
    }
    if drag.resize & RIGHT != 0 {
        new_right = (right + dx).max(left + 160);
    }
    if drag.resize & TOP != 0 {
        new_top = (top + dy).min(bottom - 120);
    }
    if drag.resize & BOTTOM != 0 {
        new_bottom = (bottom + dy).max(top + 120);
    }
    if (new_left, new_top, new_right, new_bottom) == (left, top, right, bottom) {
        return;
    }
    set_frame(
        hwnd,
        (
            new_left,
            new_top,
            new_right - new_left,
            new_bottom - new_top,
        ),
    );
}

fn end_drag(point: Option<POINT>) {
    if let Some(point) = point
        && let Some(mut drag) = DRAG.lock().unwrap().clone()
    {
        apply_drag(point, &mut drag);
    }
    *DRAG.lock().unwrap() = None;
}

fn resize_direction(point: POINT, frame: (i32, i32, i32, i32)) -> u8 {
    let (left, top, right, bottom) = frame;
    let mut direction = 0;
    if (point.x - left).abs() <= SNAP {
        direction |= LEFT;
    } else if (right - point.x).abs() <= SNAP {
        direction |= RIGHT;
    }
    if (point.y - top).abs() <= SNAP {
        direction |= TOP;
    } else if (bottom - point.y).abs() <= SNAP {
        direction |= BOTTOM;
    }
    if direction == 0 {
        direction |= if point.x < (left + right) / 2 {
            LEFT
        } else {
            RIGHT
        };
        direction |= if point.y < (top + bottom) / 2 {
            TOP
        } else {
            BOTTOM
        };
    }
    direction
}

/// Keeps an already reached anchor until the pointer escapes its 30 px
/// hysteresis, otherwise picks the nearest anchor within 8 px.
fn pick_anchor(pos: i32, current: Option<i32>, anchors: &[i32]) -> Option<i32> {
    if let Some(anchor) = current
        && (pos - anchor).abs() <= SNAP_ESCAPE
    {
        return Some(anchor);
    }
    let mut best = None;
    let mut best_distance = SNAP + 1;
    for &anchor in anchors {
        let distance = (pos - anchor).abs();
        if distance <= SNAP && distance < best_distance {
            best = Some(anchor);
            best_distance = distance;
        }
    }
    best
}

struct EnumCandidates {
    skip: HWND,
    rects: Vec<(i32, i32, i32, i32)>,
}

/// The visible rectangles of the other top-level windows, cached when a
/// move begins. A titleless but visible app window still counts; cloaked
/// windows, tool windows and the shell do not.
fn collect_candidates(skip: HWND) -> Vec<(i32, i32, i32, i32)> {
    let mut state = EnumCandidates {
        skip,
        rects: Vec::new(),
    };
    unsafe {
        let _ = EnumWindows(
            Some(collect_window),
            LPARAM((&raw mut state) as *mut _ as isize),
        );
    }
    state.rects
}

unsafe extern "system" fn collect_window(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let state = unsafe { &mut *(lparam.0 as *mut EnumCandidates) };
    if hwnd == state.skip
        || !unsafe { IsWindowVisible(hwnd) }.as_bool()
        || unsafe { IsIconic(hwnd) }.as_bool()
        || is_shell_window(hwnd)
        || is_cloaked(hwnd)
        || (unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32 & WS_EX_TOOLWINDOW.0) != 0
    {
        return BOOL(1);
    }
    if let Some((left, top, width, height)) = visible_bounds(hwnd)
        && width >= 80
        && height >= 40
    {
        state.rects.push((left, top, left + width, top + height));
    }
    BOOL(1)
}

fn visible_bounds(hwnd: HWND) -> Option<(i32, i32, i32, i32)> {
    let mut rect = RECT::default();
    let dwm = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&raw mut rect).cast(),
            std::mem::size_of::<RECT>() as u32,
        )
    }
    .is_ok()
        && rect.right > rect.left
        && rect.bottom > rect.top;
    if !dwm {
        unsafe { GetWindowRect(hwnd, &mut rect) }.ok()?;
    }
    (rect.right > rect.left && rect.bottom > rect.top)
        .then_some((rect.left, rect.top, rect.right - rect.left, rect.bottom - rect.top))
}

fn is_cloaked(hwnd: HWND) -> bool {
    let mut cloaked = 0u32;
    unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            (&raw mut cloaked).cast(),
            std::mem::size_of::<u32>() as u32,
        )
    }
    .is_ok()
        && cloaked != 0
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
    let Some((left, top, width, height)) = visible_bounds(hwnd) else {
        return (0, 0, 0, 0);
    };
    (
        left - frame.0,
        top - frame.1,
        frame.2 - (left + width),
        frame.3 - (top + height),
    )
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
    use super::{edge_frame, grid_frame, pick_anchor, target_frame};
    use windows::Win32::Foundation::RECT;

    const WORK: RECT = RECT {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1080,
    };
    const FRAME: (i32, i32, i32, i32) = (100, 100, 900, 700);

    #[test]
    fn wheel_scaling_keeps_the_visible_frame_centred_in_the_work_area() {
        let (x, y, width, height) = target_frame(FRAME, (0, 0, 0, 0), WORK, 1.1).unwrap();
        assert_eq!((width, height), (880, 660));
        assert_eq!((x, y), (520, 210));
    }

    #[test]
    fn wheel_scaling_never_exceeds_the_work_area() {
        let (x, y, width, height) = target_frame(FRAME, (0, 0, 0, 0), WORK, 10.).unwrap();
        assert_eq!((x, y, width, height), (0, 0, 1920, 1080));
    }

    #[test]
    fn arrows_touch_the_work_area_edges() {
        assert_eq!(
            edge_frame(FRAME, (0, 0, 0, 0), WORK, 0),
            Some((0, 100, 800, 600))
        );
        assert_eq!(
            edge_frame(FRAME, (0, 0, 0, 0), WORK, 1),
            Some((1120, 100, 800, 600))
        );
        assert_eq!(
            edge_frame(FRAME, (0, 0, 0, 0), WORK, 2),
            Some((100, 0, 800, 600))
        );
        assert_eq!(
            edge_frame(FRAME, (0, 0, 0, 0), WORK, 3),
            Some((100, 480, 800, 600))
        );
    }

    #[test]
    fn digits_use_the_three_by_three_grid() {
        assert_eq!(
            grid_frame(FRAME, (0, 0, 0, 0), WORK, 1),
            Some((0, 480, 800, 600))
        );
        assert_eq!(
            grid_frame(FRAME, (0, 0, 0, 0), WORK, 5),
            Some((560, 240, 800, 600))
        );
        assert_eq!(
            grid_frame(FRAME, (0, 0, 0, 0), WORK, 9),
            Some((1120, 0, 800, 600))
        );
    }

    #[test]
    fn snapping_uses_the_nearest_edge_within_the_threshold() {
        assert_eq!(pick_anchor(103, None, &[100, 200]), Some(100));
        assert_eq!(pick_anchor(190, None, &[100, 200]), None);
        assert_eq!(pick_anchor(195, None, &[100, 200]), Some(200));
        assert_eq!(pick_anchor(500, None, &[]), None);
    }

    #[test]
    fn a_snapped_edge_holds_until_the_pointer_escapes() {
        assert_eq!(pick_anchor(120, Some(100), &[100, 200]), Some(100));
        assert_eq!(pick_anchor(131, Some(100), &[100, 200]), None);
        assert_eq!(pick_anchor(190, Some(200), &[100, 200]), Some(200));
    }
}
