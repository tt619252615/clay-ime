//! The sole per-user librime owner. Pipe threads never touch librime.
use clay_rime_client::{
    transport::{self, Pipe},
    Candidate, Operation, Request, Response, Snapshot, VERSION,
};
use clay_rime_engine::RimeEngine;
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        atomic::{AtomicU64, AtomicUsize, Ordering},
        mpsc, Arc,
    },
    time::{Duration, Instant},
};
const MAX_CONNECTIONS: usize = 128;
struct ConnectionLease(Arc<AtomicUsize>);
impl Drop for ConnectionLease {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

enum Work {
    Request {
        connection: u64,
        request: Request,
        response: mpsc::SyncSender<Response>,
    },
    Disconnected(u64),
}
struct Config {
    dll: PathBuf,
    shared: PathBuf,
    user: PathBuf,
    suffix: String,
    delay_ms: u64,
    shutdown: bool,
}
fn config() -> Result<Config, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let base = exe.parent().ok_or("host path invalid")?;
    let user = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .ok_or("LOCALAPPDATA not set")?
        .join("ClayIME/rime");
    let mut result = Config {
        dll: base.join("rime.dll"),
        shared: base.join("data"),
        user,
        suffix: "main".into(),
        delay_ms: 0,
        shutdown: false,
    };
    let mut args = std::env::args_os().skip(1);
    while let Some(argument) = args.next() {
        let flag = argument.to_str().ok_or("invalid host argument")?;
        if flag == "--serve" {
            continue;
        }
        if flag == "--shutdown" {
            result.shutdown = true;
            continue;
        }
        let value = args.next().ok_or("missing host option value")?;
        match flag {
            "--dll" => result.dll = value.into(),
            "--shared" => result.shared = value.into(),
            "--user" => result.user = value.into(),
            "--pipe-suffix" => {
                result.suffix = value.to_str().ok_or("invalid pipe namespace")?.into()
            }
            "--test-delay-ms" if cfg!(debug_assertions) => {
                result.delay_ms = value
                    .to_str()
                    .ok_or("invalid delay")?
                    .parse()
                    .map_err(|_| "invalid delay")?
            }
            _ => return Err(format!("unknown host option: {flag}")),
        }
    }
    transport::pipe_name(&result.suffix)?;
    Ok(result)
}
fn epoch() -> Result<String, String> {
    let mut bytes = [0u8; 24];
    let status = unsafe {
        windows_sys::Win32::Security::Cryptography::BCryptGenRandom(
            std::ptr::null_mut(),
            bytes.as_mut_ptr(),
            bytes.len() as u32,
            2,
        )
    };
    if status != 0 {
        return Err("cannot generate host epoch".into());
    }
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}
fn snapshot(engine: &mut RimeEngine, handled: bool) -> Result<Snapshot, String> {
    let commit = engine.take_commit().unwrap_or_default();
    let context = engine.context()?;
    if context.preedit.chars().count() > 2048 {
        engine.clear_composition();
        return Err("Rime preedit exceeds 2048 characters".into());
    }
    Ok(Snapshot {
        handled,
        commit,
        preedit: context.preedit,
        candidates: context
            .candidates
            .into_iter()
            .take(5)
            .map(|c| Candidate {
                text: c.text,
                comment: c.comment,
            })
            .collect(),
        highlighted: context.highlighted,
        page_no: context.page_no,
        page_size: context.page_size,
        is_last_page: context.is_last_page,
    })
}
fn connection(pipe: Pipe, id: u64, queue: mpsc::SyncSender<Work>) {
    let mut previous = 0;
    loop {
        let request = match pipe
            .read_frame_idle(Duration::from_secs(2))
            .and_then(|bytes| {
                serde_json::from_slice::<Request>(&bytes)
                    .map_err(|_| "invalid Rime request JSON".into())
            }) {
            Ok(request) => request,
            Err(_) => break,
        };
        if request.request_id <= previous {
            break;
        }
        previous = request.request_id;
        let closing = matches!(request.operation, Operation::Close | Operation::Shutdown);
        let (tx, rx) = mpsc::sync_channel(1);
        if queue
            .try_send(Work::Request {
                connection: id,
                request,
                response: tx,
            })
            .is_err()
        {
            break;
        }
        let response = match rx.recv_timeout(Duration::from_secs(3)) {
            Ok(value) => value,
            Err(_) => break,
        };
        let bytes = match serde_json::to_vec(&response) {
            Ok(value) => value,
            Err(_) => break,
        };
        if pipe
            .write_frame(&bytes, Instant::now() + Duration::from_secs(1))
            .is_err()
        {
            break;
        }
        if closing {
            break;
        }
    }
    // A full queue is drained by the main thread; disconnect cleanup is not lost.
    let _ = queue.send(Work::Disconnected(id));
}
fn run() -> Result<(), String> {
    let config = config()?;
    if config.shutdown {
        let mut options = clay_rime_client::ConnectOptions::new(
            std::env::current_exe().map_err(|e| e.to_string())?,
        );
        options.pipe_suffix = config.suffix;
        options.launch_if_missing = false;
        options.request_timeout = Duration::from_secs(2);
        let mut client = clay_rime_client::RimeClient::connect_with_options(options)?;
        client.shutdown_host()?;
        return Ok(());
    }
    let _singleton = transport::singleton(&config.suffix)?;
    transport::ensure_user_db_available(&config.user)?;
    // Anchor holds the only process-wide runtime across individual client drops.
    let _anchor = RimeEngine::load(&config.dll, &config.shared, &config.user, "clay_pinyin")?;
    let epoch = epoch()?;
    let name = transport::pipe_name(&config.suffix)?;
    let listener = Pipe::create(&name, true)?;
    let (tx, rx) = mpsc::sync_channel::<Work>(256);
    let listener_queue = tx.clone();
    std::thread::spawn(move || {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let mut listener = Some(listener);
        let active = Arc::new(AtomicUsize::new(0));
        loop {
            let pipe = match listener.take().or_else(|| Pipe::create(&name, false).ok()) {
                Some(pipe) => pipe,
                None => {
                    std::thread::sleep(Duration::from_millis(20));
                    continue;
                }
            };
            if pipe
                .accept(Instant::now() + Duration::from_secs(600))
                .is_err()
            {
                continue;
            }
            if active.load(Ordering::Acquire) >= MAX_CONNECTIONS {
                drop(pipe);
                continue;
            }
            active.fetch_add(1, Ordering::AcqRel);
            let lease = ConnectionLease(active.clone());
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let queue = listener_queue.clone();
            // On OS thread-creation failure the closure is dropped and its lease
            // releases the capacity; the listener itself never panics.
            let _ = std::thread::Builder::new()
                .name("rime-pipe".into())
                .spawn(move || {
                    let _lease = lease;
                    connection(pipe, id, queue);
                });
        }
    });
    let mut sessions: HashMap<u64, RimeEngine> = HashMap::new();
    for work in &rx {
        match work {
            Work::Disconnected(id) => {
                sessions.remove(&id);
            }
            Work::Request {
                connection,
                request,
                response,
            } => {
                let mut stop = false;
                let result = (|| -> Result<Snapshot, String> {
                    if request.version != VERSION {
                        return Err("Rime protocol version mismatch".into());
                    }
                    if matches!(request.operation, Operation::Open) {
                        if request.session != 0
                            || !request.epoch.is_empty()
                            || sessions.contains_key(&connection)
                        {
                            return Err("invalid Rime session open".into());
                        }
                        if sessions.len() >= MAX_CONNECTIONS {
                            return Err("Rime host session limit reached".into());
                        }
                        let mut engine = RimeEngine::load(
                            &config.dll,
                            &config.shared,
                            &config.user,
                            "clay_pinyin",
                        )?;
                        let value = snapshot(&mut engine, false)?;
                        sessions.insert(connection, engine);
                        return Ok(value);
                    }
                    if request.session != connection || request.epoch != epoch {
                        return Err("Rime connection/session/epoch mismatch".into());
                    }
                    if matches!(request.operation, Operation::Shutdown) {
                        if sessions.len() != 1 {
                            return Err("Rime host still has other active sessions".into());
                        }
                        stop = true;
                        return Ok(Snapshot::default());
                    }
                    let engine = sessions
                        .get_mut(&connection)
                        .ok_or("Rime session disconnected")?;
                    match request.operation {
                        Operation::Key { keycode, modifiers } => {
                            if !(0..=0xffff).contains(&keycode)
                                || (modifiers & !(1 | 2 | 4 | 8 | (1 << 26) | (1 << 30))) != 0
                            {
                                return Err("unsupported Rime keycode or modifiers".into());
                            }
                            if config.delay_ms > 0 {
                                std::thread::sleep(Duration::from_millis(config.delay_ms));
                            }
                            let handled = engine.process_key(keycode, modifiers);
                            snapshot(engine, handled)
                        }
                        Operation::Clear => {
                            engine.clear_composition();
                            snapshot(engine, true)
                        }
                        Operation::Commit => {
                            let handled = engine.commit_composition();
                            snapshot(engine, handled)
                        }
                        Operation::Snapshot => snapshot(engine, false),
                        Operation::Close => {
                            sessions.remove(&connection);
                            Ok(Snapshot::default())
                        }
                        _ => Err("invalid Rime operation".into()),
                    }
                })();
                let (snapshot, error) = match result {
                    Ok(snapshot) => (Some(snapshot), None),
                    Err(error) => (None, Some(error)),
                };
                let _ = response.send(Response {
                    version: VERSION,
                    request_id: request.request_id,
                    session: connection,
                    epoch: epoch.clone(),
                    snapshot,
                    error,
                });
                if stop {
                    // Deliver shutdown acknowledgement before the executable exits.
                    let deadline = Instant::now() + Duration::from_secs(1);
                    while let Ok(work) =
                        rx.recv_timeout(deadline.saturating_duration_since(Instant::now()))
                    {
                        if matches!(work,Work::Disconnected(id) if id==connection) {
                            break;
                        }
                        if Instant::now() >= deadline {
                            break;
                        }
                    }
                    break;
                }
            }
        }
    }
    drop(sessions);
    Ok(())
}
fn main() {
    if let Err(error) = run() {
        eprintln!("{error}");
        std::process::exit(1);
    }
}
