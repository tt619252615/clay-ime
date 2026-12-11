use clay_rime_engine::RimeEngine;
use std::path::PathBuf;
fn main() -> Result<(), String> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_owned();
    let mut engine = RimeEngine::load(
        &root.join("vendor/rime/dist/lib/rime.dll"),
        &root.join("vendor/rime-data"),
        &root.join("crates/rime-engine/test-user-data"),
        "clay_pinyin",
    )?;
    for key in "nihao".bytes() {
        assert!(engine.process_key(key as i32, 0));
    }
    let context = engine.context()?;
    println!(
        "preedit={}; candidates={:?}",
        context.preedit, context.candidates
    );
    assert!(context
        .candidates
        .iter()
        .any(|candidate| candidate.text == "你好"));
    assert!(engine.process_key(' ' as i32, 0));
    let commit = engine.take_commit().ok_or("Expected Chinese commit")?;
    println!("commit={commit}");
    assert_eq!(commit, "你好");
    // Independent sessions coexist in one process, including on two threads.
    let mut second = RimeEngine::load(
        &root.join("vendor/rime/dist/lib/rime.dll"),
        &root.join("vendor/rime-data"),
        &root.join("crates/rime-engine/test-user-data"),
        "clay_pinyin",
    )?;
    for key in b"zhongguo" {
        second.process_key(*key as i32, 0);
    }
    assert!(second
        .context()?
        .candidates
        .iter()
        .any(|candidate| candidate.text == "中国"));
    assert!(engine.context()?.preedit.is_empty());
    drop(second);
    let other_root = root.clone();
    std::thread::spawn(move || -> Result<(), String> {
        let mut third = RimeEngine::load(
            &other_root.join("vendor/rime/dist/lib/rime.dll"),
            &other_root.join("vendor/rime-data"),
            &other_root.join("crates/rime-engine/test-user-data"),
            "clay_pinyin",
        )?;
        for key in b"shijie" {
            third.process_key(*key as i32, 0);
        }
        assert!(third
            .context()?
            .candidates
            .iter()
            .any(|candidate| candidate.text == "世界"));
        Ok(())
    })
    .join()
    .map_err(|_| "Cross-thread session panicked")??;
    // Last session finalizes; reinitialization in the same process must work.
    drop(engine);
    let mut engine = RimeEngine::load(
        &root.join("vendor/rime/dist/lib/rime.dll"),
        &root.join("vendor/rime-data"),
        &root.join("crates/rime-engine/test-user-data"),
        "clay_pinyin",
    )?;
    for key in b"nihao" {
        engine.process_key(*key as i32, 0);
    }
    assert_eq!(engine.context()?.candidates[0].text, "你好");
    println!("Independent sessions, cross-thread serialization and finalize/reload passed.");
    Ok(())
}
