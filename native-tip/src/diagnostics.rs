//! Bounded diagnostic stream: never pass input text, key codes or candidates.
use std::{
    io::Write,
    sync::{mpsc, OnceLock},
};
use windows_sys::Win32::System::LibraryLoader::*;
static LOG: OnceLock<Option<mpsc::SyncSender<String>>> = OnceLock::new();
pub fn event(code: &str, detail: &str) {
    let sender = LOG.get_or_init(|| {
        let base = std::env::var_os("LOCALAPPDATA")
            .map(std::path::PathBuf::from)?
            .join("ClayIME");
        // The logger runs DLL code after its COM caller returns: pin the module.
        let mut module = std::ptr::null_mut();
        if unsafe {
            GetModuleHandleExW(
                GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_PIN,
                event as *const () as *const u16,
                &mut module,
            )
        } == 0
        {
            return None;
        }
        let (tx, rx) = mpsc::sync_channel::<String>(64);
        std::thread::Builder::new()
            .name("clay-diagnostics".into())
            .spawn(move || {
                if std::fs::create_dir_all(&base).is_err() {
                    return;
                }
                let path = base.join("diagnostics.log");
                while let Ok(line) = rx.recv() {
                    if std::fs::metadata(&path)
                        .map(|m| m.len() > 1024 * 1024)
                        .unwrap_or(false)
                    {
                        if std::fs::write(&path, b"Clay IME diagnostics rotated\n").is_err() {
                            continue;
                        }
                    }
                    if let Ok(mut file) = std::fs::OpenOptions::new()
                        .create(true)
                        .append(true)
                        .open(&path)
                    {
                        let _ = file.write_all(line.as_bytes());
                    }
                }
            })
            .ok()?;
        Some(tx)
    });
    if let Some(tx) = sender {
        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let clean: String = detail
            .chars()
            .filter(|c| *c != '\n' && *c != '\r')
            .take(350)
            .collect();
        let _ = tx.try_send(format!(
            "{timestamp} pid={} thread={:?} {code} {clean}\n",
            std::process::id(),
            std::thread::current().id()
        ));
    }
}
