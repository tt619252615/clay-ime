# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## What this is

Clay IME (陶陶输入法) is a Rust Windows x64 **TSF input method**: pinyin via librime, plain English pass-through, and on-demand local translation through Ollama (`kaelri/hy-mt2:1.8b-q4_K_M` at `127.0.0.1:11434` only). It is a draft prototype; changes land as squash-merged PRs. `docs/GUIDE.md` (Chinese) is the user-facing behavior spec: the key table, draft semantics, `settings.json` options and the desktop mascot. It also ships as the package's `README.md`. When you change behavior, update it. `README.md` is only the homepage; build, install and release steps are in `docs/DEVELOPMENT.md`.

Layout: Rust crates in `crates/`, PowerShell scripts in `scripts/`, docs in `docs/`. `dist/`, `outputs/` and `.tools/` stay at the repo root, and the scripts take the repo root as the parent of `$PSScriptRoot`.

`crates/legacy-panel` is the **archived floating-panel experiment** (`clay-legacy-panel`, behind the `legacy-panel` feature). Do not extend it; the product is `native-tip`. It still compiles `crates/translation-worker/src/ollama.rs` (see "Shared source files" below).

## Build and test

You need Windows x64, the Rust MSVC toolchain, and Visual C++ Build Tools / Windows SDK. Most crates use the `windows` crate, `std::os::windows` and Win32 APIs and only build for Windows. The unit tests of `desktop-mascot`, `rime-engine`, `translation-client` and `translation-worker` also run on Linux (`cargo test`); that does not make their binaries Linux-buildable. `vendor/rime/dist/lib/rime.dll` is not in git: download it at the exact version and hash listed in `vendor/SOURCES.md`. If a project-local toolchain exists in `.tools/`, the build scripts use it and leave the system PATH alone.

**There is no Cargo workspace.** Each crate has its own `Cargo.lock`, so always pass `--manifest-path` and `--locked`. Crates still share code through path dependencies (`native-tip` → `rime-client`, `translation-client`; `rime-host` → `rime-client`, `rime-engine`): a change to `rime-client` needs `native-tip` and `rime-host` tested too.

```powershell
cargo test  --manifest-path crates/native-tip/Cargo.toml --locked
cargo test  --manifest-path crates/native-tip/Cargo.toml --locked english_mode_tests   # filter by test/module name
cargo build --release --manifest-path crates/rime-host/Cargo.toml --locked
cargo run   --manifest-path crates/native-tip/Cargo.toml --example skin-preview -- --export <dir>   # PNG per UI state (or --gif <file>); renderer only, no TSF
```

To build the full package (it runs `cargo test` and a release build for each of the 9 shipped crates, then stages them):

```powershell
.\scripts\build.ps1 -Version 0.3.2                                  # -> dist\native\0.3.2 with SHA256SUMS.txt
.\scripts\build.ps1 -Version 0.3.2 -CompatibleBrokerVersion 0.2.2   # TIP-only package that reuses an existing broker
.\scripts\verify.ps1 -Version 0.3.2 -Probe                          # checksum manifest + basic COM probe (no registration)
```

- Package version directories are **immutable**: building an existing version throws, so every change needs a new `-Version`.
- `-CompatibleBrokerVersion` sets `CLAY_COMPATIBLE_BROKER_VERSION` at **compile time**. `crates/native-tip/src/rime_bridge.rs` reads it with `option_env!` and points the DLL at the sibling package's `clay-rime-host.exe`. It also writes `BROKER-VERSION.txt` into the package.
- `native-test-host` (a RichEdit TSF test app) is not part of `scripts/build.ps1`; build it on its own.

## Install, upgrade and hot update

These scripts write to HKCU/TSF registration, may request UAC, and change the input method of running apps. Run them only when the user asks.

| Script | When to use it |
| --- | --- |
| `scripts/install.ps1 -Version X [-RequestElevation] [-Status] [-Uninstall]` | First install, status, or uninstall. Refuses compatible (TIP-only) packages. |
| `scripts/upgrade.ps1 -ExpectedOldVersion A -NewVersion B [-Rollback <backup.json>]` | Full upgrade when the broker, its protocol or the dictionary changed. Close the apps that use Clay first (the old broker must have no sessions), reopen them afterwards. |
| `scripts/switch-compatible-tip.ps1 -ExpectedOldVersion A -NewVersion B` | Switches the TIP DLL pointer and keeps the running broker. Newly started apps get the new DLL. |
| `scripts/hot-update.ps1 -NewVersion B` | Running apps swap DLLs in place within about 1 s, once idle. Needs a `-CompatibleBrokerVersion` package. The first run registers `clay_tip_loader.dll` instead of `clay_tip.dll`, so apps already open need one restart; from then on `scripts/upgrade.ps1` and `scripts/switch-compatible-tip.ps1` refuse at registrar's pointer check (they expect `clay_tip.dll` to be registered). |
| `scripts/mascot.ps1 -Version X` / `-Remove` | Starts or stops the desktop mascot and its sign-in autostart (no admin needed). |

Rollback snapshots go to `outputs/install-backups/`. The compatible-TIP and hot-update paths only work when the broker protocol and dictionary have not changed.

## Architecture

```text
target app process
  clay_tip.dll registered directly after install/upgrade, or, once scripts/hot-update.ps1 has run:
  clay_tip_loader.dll  (tip-loader: the registered COM server)
    └─ loads clay_tip.dll named by HKCU\Software\ClayIME\HotTip (Dll, Generation)
         native-tip: TSF/COM, key events, composition, draft state, candidate window
           ├─ named pipe (rime-client) ──► clay-rime-host.exe (rime-host, one per user) ──► rime.dll (rime-engine)
           ├─ spawns clay-translate.exe per job (translation-client; JSON over stdin/stdout) ──► Ollama
           └─ PostMessage WM_CLAY_MASCOT (+ WM_CLAY_MASCOT_NUDGE) ──► clay-mascot.exe (desktop-mascot)
clay-registrar.exe (registrar): COM/TSF profile register/enable/unregister, DLL-pointer upgrade/rollback, --hot-switch
clay-rime-setup.exe (rime-engine bin): predeploys the dictionary;  clay-rime-control.exe (rime-client bin): --ensure-ready/--shutdown/--check-user-db
```

Invariants that span crates (KNOWN-ISSUES.md explains why they exist):

- **Only `rime-host` loads librime** and opens the user dictionary (`%LOCALAPPDATA%\ClayIME\rime`), because LevelDB's exclusive lock cannot be shared across apps. The TIP must never load `rime.dll` in-process. Each app connection gets its own Rime session in the single host, and all librime calls run on the host's main thread.
- **The rime-client trusts strictly.** It verifies the pipe server's canonical exe path and user SID, and checks the protocol `VERSION` (`crates/rime-client/src/lib.rs`; the pipe name `ClayRime-v1-<SID>-<suffix>` in `transport.rs` has its own hardcoded `v1`), request id, host epoch and session id. Deadlines (`ConnectOptions::new`): cold connect 1500 ms, opening the session 3000 ms, each later request 400 ms. They were raised from 120 ms on purpose, because a timeout kills the session; do not shorten them. (Some crate READMEs still say 120 ms.) After a timeout or I/O error the client is permanently dead: **never replay an ambiguous key.** Do not fix upgrade bugs by loosening identity checks, deleting `LOCK` files or disabling learning.
- **Keycodes and offsets differ by layer.** Rime gets X11 keysyms, not Windows VK codes (`crates/native-tip/src/keymap.rs` converts them). Rime offsets are UTF-8 bytes, while TSF ranges are UTF-16.
- **No model calls on the TSF thread.** Translation runs in a separate process and can be cancelled, length-limited and timed out. Default Chinese and English modes must never send text to Ollama. Only Ctrl+Enter / Ctrl+Shift+Enter (draft translation to English / Japanese) and Ctrl+Alt+T / Ctrl+Alt+Shift+T (selection translation, Chinese↔English / to Japanese) do. The one other call is a text-free model warm-up (`TranslationWorker::keep_warm`) when a draft starts within 15 minutes of the last translation, and on Ctrl+Alt+T.
- **Privacy.** `diagnostics.rs` and the mascot protocol must never carry input text, key codes or candidates (a nudge says only key / Backspace / pick / output). The clipboard is written only when the user presses Ctrl+C on a selection-translation card.
- **Mascot protocol across versions.** An older `clay-mascot.exe` keeps running after `scripts/upgrade.ps1` and `scripts/switch-compatible-tip.ps1`, and old TIP DLLs stay loaded after a hot update. Never change the `Report` encoding in `mascot_protocol.rs` (old mascots drop reports they cannot decode); send new information in a separate message, as `WM_CLAY_MASCOT_NUDGE` does.
- **Hot-swap contract.** `clay_tip.dll` exports `ClayTipBusy()`. The loader polls `Generation` every second and swaps the DLL only when the thread is not composing, translating or showing a card. Old DLLs are never unloaded.
- **Fixed identities.** `CLSID_CLAY` and `PROFILE_CLAY` in `crates/native-tip/src/lib.rs` are also hardcoded in `crates/tip-loader/src/lib.rs` (`CLSID_CLAY`), `crates/native-test-host/src/process_activation.rs`, `crates/registrar/src/main.rs` (as `CLSID_KEY` and the `PROFILE_SPEC` string) and `scripts/install.ps1` / `scripts/hot-update.ps1` (the `HKCU:\...\CLSID\{B8D7A560-...}\InprocServer32` path). Change all of them together, or not at all.

### Shared source files

Some files are compiled into several crates through `#[path]`. If you change one, test every crate that includes it:

- `crates/translation-worker/src/ollama.rs` → `crates/legacy-panel` (archived)
- `crates/native-tip/src/{gdi,skin,looks,character_art,character_colors,theme,mascot_protocol}.rs` → `desktop-mascot`
- `crates/pack-looks.rs` packs the transparent mascot sheets for both crates. Keep the persisted IDs in `looks.rs` stable.
- `crates/native-tip/src/candidate_ui.rs` (which pulls in `gdi.rs`, `skin.rs`, and `theme.rs`) and `mascot_protocol.rs` → the `native-tip` `skin-preview` example
- `crates/native-tip/src/{gdi,skin,mascot_protocol}.rs` and `crates/desktop-mascot/src/{pet,routine,props,gestures,finish}.rs` → the `native-tip` `theme-preview` example. See `assets/README.md` for the PNG and GIF commands.

### native-tip layout

`lib.rs` holds the COM factory, the TSF sinks, key handling (including the Shift-tap and Ctrl+Space 中/英 toggles) and the draft/composition state machine, plus most of the tests. Supporting modules: `input_mode.rs` (keeps the TSF input-mode compartments in sync), `rime_bridge.rs` (broker connection with reconnect backoff), `translation.rs` (worker jobs and model warm-up), `selection.rs` (Ctrl+Alt+T card), `candidate_ui.rs` + `skin.rs` + `gdi.rs` (layered non-activating candidate window and mascot animation), `display_attributes.rs`, `diagnostics.rs`. `settings.json` is read once per process (`candidate_ui::settings()`).

Runtime user data lives in `%LOCALAPPDATA%\ClayIME\`: `rime\`, `settings.json`, `diagnostics.log`.

## Repo conventions

- **Report evidence honestly.** Unit tests, the COM probe, skin previews and successful registration do **not** prove real in-app input or translation. Say what was and was not verified, as `docs/TESTING.md` and `.github/pull_request_template.md` do. The PR checklist: default Chinese/English mode never calls the model; no dropped characters; no replay of keys with unknown outcome; on upgrade, old-process vs broker identity compatibility was checked; no local data committed.
- Never commit user input, logs, Rime user dictionaries, install backups (`outputs/`), built binaries or `dist/`.
- Commits and docs are in Chinese, with conventional prefixes such as `feat(native-tip): …` and `chore(vendor): …`.
- Licensing: the official prebuilt `rime.dll` includes the GPL-3.0 octagram plugin, so never describe the package as purely MIT/BSD. Keep `vendor/rime-data/licenses/` and `vendor/SOURCES.md` in sync with any vendor change.
- Open blockers and their acceptance criteria are tracked in `docs/KNOWN-ISSUES.md`. The original TSF design is in `docs/TSF-PLAN.md`, and history and user-mandated requirement changes are in `docs/PLAN.md`.
