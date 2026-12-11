//! Deliberately misbehaving private-pipe children, only for transport regression.
use std::io::{Read, Write};
fn main() {
    let executable = std::env::current_exe().unwrap();
    let name = executable.file_stem().unwrap().to_string_lossy();
    if name.contains("blocked") {
        std::thread::sleep(std::time::Duration::from_secs(30));
        return;
    }
    if name.contains("oversized") {
        let bytes = vec![b'x'; 600000];
        let _ = std::io::stdout().write_all(&bytes);
        std::thread::sleep(std::time::Duration::from_secs(30));
        return;
    }
    let mut request = Vec::new();
    std::io::stdin()
        .take(65537)
        .read_to_end(&mut request)
        .unwrap();
    let value: serde_json::Value = serde_json::from_slice(&request).unwrap();
    let response =
        serde_json::json!({"version":1,"id":value["id"],"translation":"Hello","error":null});
    std::io::stdout()
        .write_all(&serde_json::to_vec(&response).unwrap())
        .unwrap();
}
