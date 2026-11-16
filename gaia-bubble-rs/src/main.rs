//! gaia-bubble — the taskbar-preview path as a sense for biomeOS and the silicon eyes.
//!
//! Every top-level window is bubbled: drawn through the compositor (PrintWindow with full
//! content, so it works whichever GPU rendered the window), shrunk to a thumbnail, and kept
//! only if it changed since the last bubble. Read-only: nothing is focused, moved or resized.
//!
//! Bubbles stay on this machine, in %LOCALAPPDATA%\Gaia\bubbles — never under a served
//! data directory. Windows that exclude themselves from capture, or look private, are skipped.
//!
//!   gaia-bubble            one pass
//!   gaia-bubble watch [s]  a pass every s seconds (default 30)

use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const THUMB_W: i32 = 240;
const PRIVATE: &[&str] = &[
    "inprivate", "incognito", "private browsing", "bitwarden", "keepass", "1password",
    "password", "credential", "sign in", "log in", "login",
];

struct Bubble {
    hwnd: isize,
    title: String,
    exe: String,
    monitor: String,
    gpu: String,
    w: i32,
    h: i32,
    tw: u32,
    th: u32,
    rgba: Vec<u8>,
}

impl Bubble {
    /// Coarse fingerprint: quantized pixels, so cursor blinks and dithering don't count as change.
    fn fingerprint(&self) -> u64 {
        self.rgba.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &b| (h ^ u64::from(b >> 4)).wrapping_mul(0x100_0000_01b3))
    }

    fn luma(&self) -> f64 {
        let px = self.rgba.chunks_exact(4);
        let n = px.len().max(1) as f64;
        px.map(|p| 0.2126 * f64::from(p[0]) + 0.7152 * f64::from(p[1]) + 0.0722 * f64::from(p[2])).sum::<f64>() / n / 255.0
    }
}

fn home() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA").map_or_else(|| PathBuf::from("."), PathBuf::from);
    base.join("Gaia").join("bubbles")
}

fn write_png(path: &Path, b: &Bubble) -> std::io::Result<()> {
    let file = std::io::BufWriter::new(std::fs::File::create(path)?);
    let mut enc = png::Encoder::new(file, b.tw, b.th);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut w = enc.write_header().map_err(std::io::Error::other)?;
    w.write_image_data(&b.rgba).map_err(std::io::Error::other)
}

fn pass(seen: &mut HashMap<isize, u64>) -> std::io::Result<Value> {
    let dir = home();
    let latest = dir.join("latest");
    std::fs::create_dir_all(&latest)?;

    let (bubbles, private) = win::bubble_all();
    let mut changed = Vec::new();
    let mut per_gpu: HashMap<String, usize> = HashMap::new();
    let mut alive = Vec::new();
    for b in &bubbles {
        *per_gpu.entry(b.gpu.clone()).or_default() += 1;
        alive.push(b.hwnd);
        let fp = b.fingerprint();
        if seen.get(&b.hwnd) == Some(&fp) {
            continue;
        }
        seen.insert(b.hwnd, fp);
        write_png(&latest.join(format!("{:x}.png", b.hwnd)), b)?;
        changed.push(json!({
            "hwnd": format!("{:x}", b.hwnd), "title": b.title, "exe": b.exe,
            "monitor": b.monitor, "gpu": b.gpu, "w": b.w, "h": b.h,
            "luma": (b.luma() * 1000.0).round() / 1000.0,
        }));
    }

    // latest/ is "now": windows that closed lose their bubble.
    seen.retain(|h, _| alive.contains(h));
    for f in std::fs::read_dir(&latest)?.flatten() {
        let keep = f
            .path()
            .file_stem()
            .and_then(|s| isize::from_str_radix(&s.to_string_lossy(), 16).ok())
            .is_some_and(|h| alive.contains(&h));
        if !keep {
            let _ = std::fs::remove_file(f.path());
        }
    }

    let at = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let line = json!({
        "at_unix": at, "windows": bubbles.len(), "skipped_private": private,
        "per_gpu": per_gpu, "changed": changed,
    });
    use std::io::Write as _;
    let mut log = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("bubbles.jsonl"))?;
    writeln!(log, "{line}")?;
    Ok(line)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let every = match args.first().map(String::as_str) {
        None => None,
        Some("watch") => Some(args.get(1).and_then(|s| s.parse().ok()).unwrap_or(30u64).max(5)),
        Some(_) => {
            eprintln!("usage: gaia-bubble [watch [seconds]]");
            std::process::exit(2);
        }
    };
    win::dpi_aware();
    // Fingerprints persist so a one-shot pass also only keeps what changed.
    let state = home().join("seen.json");
    let mut seen: HashMap<isize, u64> = std::fs::read_to_string(&state)
        .ok()
        .and_then(|t| serde_json::from_str::<HashMap<String, u64>>(&t).ok())
        .map(|m| m.into_iter().filter_map(|(k, v)| Some((isize::from_str_radix(&k, 16).ok()?, v))).collect())
        .unwrap_or_default();
    loop {
        let result = pass(&mut seen);
        let saved: HashMap<String, u64> = seen.iter().map(|(h, f)| (format!("{h:x}"), *f)).collect();
        let _ = std::fs::write(&state, json!(saved).to_string());
        match result {
            Ok(line) => println!(
                "{} windows, {} changed, {} private skipped → {}",
                line["windows"], line["changed"].as_array().map_or(0, Vec::len), line["skipped_private"],
                home().display()
            ),
            Err(e) => eprintln!("bubble pass failed: {e}"),
        }
        match every {
            Some(s) => std::thread::sleep(Duration::from_secs(s)),
            None => break,
        }
    }
}

#[cfg(windows)]
mod win {
    use super::{Bubble, PRIVATE, THUMB_W};
    use std::collections::HashMap;
    use windows_sys::Win32::Foundation::{CloseHandle, BOOL, HWND, LPARAM, RECT, TRUE};
    use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
    use windows_sys::Win32::Graphics::Gdi::{
        CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, EnumDisplayDevicesW, GetDC,
        GetDIBits, GetMonitorInfoW, MonitorFromWindow, ReleaseDC, SelectObject, SetStretchBltMode, StretchBlt,
        BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, DISPLAY_DEVICEW, HALFTONE, MONITORINFO,
        MONITORINFOEXW, MONITOR_DEFAULTTONEAREST, SRCCOPY,
    };
    use windows_sys::Win32::Storage::Xps::PrintWindow;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows_sys::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowDisplayAffinity, GetWindowLongPtrW, GetWindowRect, GetWindowTextW,
        GetWindowThreadProcessId, IsIconic, IsWindowVisible, GWL_EXSTYLE, WS_EX_TOOLWINDOW,
    };

    const PW_RENDERFULLCONTENT: u32 = 2;

    pub(super) fn dpi_aware() {
        unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    }

    fn wide(s: &[u16]) -> String {
        String::from_utf16_lossy(&s[..s.iter().position(|&c| c == 0).unwrap_or(s.len())])
    }

    unsafe extern "system" fn collect(hwnd: HWND, lp: LPARAM) -> BOOL {
        (*(lp as *mut Vec<HWND>)).push(hwnd);
        TRUE
    }

    /// \\.\DISPLAYn → the adapter (GPU) driving it.
    fn adapters() -> HashMap<String, String> {
        let mut map = HashMap::new();
        for i in 0.. {
            let mut dd: DISPLAY_DEVICEW = unsafe { std::mem::zeroed() };
            dd.cb = std::mem::size_of::<DISPLAY_DEVICEW>() as u32;
            if unsafe { EnumDisplayDevicesW(std::ptr::null(), i, &mut dd, 0) } == 0 {
                break;
            }
            map.insert(wide(&dd.DeviceName), wide(&dd.DeviceString));
        }
        map
    }

    fn title(hwnd: HWND) -> String {
        let mut buf = [0u16; 512];
        let n = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
        String::from_utf16_lossy(&buf[..n.max(0) as usize])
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
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        path.rsplit('\\').next().unwrap_or_default().to_string()
    }

    fn monitor(hwnd: HWND) -> String {
        let hm = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
        let mut mi: MONITORINFOEXW = unsafe { std::mem::zeroed() };
        mi.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if unsafe { GetMonitorInfoW(hm, (&mut mi as *mut MONITORINFOEXW).cast::<MONITORINFO>()) } == 0 {
            return String::new();
        }
        wide(&mi.szDevice)
    }

    /// Windows a person would see in the taskbar, minus anything that opts out of capture.
    fn eligible(hwnd: HWND) -> Option<(i32, i32)> {
        unsafe {
            if IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 {
                return None;
            }
            if (GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32) & WS_EX_TOOLWINDOW != 0 {
                return None;
            }
            let mut cloaked = 0u32;
            DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED as _, (&mut cloaked as *mut u32).cast(), 4);
            if cloaked != 0 {
                return None;
            }
            let mut r: RECT = std::mem::zeroed();
            GetWindowRect(hwnd, &mut r);
            let (w, h) = (r.right - r.left, r.bottom - r.top);
            (w >= 64 && h >= 64).then_some((w, h))
        }
    }

    fn excluded(hwnd: HWND, title: &str) -> bool {
        let mut affinity = 0u32;
        unsafe { GetWindowDisplayAffinity(hwnd, &mut affinity) };
        let t = title.to_lowercase();
        affinity != 0 || PRIVATE.iter().any(|p| t.contains(p))
    }

    fn capture(hwnd: HWND, w: i32, h: i32) -> Option<(u32, u32, Vec<u8>)> {
        let tw = THUMB_W.min(w);
        let th = (h * tw / w).max(1);
        unsafe {
            let screen = GetDC(std::ptr::null_mut());
            let full_dc = CreateCompatibleDC(screen);
            let full = CreateCompatibleBitmap(screen, w, h);
            let old_full = SelectObject(full_dc, full);
            let drawn = PrintWindow(hwnd, full_dc, PW_RENDERFULLCONTENT) != 0;

            let thumb_dc = CreateCompatibleDC(screen);
            let thumb = CreateCompatibleBitmap(screen, tw, th);
            let old_thumb = SelectObject(thumb_dc, thumb);
            SetStretchBltMode(thumb_dc, HALFTONE);
            StretchBlt(thumb_dc, 0, 0, tw, th, full_dc, 0, 0, w, h, SRCCOPY);
            SelectObject(thumb_dc, old_thumb);

            let mut bmi: BITMAPINFO = std::mem::zeroed();
            bmi.bmiHeader = BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: tw,
                biHeight: -th,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..std::mem::zeroed()
            };
            let mut bgra = vec![0u8; (tw * th * 4) as usize];
            let rows = GetDIBits(thumb_dc, thumb, 0, th as u32, bgra.as_mut_ptr().cast(), &mut bmi, DIB_RGB_COLORS);

            SelectObject(full_dc, old_full);
            DeleteObject(full);
            DeleteObject(thumb);
            DeleteDC(full_dc);
            DeleteDC(thumb_dc);
            ReleaseDC(std::ptr::null_mut(), screen);

            if !drawn || rows == 0 {
                return None;
            }
            for px in bgra.chunks_exact_mut(4) {
                px.swap(0, 2);
                px[3] = 255;
            }
            Some((tw as u32, th as u32, bgra))
        }
    }

    /// Returns the bubbles and how many windows were skipped as private.
    pub(super) fn bubble_all() -> (Vec<Bubble>, usize) {
        let mut hwnds: Vec<HWND> = Vec::new();
        unsafe { EnumWindows(Some(collect), (&mut hwnds as *mut Vec<HWND>) as LPARAM) };
        let gpus = adapters();
        let mut out = Vec::new();
        let mut private = 0;
        for hwnd in hwnds {
            let Some((w, h)) = eligible(hwnd) else { continue };
            let t = title(hwnd);
            if t.trim().is_empty() {
                continue;
            }
            if excluded(hwnd, &t) {
                private += 1;
                continue;
            }
            let Some((tw, th, rgba)) = capture(hwnd, w, h) else { continue };
            let monitor = monitor(hwnd);
            out.push(Bubble {
                hwnd: hwnd as isize,
                gpu: gpus.get(&monitor).cloned().unwrap_or_default(),
                title: t,
                exe: exe(hwnd),
                monitor,
                w,
                h,
                tw,
                th,
                rgba,
            });
        }
        (out, private)
    }
}

#[cfg(not(windows))]
mod win {
    pub(super) fn dpi_aware() {}
    pub(super) fn bubble_all() -> (Vec<super::Bubble>, usize) {
        eprintln!("gaia-bubble reads the Windows compositor; nothing to bubble here");
        (Vec::new(), 0)
    }
}
