//! gaia-pin — the world stays put while an eye drops out and returns.
//!
//! Windows treats a display change as a reason to move every window: when the iGPU drops, the
//! left eye's windows are shoved onto the right eye and never go home. The pin inverts that.
//! Windows are pinned to the *monitor's identity* (its EDID path, not \\.\DISPLAYn, which
//! renumbers on every topology change) and to their place on it. While the layout is steady the
//! pins follow the user. When the layout changes, pins freeze; pins whose monitor is gone stay
//! frozen until it returns. Once the layout has settled, each window is put back exactly once.
//! The gap between the eyes may stretch however it likes — positions are monitor-relative.
//!
//! Log (no titles): %LOCALAPPDATA%\Gaia\pin\pin.jsonl
//!
//!   gaia-pin        run
//!   gaia-pin once   print the layout and the windows the pin would hold

use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const TICK: Duration = Duration::from_secs(2);
const SETTLE: Duration = Duration::from_secs(6);
const SLOP: i32 = 8;

#[derive(Clone, PartialEq, Debug)]
pub struct Monitor {
    id: String,
    device: String,
    origin: (i32, i32),
    size: (i32, i32),
}

#[derive(Debug)]
pub struct Win {
    hwnd: isize,
    exe: String,
    monitor: String,
    maximized: bool,
    minimized: bool,
    /// Restored-state rectangle from the window placement: left, top, right, bottom.
    normal: (i32, i32, i32, i32),
}

struct Pin {
    monitor: String,
    maximized: bool,
    /// Restored-state rectangle relative to the monitor origin: x, y, w, h.
    rel: (i32, i32, i32, i32),
}

fn log(event: &str, body: Value) {
    let dir = std::env::var_os("LOCALAPPDATA").map_or_else(|| PathBuf::from("."), PathBuf::from).join("Gaia").join("pin");
    let _ = std::fs::create_dir_all(&dir);
    let at = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let mut line = json!({"at_unix": at, "event": event});
    if let (Some(l), Value::Object(b)) = (line.as_object_mut(), body) {
        l.extend(b);
    }
    use std::io::Write as _;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("pin.jsonl")) {
        let _ = writeln!(f, "{line}");
    }
    println!("{line}");
}

fn layout_json(layout: &[Monitor]) -> Value {
    let gap = match layout {
        [a, b, ..] => json!([b.origin.0 - a.origin.0, b.origin.1 - a.origin.1]),
        _ => Value::Null,
    };
    json!({
        "monitors": layout.iter().map(|m| json!({"id": m.id, "device": m.device, "origin": [m.origin.0, m.origin.1], "size": [m.size.0, m.size.1]})).collect::<Vec<_>>(),
        "gap": gap,
    })
}

fn snapshot(pins: &mut HashMap<isize, Pin>, windows: &[Win], here: &HashMap<&str, &Monitor>) {
    let alive: HashSet<isize> = windows.iter().map(|w| w.hwnd).collect();
    pins.retain(|h, _| alive.contains(h));
    for w in windows {
        if w.minimized {
            continue;
        }
        if pins.get(&w.hwnd).is_some_and(|p| !here.contains_key(p.monitor.as_str())) {
            continue; // its eye is closed; hold the pin until it opens again
        }
        let Some(m) = here.get(w.monitor.as_str()) else { continue };
        let (l, t, r, b) = w.normal;
        pins.insert(w.hwnd, Pin { monitor: w.monitor.clone(), maximized: w.maximized, rel: (l - m.origin.0, t - m.origin.1, r - l, b - t) });
    }
}

fn restore(pins: &HashMap<isize, Pin>, windows: &[Win], here: &HashMap<&str, &Monitor>) -> Vec<Value> {
    let mut moved = Vec::new();
    for w in windows {
        let Some(p) = pins.get(&w.hwnd) else { continue };
        let Some(home) = here.get(p.monitor.as_str()) else { continue };
        if w.minimized {
            continue;
        }
        let (x, y, cw, ch) = p.rel;
        let target = (home.origin.0 + x, home.origin.1 + y, home.origin.0 + x + cw, home.origin.1 + y + ch);
        let off = (w.normal.0 - target.0).abs().max((w.normal.1 - target.1).abs());
        if w.monitor == p.monitor && w.maximized == p.maximized && off <= SLOP {
            continue;
        }
        if win::place(w.hwnd, target, p.maximized) {
            moved.push(json!({"exe": w.exe, "from": w.monitor, "to": p.monitor, "maximized": p.maximized}));
        }
    }
    moved
}

fn main() {
    win::dpi_aware();
    let once = std::env::args().nth(1).as_deref() == Some("once");
    let mut layout = win::monitors();
    if once {
        println!("{}", serde_json::to_string_pretty(&layout_json(&layout)).unwrap_or_default());
        for w in win::windows(&layout) {
            println!("  {:<28} {:<40} max={} min={} normal={:?}", w.exe, w.monitor, w.maximized, w.minimized, w.normal);
        }
        return;
    }

    log("start", layout_json(&layout));
    let mut pins: HashMap<isize, Pin> = HashMap::new();
    let mut unsettled_since: Option<Instant> = None;
    let mut disturbed = false;
    loop {
        let now = win::monitors();
        if now != layout {
            log("layout", layout_json(&now));
            layout = now;
            unsettled_since = Some(Instant::now());
            disturbed = true;
        } else if unsettled_since.is_some_and(|t| t.elapsed() >= SETTLE) {
            unsettled_since = None;
        }
        if unsettled_since.is_none() {
            let here: HashMap<&str, &Monitor> = layout.iter().map(|m| (m.id.as_str(), m)).collect();
            let windows = win::windows(&layout);
            if disturbed {
                disturbed = false;
                let fg = win::foreground();
                let moved = restore(&pins, &windows, &here);
                win::refocus(fg);
                if !moved.is_empty() {
                    log("restored", json!({"windows": moved}));
                }
            } else {
                snapshot(&mut pins, &windows, &here);
            }
        }
        std::thread::sleep(TICK);
    }
}

#[cfg(windows)]
mod win {
    use super::{Monitor, Win};
    use windows_sys::Win32::Foundation::{CloseHandle, BOOL, HWND, LPARAM, RECT, TRUE};
    use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
    use windows_sys::Win32::Graphics::Gdi::{
        EnumDisplayDevicesW, EnumDisplayMonitors, GetMonitorInfoW, MonitorFromWindow, DISPLAY_DEVICEW, HDC, HMONITOR,
        MONITORINFO, MONITORINFOEXW, MONITOR_DEFAULTTONEAREST,
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows_sys::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetForegroundWindow, GetWindowLongPtrW, GetWindowPlacement, GetWindowRect, GetWindowTextLengthW,
        GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, IsZoomed, SetForegroundWindow,
        SetWindowPlacement, GWL_EXSTYLE, SW_SHOWMAXIMIZED, SW_SHOWNOACTIVATE, WINDOWPLACEMENT, WS_EX_TOOLWINDOW,
    };

    const EDD_GET_DEVICE_INTERFACE_NAME: u32 = 1;

    pub(super) fn dpi_aware() {
        unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    }

    fn wide(s: &[u16]) -> String {
        String::from_utf16_lossy(&s[..s.iter().position(|&c| c == 0).unwrap_or(s.len())])
    }

    unsafe extern "system" fn collect_monitor(hm: HMONITOR, _: HDC, _: *mut RECT, lp: LPARAM) -> BOOL {
        (*(lp as *mut Vec<HMONITOR>)).push(hm);
        TRUE
    }

    unsafe extern "system" fn collect_window(hwnd: HWND, lp: LPARAM) -> BOOL {
        (*(lp as *mut Vec<HWND>)).push(hwnd);
        TRUE
    }

    fn device_of(hm: HMONITOR) -> Option<(String, RECT)> {
        let mut mi: MONITORINFOEXW = unsafe { std::mem::zeroed() };
        mi.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        (unsafe { GetMonitorInfoW(hm, (&mut mi as *mut MONITORINFOEXW).cast::<MONITORINFO>()) } != 0)
            .then(|| (wide(&mi.szDevice), mi.monitorInfo.rcMonitor))
    }

    /// The monitor's own path, e.g. "GSM7765#5&f876270&1&UID776": the panel and the port it hangs on.
    fn identity(device: &str) -> String {
        let name: Vec<u16> = device.encode_utf16().chain(Some(0)).collect();
        let mut dd: DISPLAY_DEVICEW = unsafe { std::mem::zeroed() };
        dd.cb = std::mem::size_of::<DISPLAY_DEVICEW>() as u32;
        if unsafe { EnumDisplayDevicesW(name.as_ptr(), 0, &mut dd, EDD_GET_DEVICE_INTERFACE_NAME) } == 0 {
            return device.to_string();
        }
        let path = wide(&dd.DeviceID);
        path.split_once("DISPLAY#")
            .and_then(|(_, rest)| rest.split_once("#{"))
            .map_or_else(|| device.to_string(), |(id, _)| id.to_string())
    }

    pub(super) fn monitors() -> Vec<Monitor> {
        let mut hms: Vec<HMONITOR> = Vec::new();
        unsafe {
            EnumDisplayMonitors(std::ptr::null_mut(), std::ptr::null(), Some(collect_monitor), (&mut hms as *mut Vec<HMONITOR>) as LPARAM)
        };
        let mut out: Vec<Monitor> = hms
            .into_iter()
            .filter_map(device_of)
            .map(|(device, r)| Monitor {
                id: identity(&device),
                device,
                origin: (r.left, r.top),
                size: (r.right - r.left, r.bottom - r.top),
            })
            .collect();
        out.sort_by(|a, b| a.id.cmp(&b.id));
        out
    }

    fn exe(hwnd: HWND) -> String {
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
        let h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if h.is_null() {
            return String::new();
        }
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = unsafe { QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len) };
        unsafe { CloseHandle(h) };
        if ok == 0 {
            return String::new();
        }
        String::from_utf16_lossy(&buf[..len as usize]).rsplit('\\').next().unwrap_or_default().to_string()
    }

    /// Windows a person would see in the taskbar.
    fn eligible(hwnd: HWND) -> bool {
        unsafe {
            if IsWindowVisible(hwnd) == 0 || GetWindowTextLengthW(hwnd) == 0 {
                return false;
            }
            if (GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32) & WS_EX_TOOLWINDOW != 0 {
                return false;
            }
            let mut cloaked = 0u32;
            DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED as _, (&mut cloaked as *mut u32).cast(), 4);
            if cloaked != 0 {
                return false;
            }
            let mut r: RECT = std::mem::zeroed();
            GetWindowRect(hwnd, &mut r);
            r.right - r.left >= 64 && r.bottom - r.top >= 64
        }
    }

    pub(super) fn windows(layout: &[Monitor]) -> Vec<Win> {
        let mut hwnds: Vec<HWND> = Vec::new();
        unsafe { EnumWindows(Some(collect_window), (&mut hwnds as *mut Vec<HWND>) as LPARAM) };
        hwnds
            .into_iter()
            .filter(|&h| eligible(h))
            .filter_map(|h| {
                let mut wp: WINDOWPLACEMENT = unsafe { std::mem::zeroed() };
                wp.length = std::mem::size_of::<WINDOWPLACEMENT>() as u32;
                if unsafe { GetWindowPlacement(h, &mut wp) } == 0 {
                    return None;
                }
                let device = device_of(unsafe { MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) })?.0;
                let monitor = layout.iter().find(|m| m.device == device)?.id.clone();
                let r = wp.rcNormalPosition;
                Some(Win {
                    hwnd: h as isize,
                    exe: exe(h),
                    monitor,
                    maximized: unsafe { IsZoomed(h) } != 0,
                    minimized: unsafe { IsIconic(h) } != 0,
                    normal: (r.left, r.top, r.right, r.bottom),
                })
            })
            .collect()
    }

    /// Put a window's restored rectangle at `normal` (placement coordinates), maximized if it was.
    /// Placement rectangles are workspace coordinates; the pin stores them relative to a monitor
    /// origin and writes them back the same way, so the workspace offset cancels.
    pub(super) fn place(hwnd: isize, normal: (i32, i32, i32, i32), maximized: bool) -> bool {
        let h = hwnd as HWND;
        let mut wp: WINDOWPLACEMENT = unsafe { std::mem::zeroed() };
        wp.length = std::mem::size_of::<WINDOWPLACEMENT>() as u32;
        if unsafe { IsWindow(h) } == 0 || unsafe { GetWindowPlacement(h, &mut wp) } == 0 {
            return false;
        }
        wp.flags = 0;
        wp.rcNormalPosition = RECT { left: normal.0, top: normal.1, right: normal.2, bottom: normal.3 };
        // Restore first so a maximized window actually changes monitor, then maximize there.
        wp.showCmd = SW_SHOWNOACTIVATE as u32;
        let ok = unsafe { SetWindowPlacement(h, &wp) } != 0;
        if ok && maximized {
            wp.showCmd = SW_SHOWMAXIMIZED as u32;
            unsafe { SetWindowPlacement(h, &wp) };
        }
        ok
    }

    pub(super) fn foreground() -> isize {
        unsafe { GetForegroundWindow() as isize }
    }

    pub(super) fn refocus(fg: isize) {
        if fg != 0 && unsafe { GetForegroundWindow() as isize } != fg {
            unsafe { SetForegroundWindow(fg as HWND) };
        }
    }
}

#[cfg(not(windows))]
mod win {
    use super::{Monitor, Win};
    pub(super) fn dpi_aware() {}
    pub(super) fn monitors() -> Vec<Monitor> {
        Vec::new()
    }
    pub(super) fn windows(_: &[Monitor]) -> Vec<Win> {
        Vec::new()
    }
    pub(super) fn place(_: isize, _: (i32, i32, i32, i32), _: bool) -> bool {
        false
    }
    pub(super) fn foreground() -> isize {
        0
    }
    pub(super) fn refocus(_: isize) {}
}
