//! Per-connection Rime session RPC. The caller never opens a user dictionary.
//! An ambiguous timeout permanently invalidates this client: no key is replayed.
pub mod transport;
use serde::{Deserialize, Serialize};
use std::{
    io::Read,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use transport::Pipe;

pub const VERSION: u32 = 1;
pub const MAX_FRAME: usize = 65_536;
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Candidate {
    pub text: String,
    pub comment: String,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Snapshot {
    pub handled: bool,
    pub commit: String,
    pub preedit: String,
    pub candidates: Vec<Candidate>,
    pub highlighted: usize,
    pub page_no: usize,
    pub page_size: usize,
    pub is_last_page: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Operation {
    Open,
    Key { keycode: i32, modifiers: i32 },
    Clear,
    Commit,
    Snapshot,
    Close,
    Shutdown,
}
#[derive(Debug, Serialize, Deserialize)]
pub struct Request {
    pub version: u32,
    pub request_id: u64,
    pub session: u64,
    pub epoch: String,
    pub operation: Operation,
}
#[derive(Debug, Serialize, Deserialize)]
pub struct Response {
    pub version: u32,
    pub request_id: u64,
    pub session: u64,
    pub epoch: String,
    pub snapshot: Option<Snapshot>,
    pub error: Option<String>,
}

#[derive(Clone, Debug)]
pub struct ConnectOptions {
    pub host_exe: PathBuf,
    pub pipe_suffix: String,
    pub connect_timeout: Duration,
    /// Per-key deadline. A timeout invalidates the session (no replay), so this
    /// must cover ordinary scheduling hiccups, not only the fast path.
    pub request_timeout: Duration,
    /// Deadline for creating the per-connection Rime session. The first session
    /// in a freshly started host loads dictionaries and is much slower than a key.
    pub open_timeout: Duration,
    pub launch_if_missing: bool,
}
impl ConnectOptions {
    pub fn new(host_exe: impl Into<PathBuf>) -> Self {
        Self {
            host_exe: host_exe.into(),
            pipe_suffix: "main".into(),
            connect_timeout: Duration::from_millis(1500),
            request_timeout: Duration::from_millis(400),
            open_timeout: Duration::from_millis(3000),
            launch_if_missing: true,
        }
    }
}
pub struct RimeClient {
    pipe: Option<Pipe>,
    next_id: u64,
    session: u64,
    epoch: String,
    timeout: Duration,
}
impl RimeClient {
    pub fn connect(host_exe: &Path) -> Result<Self, String> {
        Self::connect_with_options(ConnectOptions::new(host_exe))
    }
    pub fn connect_with_options(options: ConnectOptions) -> Result<Self, String> {
        let expected = options
            .host_exe
            .canonicalize()
            .map_err(|e| format!("找不到 Rime host：{e}"))?;
        let name = transport::pipe_name(&options.pipe_suffix)?;
        let deadline = Instant::now() + options.connect_timeout;
        let mut launched = false;
        let mut startup: Option<std::process::Child> = None;
        let pipe = loop {
            match Pipe::open(&name) {
                Ok(pipe) => {
                    pipe.verify_server_image(&expected)?;
                    break pipe;
                }
                Err(error) => {
                    if !transport::is_retryable_open(&error) {
                        return Err(error);
                    }
                    if options.launch_if_missing && !launched && transport::is_not_running(&error) {
                        use std::os::windows::process::CommandExt;
                        startup = Some(
                            std::process::Command::new(&expected)
                                .args(["--serve", "--pipe-suffix", &options.pipe_suffix])
                                .stdin(std::process::Stdio::null())
                                .stdout(std::process::Stdio::null())
                                .stderr(std::process::Stdio::piped())
                                .creation_flags(0x08000000)
                                .spawn()
                                .map_err(|e| format!("启动 Rime host 失败：{e}"))?,
                        );
                        launched = true;
                    }
                    if let Some(child) = startup.as_mut() {
                        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
                            let mut details = String::new();
                            if let Some(stderr) = child.stderr.take() {
                                let _ = stderr.take(8192).read_to_string(&mut details);
                            }
                            startup = None;
                            // Concurrent cold clients may race to launch the same
                            // singleton; a losing launcher waits for the winner.
                            if !details.contains("Rime host already running") {
                                return Err(format!(
                                    "Rime host 启动失败 ({status})：{}",
                                    details.trim()
                                ));
                            }
                        }
                    }
                    if Instant::now() >= deadline {
                        return Err(format!("Rime host 未就绪（旧版应用可能仍占用词库）；请关闭旧版输入法应用并重新启动 host：{error}"));
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
            }
        };
        let mut client = Self {
            pipe: Some(pipe),
            next_id: 0,
            session: 0,
            epoch: String::new(),
            timeout: options.request_timeout.max(options.open_timeout),
        };
        client.exchange(Operation::Open)?;
        client.timeout = options.request_timeout;
        Ok(client)
    }
    fn exchange(&mut self, operation: Operation) -> Result<Snapshot, String> {
        let opening = matches!(operation, Operation::Open);
        self.next_id = self
            .next_id
            .checked_add(1)
            .ok_or("Rime request sequence exhausted")?;
        let request = Request {
            version: VERSION,
            request_id: self.next_id,
            session: self.session,
            epoch: self.epoch.clone(),
            operation,
        };
        let result = (|| {
            let pipe = self
                .pipe
                .as_ref()
                .ok_or("Rime 会话已失效，请重连；按键不会自动重放")?;
            let deadline = Instant::now() + self.timeout;
            pipe.write_frame(
                &serde_json::to_vec(&request).map_err(|e| e.to_string())?,
                deadline,
            )?;
            let bytes = pipe.read_frame(deadline)?;
            let response: Response =
                serde_json::from_slice(&bytes).map_err(|_| "Rime host 响应无效")?;
            if response.version != VERSION
                || response.request_id != self.next_id
                || response.session == 0
                || response.epoch.is_empty()
                || (!opening && (response.session != self.session || response.epoch != self.epoch))
            {
                return Err("Rime 响应会话/序号不匹配；结果已丢弃".into());
            }
            if let Some(error) = response.error {
                return Err(error);
            }
            self.session = response.session;
            self.epoch = response.epoch;
            response
                .snapshot
                .ok_or_else(|| "Rime host 缺少原子状态".into())
        })();
        if result.is_err() {
            self.pipe = None;
        }
        result
    }
    pub fn process_key(&mut self, keycode: i32, modifiers: i32) -> Result<Snapshot, String> {
        self.exchange(Operation::Key { keycode, modifiers })
    }
    pub fn clear_composition(&mut self) -> Result<(), String> {
        self.exchange(Operation::Clear).map(|_| ())
    }
    pub fn commit_composition(&mut self) -> Result<Snapshot, String> {
        self.exchange(Operation::Commit)
    }
    pub fn snapshot(&mut self) -> Result<Snapshot, String> {
        self.exchange(Operation::Snapshot)
    }
    pub fn shutdown_host(&mut self) -> Result<(), String> {
        self.exchange(Operation::Shutdown).map(|_| ())
    }
    pub fn session_id(&self) -> u64 {
        self.session
    }
    pub fn host_epoch(&self) -> &str {
        &self.epoch
    }
    pub fn is_connected(&self) -> bool {
        self.pipe.is_some()
    }
    /// Close the transport without an RPC; host must destroy its per-connection
    /// session on EOF. Also useful when the TSF context is already disconnected.
    pub fn abort(&mut self) {
        self.pipe = None;
    }
}
impl Drop for RimeClient {
    fn drop(&mut self) {
        if self.pipe.is_some() {
            self.timeout = self.timeout.min(Duration::from_millis(40));
            let _ = self.exchange(Operation::Close);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn protocol_round_trip() {
        let request = Request {
            version: VERSION,
            request_id: 9,
            session: 3,
            epoch: "epoch".into(),
            operation: Operation::Key {
                keycode: 110,
                modifiers: 0,
            },
        };
        let bytes = serde_json::to_vec(&request).unwrap();
        let decoded: Request = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(decoded.request_id, 9);
        assert!(matches!(
            decoded.operation,
            Operation::Key { keycode: 110, .. }
        ));
    }
    #[test]
    fn namespace_cannot_be_a_remote_or_arbitrary_path() {
        assert!(transport::pipe_name("test-01").is_ok());
        for value in ["", r"\\server\pipe\x", "a/b", "a b"] {
            assert!(transport::pipe_name(value).is_err());
        }
    }
}
