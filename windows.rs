use crate::{
    build_order::{Button, Point, Result, Size},
    session::Surface,
};
use image::GrayImage;
use std::{io, mem, ptr::null_mut, slice, thread, time::Duration};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, ClientToScreen, CreateCompatibleDC,
        CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GdiFlush, GetDC, ReleaseDC,
        SRCCOPY, SelectObject,
    },
    UI::{
        HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext},
        Input::KeyboardAndMouse::{
            GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT,
            KEYEVENTF_KEYUP, KEYEVENTF_SCANCODE, MAPVK_VK_TO_VSC, MOUSEEVENTF_LEFTDOWN,
            MOUSEEVENTF_LEFTUP, MOUSEINPUT, MapVirtualKeyW, SendInput, VK_ESCAPE, VK_F8,
        },
        WindowsAndMessaging::{
            GA_ROOT, GetAncestor, GetClientRect, GetForegroundWindow, GetSystemMetrics,
            GetWindowTextW, GetWindowThreadProcessId, IsIconic, SM_CXVIRTUALSCREEN,
            SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SetCursorPos,
            WindowFromPoint,
        },
    },
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Geometry {
    origin: Point,
    size: Size,
}

struct Game {
    hwnd: HWND,
    pid: u32,
    bounds: Geometry,
}

fn os_error(context: &str) -> String {
    format!("{context}: {}", io::Error::last_os_error())
}

fn key_down(vk: u16) -> bool {
    // SAFETY: GetAsyncKeyState takes a virtual-key code and no borrowed memory.
    unsafe { GetAsyncKeyState(i32::from(vk)) < 0 }
}

fn title(hwnd: HWND) -> String {
    let mut buffer = [0_u16; 256];
    // SAFETY: buffer is writable for its given length. A missing title returns 0.
    let n = unsafe { GetWindowTextW(hwnd, buffer.as_mut_ptr(), buffer.len() as i32) };
    String::from_utf16_lossy(&buffer[..n.max(0) as usize])
}

fn window_pid(hwnd: HWND) -> u32 {
    let mut pid = 0;
    // SAFETY: pid points to a writable u32 for the full call.
    unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
    pid
}

fn geometry(hwnd: HWND) -> Result<Geometry> {
    let mut rect = RECT::default();
    let mut origin = POINT::default();
    // SAFETY: rect and origin are valid mutable Win32 structures.
    unsafe {
        if hwnd.is_null()
            || GetClientRect(hwnd, &mut rect) == 0
            || ClientToScreen(hwnd, &mut origin) == 0
        {
            return Err(os_error("can't read game window bounds"));
        }
        let size = Size(rect.right - rect.left, rect.bottom - rect.top);
        let left = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let top = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let right = left + GetSystemMetrics(SM_CXVIRTUALSCREEN);
        let bottom = top + GetSystemMetrics(SM_CYVIRTUALSCREEN);
        if !(320..=8192).contains(&size.0)
            || !(240..=8192).contains(&size.1)
            || i64::from(size.0) * i64::from(size.1) > 16_777_216
            || origin.x < left
            || origin.y < top
            || origin.x + size.0 > right
            || origin.y + size.1 > bottom
        {
            return Err("game client must be fully visible, between 320x240 and 8192x8192, and no more than 16 MP".into());
        }
        Ok(Geometry {
            origin: Point(origin.x, origin.y),
            size,
        })
    }
}

fn capture(g: Geometry) -> Result<GrayImage> {
    let Geometry {
        origin: Point(x, y),
        size: Size(w, h),
    } = g;
    // SAFETY: dimensions were validated; we own the screen DC, memory DC and
    // 32-bit top-down DIB until cleanup. The DIB buffer is read only after GdiFlush.
    unsafe {
        let root = GetDC(null_mut());
        if root.is_null() {
            return Err(os_error("screen DC unavailable"));
        }
        let mem_dc = CreateCompatibleDC(root);
        if mem_dc.is_null() {
            let e = os_error("capture DC unavailable");
            ReleaseDC(null_mut(), root);
            return Err(e);
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = null_mut();
        let bitmap = CreateDIBSection(root, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        let result = if bitmap.is_null() || bits.is_null() {
            Err(os_error("capture bitmap unavailable"))
        } else {
            let previous = SelectObject(mem_dc, bitmap);
            if previous.is_null() || previous as isize == -1 {
                Err(os_error("can't select capture bitmap"))
            } else {
                let result = if BitBlt(mem_dc, 0, 0, w, h, root, x, y, SRCCOPY) == 0
                    || GdiFlush() == 0
                {
                    Err(os_error("screen capture failed"))
                } else {
                    let raw = slice::from_raw_parts(bits.cast::<u8>(), w as usize * h as usize * 4);
                    let gray = raw
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .map(|p| {
                            ((29 * u32::from(p[0])
                                + 150 * u32::from(p[1])
                                + 77 * u32::from(p[2])
                                + 128)
                                >> 8) as u8
                        })
                        .collect();
                    GrayImage::from_raw(w as u32, h as u32, gray)
                        .ok_or_else(|| "invalid screen buffer".into())
                };
                SelectObject(mem_dc, previous);
                result
            }
        };
        DeleteDC(mem_dc);
        if !bitmap.is_null() {
            DeleteObject(bitmap);
        }
        ReleaseDC(null_mut(), root);
        result
    }
}

fn mouse(flags: u32) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dwFlags: flags,
                ..Default::default()
            },
        },
    }
}

fn keyboard(scan: u16, flags: u32) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wScan: scan,
                dwFlags: flags,
                ..Default::default()
            },
        },
    }
}

fn send(events: [INPUT; 2]) -> Result<()> {
    // SAFETY: canonical down/up pair with matching event layouts and array length.
    let n = unsafe { SendInput(2, events.as_ptr(), mem::size_of::<INPUT>() as i32) };
    if n == 2 {
        return Ok(());
    }
    let e = os_error("Windows rejected input (use the same privilege level as the game)");
    if n == 1 {
        // One down event entered the queue. Release it to avoid a stuck key/button.
        unsafe { SendInput(1, &events[1], mem::size_of::<INPUT>() as i32) };
    }
    Err(e)
}

impl Surface for Game {
    fn guard(&self) -> Result<()> {
        if key_down(VK_ESCAPE) {
            return Err("stopped by Escape".into());
        }
        // SAFETY: these only inspect the foreground window and stored handle.
        if unsafe { GetForegroundWindow() } != self.hwnd
            || window_pid(self.hwnd) != self.pid
            || unsafe { IsIconic(self.hwnd) } != 0
        {
            return Err("game lost focus; stopped without trying to refocus it".into());
        }
        if geometry(self.hwnd)? != self.bounds {
            return Err("game window moved or resized; stopped".into());
        }
        Ok(())
    }

    fn capture(&self) -> Result<GrayImage> {
        self.guard()?;
        capture(self.bounds)
    }

    fn click(&self, local: Point, button: Button) -> Result<()> {
        self.guard()?;
        if !self.bounds.size.contains(local) {
            return Err("refusing to click outside game client".into());
        }
        let screen = POINT {
            x: local.0 + self.bounds.origin.0,
            y: local.1 + self.bounds.origin.1,
        };
        // SAFETY: point is inside the game bounds and window handles aren't dereferenced.
        if unsafe { GetAncestor(WindowFromPoint(screen), GA_ROOT) } != self.hwnd {
            return Err("game target is covered by another window; stopped".into());
        }
        if unsafe { SetCursorPos(screen.x, screen.y) } == 0 {
            return Err(os_error("can't move cursor"));
        }
        self.guard()?;
        let (down, up) = match button {
            Button::Left => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
        };
        send([mouse(down), mouse(up)])
    }

    fn buildings_tab(&self) -> Result<()> {
        game_key(self, b'E')
    }

    fn deploy(&self) -> Result<()> {
        game_key(self, b'F')
    }

    fn size(&self) -> Size {
        self.bounds.size
    }
}

fn game_key(game: &Game, key: u8) -> Result<()> {
    game.guard()?;
    // SAFETY: this maps one virtual-key code and takes no pointers.
    let scancode = unsafe { MapVirtualKeyW(u32::from(key), MAPVK_VK_TO_VSC) } as u16;
    if scancode == 0 {
        return Err(format!("can't map {}", char::from(key)));
    }
    send([
        keyboard(scancode, KEYEVENTF_SCANCODE),
        keyboard(scancode, KEYEVENTF_SCANCODE | KEYEVENTF_KEYUP),
    ])
}

pub fn connect(expected: Option<&str>) -> Result<impl Surface + use<>> {
    // SAFETY: the documented DPI mode is enabled before reading any window bounds.
    if unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) } == 0 {
        return Err(os_error("can't enable physical-pixel capture"));
    }
    const T: u16 = VK_F8;
    let acceptable = |title: &str| match expected {
        Some(expected) => title == expected,
        None => matches!(title, "OpenRA - Red Alert" | "Red Alert" | "OpenRA"),
    };
    println!("Switch to the offline Allied skirmish and press and release F8. Esc cancels.");
    let mut previous = key_down(T);
    let hwnd = loop {
        if key_down(VK_ESCAPE) {
            return Err("stopped by Escape".into());
        }
        let active = key_down(T);
        if active && !previous {
            // SAFETY: only returns the current foreground window handle.
            let hwnd = unsafe { GetForegroundWindow() };
            if !hwnd.is_null() && acceptable(&title(hwnd)) {
                break hwnd;
            }
            eprintln!("F8 ignored: activate the OpenRA Red Alert window and try again");
        }
        previous = active;
        thread::sleep(Duration::from_millis(20));
    };
    let pid = window_pid(hwnd);
    if pid == 0 {
        return Err("game window closed".into());
    }
    let game = Game {
        hwnd,
        pid,
        bounds: geometry(hwnd)?,
    };
    while key_down(T) {
        game.guard()?;
        thread::sleep(Duration::from_millis(20));
    }
    game.guard()?;
    Ok(game)
}
