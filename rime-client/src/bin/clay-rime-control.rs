//! Explicit installer/control command. Never synthesizes input or opens a UI.
use clay_rime_client::{ConnectOptions, RimeClient};
use std::path::PathBuf;
fn run() -> Result<(), String> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let [operation, path] = args.as_slice() else {
        return Err("Usage: clay-rime-control --ensure-ready|--shutdown|--check-user-db <absolute-host.exe>".into());
    };
    let path = PathBuf::from(path);
    if !path.is_absolute() {
        return Err("Host path must be absolute".into());
    }
    match operation.to_str() {
        Some("--check-user-db") => {
            let user = std::env::var_os("LOCALAPPDATA")
                .map(PathBuf::from)
                .ok_or("LOCALAPPDATA not set")?
                .join("ClayIME/rime");
            clay_rime_client::transport::ensure_user_db_available(&user)?;
            println!("Unified user dictionary is not exclusively held by a legacy process.");
        }
        Some("--ensure-ready") => {
            let client = RimeClient::connect(&path)?;
            println!(
                "Rime broker ready; session={}, no key or translation request sent.",
                client.session_id()
            );
        }
        Some("--shutdown") => {
            let pipe = clay_rime_client::transport::pipe_name("main")?;
            match clay_rime_client::transport::Pipe::open(&pipe) {
                Err(error) if clay_rime_client::transport::is_not_running(&error) => {
                    println!("Rime broker is already stopped.");
                    return Ok(());
                }
                Ok(check) => {
                    check.verify_server_image(&path.canonicalize().map_err(|e| e.to_string())?)?;
                    drop(check);
                }
                Err(error) => return Err(error),
            }
            let mut options = ConnectOptions::new(path);
            options.launch_if_missing = false;
            let mut client = RimeClient::connect_with_options(options)?;
            client.shutdown_host()?;
            println!("Rime broker stopped after confirming no other active sessions.");
        }
        _ => return Err("Unknown Rime control command".into()),
    }
    Ok(())
}
fn main() {
    if let Err(error) = run() {
        eprintln!("Rime control: {error}");
        std::process::exit(1);
    }
}
