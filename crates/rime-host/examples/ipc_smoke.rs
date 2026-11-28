//! Real multiprocess integration checks, using only fresh workspace test data.
use clay_rime_client::{ConnectOptions, RimeClient};
use std::os::windows::process::CommandExt;
use std::{
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};
struct Host {
    child: Child,
    exe: PathBuf,
    suffix: String,
    user: PathBuf,
}
impl Host {
    fn start(root: &Path, tag: &str, delay: u64) -> Result<Self, String> {
        let exe = root
            .join("crates/rime-host/target/debug/clay-rime-host.exe")
            .canonicalize()
            .map_err(|e| e.to_string())?;
        let suffix = format!("test-{}-{tag}", std::process::id());
        let user = root.join("crates/rime-host/test-data").join(&suffix);
        let mut command = Command::new(&exe);
        command
            .arg("--serve")
            .arg("--pipe-suffix")
            .arg(&suffix)
            .arg("--dll")
            .arg(root.join("vendor/rime/dist/lib/rime.dll"))
            .arg("--shared")
            .arg(root.join("vendor/rime-data"))
            .arg("--user")
            .arg(&user)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .creation_flags(0x08000000);
        if delay > 0 {
            command.arg("--test-delay-ms").arg(delay.to_string());
        }
        let child = command.spawn().map_err(|e| e.to_string())?;
        let mut result = Self {
            child,
            exe,
            suffix,
            user,
        };
        match result.connect(Duration::from_secs(10), Duration::from_secs(2)) {
            Ok(ready) => {
                drop(ready);
                Ok(result)
            }
            Err(error) => {
                if result
                    .child
                    .try_wait()
                    .map_err(|e| e.to_string())?
                    .is_some()
                {
                    use std::io::Read;
                    let mut stderr = String::new();
                    if let Some(mut pipe) = result.child.stderr.take() {
                        let _ = pipe.read_to_string(&mut stderr);
                    }
                    return Err(format!("{error}; host stderr: {stderr}"));
                }
                Err(error)
            }
        }
    }
    fn connect(
        &self,
        connect_timeout: Duration,
        request_timeout: Duration,
    ) -> Result<RimeClient, String> {
        let mut options = ConnectOptions::new(&self.exe);
        options.pipe_suffix = self.suffix.clone();
        options.launch_if_missing = false;
        options.connect_timeout = connect_timeout;
        options.request_timeout = request_timeout;
        RimeClient::connect_with_options(options)
    }
    fn stop(&mut self) -> Result<(), String> {
        let mut client = self.connect(Duration::from_secs(2), Duration::from_secs(2))?;
        client.shutdown_host()?;
        drop(client);
        let deadline = Instant::now() + Duration::from_secs(3);
        while self.child.try_wait().map_err(|e| e.to_string())?.is_none() {
            if Instant::now() >= deadline {
                return Err("host did not shut down".into());
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        Ok(())
    }
}
impl Drop for Host {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
fn probe(
    root: &Path,
    host: &Host,
    pinyin: &str,
    expected: &str,
    abrupt: bool,
) -> Result<Child, String> {
    let mut command = Command::new(root.join("crates/rime-client/target/debug/clay-rime-probe.exe"));
    command
        .arg(&host.exe)
        .arg(&host.suffix)
        .arg(pinyin)
        .arg(expected)
        .arg("250");
    if abrupt {
        command.arg("abrupt");
    }
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(0x08000000)
        .spawn()
        .map_err(|e| e.to_string())
}
fn run() -> Result<(), String> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_owned();
    let mut host = Host::start(&root, "parallel", 0)?;
    let pipe = clay_rime_client::transport::Pipe::open(&clay_rime_client::transport::pipe_name(
        &host.suffix,
    )?)?;
    let security = pipe.security_sddl()?;
    let sid = clay_rime_client::transport::user_sid()?;
    assert!(security.contains(&sid));
    assert!(security.starts_with("D:P"));
    assert!(!security.contains(";;;WD)") && !security.contains(";;;AN)"));
    drop(pipe);
    println!("PASS actual pipe protected DACL contains current user, no Everyone/Anonymous ACE");
    let mut idle = host.connect(Duration::from_secs(2), Duration::from_millis(120))?;
    let session = idle.session_id();
    std::thread::sleep(Duration::from_millis(2300));
    assert!(idle.snapshot()?.preedit.is_empty());
    assert_eq!(idle.session_id(), session);
    drop(idle);
    #[cfg(debug_assertions)]
    {
        let partial = clay_rime_client::transport::Pipe::open(
            &clay_rime_client::transport::pipe_name(&host.suffix)?,
        )?;
        partial.test_write_raw(&[1], Instant::now() + Duration::from_millis(120))?;
        std::thread::sleep(Duration::from_millis(2300));
        let start = Instant::now();
        assert!(partial
            .read_frame(Instant::now() + Duration::from_millis(120))
            .is_err());
        assert!(start.elapsed() < Duration::from_millis(60));
        drop(partial);
    }
    println!("PASS idle session survives beyond partial-frame budget; stalled partial header is disconnected");
    let first = probe(&root, &host, "nihao", "你好", false)?;
    let second = probe(&root, &host, "zhongguo", "中国", false)?;
    let a = first.wait_with_output().map_err(|e| e.to_string())?;
    let b = second.wait_with_output().map_err(|e| e.to_string())?;
    if !a.status.success() || !b.status.success() {
        return Err(format!(
            "client failed: {} {}",
            String::from_utf8_lossy(&a.stderr),
            String::from_utf8_lossy(&b.stderr)
        ));
    }
    let a: serde_json::Value = serde_json::from_slice(&a.stdout).map_err(|e| e.to_string())?;
    let b: serde_json::Value = serde_json::from_slice(&b.stdout).map_err(|e| e.to_string())?;
    assert_ne!(a["pid"], b["pid"]);
    assert_ne!(a["session"], b["session"]);
    assert_eq!(a["epoch"], b["epoch"]);
    assert_eq!(a["commit"], "你好");
    assert_eq!(b["commit"], "中国");
    println!("PASS two processes, one host epoch, independent sessions, shared learning DB");
    let mut first = host.connect(Duration::from_secs(2), Duration::from_millis(120))?;
    for key in b"ni" {
        first.process_key(*key as i32, 0)?;
    }
    let mut second = host.connect(Duration::from_secs(2), Duration::from_millis(120))?;
    assert!(second.snapshot()?.preedit.is_empty());
    first.abort();
    drop(first);
    drop(second);
    let abrupt = probe(&root, &host, "shijie", "世界", true)?
        .wait_with_output()
        .map_err(|e| e.to_string())?;
    assert!(abrupt.status.success());
    let mut next = host.connect(Duration::from_secs(2), Duration::from_millis(120))?;
    assert!(next.snapshot()?.preedit.is_empty());
    drop(next);
    println!("PASS abrupt client exit / EOF cleanup; next session has no abandoned preedit");
    let mut wrong = ConnectOptions::new(root.join("crates/rime-client/target/debug/clay-rime-probe.exe"));
    wrong.pipe_suffix = host.suffix.clone();
    wrong.launch_if_missing = false;
    assert!(RimeClient::connect_with_options(wrong)
        .err()
        .ok_or("wrong image unexpectedly accepted")?
        .contains("different executable"));
    println!("PASS server executable identity check rejects a mismatched image");
    let occupied = Command::new(&host.exe)
        .arg("--serve")
        .arg("--pipe-suffix")
        .arg(format!("{}-occupied", host.suffix))
        .arg("--dll")
        .arg(root.join("vendor/rime/dist/lib/rime.dll"))
        .arg("--shared")
        .arg(root.join("vendor/rime-data"))
        .arg("--user")
        .arg(&host.user)
        .creation_flags(0x08000000)
        .output()
        .map_err(|e| e.to_string())?;
    assert!(!occupied.status.success());
    assert!(String::from_utf8_lossy(&occupied.stderr).contains("旧版输入法进程占用"));
    assert!(host.user.join("luna_pinyin.userdb/LOCK").exists());
    println!("PASS occupied user DB refuses migration without deleting/rebuilding the existing DB");
    host.stop()?;
    // librime keeps pending transactions and LevelDB buffers. Verify learning
    // after clean finalization, not by assuming immediate .log size growth.
    let tools = root
        .join("crates/rime-host/test-data")
        .join(format!("tools-{}", std::process::id()));
    std::fs::create_dir_all(&tools).map_err(|e| e.to_string())?;
    std::fs::copy(
        root.join("vendor/rime/dist/bin/rime_dict_manager.exe"),
        tools.join("rime_dict_manager.exe"),
    )
    .map_err(|e| e.to_string())?;
    std::fs::copy(
        root.join("vendor/rime/dist/lib/rime.dll"),
        tools.join("rime.dll"),
    )
    .map_err(|e| e.to_string())?;
    let export = Command::new(tools.join("rime_dict_manager.exe"))
        .args(["--export", "luna_pinyin", "learning-export.txt"])
        .current_dir(&host.user)
        .creation_flags(0x08000000)
        .output()
        .map_err(|e| e.to_string())?;
    if !export.status.success() {
        return Err(format!(
            "official user dictionary export failed: {}",
            String::from_utf8_lossy(&export.stderr)
        ));
    }
    let learned = std::fs::read_to_string(host.user.join("learning-export.txt"))
        .map_err(|e| e.to_string())?;
    assert!(
        learned.contains("你好") && learned.contains("中國"),
        "shared learning export lacks commits from both client processes: {learned}"
    );
    assert!(
        !learned.contains("世界"),
        "uncommitted abrupt-exit preedit must not become a learned word"
    );
    println!("PASS official user-dictionary export after clean shutdown contains both clients' learned words");
    let mut delayed = Host::start(&root, "deadline", 300)?;
    let mut client = delayed.connect(Duration::from_secs(2), Duration::from_millis(40))?;
    let start = Instant::now();
    let error = client.process_key('n' as i32, 0).unwrap_err();
    assert!(error.contains("deadline"), "{error}");
    assert!(start.elapsed() < Duration::from_millis(250));
    assert!(!client.is_connected());
    let start = Instant::now();
    assert!(client.process_key('i' as i32, 0).is_err());
    assert!(start.elapsed() < Duration::from_millis(30));
    drop(client);
    std::thread::sleep(Duration::from_millis(500));
    let mut fresh = delayed.connect(Duration::from_secs(2), Duration::from_millis(120))?;
    assert!(fresh.snapshot()?.preedit.is_empty());
    drop(fresh);
    println!(
        "PASS bounded deadline, invalidated session, no automatic key replay, clean reconnect"
    );
    delayed.stop()?;
    // Cold host process with installer-predeployed shared user data. Only the
    // namespace and LOCALAPPDATA are isolated; production timeouts stay unchanged.
    let fixture = root
        .join("crates/rime-host/test-data")
        .join(format!("default-{}", std::process::id()));
    let package = fixture.join("package");
    std::fs::create_dir_all(&package).map_err(|e| e.to_string())?;
    let release_host = root.join("crates/rime-host/target/release/clay-rime-host.exe");
    std::fs::copy(
        if release_host.exists() {
            &release_host
        } else {
            &host.exe
        },
        package.join("clay-rime-host.exe"),
    )
    .map_err(|e| e.to_string())?;
    std::fs::copy(
        root.join("vendor/rime/dist/lib/rime.dll"),
        package.join("rime.dll"),
    )
    .map_err(|e| e.to_string())?;
    copy_tree(&root.join("vendor/rime-data"), &package.join("data"))?;
    let local = fixture.join("local-app-data");
    let user = local.join("ClayIME/rime");
    let setup = root.join("crates/rime-engine/target/debug/clay-rime-setup.exe");
    let setup = Command::new(setup)
        .arg(package.join("rime.dll"))
        .arg(package.join("data"))
        .arg(&user)
        .creation_flags(0x08000000)
        .output()
        .map_err(|e| e.to_string())?;
    if !setup.status.success() {
        return Err(format!(
            "predeployment failed: {}",
            String::from_utf8_lossy(&setup.stderr)
        ));
    }
    let suffix = format!("test-default-{}", std::process::id());
    let output = Command::new(root.join("crates/rime-client/target/debug/clay-rime-probe.exe"))
        .arg("--default")
        .arg(package.join("clay-rime-host.exe"))
        .arg(&suffix)
        .env("LOCALAPPDATA", &local)
        .creation_flags(0x08000000)
        .output()
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        let _ = Command::new(package.join("clay-rime-host.exe"))
            .args(["--shutdown", "--pipe-suffix", &suffix])
            .env("LOCALAPPDATA", &local)
            .creation_flags(0x08000000)
            .output();
        return Err(format!(
            "production default cold-start test failed: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    println!(
        "PASS unchanged production defaults cold/warm: {}",
        String::from_utf8_lossy(&output.stdout).trim()
    );
    let defaults: serde_json::Value =
        serde_json::from_slice(&output.stdout).map_err(|e| e.to_string())?;
    let report = serde_json::json!({"passed":true,"two_separate_client_processes":true,"independent_sessions_one_host_epoch":true,
        "shared_learning_verified_by_official_export":true,"uncommitted_preedit_not_learned":true,"current_user_protected_dacl":true,
        "wrong_server_image_rejected":true,"legacy_db_occupancy_refused_without_rebuild":true,"idle_session_survives_frame_budget":true,
        "partial_frame_stall_disconnected":cfg!(debug_assertions),"ambiguous_deadline_invalidates_client_without_replay":true,
        "production_defaults":defaults,"production_user_data_touched":false});
    std::fs::write(
        root.join("crates/rime-host/ipc-smoke-results.json"),
        serde_json::to_vec_pretty(&report).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}
fn copy_tree(source: &Path, destination: &Path) -> Result<(), String> {
    std::fs::create_dir_all(destination).map_err(|e| e.to_string())?;
    for entry in std::fs::read_dir(source).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let target = destination.join(entry.file_name());
        if entry.file_type().map_err(|e| e.to_string())?.is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), target).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}
fn main() {
    if let Err(error) = run() {
        eprintln!("{error}");
        std::process::exit(1);
    }
}
