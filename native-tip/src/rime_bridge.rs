//! No librime or user dictionary is loaded in a target application's process.
use clay_rime_client::{RimeClient, Snapshot};
use std::{path::PathBuf, time::Instant};

pub(super) struct Engine {
    host: PathBuf,
    client: Option<RimeClient>,
    needs_reset: bool,
}

#[derive(Debug)]
pub(super) struct EngineOutput {
    pub preedit: String,
    pub candidates: Vec<String>,
    pub highlighted: usize,
    pub commit: String,
}

fn output(snapshot: Snapshot) -> EngineOutput {
    EngineOutput {
        preedit: snapshot.preedit,
        candidates: snapshot.candidates.into_iter().map(|c| c.text).collect(),
        highlighted: snapshot.highlighted,
        commit: snapshot.commit,
    }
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
        let host = dll
            .parent()
            .ok_or("输入法目录缺失")?
            .join("clay-rime-host.exe");
        if !host.is_file() {
            return Err("缺少统一拼音服务 clay-rime-host.exe；请安装完整包（仍可英文输入）".into());
        }
        Ok(Self {
            host,
            client: None,
            needs_reset: false,
        })
    }

    fn request(
        &mut self,
        operation: impl FnOnce(&mut RimeClient) -> Result<Snapshot, String>,
    ) -> Result<Snapshot, String> {
        if self.needs_reset {
            return Err("拼音会话已中断，草稿已保留；请按 Esc 取消后重试".into());
        }
        if self.client.is_none() {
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
                }
                Err(error) => {
                    self.needs_reset = true;
                    super::diagnostics::event("rime_connect_failed", &error);
                    return Err(format!(
                        "拼音服务未就绪：{error}；Esc取消后重试，或 Shift 英文输入"
                    ));
                }
            }
        }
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
        if !handled
            && value.commit.is_empty()
            && value.preedit.is_empty()
            && (32..=126).contains(&key)
        {
            if let Some(character) = char::from_u32(key) {
                value.commit.push(character);
            }
        }
        Ok(value)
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
        };
        assert!(engine.key('n' as u32, 0).unwrap_err().contains("Esc"));
        engine.clear();
        assert!(!engine.needs_reset());
        assert!(engine.client.is_none());
    }
}
