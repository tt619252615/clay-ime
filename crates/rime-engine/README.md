# clay-rime-engine

Small Rust C-ABI adapter for the **real librime Chinese pinyin engine**. This is
not a keyboard hook, clipboard injector, translation panel, or TSF implementation.
The native Clay TIP owns TSF composition, candidate presentation and final English
commit; this crate supplies pinyin state and Chinese candidate selection.

## API

```rust,no_run
use clay_rime_engine::RimeEngine;
use std::path::Path;

let mut engine = RimeEngine::load(
    Path::new("rime.dll"), Path::new("data"), Path::new("user-data"), "clay_pinyin"
)?;
for key in b"nihao" { engine.process_key(*key as i32, 0); }
let state = engine.context()?; // preedit "ni hao", candidates include "你好"
engine.process_key(' ' as i32, 0);
let chinese = engine.take_commit(); // Some("你好")
# Ok::<(), String>(())
```

- `load(dll, shared, user, schema)` dynamically loads a **trusted** DLL by absolute
  canonical path. Windows DLL search is limited to its directory and default
  system/application directories; no arbitrary current-directory lookup.
- Every instance owns an independent Rime session. Instances on different TSF
  threads share a process-wide runtime; **all** C API calls, initialize,
  maintenance, finalization and DLL unload use one mutex. An individual engine is
  intentionally `!Send + !Sync` to keep the TSF session thread-affine.
- The last session's `Drop` destroys it, finalizes Rime and unloads the library
  while still holding the same mutex. Reload in the same process is supported.
- Concurrent sessions must use identical DLL/shared/user paths. Schema selection
  is per session. The shared path supplies dictionaries, schema YAML, essay
  vocabulary and OpenCC data; the writable user path stores compiled dictionaries
  and user learning data. **User input may be persisted by Rime learning**; this
  is separate from the non-persisting Ollama translation adapter.
- `process_key(i32, i32)` accepts **X11/Rime keycodes**, not Windows virtual keys.
  ASCII maps directly. Return=`0xff0d`, BackSpace=`0xff08`, Escape=`0xff1b`,
  Left/Up/Right/Down=`0xff51..0xff54`, Page_Up=`0xff55`, Page_Down=`0xff56`.
  Rime modifiers: Shift=`1`, Control=`4`, Alt=`8`, Release=`1 << 30`.
- `context()` copies all C-owned strings/candidates and immediately frees the
  original Rime context. `cursor_pos`/selection offsets are UTF-8 **byte** offsets;
  a TSF caller must convert them before using UTF-16 text ranges.
- `take_commit()` copies and frees an unread Chinese commit. The native TIP should
  append it to its **Chinese sentence buffer**, not submit it to the application
  if the user is still composing a sentence for English translation.
- `commit_composition()` confirms current Rime input. `clear_composition()` clears
  only unconfirmed Rime composition; sentence-buffer state belongs to the TIP.

## ABI and data

`repr(C)` declarations match the official versioned `rime_api.h` from 1.17.0;
the adapter reads the exact prefix through `select_schema` after validating
`data_size` and required function pointers. The upstream header is preserved at
`../../vendor/rime/rime_api.h`. Unit tests verify Windows x64 sizes and offsets.
This is a narrow binding, not generated bindings for the entire Rime API.

Default schema: **`clay_pinyin`**, simplified Chinese, 5 candidates per page.
It is a minimal **derived** Luna schema; the upstream schema is preserved
unchanged next to it. See `../../vendor/SOURCES.md` for exact downloads, hashes,
licenses, source revisions and deployment files.

## Build / verify

With Rust's `x86_64-pc-windows-msvc` toolchain and the project-local Cargo setup:

```powershell
cargo test --manifest-path crates/rime-engine/Cargo.toml --locked
cargo run --manifest-path crates/rime-engine/Cargo.toml --example smoke --locked
cargo build --manifest-path crates/rime-engine/Cargo.toml --bin clay-rime-setup --release --locked
```

The real-engine smoke checks `nihao` -> `你好`, `zhongguo` -> `中国`,
`shijie` -> `世界`, independent concurrent sessions, cross-thread serialization,
and finalize/reload. It writes only `crates/rime-engine/test-user-data/`.

Installer predeployment (run **before** activating the TIP):

```powershell
clay-rime-setup.exe <absolute-rime.dll> <absolute-shared-data-dir> <absolute-user-dir>
```

The tool creates/deploys the user directory, verifies `nihao` offers `你好` first,
clears the test composition, and exits nonzero on failure. It does not register
the TIP or change system settings. Do not run it against another input method's
user directory. First-run deployment compiles a roughly 13 MB pinyin table and
may take seconds; subsequent process activation reuses it.

Each target application hosts the native TIP in its own process. Although
in-process API concurrency is serialized here, cross-process user dictionary
learning/locking behavior remains owned by librime; Chinese static dictionary
input and learning should be tested across multiple target applications before
considering the product production-ready.
