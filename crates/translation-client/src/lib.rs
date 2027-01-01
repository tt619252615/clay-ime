//! Background translation process bridge. Only owned data crosses threads.
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::{
    io::{Read, Write},
    path::PathBuf,
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    time::{Duration, Instant},
};

#[derive(Debug)]
pub struct TranslationResult {
    pub id: u64,
    pub result: Result<String, String>,
}

/// Call on a worker thread. Does not touch COM objects or target application text.
pub fn translate(worker: PathBuf, id: u64, text: String) -> Result<String, String> {
    translate_inner(
        worker,
        id,
        text,
        Target::English,
        Arc::new(AtomicBool::new(false)),
    )
}

/// Language the worker translates into. English is the input-method default.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Target {
    #[default]
    English,
    Chinese,
    Japanese,
}
impl Target {
    pub fn code(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::Chinese => "zh",
            Self::Japanese => "ja",
        }
    }
}

fn request_bytes(id: u64, text: &str, target: Target) -> Result<Vec<u8>, String> {
    serde_json::to_vec(
        &serde_json::json!({"version":1,"id":id,"text":text,"target":target.code()}),
    )
    .map_err(|e| e.to_string())
}

fn translate_inner(
    worker: PathBuf,
    id: u64,
    text: String,
    target: Target,
    cancelled: Arc<AtomicBool>,
) -> Result<String, String> {
    if cancelled.load(Ordering::Acquire) {
        return Err("翻译已取消".into());
    }
    if text.trim().is_empty() || text.chars().count() > 12000 {
        return Err("要翻译的文字为空或超过 12000 字".into());
    }
    let request = request_bytes(id, &text, target)?;
    if request.len() > 65536 {
        return Err("翻译请求编码后过大，中文草稿已保留".into());
    }
    let mut command = Command::new(worker);
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    command.creation_flags(0x08000000); // CREATE_NO_WINDOW, not an interactive console.
    let mut child = command
        .spawn()
        .map_err(|e| format!("无法启动本地翻译程序：{e}"))?;
    let deadline = Instant::now() + Duration::from_secs(190);
    let (Some(mut stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
        let _ = child.kill();
        let _ = child.wait();
        return Err("翻译进程管道缺失".into());
    };
    // A large Chinese draft can fill the anonymous pipe if a child stalls before
    // reading stdin. Never block the cancellation/deadline loop in write_all.
    let (write_tx, write_rx) = mpsc::channel();
    if let Err(error) = std::thread::Builder::new()
        .name("clay-translate-stdin".into())
        .spawn(move || {
            let result = stdin.write_all(&request).map_err(|e| e.to_string());
            drop(stdin); // EOF is the one-request framing boundary.
            let _ = write_tx.send(result);
        })
    {
        let _ = child.kill();
        let _ = child.wait();
        return Err(format!("无法启动翻译输入线程：{error}"));
    }
    let (tx, rx) = mpsc::channel();
    if let Err(error) = std::thread::Builder::new()
        .name("clay-translate-stdout".into())
        .spawn(move || {
            let mut bytes = Vec::new();
            let result = stdout
                .take(524289)
                .read_to_end(&mut bytes)
                .map(|_| bytes)
                .map_err(|e| e.to_string());
            let _ = tx.send(result);
        })
    {
        let _ = child.kill();
        let _ = child.wait();
        return Err(format!("无法启动翻译输出线程：{error}"));
    }
    let mut output = None;
    let status = loop {
        if cancelled.load(Ordering::Acquire) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("翻译已取消".into());
        }
        if let Ok(Err(error)) = write_rx.try_recv() {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("翻译管道写入失败：{error}"));
        }
        if output.is_none() {
            if let Ok(result) = rx.try_recv() {
                match result {
                    Ok(bytes) if bytes.len() <= 524288 => output = Some(bytes),
                    other => {
                        let _ = child.kill();
                        let _ = child.wait();
                        return Err(match other {
                            Ok(_) => "翻译响应过大".into(),
                            Err(error) => error,
                        });
                    }
                }
            }
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(25)),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("本机翻译超时；中文仍保留".into());
            }
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(e.to_string());
            }
        }
    };
    if !status.success() {
        return Err(format!("翻译程序退出：{status}"));
    }
    let bytes = match output {
        Some(bytes) => bytes,
        None => rx
            .recv_timeout(Duration::from_secs(2))
            .map_err(|_| "翻译输出超时")??,
    };
    if bytes.len() > 524288 {
        return Err("翻译响应过大".into());
    }
    decode_response(&bytes, id)
}

fn decode_response(bytes: &[u8], id: u64) -> Result<String, String> {
    let value: serde_json::Value = serde_json::from_slice(bytes).map_err(|_| "无效翻译响应")?;
    if value["version"].as_u64() != Some(1) || value["id"].as_u64() != Some(id) {
        return Err("翻译会话不匹配，已丢弃结果".into());
    }
    if let Some(error) = value["error"].as_str() {
        return Err(error.into());
    }
    let text = value["translation"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or("翻译为空")?;
    Ok(text.to_owned())
}

pub struct TranslationJob {
    receiver: mpsc::Receiver<TranslationResult>,
    cancelled: Arc<AtomicBool>,
}
impl TranslationJob {
    pub fn try_recv(&self) -> Result<TranslationResult, mpsc::TryRecvError> {
        self.receiver.try_recv()
    }
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
    }
}
impl Drop for TranslationJob {
    fn drop(&mut self) {
        self.cancel();
    }
}

/// Ask the worker to load the model without translating anything. Detached:
/// the caller never waits, and the child is killed if it outlives the deadline.
pub fn warm_up(worker: PathBuf) {
    let _ = std::thread::Builder::new()
        .name("clay-translate-warmup".into())
        .spawn(move || {
            let mut command = Command::new(worker);
            command
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            #[cfg(windows)]
            command.creation_flags(0x08000000);
            let Ok(mut child) = command.spawn() else {
                return;
            };
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(br#"{"version":1,"id":0,"text":"","warmup":true}"#);
            }
            let deadline = Instant::now() + Duration::from_secs(120);
            while Instant::now() < deadline {
                if !matches!(child.try_wait(), Ok(None)) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            let _ = child.kill();
            let _ = child.wait();
        });
}

pub fn start(worker: PathBuf, id: u64, text: String) -> TranslationJob {
    start_to(worker, id, text, Target::English)
}

pub fn start_to(worker: PathBuf, id: u64, text: String, target: Target) -> TranslationJob {
    let (tx, rx) = mpsc::channel();
    let cancelled = Arc::new(AtomicBool::new(false));
    let token = cancelled.clone();
    let result_tx = tx.clone();
    if let Err(error) = std::thread::Builder::new()
        .name("clay-translate-job".into())
        .spawn(move || {
            let result = translate_inner(worker, id, text, target, token);
            let _ = result_tx.send(TranslationResult { id, result });
        })
    {
        let _ = tx.send(TranslationResult {
            id,
            result: Err(format!("无法启动后台翻译：{error}")),
        });
    }
    TranslationJob {
        receiver: rx,
        cancelled,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn requests_name_their_target_language() {
        let value: serde_json::Value =
            serde_json::from_slice(&request_bytes(7, "hello", Target::Chinese).unwrap()).unwrap();
        assert_eq!(value["target"], "zh");
        assert_eq!(value["id"], 7);
        let value: serde_json::Value =
            serde_json::from_slice(&request_bytes(8, "你好", Target::default()).unwrap()).unwrap();
        assert_eq!(value["target"], "en");
        let value: serde_json::Value =
            serde_json::from_slice(&request_bytes(9, "你好", Target::Japanese).unwrap()).unwrap();
        assert_eq!(value["target"], "ja");
    }
    #[test]
    fn protocol_requires_matching_id_and_nonempty_translation() {
        assert_eq!(
            decode_response(br#"{"version":1,"id":3,"translation":"Hello"}"#, 3).unwrap(),
            "Hello"
        );
        assert!(decode_response(br#"{"version":1,"id":4,"translation":"Hello"}"#, 3).is_err());
        assert!(decode_response(br#"{"version":1,"id":3,"translation":" "}"#, 3).is_err());
        assert!(decode_response(br#"{"version":2,"id":3,"translation":"Hello"}"#, 3).is_err());
    }
    #[test]
    fn cancelled_job_does_not_spawn_a_process() {
        let result = translate_inner(
            PathBuf::from("nonexistent.exe"),
            1,
            "你好".into(),
            Target::English,
            Arc::new(AtomicBool::new(true)),
        );
        assert_eq!(result.unwrap_err(), "翻译已取消");
    }
}
