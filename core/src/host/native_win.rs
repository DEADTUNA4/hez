//! Windows helper for launching and embedding native companion apps (such as
//! `ytm-rs.exe` / Aeri) directly inside Hezflix's content area as a child HWND.

use std::path::Path;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use tao::platform::windows::WindowExtWindows;
use tao::window::Window;

type Hwnd = isize;
type Bool = i32;

const GWL_STYLE: i32 = -16;
const GWL_EXSTYLE: i32 = -20;

const WS_CHILD: isize = 0x4000_0000;
const WS_CLIPSIBLINGS: isize = 0x0400_0000;
const WS_POPUP: isize = 0x8000_0000;
const WS_CAPTION: isize = 0x00C0_0000;
const WS_THICKFRAME: isize = 0x0004_0000;
const WS_MINIMIZEBOX: isize = 0x0002_0000;
const WS_MAXIMIZEBOX: isize = 0x0001_0000;
const WS_SYSMENU: isize = 0x0008_0000;
const WS_BORDER: isize = 0x0080_0000;

const WS_EX_APPWINDOW: isize = 0x0004_0000;
const WS_EX_WINDOWEDGE: isize = 0x0000_0100;
const WS_EX_CLIENTEDGE: isize = 0x0000_0200;
const WS_EX_DLGMODALFRAME: isize = 0x0000_0001;

const SW_HIDE: i32 = 0;
const SW_SHOW: i32 = 5;

const HWND_TOP: isize = 0;
const SWP_NOACTIVATE: u32 = 0x0010;
const SWP_FRAMECHANGED: u32 = 0x0020;

const WM_CLOSE: u32 = 0x0010;

const GW_OWNER: u32 = 4;

extern "system" {
    fn EnumWindows(cb: extern "system" fn(Hwnd, isize) -> Bool, lparam: isize) -> Bool;
    fn GetWindowThreadProcessId(hwnd: Hwnd, pid: *mut u32) -> u32;
    fn IsWindowVisible(hwnd: Hwnd) -> Bool;
    fn IsWindow(hwnd: Hwnd) -> Bool;
    fn GetWindow(hwnd: Hwnd, cmd: u32) -> Hwnd;
    fn GetParent(hwnd: Hwnd) -> Hwnd;
    fn GetWindowLongPtrW(hwnd: Hwnd, index: i32) -> isize;
    fn SetWindowLongPtrW(hwnd: Hwnd, index: i32, new_long: isize) -> isize;
    fn GetLastError() -> u32;
    fn SetLastError(error: u32);
    fn SetParent(child: Hwnd, new_parent: Hwnd) -> Hwnd;
    fn SetWindowPos(hwnd: Hwnd, after: Hwnd, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> Bool;
    fn ShowWindow(hwnd: Hwnd, cmd_show: i32) -> Bool;
    fn PostMessageW(hwnd: Hwnd, msg: u32, wparam: usize, lparam: isize) -> Bool;
    fn SetFocus(hwnd: Hwnd) -> Hwnd;
    fn SetForegroundWindow(hwnd: Hwnd) -> Bool;
    fn GetWindowRect(hwnd: Hwnd, rect: *mut [i32; 4]) -> Bool;
}

fn set_window_long(hwnd: Hwnd, index: i32, value: isize) -> std::io::Result<()> {
    unsafe {
        SetLastError(0);
        let previous = SetWindowLongPtrW(hwnd, index, value);
        let error = GetLastError();
        if previous == 0 && error != 0 {
            return Err(std::io::Error::from_raw_os_error(error as i32));
        }
    }
    Ok(())
}

fn set_parent(hwnd: Hwnd, parent: Hwnd) -> std::io::Result<()> {
    unsafe {
        SetLastError(0);
        let previous = SetParent(hwnd, parent);
        let error = GetLastError();
        if previous == 0 && error != 0 {
            return Err(std::io::Error::from_raw_os_error(error as i32));
        }
    }
    Ok(())
}

fn set_position(
    hwnd: Hwnd,
    after: Hwnd,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    flags: u32,
) -> std::io::Result<()> {
    if unsafe { SetWindowPos(hwnd, after, x, y, w.max(1), h.max(1), flags) } == 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

struct FindCtx {
    target_pid: u32,
    found: Hwnd,
    best_area: i64,
}

extern "system" fn enum_find_pid(hwnd: Hwnd, lparam: isize) -> Bool {
    unsafe {
        let ctx = &mut *(lparam as *mut FindCtx);
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid != ctx.target_pid {
            return 1;
        }
        if IsWindowVisible(hwnd) == 0 {
            return 1;
        }
        // Skip owned helper/tooltip windows.
        if GetWindow(hwnd, GW_OWNER) != 0 {
            return 1;
        }
        let mut rect = [0i32; 4];
        if GetWindowRect(hwnd, &mut rect) != 0 {
            let w = (rect[2] - rect[0]).max(0) as i64;
            let h = (rect[3] - rect[1]).max(0) as i64;
            let area = w * h;
            if w >= 200 && h >= 150 && area >= ctx.best_area {
                ctx.best_area = area;
                ctx.found = hwnd;
            }
        }
        1
    }
}

pub fn find_main_window_for_pid(pid: u32, timeout: Duration) -> Option<Hwnd> {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        let mut ctx = FindCtx {
            target_pid: pid,
            found: 0,
            best_area: 0,
        };
        unsafe {
            EnumWindows(enum_find_pid, &mut ctx as *mut FindCtx as isize);
        }
        if ctx.found != 0 {
            return Some(ctx.found);
        }
        std::thread::sleep(Duration::from_millis(80));
    }
    None
}

pub struct NativeApp {
    pub child: Child,
    pub pid: u32,
    pub hwnd: Option<Hwnd>,
    pub embedded: bool,
    pub detached: bool,
    original_style: Option<isize>,
    original_ex_style: Option<isize>,
    original_parent: Option<Hwnd>,
    embedded_parent: Option<Hwnd>,
    original_bounds: Option<[i32; 4]>,
}

impl NativeApp {
    pub fn spawn(exe: &Path, detached: bool) -> std::io::Result<Self> {
        let mut cmd = Command::new(exe);
        if let Some(dir) = exe.parent() {
            cmd.current_dir(dir);
        }
        let child = cmd.spawn()?;
        let pid = child.id();
        Ok(Self {
            child,
            pid,
            hwnd: None,
            embedded: false,
            detached,
            original_style: None,
            original_ex_style: None,
            original_parent: None,
            embedded_parent: None,
            original_bounds: None,
        })
    }

    pub fn is_alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    pub fn attach_hwnd(
        &mut self,
        hwnd: Hwnd,
        parent: &Window,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        visible: bool,
    ) -> std::io::Result<()> {
        self.hwnd = Some(hwnd);
        if self.detached {
            unsafe {
                ShowWindow(hwnd, SW_SHOW);
                SetForegroundWindow(hwnd);
            }
            return Ok(());
        }
        let parent_hwnd = parent.hwnd() as Hwnd;
        if self.embedded {
            set_position(
                hwnd,
                HWND_TOP,
                x,
                y,
                w,
                h,
                SWP_NOACTIVATE | SWP_FRAMECHANGED,
            )?;
        } else {
            if self.original_style.is_none() {
                let mut bounds = [0i32; 4];
                if unsafe { GetWindowRect(hwnd, &mut bounds) } == 0 {
                    return Err(std::io::Error::last_os_error());
                }
                self.original_style = Some(unsafe { GetWindowLongPtrW(hwnd, GWL_STYLE) });
                self.original_ex_style = Some(unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) });
                self.original_parent = Some(unsafe { GetParent(hwnd) });
                self.original_bounds = Some(bounds);
            }

            let style = unsafe { GetWindowLongPtrW(hwnd, GWL_STYLE) };
            let cleaned = (style
                & !(WS_POPUP
                    | WS_CAPTION
                    | WS_THICKFRAME
                    | WS_MINIMIZEBOX
                    | WS_MAXIMIZEBOX
                    | WS_SYSMENU
                    | WS_BORDER))
                | WS_CHILD
                | WS_CLIPSIBLINGS;
            let ex = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) };
            let cleaned_ex =
                ex & !(WS_EX_APPWINDOW | WS_EX_WINDOWEDGE | WS_EX_CLIENTEDGE | WS_EX_DLGMODALFRAME);
            set_window_long(hwnd, GWL_STYLE, cleaned)?;
            if let Err(error) = set_window_long(hwnd, GWL_EXSTYLE, cleaned_ex) {
                if let Some(original) = self.original_style {
                    let _ = set_window_long(hwnd, GWL_STYLE, original);
                }
                return Err(error);
            }
            if let Err(error) = set_parent(hwnd, parent_hwnd) {
                if let Some(original) = self.original_style {
                    let _ = set_window_long(hwnd, GWL_STYLE, original);
                }
                if let Some(original) = self.original_ex_style {
                    let _ = set_window_long(hwnd, GWL_EXSTYLE, original);
                }
                return Err(error);
            }
            if let Err(error) = set_position(
                hwnd,
                HWND_TOP,
                x,
                y,
                w,
                h,
                SWP_NOACTIVATE | SWP_FRAMECHANGED,
            ) {
                if let Some(original) = self.original_parent {
                    let _ = set_parent(hwnd, original);
                }
                if let Some(original) = self.original_style {
                    let _ = set_window_long(hwnd, GWL_STYLE, original);
                }
                if let Some(original) = self.original_ex_style {
                    let _ = set_window_long(hwnd, GWL_EXSTYLE, original);
                }
                return Err(error);
            }
            self.embedded_parent = Some(parent_hwnd);
        }
        unsafe {
            ShowWindow(hwnd, if visible { SW_SHOW } else { SW_HIDE });
            if visible {
                SetFocus(hwnd);
            }
        }
        self.embedded = true;
        Ok(())
    }

    pub fn set_mode(
        &mut self,
        detached: bool,
        parent: &Window,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        visible: bool,
    ) -> std::io::Result<()> {
        if detached {
            if self.embedded {
                self.detach_hwnd()?;
            } else if let Some(hwnd) = self.hwnd {
                unsafe {
                    ShowWindow(hwnd, SW_SHOW);
                    SetForegroundWindow(hwnd);
                }
            }
            self.detached = true;
            return Ok(());
        }

        let was_detached = self.detached;
        self.detached = false;
        if let Some(hwnd) = self.hwnd {
            if let Err(error) = self.attach_hwnd(hwnd, parent, x, y, w, h, visible) {
                self.detached = was_detached;
                return Err(error);
            }
        }
        Ok(())
    }

    fn detach_hwnd(&mut self) -> std::io::Result<()> {
        let Some(hwnd) = self.hwnd else {
            return Ok(());
        };
        if unsafe { IsWindow(hwnd) } == 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "Aeri window no longer exists",
            ));
        }

        let parent = self.original_parent.unwrap_or(0);
        let style = self.original_style.ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "Original Aeri window style is unavailable",
            )
        })?;
        let ex_style = self.original_ex_style.ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "Original Aeri window style is unavailable",
            )
        })?;
        let bounds = self.original_bounds.ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "Original Aeri window bounds are unavailable",
            )
        })?;
        let embedded_style = unsafe { GetWindowLongPtrW(hwnd, GWL_STYLE) };
        let embedded_ex_style = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) };

        set_parent(hwnd, parent)?;
        if let Err(error) = set_window_long(hwnd, GWL_STYLE, style) {
            if let Some(embedded_parent) = self.embedded_parent {
                let _ = set_parent(hwnd, embedded_parent);
            }
            return Err(error);
        }
        if let Err(error) = set_window_long(hwnd, GWL_EXSTYLE, ex_style) {
            if let Some(embedded_parent) = self.embedded_parent {
                let _ = set_parent(hwnd, embedded_parent);
            }
            let _ = set_window_long(hwnd, GWL_STYLE, embedded_style);
            return Err(error);
        }
        if let Err(error) = set_position(
            hwnd,
            HWND_TOP,
            bounds[0],
            bounds[1],
            bounds[2] - bounds[0],
            bounds[3] - bounds[1],
            SWP_NOACTIVATE | SWP_FRAMECHANGED,
        ) {
            if let Some(embedded_parent) = self.embedded_parent {
                let _ = set_parent(hwnd, embedded_parent);
            }
            let _ = set_window_long(hwnd, GWL_STYLE, embedded_style);
            let _ = set_window_long(hwnd, GWL_EXSTYLE, embedded_ex_style);
            return Err(error);
        }
        unsafe {
            ShowWindow(hwnd, SW_SHOW);
            SetForegroundWindow(hwnd);
        }
        self.embedded = false;
        self.embedded_parent = None;
        Ok(())
    }

    pub fn set_bounds(&self, x: i32, y: i32, w: i32, h: i32) {
        if self.detached || !self.embedded {
            return;
        }
        if let Some(hwnd) = self.hwnd {
            unsafe {
                if IsWindow(hwnd) != 0 {
                    SetWindowPos(hwnd, HWND_TOP, x, y, w.max(1), h.max(1), SWP_NOACTIVATE);
                }
            }
        }
    }

    pub fn set_visible(&self, visible: bool) {
        if self.detached {
            if visible {
                if let Some(hwnd) = self.hwnd {
                    unsafe {
                        if IsWindow(hwnd) != 0 {
                            ShowWindow(hwnd, SW_SHOW);
                            SetForegroundWindow(hwnd);
                        }
                    }
                }
            }
            return;
        }
        if let Some(hwnd) = self.hwnd {
            unsafe {
                if IsWindow(hwnd) != 0 {
                    ShowWindow(hwnd, if visible { SW_SHOW } else { SW_HIDE });
                    if visible {
                        SetFocus(hwnd);
                    }
                }
            }
        }
    }

    pub fn focus(&self) {
        if let Some(hwnd) = self.hwnd {
            unsafe {
                if IsWindow(hwnd) != 0 {
                    if self.detached {
                        SetForegroundWindow(hwnd);
                    } else {
                        SetFocus(hwnd);
                    }
                }
            }
        }
    }

    pub fn close_background(mut self) {
        if let Some(hwnd) = self.hwnd.take() {
            unsafe {
                if IsWindow(hwnd) != 0 {
                    PostMessageW(hwnd, WM_CLOSE, 0, 0);
                }
            }
        }
        std::thread::Builder::new()
            .name("hez-native-close".into())
            .spawn(move || {
                let deadline = Instant::now() + Duration::from_millis(900);
                while Instant::now() < deadline {
                    if !self.is_alive() {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(40));
                }
                let _ = self.child.kill();
                let _ = self.child.wait();
            })
            .ok();
    }

    pub fn close(&mut self) {
        if let Some(hwnd) = self.hwnd.take() {
            unsafe {
                if IsWindow(hwnd) != 0 {
                    PostMessageW(hwnd, WM_CLOSE, 0, 0);
                }
            }
        }
        // Give it a brief moment to save state/cookies cleanly, then force-kill if still alive.
        let deadline = Instant::now() + Duration::from_millis(800);
        while Instant::now() < deadline {
            if !self.is_alive() {
                return;
            }
            std::thread::sleep(Duration::from_millis(40));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Gently update Aeri/ytm-rs portable `app.ron` so its appearance, accent color,
/// and volume match Hezflix on launch (without overwriting the user's sign-in or
/// playback preferences).
pub fn sync_music_config(exe: &Path, accent: &str, volume01: f64, muted: bool) {
    let Some(dir) = exe.parent() else { return };
    let ron_path = dir.join("data").join("app.ron");
    let Ok(content) = std::fs::read_to_string(&ron_path) else {
        return;
    };
    let vol = if muted { 0.0 } else { volume01.clamp(0.0, 1.0) };
    let updates: [(&str, String); 5] = [
        ("appearance", "dark".to_string()),
        ("custom_accent", accent.to_string()),
        ("volume", format!("{vol:.6}")),
        ("auto_update", "0".to_string()),
        ("close_to_tray", "0".to_string()),
    ];

    let mut out = String::with_capacity(content.len() + 64);
    for line in content.lines() {
        let trimmed = line.trim_start();
        let mut replaced = false;
        for (key, val) in &updates {
            let prefix = format!("\"{key}\":");
            if trimmed.starts_with(&prefix) {
                let indent_len = line.len() - trimmed.len();
                let indent = &line[..indent_len];
                let trailing = if trimmed.ends_with(',') { "," } else { "" };
                out.push_str(&format!("{indent}\"{key}\": \"{val}\"{trailing}\r\n"));
                replaced = true;
                break;
            }
        }
        if !replaced {
            out.push_str(line);
            out.push_str("\r\n");
        }
    }
    let _ = std::fs::write(&ron_path, out);
}

pub fn open_folder(path: &Path) {
    let _ = Command::new("explorer.exe").arg(path).spawn();
}
