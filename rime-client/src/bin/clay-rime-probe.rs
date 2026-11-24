//! Isolated integration-test client. Never used by the installed input method.
use clay_rime_client::{ConnectOptions, RimeClient};
use std::{path::PathBuf, time::Duration};
fn run() -> Result<(), String> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|argument| argument == "--default") {
        if args.len() != 3 {
            return Err("usage: clay-rime-probe --default <host.exe> <suffix>".into());
        }
        let mut options = ConnectOptions::new(&args[1]);
        options.pipe_suffix = args[2].clone();
        let start = std::time::Instant::now();
        let mut client = RimeClient::connect_with_options(options.clone())?;
        let cold_ms = start.elapsed().as_millis();
        let mut max_key_ms = 0;
        for key in b"nihao" {
            let start = std::time::Instant::now();
            client.process_key(*key as i32, 0)?;
            max_key_ms = max_key_ms.max(start.elapsed().as_millis());
        }
        assert_eq!(client.process_key(32, 0)?.commit, "你好");
        let start = std::time::Instant::now();
        let mut warm = RimeClient::connect_with_options(options)?;
        let warm_ms = start.elapsed().as_millis();
        assert!(warm.snapshot()?.preedit.is_empty());
        drop(warm);
        println!(
            "{}",
            serde_json::json!({"cold_connect_ms":cold_ms,"warm_connect_ms":warm_ms,"max_key_ms":max_key_ms,"default_connect_deadline_ms":1500,"default_request_deadline_ms":120})
        );
        client.shutdown_host()?;
        return Ok(());
    }
    if args.len() < 4 {
        return Err("usage: clay-rime-probe <host.exe> <suffix> <pinyin> <expected-commit> [hold-ms] [abrupt]".into());
    }
    let mut options = ConnectOptions::new(PathBuf::from(&args[0]));
    options.pipe_suffix = args[1].clone();
    options.launch_if_missing = false;
    options.connect_timeout = Duration::from_secs(3);
    let mut client = RimeClient::connect_with_options(options)?;
    for key in args[2].bytes() {
        client.process_key(key as i32, 0)?;
    }
    let state = client.snapshot()?;
    if state.candidates.first().map(|c| c.text.as_str()) != Some(args[3].as_str()) {
        return Err(format!("unexpected candidates: {:?}", state.candidates));
    }
    if let Some(value) = args.get(4) {
        std::thread::sleep(Duration::from_millis(
            value.parse().map_err(|_| "invalid hold time")?,
        ));
    }
    if args.get(5).is_some_and(|value| value == "abrupt") {
        println!(
            "{}",
            serde_json::json!({"pid":std::process::id(),"session":client.session_id(),"epoch":client.host_epoch(),"abrupt":true})
        );
        std::process::exit(0);
    }
    let committed = client.process_key(32, 0)?;
    if committed.commit != args[3] {
        return Err(format!("unexpected commit: {}", committed.commit));
    }
    println!(
        "{}",
        serde_json::json!({"pid":std::process::id(),"session":client.session_id(),"epoch":client.host_epoch(),"commit":committed.commit})
    );
    Ok(())
}
fn main() {
    if let Err(error) = run() {
        eprintln!("{error}");
        std::process::exit(1);
    }
}
