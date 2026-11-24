//! Uses only project-owned fixture executables. No UI input, Ollama or network.
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};
fn main() -> Result<(), String> {
    let root = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .ok_or("fixture directory required")?;
    assert_eq!(
        clay_translation_client::translate(root.join("valid-worker.exe"), 1, "你好".into())?,
        "Hello"
    );
    let job =
        clay_translation_client::start(root.join("blocked-worker.exe"), 2, "中".repeat(12000));
    std::thread::sleep(Duration::from_millis(150));
    let started = Instant::now();
    job.cancel();
    loop {
        if let Ok(result) = job.try_recv() {
            assert_eq!(result.id, 2);
            assert!(result.result.unwrap_err().contains("取消"));
            break;
        }
        if started.elapsed() > Duration::from_secs(4) {
            return Err("blocked stdin cancellation did not finish".into());
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    println!("Blocked-stdin child cancelled in {:?}", started.elapsed());
    let started = Instant::now();
    let result =
        clay_translation_client::translate(root.join("oversized-worker.exe"), 3, "你好".into());
    assert!(result.unwrap_err().contains("过大"));
    if started.elapsed() > Duration::from_secs(4) {
        return Err("oversized response was not stopped promptly".into());
    }
    println!("Oversized child stopped in {:?}", started.elapsed());
    Ok(())
}
