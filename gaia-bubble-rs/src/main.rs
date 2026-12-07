//! gaia-bubble — the taskbar-preview path as a sense for biomeOS and the silicon eyes.
//!
//! Every top-level window is bubbled: drawn through the compositor (PrintWindow with full
//! content, so it works whichever GPU rendered the window), shrunk to a thumbnail, and kept
//! only if it changed since the last bubble. Read-only: nothing is focused, moved or resized.
//!
//! Bubbles stay on this machine, in %LOCALAPPDATA%\Gaia\bubbles — never under a served
//! data directory. Windows that exclude themselves from capture, or look private, are skipped.
//!
//! Each pass also demixes the eyes and remixes them, into bubbles\eyes:
//!   eye1-right  the dGPU monitor          eye2-left   the iGPU monitor
//!   eye3-blend  both, in desktop layout, framed in their GPU's colour
//!   eye4-delta  what moved since the last pass
//!   eye5-plane  the taskbars — the plane both eyes share
//! Private windows are blacked out before anything is scaled.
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
        luma(&self.rgba)
    }
}

fn luma(rgba: &[u8]) -> f64 {
    let px = rgba.chunks_exact(4);
    let n = px.len().max(1) as f64;
    px.map(|p| 0.2126 * f64::from(p[0]) + 0.7152 * f64::from(p[1]) + 0.0722 * f64::from(p[2])).sum::<f64>() / n / 255.0
}

/// Screen-space rectangle: left, top, right, bottom.
type Rect = (i32, i32, i32, i32);

struct Img {
    w: u32,
    h: u32,
    rgba: Vec<u8>,
}

impl Img {
    fn frame(&mut self, (l, t, r, b): (u32, u32, u32, u32), rgb: [u8; 3], thick: u32) {
        let (r, b) = (r.min(self.w), b.min(self.h));
        for y in t..b {
            for x in l..r {
                if x < l + thick || x + thick >= r || y < t + thick || y + thick >= b {
                    let i = ((y * self.w + x) * 4) as usize;
                    self.rgba[i..i + 3].copy_from_slice(&rgb);
                }
            }
        }
    }

    /// Dimmed copy of `self` with what moved since `prev` lit up, and the fraction that moved.
    fn delta(&self, prev: &Self) -> Option<(Self, f64)> {
        if (self.w, self.h) != (prev.w, prev.h) {
            return None;
        }
        let mut moved = 0usize;
        let mut rgba = Vec::with_capacity(self.rgba.len());
        for (a, b) in self.rgba.chunks_exact(4).zip(prev.rgba.chunks_exact(4)) {
            let d: u32 = (0..3).map(|i| u32::from(a[i].abs_diff(b[i]))).sum();
            if d > 48 {
                moved += 1;
                rgba.extend_from_slice(&[255, 64, 255, 255]);
            } else {
                rgba.extend_from_slice(&[a[0] / 4, a[1] / 4, a[2] / 4, 255]);
            }
        }
        let frac = moved as f64 / (self.rgba.len() / 4).max(1) as f64;
        Some((Self { w: self.w, h: self.h, rgba }, frac))
    }

    fn stack(parts: &[Self]) -> Option<Self> {
        let w = parts.iter().map(|p| p.w).max()?;
        let h = parts.iter().map(|p| p.h).sum();
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        for p in parts {
            for row in p.rgba.chunks_exact((p.w * 4) as usize) {
                rgba.extend_from_slice(row);
                rgba.resize(rgba.len() + ((w - p.w) * 4) as usize, 0);
            }
        }
        for px in rgba.chunks_exact_mut(4) {
            px[3] = 255;
        }
        Some(Self { w, h, rgba })
    }
}

fn home() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA").map_or_else(|| PathBuf::from("."), PathBuf::from);
    base.join("Gaia").join("bubbles")
}

fn write_png(path: &Path, w: u32, h: u32, rgba: &[u8]) -> std::io::Result<()> {
    let file = std::io::BufWriter::new(std::fs::File::create(path)?);
    let mut enc = png::Encoder::new(file, w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut wr = enc.write_header().map_err(std::io::Error::other)?;
    wr.write_image_data(rgba).map_err(std::io::Error::other)
}

const EYE_H: u32 = 360;
const BLEND_H: u32 = 480;
const NVIDIA_GREEN: [u8; 3] = [118, 185, 0];
const AMD_RED: [u8; 3] = [237, 28, 36];

fn scaled(len: i32, s: f64) -> u32 {
    ((f64::from(len) * s).round() as u32).max(1)
}

/// Demix the eyes per GPU, then remix them into blend, delta and the shared plane.
fn remix(dir: &Path, prev: &mut Option<Img>, private: &[Rect]) -> std::io::Result<Value> {
    let eyes = dir.join("eyes");
    std::fs::create_dir_all(&eyes)?;
    let screens = win::screens();
    let mut out = serde_json::Map::new();

    for s in &screens {
        let (name, role) = if s.gpu.contains("NVIDIA") {
            ("eye1-right", "right")
        } else if s.gpu.contains("AMD") || s.gpu.contains("Radeon") {
            ("eye2-left", "left")
        } else {
            continue;
        };
        let (w, h) = (s.rect.2 - s.rect.0, s.rect.3 - s.rect.1);
        let k = f64::from(EYE_H) / f64::from(h.max(1));
        let (ow, oh) = (scaled(w, k), scaled(h, k));
        if let Some(rgba) = win::grab(s.rect, ow, oh, private) {
            write_png(&eyes.join(format!("{name}.png")), ow, oh, &rgba)?;
            out.insert(role.into(), json!({"monitor": s.name, "gpu": s.gpu, "luma": (luma(&rgba) * 1000.0).round() / 1000.0}));
        }
    }

    if let (Some(l), Some(t), Some(r), Some(b)) = (
        screens.iter().map(|s| s.rect.0).min(),
        screens.iter().map(|s| s.rect.1).min(),
        screens.iter().map(|s| s.rect.2).max(),
        screens.iter().map(|s| s.rect.3).max(),
    ) {
        let k = f64::from(BLEND_H) / f64::from((b - t).max(1));
        let (ow, oh) = (scaled(r - l, k), scaled(b - t, k));
        if let Some(rgba) = win::grab((l, t, r, b), ow, oh, private) {
            let mut blend = Img { w: ow, h: oh, rgba };
            for s in &screens {
                let colour = if s.gpu.contains("NVIDIA") { NVIDIA_GREEN } else { AMD_RED };
                let at = |v: i32, o: i32| (f64::from(v - o) * k).round() as u32;
                blend.frame((at(s.rect.0, l), at(s.rect.1, t), at(s.rect.2, l), at(s.rect.3, t)), colour, 3);
            }
            write_png(&eyes.join("eye3-blend.png"), blend.w, blend.h, &blend.rgba)?;
            if let Some((d, frac)) = prev.as_ref().and_then(|p| blend.delta(p)) {
                write_png(&eyes.join("eye4-delta.png"), d.w, d.h, &d.rgba)?;
                out.insert("moved".into(), json!((frac * 10_000.0).round() / 10_000.0));
            }
            *prev = Some(blend);
        }
    }

    let bars: Vec<Img> = win::taskbars()
        .into_iter()
        .filter_map(|r| {
            let (ow, oh) = (scaled(r.2 - r.0, 0.5), scaled(r.3 - r.1, 0.5));
            win::grab(r, ow, oh, private).map(|rgba| Img { w: ow, h: oh, rgba })
        })
        .collect();
    if let Some(plane) = Img::stack(&bars) {
        write_png(&eyes.join("eye5-plane.png"), plane.w, plane.h, &plane.rgba)?;
        out.insert("taskbars".into(), json!(bars.len()));
    }
    Ok(Value::Object(out))
}

fn pass(seen: &mut HashMap<isize, u64>, prev: &mut Option<Img>) -> std::io::Result<Value> {
    let dir = home();
    let latest = dir.join("latest");
    std::fs::create_dir_all(&latest)?;

    let (bubbles, private_rects) = win::bubble_all();
    let private = private_rects.len();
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
        write_png(&latest.join(format!("{:x}.png", b.hwnd)), b.tw, b.th, &b.rgba)?;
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

    let eyes = remix(&dir, prev, &private_rects).unwrap_or_else(|e| json!({"error": e.to_string()}));

    let at = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let line = json!({
        "at_unix": at, "windows": bubbles.len(), "skipped_private": private,
        "per_gpu": per_gpu, "changed": changed, "eyes": eyes,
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
    let mut prev = None;
    loop {
        let result = pass(&mut seen, &mut prev);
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
    use super::{Bubble, Rect, PRIVATE, THUMB_W};
    use std::collections::HashMap;
    use windows_sys::Win32::Foundation::{CloseHandle, BOOL, HWND, LPARAM, RECT, TRUE};
    use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
    use windows_sys::Win32::Graphics::Gdi::{
        BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, EnumDisplayDevicesW,
        EnumDisplayMonitors, FillRect, GetDC, GetDIBits, GetMonitorInfoW, GetStockObject, MonitorFromWindow,
        ReleaseDC, SelectObject, SetStretchBltMode, StretchBlt, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLACK_BRUSH,
        CAPTUREBLT, DIB_RGB_COLORS, DISPLAY_DEVICEW, HALFTONE, HBITMAP, HDC, HMONITOR, MONITORINFO, MONITORINFOEXW,
        MONITOR_DEFAULTTONEAREST, SRCCOPY,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::FindWindowExW;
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

            let rgba = shrink(screen, full_dc, w, h, tw, th);
            SelectObject(full_dc, old_full);
            DeleteObject(full);
            DeleteDC(full_dc);
            ReleaseDC(std::ptr::null_mut(), screen);
            if !drawn {
                return None;
            }
            Some((tw as u32, th as u32, rgba?))
        }
    }

    /// HALFTONE-scale `src` (w×h) to tw×th and read it back as RGBA.
    unsafe fn shrink(screen: HDC, src: HDC, w: i32, h: i32, tw: i32, th: i32) -> Option<Vec<u8>> {
        let dc = CreateCompatibleDC(screen);
        let bmp: HBITMAP = CreateCompatibleBitmap(screen, tw, th);
        let old = SelectObject(dc, bmp);
        SetStretchBltMode(dc, HALFTONE);
        StretchBlt(dc, 0, 0, tw, th, src, 0, 0, w, h, SRCCOPY);
        SelectObject(dc, old);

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
        let mut px = vec![0u8; (tw * th * 4) as usize];
        let rows = GetDIBits(dc, bmp, 0, th as u32, px.as_mut_ptr().cast(), &mut bmi, DIB_RGB_COLORS);
        DeleteObject(bmp);
        DeleteDC(dc);
        if rows == 0 {
            return None;
        }
        for p in px.chunks_exact_mut(4) {
            p.swap(0, 2);
            p[3] = 255;
        }
        Some(px)
    }

    pub(super) struct Screen {
        pub name: String,
        pub gpu: String,
        pub rect: Rect,
    }

    unsafe extern "system" fn collect_monitor(hm: HMONITOR, _: HDC, _: *mut RECT, lp: LPARAM) -> BOOL {
        (*(lp as *mut Vec<HMONITOR>)).push(hm);
        TRUE
    }

    pub(super) fn screens() -> Vec<Screen> {
        let mut hms: Vec<HMONITOR> = Vec::new();
        unsafe {
            EnumDisplayMonitors(std::ptr::null_mut(), std::ptr::null(), Some(collect_monitor), (&mut hms as *mut Vec<HMONITOR>) as LPARAM)
        };
        let gpus = adapters();
        hms.into_iter()
            .filter_map(|hm| {
                let mut mi: MONITORINFOEXW = unsafe { std::mem::zeroed() };
                mi.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
                if unsafe { GetMonitorInfoW(hm, (&mut mi as *mut MONITORINFOEXW).cast::<MONITORINFO>()) } == 0 {
                    return None;
                }
                let r = mi.monitorInfo.rcMonitor;
                let name = wide(&mi.szDevice);
                Some(Screen { gpu: gpus.get(&name).cloned().unwrap_or_default(), name, rect: (r.left, r.top, r.right, r.bottom) })
            })
            .collect()
    }

    /// What the compositor shows in `rect` (screen space), private windows blacked out, scaled to ow×oh.
    pub(super) fn grab(rect: Rect, ow: u32, oh: u32, private: &[Rect]) -> Option<Vec<u8>> {
        let (l, t, r, b) = rect;
        let (w, h) = (r - l, b - t);
        if w <= 0 || h <= 0 {
            return None;
        }
        unsafe {
            let screen = GetDC(std::ptr::null_mut());
            let dc = CreateCompatibleDC(screen);
            let bmp = CreateCompatibleBitmap(screen, w, h);
            let old = SelectObject(dc, bmp);
            let ok = BitBlt(dc, 0, 0, w, h, screen, l, t, SRCCOPY | CAPTUREBLT) != 0;
            for &(pl, pt, pr, pb) in private {
                let cut = RECT { left: pl - l, top: pt - t, right: pr - l, bottom: pb - t };
                FillRect(dc, &cut, GetStockObject(BLACK_BRUSH));
            }
            let px = if ok { shrink(screen, dc, w, h, ow as i32, oh as i32) } else { None };
            SelectObject(dc, old);
            DeleteObject(bmp);
            DeleteDC(dc);
            ReleaseDC(std::ptr::null_mut(), screen);
            px
        }
    }

    pub(super) fn taskbars() -> Vec<Rect> {
        let mut out = Vec::new();
        for class in ["Shell_TrayWnd", "Shell_SecondaryTrayWnd"] {
            let class: Vec<u16> = class.encode_utf16().chain(Some(0)).collect();
            let mut after: HWND = std::ptr::null_mut();
            loop {
                after = unsafe { FindWindowExW(std::ptr::null_mut(), after, class.as_ptr(), std::ptr::null()) };
                if after.is_null() {
                    break;
                }
                let mut r: RECT = unsafe { std::mem::zeroed() };
                unsafe { GetWindowRect(after, &mut r) };
                if r.right > r.left && r.bottom > r.top {
                    out.push((r.left, r.top, r.right, r.bottom));
                }
            }
        }
        out
    }

    /// Returns the bubbles and the screen rectangles of windows skipped as private.
    pub(super) fn bubble_all() -> (Vec<Bubble>, Vec<Rect>) {
        let mut hwnds: Vec<HWND> = Vec::new();
        unsafe { EnumWindows(Some(collect), (&mut hwnds as *mut Vec<HWND>) as LPARAM) };
        let gpus = adapters();
        let mut out = Vec::new();
        let mut private = Vec::new();
        for hwnd in hwnds {
            let Some((w, h)) = eligible(hwnd) else { continue };
            let t = title(hwnd);
            if t.trim().is_empty() {
                continue;
            }
            if excluded(hwnd, &t) {
                let mut r: RECT = unsafe { std::mem::zeroed() };
                unsafe { GetWindowRect(hwnd, &mut r) };
                private.push((r.left, r.top, r.right, r.bottom));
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
    use super::Rect;
    pub(super) struct Screen {
        pub name: String,
        pub gpu: String,
        pub rect: Rect,
    }
    pub(super) fn dpi_aware() {}
    pub(super) fn bubble_all() -> (Vec<super::Bubble>, Vec<Rect>) {
        eprintln!("gaia-bubble reads the Windows compositor; nothing to bubble here");
        (Vec::new(), Vec::new())
    }
    pub(super) fn screens() -> Vec<Screen> {
        Vec::new()
    }
    pub(super) fn grab(_: Rect, _: u32, _: u32, _: &[Rect]) -> Option<Vec<u8>> {
        None
    }
    pub(super) fn taskbars() -> Vec<Rect> {
        Vec::new()
    }
}
