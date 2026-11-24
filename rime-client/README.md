# clay-rime-client

Windows named-pipe client for the one-user, out-of-process `clay-rime-host.exe`.
This crate has **no librime dependency** and never opens the user dictionary.
See `../rime-host/README.md` for architecture, security, migration, lifecycle,
timeouts, limits and real multiprocess tests.

```rust,no_run
use clay_rime_client::RimeClient;
use std::path::Path;

let mut client=RimeClient::connect(Path::new("C:/installed/ClayIME/clay-rime-host.exe"))?;
let state=client.process_key('n' as i32,0)?;
// state.handled, state.commit (owned String), state.preedit,
// state.candidates: Vec<Candidate {text,comment}>, state.highlighted,
// state.page_no, state.page_size, state.is_last_page.
client.clear_composition()?;
# Ok::<(),String>(())
```

Public session methods:

- `connect(host_exe: &Path) -> Result<RimeClient,String>`
- `connect_with_options(ConnectOptions) -> Result<RimeClient,String>`
- `process_key(keycode:i32, modifiers:i32) -> Result<Snapshot,String>`
- `commit_composition() -> Result<Snapshot,String>`
- `snapshot() -> Result<Snapshot,String>`
- `clear_composition() -> Result<(),String>`
- `abort()` closes transport immediately, without sending another request.
- `is_connected()`, `session_id()`, `host_epoch()` inspect local connection state.
- `shutdown_host()` requests controlled shutdown; rejected while other sessions
  exist. This is intended for the installer/control tools, not normal keystrokes.

Keycodes remain X11/Rime keysyms, **not Windows VK codes**. A key request returns
its Chinese commit and candidate/preedit state **atomically**. A native TIP may
commit Chinese normally or append it to an explicitly enabled translation draft;
the broker itself never invokes Ollama or writes application text.

`ConnectOptions::new(host_exe)` defaults to suffix `main`, 1500 ms cold-connect
deadline, 120 ms per-request deadline and on-demand no-window host launch. The
installer should predeploy and prestart the host to avoid cold TSF activation.
Options can adjust deadlines explicitly, but tests of production behavior must
not silently enlarge those defaults. After a timeout or protocol/I/O error this
client is permanently disconnected: create a **new** session only after explicitly
canceling the old application composition, and never replay the ambiguous key.

Drop attempts `Close` with a budget of at most 40 ms, then closes the pipe; server
EOF cleanup covers abrupt termination. Each response checks version, request ID,
host epoch and connection's session ID. The expected canonical server image and
its user SID are checked before sending any input.

The `clay-rime-probe` executable is an integration-test tool, not part of the
installed input method. `transport` exports shared Win32 plumbing for the host;
application code should use `RimeClient`, not raw `Pipe`/protocol structures.
