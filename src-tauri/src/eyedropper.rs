//! Screen color picker (Windows). The webview's own EyeDropper API isn't
//! reliable inside WebView2, so this reads pixels straight from the screen:
//!
//! - While picking, every mouse move sends `eyedropper://move` {x, y, hex} to
//!   the window that asked, for a live preview.
//! - The next left click anywhere picks that pixel. The click is swallowed, so
//!   it doesn't also press whatever is underneath.
//! - Esc or a right click cancels. So does a minute without a pick.
//!
//! Uses low-level mouse/keyboard hooks, which see input for the whole screen
//! but only while a pick is running; they're removed as soon as it ends.

use serde::Serialize;

#[derive(Serialize, Clone)]
pub(crate) struct Move {
    x: i32,
    y: i32,
    hex: String,
}

#[cfg(windows)]
mod imp {
    use super::Move;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::sync::Mutex;
    use std::time::{Duration, Instant};
    use tauri::{Emitter, WebviewWindow};
    use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
    use windows::Win32::Graphics::Gdi::{GetDC, GetPixel, ReleaseDC, CLR_INVALID};
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, GetMessageW, PostThreadMessageW, SetWindowsHookExW, UnhookWindowsHookEx, KBDLLHOOKSTRUCT, MSG,
        MSLLHOOKSTRUCT, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_QUIT,
        WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SYSKEYDOWN,
    };

    const VK_ESCAPE: u32 = 0x1B;
    const TIMEOUT: Duration = Duration::from_secs(60);
    /// Live preview at most this often (reading a pixel takes a moment).
    const MOVE_EVERY: Duration = Duration::from_millis(30);

    pub(super) static PICKING: AtomicBool = AtomicBool::new(false);
    /// Which pick is running, so a late timeout can't end a newer one.
    static GENERATION: AtomicU64 = AtomicU64::new(0);

    /// State shared with the hook callbacks, which are plain functions.
    struct Pick {
        thread: u32,
        /// Sends the live preview (to the window that asked).
        on_move: Box<dyn Fn(Move) + Send>,
        result: Option<String>,
        last_move: Instant,
        /// Swallow the button-up that follows the swallowed button-down.
        eat_up: Option<u32>,
    }
    static STATE: Mutex<Option<Pick>> = Mutex::new(None);

    /// The screen pixel at (x, y) in physical pixels, as #rrggbb.
    pub fn pixel_hex(x: i32, y: i32) -> Option<String> {
        unsafe {
            let dc = GetDC(None);
            if dc.is_invalid() {
                return None;
            }
            let c = GetPixel(dc, x, y);
            ReleaseDC(None, dc);
            if c.0 == CLR_INVALID {
                return None;
            }
            let v = c.0; // 0x00BBGGRR
            Some(format!("#{:02x}{:02x}{:02x}", v & 0xff, (v >> 8) & 0xff, (v >> 16) & 0xff))
        }
    }

    fn finish(result: Option<String>) {
        if let Some(p) = STATE.lock().unwrap().as_mut() {
            p.result = result;
            unsafe {
                let _ = PostThreadMessageW(p.thread, WM_QUIT, WPARAM(0), LPARAM(0));
            }
        }
    }

    unsafe extern "system" fn mouse_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code >= 0 {
            let info = &*(lparam.0 as *const MSLLHOOKSTRUCT);
            let (x, y) = (info.pt.x, info.pt.y);
            let msg = wparam.0 as u32;
            let mut guard = STATE.lock().unwrap();
            if let Some(p) = guard.as_mut() {
                if p.eat_up == Some(msg) {
                    p.eat_up = None;
                    return LRESULT(1);
                }
                match msg {
                    WM_MOUSEMOVE if p.last_move.elapsed() >= MOVE_EVERY => {
                        p.last_move = Instant::now();
                        if let Some(hex) = pixel_hex(x, y) {
                            (p.on_move)(Move { x, y, hex });
                        }
                    }
                    WM_LBUTTONDOWN => {
                        p.eat_up = Some(WM_LBUTTONUP);
                        drop(guard);
                        finish(pixel_hex(x, y));
                        return LRESULT(1);
                    }
                    WM_RBUTTONDOWN => {
                        p.eat_up = Some(WM_RBUTTONUP);
                        drop(guard);
                        finish(None);
                        return LRESULT(1);
                    }
                    _ => {}
                }
            }
        }
        CallNextHookEx(None, code, wparam, lparam)
    }

    unsafe extern "system" fn key_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code >= 0 {
            let info = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
            let msg = wparam.0 as u32;
            if (msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN) && info.vkCode == VK_ESCAPE && PICKING.load(Ordering::SeqCst) {
                finish(None);
                return LRESULT(1);
            }
        }
        CallNextHookEx(None, code, wparam, lparam)
    }

    /// Runs on its own thread: hooks need a message loop on the thread that set them.
    pub(super) fn run(on_move: Box<dyn Fn(Move) + Send>) -> Result<Option<String>, String> {
        let thread = unsafe { GetCurrentThreadId() };
        *STATE.lock().unwrap() = Some(Pick { thread, on_move, result: None, last_move: Instant::now(), eat_up: None });

        let hooks = unsafe {
            let m = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook), None, 0);
            let k = SetWindowsHookExW(WH_KEYBOARD_LL, Some(key_hook), None, 0);
            (m, k)
        };
        let (Ok(mouse), Ok(keys)) = hooks else {
            if let Ok(h) = hooks.0 {
                unsafe { let _ = UnhookWindowsHookEx(h); }
            }
            if let Ok(h) = hooks.1 {
                unsafe { let _ = UnhookWindowsHookEx(h); }
            }
            *STATE.lock().unwrap() = None;
            return Err("Windows didn't allow watching the mouse for the color picker.".into());
        };

        // Give up after a while so a forgotten pick doesn't keep the hooks.
        let generation = GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
        std::thread::spawn(move || {
            std::thread::sleep(TIMEOUT);
            if GENERATION.load(Ordering::SeqCst) == generation && PICKING.load(Ordering::SeqCst) {
                unsafe {
                    let _ = PostThreadMessageW(thread, WM_QUIT, WPARAM(0), LPARAM(0));
                }
            }
        });

        let mut msg = MSG::default();
        unsafe {
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {}
            let _ = UnhookWindowsHookEx(mouse);
            let _ = UnhookWindowsHookEx(keys);
        }
        Ok(STATE.lock().unwrap().take().and_then(|p| p.result))
    }

    pub async fn pick(window: WebviewWindow) -> Result<Option<String>, String> {
        if PICKING.swap(true, Ordering::SeqCst) {
            return Err("Already picking a color.".into());
        }
        // A fresh thread each time: its message queue starts empty.
        let (tx, rx) = tokio::sync::oneshot::channel();
        let spawned = std::thread::Builder::new().name("eyedropper".into()).spawn(move || {
            let label = window.label().to_string();
            let on_move = Box::new(move |m: Move| {
                let _ = window.emit_to(label.as_str(), "eyedropper://move", m);
            });
            let _ = tx.send(run(on_move));
        });
        let r = match spawned {
            Ok(_) => rx.await.unwrap_or_else(|_| Err("The color picker stopped unexpectedly.".into())),
            Err(e) => Err(e.to_string()),
        };
        PICKING.store(false, Ordering::SeqCst);
        r
    }
}

/// Pick a color from anywhere on screen. Resolves to "#rrggbb", or None if cancelled.
#[tauri::command]
pub async fn eyedropper_pick(window: tauri::WebviewWindow) -> Result<Option<String>, String> {
    #[cfg(windows)]
    {
        imp::pick(window).await
    }
    #[cfg(not(windows))]
    {
        let _ = window;
        Err("not-supported".into())
    }
}

#[cfg(all(test, windows))]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_KEYUP, MOUSEEVENTF_MOVE, MOUSEINPUT, VK_ESCAPE,
    };

    /// Hooks install, a mouse move gives a live preview, Esc cancels (and is swallowed).
    /// Nudges the cursor 1px and back, then Esc; never a click.
    #[test]
    fn move_then_escape_cancels() {
        let moves = Arc::new(AtomicUsize::new(0));
        let seen = moves.clone();
        super::imp::PICKING.store(true, Ordering::SeqCst);
        let picker = std::thread::spawn(move || super::imp::run(Box::new(move |_| { seen.fetch_add(1, Ordering::SeqCst); })));
        std::thread::sleep(std::time::Duration::from_millis(300));
        let send = |i: INPUT| unsafe { SendInput(&[i], std::mem::size_of::<INPUT>() as i32) };
        let mouse = |dx| INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dx, dwFlags: MOUSEEVENTF_MOVE, ..Default::default() } } };
        send(mouse(1));
        std::thread::sleep(std::time::Duration::from_millis(100));
        send(mouse(-1));
        std::thread::sleep(std::time::Duration::from_millis(100));
        let key = |flags| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VK_ESCAPE, dwFlags: flags, ..Default::default() } } };
        send(key(Default::default()));
        send(key(KEYEVENTF_KEYUP));
        let result = picker.join().unwrap();
        super::imp::PICKING.store(false, Ordering::SeqCst);
        println!("moves seen: {}, result: {:?}", moves.load(Ordering::SeqCst), result);
        assert_eq!(result, Ok(None), "Esc cancels");
        assert!(moves.load(Ordering::SeqCst) >= 1, "a mouse move gives a preview");
    }

    #[test]
    fn reads_a_screen_pixel() {
        let hex = super::imp::pixel_hex(0, 0).expect("pixel at 0,0");
        assert!(hex.len() == 7 && hex.starts_with('#'), "{hex}");
        println!("pixel at 0,0: {hex}");
    }
}
