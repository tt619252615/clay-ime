use std::path::PathBuf;

fn main() -> Result<(), String> {
    let worker = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .ok_or("Usage: cargo run --example smoke -- <absolute-clay-translate.exe>")?;
    let text = clay_translation_client::translate(worker, 123, "你好，明天见。".into())?;
    println!("translation={text}");
    if text.trim().is_empty() || !text.chars().any(|c| c.is_ascii_alphabetic()) {
        return Err("Expected nonempty English output".into());
    }
    Ok(())
}
