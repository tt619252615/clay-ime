//! Reversible hotkey/input bridge. This is not a TSF text service.
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, RegisterHotKey, SendInput, UnregisterHotKey, INPUT, INPUT_0,
    INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, MOD_ALT,
    MOD_CONTROL, MOD_NOREPEAT, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT, VK_SPACE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetMessageW, GetWindowTextW, GetWindowThreadProcessId, IsWindow,
    PeekMessageW, PostThreadMessageW, SetForegroundWindow, MSG, PM_NOREMOVE, WM_HOTKEY,
    WM_QUIT,
};

const HOTKEY_ID: i32 = 0x434C;

/// HWND plus owning process ID guards against reusing a destroyed window handle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TargetWindow {
    handle: usize,
    process_id: u32,
}

impl TargetWindow {
    pub fn capture() -> Option<Self> {
        unsafe {
            let hwnd = GetForegroundWindow();
            if hwnd.is_null() { return None; }
            let mut process_id = 0;
            GetWindowThreadProcessId(hwnd, &mut process_id);
            (process_id != 0).then_some(Self { handle: hwnd as usize, process_id })
        }
    }

    fn hwnd(self) -> HWND { self.handle as HWND }

    pub fn is_valid(self) -> bool {
        unsafe {
            let mut process_id = 0;
            IsWindow(self.hwnd()) != 0
                && GetWindowThreadProcessId(self.hwnd(), &mut process_id) != 0
                && process_id == self.process_id
        }
    }

    pub fn title(self) -> String {
        let mut buf = [0u16; 512];
        let len = unsafe { GetWindowTextW(self.hwnd(), buf.as_mut_ptr(), buf.len() as i32) };
        String::from_utf16_lossy(&buf[..len.max(0) as usize])
    }
}

#[derive(Debug)]
pub enum HotkeyEvent {
    Activated(TargetWindow),
}

pub struct HotkeyListener {
    pub events: Receiver<HotkeyEvent>,
    thread_id: u32,
}

impl HotkeyListener {
    pub fn start() -> Result<Self, String> {
        let (events_tx, events) = mpsc::channel();
        let (ready_tx, ready_rx) = mpsc::sync_channel(1);
        thread::Builder::new().name("clay-hotkey".into()).spawn(move || unsafe {
            // A message queue must exist before Drop can post WM_QUIT.
            let mut msg: MSG = std::mem::zeroed();
            PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_NOREMOVE);
            if RegisterHotKey(std::ptr::null_mut(), HOTKEY_ID,
                MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, VK_SPACE as u32) == 0 {
                let _ = ready_tx.send(Err(format!(
                    "无法注册 Ctrl+Alt+Space（可能已被占用）：{}", std::io::Error::last_os_error())));
                return;
            }
            if ready_tx.send(Ok(GetCurrentThreadId())).is_err() {
                UnregisterHotKey(std::ptr::null_mut(), HOTKEY_ID);
                return;
            }
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                if msg.message == WM_HOTKEY && msg.wParam == HOTKEY_ID as usize {
                    if let Some(target) = TargetWindow::capture() {
                        if events_tx.send(HotkeyEvent::Activated(target)).is_err() { break; }
                    }
                }
            }
            UnregisterHotKey(std::ptr::null_mut(), HOTKEY_ID);
        }).map_err(|e| e.to_string())?;
        let thread_id = ready_rx.recv().map_err(|e| e.to_string())??;
        Ok(Self { events, thread_id })
    }
}

impl Drop for HotkeyListener {
    fn drop(&mut self) {
        unsafe { PostThreadMessageW(self.thread_id, WM_QUIT, 0, 0); }
    }
}

/// Call after hiding the input popup, on a worker thread (can wait up to 1 s).
/// No clipboard or privileged hooks are used. Failure must leave the translation
/// available for retry; do not automatically resend a partially inserted string.
pub fn submit_text(target: TargetWindow, text: &str) -> Result<(), String> {
    if !target.is_valid() { return Err("原输入窗口已关闭，请重新选择目标。".into()); }
    if text.is_empty() { return Err("译文为空，未提交。".into()); }
    if text.encode_utf16().count() > 32_768 { return Err("译文过长，未提交。".into()); }
    // Never release physical keys on the user's behalf: wait for them instead.
    let deadline = Instant::now() + Duration::from_secs(1);
    while unsafe {
        [VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN]
            .iter().any(|key| GetAsyncKeyState(*key as i32) < 0)
    } {
        if Instant::now() >= deadline {
            return Err("请松开 Ctrl / Alt / Shift / Win 后再提交。".into());
        }
        thread::sleep(Duration::from_millis(15));
    }
    unsafe { SetForegroundWindow(target.hwnd()); }
    let deadline = Instant::now() + Duration::from_millis(350);
    while unsafe { GetForegroundWindow() } != target.hwnd() {
        if Instant::now() >= deadline {
            return Err("无法恢复原窗口焦点，未提交；请重新激活目标窗口。".into());
        }
        thread::sleep(Duration::from_millis(10));
    }
    let mut inputs = Vec::with_capacity(text.len() * 2);
    for code_unit in text.encode_utf16() {
        for flags in [KEYEVENTF_UNICODE, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP] {
            inputs.push(INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 { ki: KEYBDINPUT {
                    wVk: 0, wScan: code_unit, dwFlags: flags, time: 0, dwExtraInfo: 0,
                } },
            });
        }
    }
    // Recheck immediately before the single atomic OS input batch.
    if !target.is_valid() || unsafe { GetForegroundWindow() } != target.hwnd() {
        return Err("焦点已改变，未提交。".into());
    }
    let inserted = unsafe {
        SendInput(inputs.len() as u32, inputs.as_ptr(), std::mem::size_of::<INPUT>() as i32)
    };
    if inserted != inputs.len() as u32 {
        return Err(format!(
            "仅提交 {inserted}/{} 个键盘事件（可能受窗口权限限制）。为避免重复，不自动重试。",
            inputs.len()));
    }
    Ok(())
}
