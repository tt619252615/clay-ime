//! Win32 overlapped byte-pipe transport; all operations have explicit deadlines.
use crate::MAX_FRAME;
use std::{
    ffi::c_void,
    path::Path,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*,
    Security::{Authorization::*, *},
    Storage::FileSystem::*,
    System::{Pipes::*, Threading::*, IO::*},
};

pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}
fn os_error(context: &str) -> String {
    format!("{context}: {}", std::io::Error::last_os_error())
}
pub struct Handle(pub HANDLE);
unsafe impl Send for Handle {}
impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}
pub fn user_sid() -> Result<String, String> {
    unsafe { process_user_sid(GetCurrentProcess()) }
}
unsafe fn process_user_sid(process: HANDLE) -> Result<String, String> {
    let mut token = std::ptr::null_mut();
    if OpenProcessToken(process, TOKEN_QUERY, &mut token) == 0 {
        return Err(os_error("OpenProcessToken"));
    }
    let token = Handle(token);
    let mut size = 0;
    GetTokenInformation(token.0, TokenUser, std::ptr::null_mut(), 0, &mut size);
    if size == 0 {
        return Err(os_error("GetTokenInformation size"));
    }
    let mut memory = vec![
        0usize;
        (size as usize + std::mem::size_of::<usize>() - 1)
            / std::mem::size_of::<usize>()
    ];
    if GetTokenInformation(
        token.0,
        TokenUser,
        memory.as_mut_ptr() as *mut _,
        size,
        &mut size,
    ) == 0
    {
        return Err(os_error("GetTokenInformation"));
    }
    let sid = (*(memory.as_ptr() as *const TOKEN_USER)).User.Sid;
    let mut string = std::ptr::null_mut();
    if ConvertSidToStringSidW(sid, &mut string) == 0 {
        return Err(os_error("ConvertSidToStringSid"));
    }
    let mut length = 0;
    while *string.add(length) != 0 {
        length += 1;
    }
    let value = String::from_utf16_lossy(std::slice::from_raw_parts(string, length));
    LocalFree(string as *mut c_void);
    Ok(value)
}
pub fn pipe_name(suffix: &str) -> Result<String, String> {
    if suffix.is_empty()
        || suffix.len() > 48
        || !suffix
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-')
    {
        return Err(
            "Rime pipe namespace must contain only 1..48 ASCII letters, digits or hyphens".into(),
        );
    }
    Ok(format!(r"\\.\pipe\ClayRime-v1-{}-{suffix}", user_sid()?))
}
pub fn is_not_running(error: &str) -> bool {
    error.starts_with("open:2:")
}
pub fn is_retryable_open(error: &str) -> bool {
    is_not_running(error) || error.starts_with("open:231:")
}

pub struct SecurityDescriptor(*mut c_void);
impl SecurityDescriptor {
    pub fn current_user() -> Result<Self, String> {
        unsafe {
            // Explicit protected DACL: no Everyone/Anonymous/default inherited ACEs.
            // Medium integrity allows a normal desktop client if installer was elevated.
            let sddl = wide(&format!("D:P(A;;GA;;;{})S:(ML;;NW;;;ME)", user_sid()?));
            let mut pointer = std::ptr::null_mut();
            if ConvertStringSecurityDescriptorToSecurityDescriptorW(
                sddl.as_ptr(),
                1,
                &mut pointer,
                std::ptr::null_mut(),
            ) == 0
            {
                return Err(os_error("Create current-user security descriptor"));
            }
            Ok(Self(pointer))
        }
    }
    pub fn attributes(&self) -> SECURITY_ATTRIBUTES {
        SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: self.0,
            bInheritHandle: 0,
        }
    }
}
impl Drop for SecurityDescriptor {
    fn drop(&mut self) {
        unsafe {
            LocalFree(self.0);
        }
    }
}
pub fn singleton(suffix: &str) -> Result<Handle, String> {
    unsafe {
        let name = wide(&format!(r"Global\ClayRimeHost-v1-{}-{suffix}", user_sid()?));
        let descriptor = SecurityDescriptor::current_user()?;
        let attributes = descriptor.attributes();
        SetLastError(0);
        let handle = CreateMutexW(&attributes, 0, name.as_ptr());
        let error = GetLastError();
        if handle.is_null() {
            return Err(os_error("Create Rime singleton mutex"));
        }
        let handle = Handle(handle);
        if error == ERROR_ALREADY_EXISTS {
            return Err("Rime host already running".into());
        }
        Ok(handle)
    }
}

pub struct Pipe(Handle);
unsafe impl Send for Pipe {}
impl Pipe {
    pub fn open(name: &str) -> Result<Self, String> {
        unsafe {
            let handle = CreateFileW(
                wide(name).as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                0,
                std::ptr::null(),
                OPEN_EXISTING,
                FILE_FLAG_OVERLAPPED | SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION,
                std::ptr::null_mut(),
            );
            if handle == INVALID_HANDLE_VALUE {
                return Err(format!(
                    "open:{}:{}",
                    GetLastError(),
                    std::io::Error::last_os_error()
                ));
            }
            Ok(Self(Handle(handle)))
        }
    }
    pub fn create(name: &str, first: bool) -> Result<Self, String> {
        unsafe {
            let descriptor = SecurityDescriptor::current_user()?;
            let attributes = descriptor.attributes();
            let flags = PIPE_ACCESS_DUPLEX
                | FILE_FLAG_OVERLAPPED
                | if first {
                    FILE_FLAG_FIRST_PIPE_INSTANCE
                } else {
                    0
                };
            let handle = CreateNamedPipeW(
                wide(name).as_ptr(),
                flags,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                129,
                MAX_FRAME as u32,
                MAX_FRAME as u32,
                1000,
                &attributes,
            );
            if handle == INVALID_HANDLE_VALUE {
                return Err(os_error("CreateNamedPipe"));
            }
            Ok(Self(Handle(handle)))
        }
    }
    pub fn accept(&self, deadline: Instant) -> Result<(), String> {
        unsafe {
            let event = event()?;
            let mut overlapped: OVERLAPPED = std::mem::zeroed();
            overlapped.hEvent = event.0;
            if ConnectNamedPipe(self.0 .0, &mut overlapped) != 0 {
                return Ok(());
            }
            match GetLastError() {
                ERROR_PIPE_CONNECTED => Ok(()),
                ERROR_IO_PENDING => self.complete(&overlapped, deadline).map(|_| ()),
                _ => Err(os_error("ConnectNamedPipe")),
            }
        }
    }
    unsafe fn complete(&self, overlapped: &OVERLAPPED, deadline: Instant) -> Result<u32, String> {
        let remaining = deadline.saturating_duration_since(Instant::now());
        let wait = WaitForSingleObject(
            overlapped.hEvent,
            remaining.as_millis().min(u32::MAX as u128 - 1) as u32,
        );
        let mut bytes = 0;
        if wait != WAIT_OBJECT_0 {
            // Drain the kernel completion before freeing its buffer/OVERLAPPED.
            // Cancellation latency is additional to the application I/O deadline.
            CancelIoEx(self.0 .0, overlapped);
            GetOverlappedResult(self.0 .0, overlapped, &mut bytes, 1);
            return Err(if wait == WAIT_TIMEOUT {
                "Rime IPC deadline exceeded; session invalidated".into()
            } else {
                os_error("WaitForSingleObject")
            });
        }
        if GetOverlappedResult(self.0 .0, overlapped, &mut bytes, 0) == 0 {
            return Err(os_error("Rime overlapped I/O"));
        }
        Ok(bytes)
    }
    fn transfer(&self, bytes: &mut [u8], writing: bool, deadline: Instant) -> Result<(), String> {
        unsafe {
            let mut offset = 0;
            while offset < bytes.len() {
                if Instant::now() >= deadline {
                    return Err("Rime IPC deadline exceeded; session invalidated".into());
                }
                let event = event()?;
                let mut overlapped: OVERLAPPED = std::mem::zeroed();
                overlapped.hEvent = event.0;
                let size = (bytes.len() - offset).min(u32::MAX as usize) as u32;
                let mut count = 0;
                let result = if writing {
                    WriteFile(
                        self.0 .0,
                        bytes[offset..].as_ptr(),
                        size,
                        &mut count,
                        &mut overlapped,
                    )
                } else {
                    ReadFile(
                        self.0 .0,
                        bytes[offset..].as_mut_ptr(),
                        size,
                        &mut count,
                        &mut overlapped,
                    )
                };
                if result == 0 {
                    if GetLastError() != ERROR_IO_PENDING {
                        return Err(os_error("Rime pipe I/O"));
                    }
                    count = self.complete(&overlapped, deadline)?;
                }
                if count == 0 {
                    return Err("Rime pipe disconnected".into());
                }
                offset += count as usize;
            }
            Ok(())
        }
    }
    pub fn write_frame(&self, bytes: &[u8], deadline: Instant) -> Result<(), String> {
        if bytes.is_empty() || bytes.len() > MAX_FRAME {
            return Err("Rime IPC frame size invalid".into());
        }
        let mut frame = Vec::with_capacity(bytes.len() + 4);
        frame.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
        frame.extend_from_slice(bytes);
        self.transfer(&mut frame, true, deadline)
    }
    pub fn read_frame(&self, deadline: Instant) -> Result<Vec<u8>, String> {
        let mut header = [0; 4];
        self.transfer(&mut header, false, deadline)?;
        let length = u32::from_le_bytes(header) as usize;
        if length == 0 || length > MAX_FRAME {
            return Err("Rime IPC frame size invalid".into());
        }
        let mut bytes = vec![0; length];
        self.transfer(&mut bytes, false, deadline)?;
        Ok(bytes)
    }
    /// A legal idle connection has no inactivity expiry. Wait only for the
    /// first byte indefinitely; once any frame has started, enforce its budget.
    /// The server's hard connection cap bounds idle threads/handles.
    pub fn read_frame_idle(&self, frame_timeout: Duration) -> Result<Vec<u8>, String> {
        unsafe {
            let mut header = [0u8; 4];
            let event = event()?;
            let mut overlapped: OVERLAPPED = std::mem::zeroed();
            overlapped.hEvent = event.0;
            let mut count = 0;
            if ReadFile(
                self.0 .0,
                header.as_mut_ptr(),
                1,
                &mut count,
                &mut overlapped,
            ) == 0
            {
                if GetLastError() != ERROR_IO_PENDING {
                    return Err(os_error("Rime idle read"));
                }
                // Server process owns this thread and handle until completion/EOF.
                if GetOverlappedResult(self.0 .0, &overlapped, &mut count, 1) == 0 {
                    return Err(os_error("Rime idle read completion"));
                }
            }
            if count != 1 {
                return Err("Rime pipe disconnected while idle".into());
            }
            let deadline = Instant::now() + frame_timeout;
            self.transfer(&mut header[1..], false, deadline)?;
            let length = u32::from_le_bytes(header) as usize;
            if length == 0 || length > MAX_FRAME {
                return Err("Rime IPC frame size invalid".into());
            }
            let mut bytes = vec![0; length];
            self.transfer(&mut bytes, false, deadline)?;
            Ok(bytes)
        }
    }
    #[cfg(debug_assertions)]
    pub fn test_write_raw(&self, bytes: &[u8], deadline: Instant) -> Result<(), String> {
        self.transfer(&mut bytes.to_vec(), true, deadline)
    }
    pub fn verify_server_image(&self, expected: &Path) -> Result<(), String> {
        unsafe {
            let mut pid = 0;
            if GetNamedPipeServerProcessId(self.0 .0, &mut pid) == 0 {
                return Err(os_error("GetNamedPipeServerProcessId"));
            }
            let process = Handle(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid));
            if process.0.is_null() {
                return Err(os_error("Open Rime server process"));
            }
            if process_user_sid(process.0)? != user_sid()? {
                return Err("Rime pipe server belongs to another user; refusing connection".into());
            }
            let mut buffer = vec![0u16; 32768];
            let mut length = buffer.len() as u32;
            if QueryFullProcessImageNameW(process.0, 0, buffer.as_mut_ptr(), &mut length) == 0 {
                return Err(os_error("Query Rime server image"));
            }
            let actual =
                std::path::PathBuf::from(String::from_utf16_lossy(&buffer[..length as usize]))
                    .canonicalize()
                    .map_err(|e| e.to_string())?;
            if !actual
                .to_string_lossy()
                .eq_ignore_ascii_case(&expected.to_string_lossy())
            {
                return Err(
                    "Rime pipe belongs to a different executable; refusing connection".into(),
                );
            }
            Ok(())
        }
    }
    pub fn security_sddl(&self) -> Result<String, String> {
        unsafe {
            let mut descriptor = std::ptr::null_mut();
            let information = DACL_SECURITY_INFORMATION | LABEL_SECURITY_INFORMATION;
            let status = GetSecurityInfo(
                self.0 .0,
                SE_KERNEL_OBJECT,
                information,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &mut descriptor,
            );
            if status != 0 {
                return Err(format!("GetSecurityInfo failed: {status}"));
            }
            let descriptor = SecurityDescriptor(descriptor);
            let mut text = std::ptr::null_mut();
            if ConvertSecurityDescriptorToStringSecurityDescriptorW(
                descriptor.0,
                1,
                information,
                &mut text,
                std::ptr::null_mut(),
            ) == 0
            {
                return Err(os_error("Convert pipe security descriptor"));
            }
            let mut length = 0;
            while *text.add(length) != 0 {
                length += 1;
            }
            let result = String::from_utf16_lossy(std::slice::from_raw_parts(text, length));
            LocalFree(text as *mut c_void);
            Ok(result)
        }
    }
}
fn event() -> Result<Handle, String> {
    unsafe {
        let value = CreateEventW(std::ptr::null(), 1, 0, std::ptr::null());
        if value.is_null() {
            Err(os_error("CreateEvent"))
        } else {
            Ok(Handle(value))
        }
    }
}

/// Non-mutating migration check. Never removes/repairs/rebuilds an existing DB.
pub fn ensure_user_db_available(user: &Path) -> Result<(), String> {
    let lock = user.join("luna_pinyin.userdb").join("LOCK");
    if !lock.exists() {
        return Ok(());
    }
    unsafe {
        let handle = CreateFileW(
            wide(&lock.to_string_lossy()).as_ptr(),
            GENERIC_READ | GENERIC_WRITE,
            0,
            std::ptr::null(),
            OPEN_EXISTING,
            0,
            std::ptr::null_mut(),
        );
        if handle == INVALID_HANDLE_VALUE {
            return Err("统一词库仍被旧版输入法进程占用或不可访问；请关闭使用旧版输入法的应用后重试。现有词库未删除、修复或重建".into());
        }
        drop(Handle(handle));
        Ok(())
    }
}
