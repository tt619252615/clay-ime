# Dedicated native TSF test host

This is **not the input method and not a replacement input panel**. It is a fresh, isolated test application containing only its own `RICHEDIT50W` text control. It never reads another application's text, injects keys, simulates `WM_CHAR`, or changes input-method registration. Default startup does not select a named profile.

```powershell
clay-native-test-host.exe --output C:\Users\t1573\Documents\workspace\clay-test-result.json
clay-native-test-host.exe --output C:\Users\t1573\Documents\workspace\clay-test-result.json --activate-clay
```

The window is titled **陶陶输入法 · TEST HOST**. The initial text is `Before:  | After`, with the caret at UTF-16 offset 8, between the preserved sentinels. Manually select 陶陶 and type using ordinary UI interaction. Press **Ctrl+S** or close the window to save only this test control's text, selection and TSF diagnostics to the explicit workspace JSON path. Saving overwrites that explicitly selected test-result file; it never saves arbitrary user documents. Without `--output`, no result file is written.

## Real TSF text-store setup

- Initializes OLE on the UI thread.
- Creates and activates the same UI thread's `ITfThreadMgr`, queries `ITfMessagePump` and `ITfKeystrokeMgr`, and deactivates the manager before OLE teardown.
- Receives messages through **`ITfMessagePump::GetMessageW`**. Before normal translation/dispatch, offers `WM_KEYDOWN`/`WM_SYSKEYDOWN` to `TestKeyDown` then `KeyDown`, and `WM_KEYUP`/`WM_SYSKEYUP` to `TestKeyUp` then `KeyUp`. Including system-key messages routes Ctrl+Alt+E correctly. A consumed key is never forwarded to `TranslateMessage` or the control; this avoids mistaking ordinary `WM_CHAR` handling for successful TIP input. The loop follows Microsoft's TSF application sample, extended to system-key messages. Ctrl+S is handled by the application only after the selected TIP declines the key.
- Loads only the system `msftedit.dll` with `LOAD_LIBRARY_SEARCH_SYSTEM32` and creates `RICHEDIT50W`.
- Sends `EM_SETEDITSTYLE(SES_USECTF, SES_USECTF | SES_NOIME | SES_CTFNOLOCK)` to enable TSF while clearing IME-disable/TSF-lock-disable flags.
- Reads `EM_GETEDITSTYLE` and refuses startup unless `SES_USECTF` is set and the disabling flags are clear.
- When saving, queries the thread's TSF focused document/context and records its status, including whether the context is transitory. That runtime field is stronger evidence than style flags alone, but still not a proof of successful translation.
- Saves counters for actual TSF test/dispatch/eaten/error calls, active profile GUIDs, and live composition ranges/text obtained inside a synchronous **read-only** TSF edit session. A read-session refusal is reported explicitly instead of inventing empty composition data.

## Optional explicit process-only Clay activation

`--activate-clay` verifies that the fixed Clay CLSID/profile is already registered with Windows, then requests `ActivateProfile` using **only** `TF_IPPMF_FORPROCESS | TF_IPPMF_DONTCARECURRENTINPUTLANGUAGE`. It does not manually construct the TIP, fake registration, request `FORSESSION`/`FORSYSTEMALL`, change defaults, or enable/disable a profile. The request affects this dedicated test process, not other applications. Activation HRESULT, prior profile, requested scope and observed active profile are recorded; `S_FALSE` is not labelled success. Language mismatch can defer activation, so an `S_OK` request still requires active-profile/TIP-event verification. The process-only selection ends when the test process exits.

Activation is now scheduled through a private application message **after** the window is shown and RichEdit receives focus, rather than before the edit context exists. The **仅本窗口启用陶陶** button also explicitly focuses the edit control, then requests the same process-only activation. It never reactivates on every key: focus/layout changes remain visible rather than being masked. The JSON records the CLSID/profile GUID immediately before the last key test, plus the last 64 `WM_INPUTLANGCHANGE` notifications (layout metadata and profile identities only, no raw keys) to diagnose external layout changes.

The initial sentinel text is setup data, not a simulated typing test. A valid end-to-end result needs actual manual/CUA input through the selected TIP and a saved result showing English between intact sentinels. Use the input method's diagnostics to correlate actual activation, Rime and translation events. Do not regard this host's ordinary character rendering alone as proof of TSF execution.

Official references: [Rich Edit 4.1 TSF support](https://learn.microsoft.com/en-us/windows/win32/controls/about-rich-edit-controls), [EM_SETEDITSTYLE](https://learn.microsoft.com/en-us/windows/win32/controls/em-seteditstyle), [EM_GETEDITSTYLE](https://learn.microsoft.com/en-us/windows/win32/controls/em-geteditstyle). Numeric constants are checked against local Windows SDK `10.0.19041.0\um\Richedit.h`.

Message-loop references: [Microsoft TSF application sample](https://github.com/microsoft/Windows-classic-samples/blob/main/Samples/Win7Samples/winui/tsf/tsfapp/tsfapp.cpp), [ITfMessagePump::GetMessageW](https://learn.microsoft.com/en-us/windows/win32/api/msctf/nf-msctf-itfmessagepump-getmessagew), [ActivateProfile flags](https://learn.microsoft.com/en-us/windows/win32/api/msctf/nf-msctf-itfinputprocessorprofilemgr-activateprofile).
