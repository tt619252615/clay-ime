# Single-user out-of-process Rime host

`clay-rime-host.exe` is the **only process allowed to load librime and open the
unified user dictionary**. A native TIP must use `clay-rime-client`; it must not
also load `rime.dll` in the application's process. This is a correction to the
earlier in-process multi-session prototype, which serialized threads inside one
application but could not share LevelDB's exclusive user-dictionary lock across
applications.

## Process and data model

- One singleton host per user/production namespace. Its main thread owns an
  anchor `RimeEngine` plus one separate `RimeEngine` session per client connection.
  All actual librime calls happen on this **one thread**.
- Pipe I/O threads carry owned protocol messages only and submit them to a
  bounded 256-entry queue. There are at most **128 total client connections**,
  including clients that have not sent `Open` and idle clients; 129 pipe instances
  leave one listener slot. The 128 ceiling is a deliberate bounded prototype
  limit, not a claim that an arbitrary number of GUI threads is supported.
- All sessions use the **same** user directory and normal learning is enabled.
  Dropping one client does not finalize the runtime or close another session.
  EOF, explicit Close, malformed frames, protocol mismatches and partial-frame
  stalls destroy only that connection's session. The anchor keeps the shared
  dictionary open until controlled host shutdown/process exit.
- No per-process dictionary copies and no permanent disabling of user learning
  are used to avoid the LevelDB conflict.

## Deployment and startup

Place these together:

```text
clay-rime-host.exe
rime.dll
data/                 # complete vendor/rime-data, including opencc and notices
clay_tip.dll
clay-translate.exe
```

Default user directory: `%LOCALAPPDATA%/ClayIME/rime`. Schema: `clay_pinyin`.
The installer should predeploy using `clay-rime-setup` and may prestart the host
before activating the TIP. Client-side cold startup waits up to **1500 ms** for
the host's pipe; each Open/key/clear/snapshot transaction has a separate **120 ms**
deadline. Initialization and dictionary deployment must never occur on a target
application's TSF thread.

The host does not create its public pipe until Rime initialization is complete.
The client can start the same-directory executable with `CREATE_NO_WINDOW`,
then verify the actual pipe server's user SID and canonical executable path.
An early startup failure (including an occupied legacy dictionary) is returned
from captured, bounded startup stderr rather than silently ignored.

```powershell
clay-rime-host.exe --serve
clay-rime-host.exe --shutdown
```

Shutdown is accepted only when the requesting control connection is the only
active session; otherwise it returns an explicit error instead of dropping other
applications' composition. The shutdown reply is delivered before process exit.

### Migration from the old in-process TIP

Before initializing Rime, the host performs a non-mutating exclusive-open check
of an existing `luna_pinyin.userdb/LOCK`. If an old application's librime still
holds it, startup fails with an explicit instruction to close old input-method
applications. It does **not** delete LOCK, repair/rebuild the user database, kill
unrelated applications, silently use another dictionary, or disable learning.

This preflight is a migration guard, not an OS-wide transaction against an old
uncoordinated binary opening the dictionary immediately afterward. Stop/deactivate
old in-process TIP instances before migrating; librime/LevelDB still owns the
actual lock. Do not run `clay-rime-setup` against a dictionary while the host is
using it.

### Upgrades and compatibility

The production pipe namespace is stable, but clients intentionally reject a host
whose canonical executable path differs from their expected installed version.
An old version's still-running host must be explicitly closed (after its client
applications disconnect) before activating a new installation path. We do not
weaken server-path verification to hide upgrade incompatibility.

CLI overrides `--dll`, `--shared`, `--user`, `--pipe-suffix` support isolated
workspace tests. Production uses namespace `main`; tests must use a unique suffix
**and a separate user directory**. Two namespaces must not intentionally open the
same user dictionary. `--test-delay-ms` is accepted **only in debug builds**.

## Security and protocol

- Local Windows named pipe only, `PIPE_REJECT_REMOTE_CLIENTS`.
- Explicit protected DACL grants access only to the current user's SID; no
  Everyone/Anonymous ACE. Medium mandatory-integrity label permits a normal
  desktop client when installation was elevated; a low-integrity/AppContainer
  target is not automatically allowed and requires separate compatibility work.
- First pipe instance protection plus a user-scoped named mutex prevents normal
  duplicate hosts. The client checks the server process's SID and executable
  path. This does not treat arbitrary malicious code already running as the same
  Windows user as a separate security principal.
- Client handles use identification-only security QoS and are not inherited.
- Little-endian u32 length prefix, **1..65536 bytes**, JSON protocol version 1.
  Request sequence must strictly increase on each connection. A random host epoch
  and server-assigned per-connection session ID must match on every later request.
  Session IDs cannot be used to act on another connection's session.
- `Key` is one atomic operation: process key, take commit, copy context/candidates,
  free C-owned output, return a single `Snapshot`. No key replay is attempted.
- An idle connection can wait indefinitely for the first header byte. Once a
  frame starts, the remaining header and payload have a combined **2-second**
  budget. Writes have a 1-second server budget. This prevents partial-frame
  stalls without silently disconnecting legitimate users after ten idle minutes.
- Client operations use overlapped I/O and a total request deadline. On timeout,
  `CancelIoEx` is followed by draining the canceled completion before buffers and
  OVERLAPPED storage are freed. Kernel cancellation-drain latency is additional
  to the application deadline; no unsafe abandoned stack buffers are used.
- A failed/ambiguous request permanently invalidates that `RimeClient`. The TIP
  must cancel its own composition and explicitly create a fresh session before
  accepting fresh keys. It must **not** replay the unknown previous key.
- Rime preedit is bounded to 2048 characters; keycodes/modifiers are checked before
  entering the C ABI. The broker does not add raw protocol/pinyin text to its
  diagnostic logs. Upstream librime retains its own error diagnostics; Rime's
  intentional user-learning database does persist learned words.

## Build and integration tests

Use the project-local Rust environment, then:

```powershell
cargo test --manifest-path crates/rime-client/Cargo.toml --locked
cargo build --manifest-path crates/rime-client/Cargo.toml --bin clay-rime-probe --locked
cargo build --manifest-path crates/rime-host/Cargo.toml --locked
cargo run --manifest-path crates/rime-host/Cargo.toml --example ipc_smoke --locked
cargo build --manifest-path crates/rime-host/Cargo.toml --release --locked
```

`ipc_smoke` also needs the already-built `crates/rime-engine/target/debug/clay-rime-setup.exe`.
Run real Windows IPC tests with a normal desktop user token: the Codex filesystem
sandbox token cannot create the required secured global mutex. Every smoke test
uses fresh directories under `crates/rime-host/test-data/` and unique pipe names. The
default-start test overrides only the child processes' `LOCALAPPDATA`, never the
user's real environment or actual dictionary.

The smoke tests cover two **separate client processes**, independent sessions,
common host epoch, Chinese commits, shared user-dictionary learning, abrupt process
exit/EOF cleanup, actual DACL inspection, wrong-server-image rejection, legacy
dictionary occupancy refusal, idle-vs-partial-frame timeouts, deadline poisoning,
no automatic replay and fresh reconnect. They also measure unchanged production
connect/request deadlines on a cold host with installer-predeployed data and on
a warm host. These broker tests do not replace end-to-end native TSF host tests.
