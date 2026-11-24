use clay_rime_engine::RimeEngine;
use std::path::PathBuf;

fn setup() -> Result<(), String> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.len() != 3 {
        return Err("Usage: clay-rime-setup <rime.dll> <shared-data-dir> <user-data-dir>".into());
    }
    let mut engine = RimeEngine::load(
        &PathBuf::from(&args[0]),
        &PathBuf::from(&args[1]),
        &PathBuf::from(&args[2]),
        "clay_pinyin",
    )?;
    for key in b"nihao" {
        engine.process_key(*key as i32, 0);
    }
    let state = engine.context()?;
    if state
        .candidates
        .first()
        .map(|candidate| candidate.text.as_str())
        != Some("你好")
    {
        return Err("Rime deployment validation failed: nihao must offer 你好 first".into());
    }
    engine.clear_composition();
    println!("Rime deployment ready: clay_pinyin, simplified Chinese, 5 candidates per page.");
    Ok(())
}
fn main() {
    if let Err(error) = setup() {
        eprintln!("{error}");
        std::process::exit(1);
    }
}
