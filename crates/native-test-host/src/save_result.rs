use std::{io::Write, os::windows::ffi::OsStrExt, path::Path};
use windows_sys::Win32::Storage::FileSystem::{
    MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
};

/// Asia/Shanghai UTC+08:00 for contemporary acceptance-test timestamps.
pub fn shanghai_timestamp(unix_ms: u64) -> String {
    let local_seconds = unix_ms / 1000 + 8 * 3600;
    let days = (local_seconds / 86400) as i64;
    let clock = local_seconds % 86400;
    // Proleptic Gregorian civil date, using 400-year eras.
    let z = days + 719468;
    let era = z / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let mut year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    year += if month <= 2 { 1 } else { 0 };
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}+08:00",
        clock / 3600,
        (clock % 3600) / 60,
        clock % 60,
        unix_ms % 1000
    )
}

/// Same-directory rename commit. No reader can observe a partly written JSON;
/// external handles that deny replacement cause failure, leaving the old file.
pub fn atomic_write(path: &Path, bytes: &[u8], sequence: u64) -> crate::Result<()> {
    let mut name = path.file_name().ok_or("No result filename")?.to_os_string();
    name.push(format!(".{}.{}.tmp", std::process::id(), sequence));
    let temp = path.with_file_name(name);
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)
        .map_err(|e| format!("Create result temporary file: {e}"))?;
    let written = (|| -> std::io::Result<()> {
        file.write_all(bytes)?;
        file.write_all(b"\n")?;
        file.sync_all()
    })();
    drop(file);
    if let Err(e) = written {
        let _ = std::fs::remove_file(&temp);
        return Err(e.into());
    }
    let source: Vec<u16> = temp.as_os_str().encode_wide().chain(Some(0)).collect();
    let destination: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let ok = unsafe {
        MoveFileExW(
            source.as_ptr(),
            destination.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if ok == 0 {
        let e = std::io::Error::last_os_error();
        let _ = std::fs::remove_file(&temp);
        return Err(format!("Commit result JSON replacement: {e}").into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn timestamps_use_explicit_shanghai_offset() {
        assert_eq!(shanghai_timestamp(0), "1970-01-01T08:00:00.000+08:00");
        assert_eq!(
            shanghai_timestamp(1704067200123),
            "2024-01-01T08:00:00.123+08:00"
        );
    }
    #[test]
    fn replaces_complete_json_and_removes_temp() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("target-save-ui-test");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!("atomic-{}.json", std::process::id()));
        atomic_write(&path, br#"{"sequence":1}"#, 1).unwrap();
        atomic_write(&path, br#"{"sequence":2,"text":"complete"}"#, 2).unwrap();
        let v: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(v["sequence"], 2);
        assert_eq!(v["text"], "complete");
        std::fs::remove_file(path).unwrap();
    }
}
