//! No librime or user dictionary is loaded in a target application's process.
use clay_rime_client::{RimeClient, Snapshot};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

/// After a failed connect, keys fail fast for this long instead of blocking the
/// application's UI thread on another launch/connect attempt for every key.
const RECONNECT_BACKOFF: Duration = Duration::from_secs(3);
const XK_RETURN: u32 = 0xff0d;

fn broker_path(dll: &std::path::Path, compatible_version: Option<&str>) -> Result<PathBuf, String> {
    let package = dll.parent().ok_or("输入法目录缺失")?;
    let directory = if let Some(version) = compatible_version {
        let segments: Vec<_> = version.split('.').collect();
        if segments.len() != 3
            || !segments.iter().all(|part| {
                !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit())
            })
        {
            return Err("无效的兼容拼音服务版本".into());
        }
        package.parent().ok_or("缺少兼容拼音服务目录")?.join(version)
    } else {
        package.to_owned()
    };
    Ok(directory.join("clay-rime-host.exe"))
}

pub(super) struct Engine {
    host: PathBuf,
    client: Option<RimeClient>,
    needs_reset: bool,
    last_connect_failure: Option<Instant>,
    connect_failed: bool,
}

#[derive(Debug, Default)]
pub(super) struct EngineOutput {
    pub preedit: String,
    pub candidates: Vec<String>,
    pub highlighted: usize,
    pub commit: String,
    pub has_prev_page: bool,
    pub has_next_page: bool,
}

fn output(snapshot: Snapshot) -> EngineOutput {
    let has_candidates = !snapshot.candidates.is_empty();
    EngineOutput {
        preedit: snapshot.preedit,
        candidates: snapshot.candidates.into_iter().map(|c| c.text).collect(),
        highlighted: snapshot.highlighted,
        commit: snapshot.commit,
        has_prev_page: has_candidates && snapshot.page_no > 0,
        has_next_page: has_candidates && !snapshot.is_last_page,
    }
}

/// The letters a user typed, recovered from a Rime preedit such as
/// `你好shi jie` (confirmed segment + syllables with auto delimiters).
/// Only a fallback: the authoritative path is Rime's own commit_raw_input.
pub(super) fn raw_from_preedit(preedit: &str) -> String {
    preedit
        .chars()
        .filter(|c| *c != ' ' && *c != '\'')
        .collect()
}

impl Engine {
    /// Locates the broker only. English mode and TIP activation perform no IPC,
    /// dictionary opening or model request. Installer prewarms the broker.
    pub fn load() -> Result<Self, String> {
        use windows_sys::Win32::System::LibraryLoader::*;
        let mut module = std::ptr::null_mut();
        if unsafe {
            GetModuleHandleExW(
                GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS
                    | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                Self::load as *const () as *const u16,
                &mut module,
            )
        } == 0
        {
            return Err("无法定位输入法 DLL".into());
        }
        let mut buffer = vec![0u16; 32768];
        let len = unsafe { GetModuleFileNameW(module, buffer.as_mut_ptr(), buffer.len() as u32) }
            as usize;
        if len == 0 || len >= buffer.len() {
            return Err("输入法安装路径无效".into());
        }
        let dll = PathBuf::from(String::from_utf16_lossy(&buffer[..len]));
        // Build-time opt-in for an independently verified, protocol-compatible
        // sibling package. Server SID and exact executable path checks remain.
        let host = broker_path(&dll, option_env!("CLAY_COMPATIBLE_BROKER_VERSION"))?;
        if !host.is_file() {
            return Err("缺少统一拼音服务 clay-rime-host.exe；请安装完整包（仍可英文输入）".into());
        }
        Ok(Self {
            host,
            client: None,
            needs_reset: false,
            last_connect_failure: None,
            connect_failed: false,
        })
    }

    fn request(
        &mut self,
        operation: impl FnOnce(&mut RimeClient) -> Result<Snapshot, String>,
    ) -> Result<Snapshot, String> {
        if self.needs_reset {
            return Err("拼音会话已中断：Enter 按字母上屏，Esc 取消后重试".into());
        }
        if self.client.is_none() {
            if self
                .last_connect_failure
                .is_some_and(|failed| failed.elapsed() < RECONNECT_BACKOFF)
            {
                self.connect_failed = true;
                return Err("拼音服务未就绪；稍后重试，或 Shift 切到英文".into());
            }
            let started = Instant::now();
            match RimeClient::connect(&self.host) {
                Ok(client) => {
                    super::diagnostics::event(
                        "rime_connected",
                        &format!(
                            "session={} connect_ms={}",
                            client.session_id(),
                            started.elapsed().as_millis()
                        ),
                    );
                    self.client = Some(client);
                    self.last_connect_failure = None;
                }
                Err(error) => {
                    self.needs_reset = true;
                    self.connect_failed = true;
                    self.last_connect_failure = Some(Instant::now());
                    super::diagnostics::event("rime_connect_failed", &error);
                    return Err(format!(
                        "拼音服务未就绪：{error}；Esc取消后重试，或 Shift 英文输入"
                    ));
                }
            }
        }
        self.connect_failed = false;
        let started = Instant::now();
        let result = operation(self.client.as_mut().ok_or("拼音连接缺失")?);
        if started.elapsed().as_millis() > 32 {
            super::diagnostics::event(
                "rime_slow_request",
                &format!("elapsed_ms={}", started.elapsed().as_millis()),
            );
        }
        if let Err(error) = &result {
            if let Some(mut client) = self.client.take() {
                client.abort();
            }
            self.needs_reset = true;
            super::diagnostics::event("rime_request_failed", error);
        }
        result
    }

    pub fn needs_reset(&self) -> bool {
        self.needs_reset
    }

    pub fn key(&mut self, key: u32, mask: u32) -> Result<EngineOutput, String> {
        let snapshot = self.request(|client| client.process_key(key as i32, mask as i32))?;
        let handled = snapshot.handled;
        let mut value = output(snapshot);
        // A printable key Rime rejects (e.g. Shift+letter or a digit beyond the
        // page while composing) commits the composition first and must then be
        // output itself; the TIP already ate it, so dropping it loses input.
        if !handled && value.preedit.is_empty() && (32..=126).contains(&key) {
            if let Some(character) = char::from_u32(key) {
                value.commit.push(character);
            }
        }
        Ok(value)
    }

    /// First key of a new composition. Nothing has been composed yet, so a broken
    /// session cannot hold user input: drop it and feed this key exactly once to a
    /// fresh session instead of making the user press Esc first. A failed
    /// *connect* is not retried here (backoff applies), so a missing host never
    /// blocks every keystroke.
    pub fn key_fresh(&mut self, key: u32, mask: u32) -> Result<EngineOutput, String> {
        if self.needs_reset {
            self.clear();
        }
        match self.key(key, mask) {
            Err(_) if !self.connect_failed => {
                super::diagnostics::event("rime_session_recovered", "");
                self.clear();
                self.key(key, mask)
            }
            result => result,
        }
    }

    /// Output what the user typed as letters (librime express_editor binds Return
    /// to commit_raw_input): confirmed segments keep their Chinese text and
    /// unconverted pinyin is committed exactly as typed, e.g. `nihao`.
    pub fn commit_raw(&mut self) -> Result<EngineOutput, String> {
        self.key(XK_RETURN, 0)
    }

    pub fn confirm_all(&mut self) -> Result<EngineOutput, String> {
        self.request(|client| client.commit_composition())
            .map(output)
    }

    pub fn clear(&mut self) {
        // Explicit composition cancel/reset is the only recovery from an
        // ambiguous key timeout. No unknown key is ever automatically replayed.
        if self.needs_reset {
            if let Some(mut client) = self.client.take() {
                client.abort();
            }
        } else if let Some(client) = self.client.as_mut() {
            if let Err(error) = client.clear_composition() {
                super::diagnostics::event("rime_clear_failed", &error);
                if let Some(mut client) = self.client.take() {
                    client.abort();
                }
            }
        }
        self.needs_reset = false;
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        // Context teardown must not wait on a shutdown RPC from an application.
        if let Some(client) = self.client.as_mut() {
            client.abort();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn broker_path_uses_only_the_explicit_versioned_sibling() {
        let dll = std::path::Path::new(r"C:\clay\0.2.6\clay_tip.dll");
        assert_eq!(broker_path(dll, None).unwrap(), PathBuf::from(r"C:\clay\0.2.6\clay-rime-host.exe"));
        assert_eq!(broker_path(dll, Some("0.2.2")).unwrap(), PathBuf::from(r"C:\clay\0.2.2\clay-rime-host.exe"));
        for invalid in ["", "1.2", "1..2", "..\\0.2.2", "0.2.2\\foo", "1.2.3.4"] {
            assert!(broker_path(dll, Some(invalid)).is_err());
        }
    }
    #[test]
    fn atomic_snapshot_preserves_commit_and_candidates() {
        let snapshot = Snapshot {
            preedit: "ni".into(),
            commit: "你好".into(),
            highlighted: 1,
            candidates: vec![clay_rime_client::Candidate {
                text: "你".into(),
                comment: String::new(),
            }],
            ..Default::default()
        };
        let value = output(snapshot);
        assert_eq!(value.preedit, "ni");
        assert_eq!(value.commit, "你好");
        assert_eq!(value.highlighted, 1);
        assert_eq!(value.candidates, ["你"]);
    }
    #[test]
    fn ambiguous_failure_requires_explicit_reset_without_replay() {
        let mut engine = Engine {
            host: PathBuf::from("must-not-launch.exe"),
            client: None,
            needs_reset: true,
            last_connect_failure: None,
            connect_failed: false,
        };
        assert!(engine.key('n' as u32, 0).unwrap_err().contains("Esc"));
        engine.clear();
        assert!(!engine.needs_reset());
        assert!(engine.client.is_none());
    }
    #[test]
    fn failed_connect_backs_off_instead_of_blocking_every_key() {
        let mut engine = Engine {
            host: PathBuf::from("must-not-launch.exe"),
            client: None,
            needs_reset: false,
            last_connect_failure: Some(Instant::now()),
            connect_failed: false,
        };
        let started = Instant::now();
        assert!(engine.key_fresh('n' as u32, 0).is_err());
        assert!(started.elapsed() < Duration::from_millis(50));
        assert!(engine.connect_failed);
    }
    #[test]
    fn raw_letters_drop_only_rime_syllable_delimiters() {
        assert_eq!(raw_from_preedit("ni hao"), "nihao");
        assert_eq!(raw_from_preedit("你好shi jie"), "你好shijie");
        assert_eq!(raw_from_preedit("xi'an"), "xian");
    }
}
