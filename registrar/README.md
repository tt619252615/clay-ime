# Clay TSF registrar

Standalone Rust command-line utility. It does not run automatically or request administrator privileges.

Scope distinction: COM class registration is explicitly HKCU. Windows TSF `RegisterProfile` / category APIs are not promised to be per-user by their official contract and may require administrator permission or write system TSF registration. Do **not** describe this utility as entirely current-user-only. It does not automatically elevate. `--enable` changes only the current user's Clay enabled-list entry; session activation below is temporary and does not change defaults.

For an installer that requests UAC, first obtain `clay-registrar.exe --user-sid` under the original user token. Pass that exact hex value to `--register <dll> --expected-user-sid <hex>` or `--unregister --expected-user-sid <hex>` in the elevated process. The registrar compares the real process-token SID **before COM initialization or registration actions**, refusing a different account rather than writing another administrator's HKCU. `--user-sid` prints only the binary SID hex value. Unguarded forms remain available for explicit developer use; installers should use guarded forms.

Integration diagnostic (2026-11-24): the empty-icon-path build returned `E_FAIL (0x80004005)` specifically at `ITfInputProcessorProfileMgr::RegisterProfile`, before category or enable calls. Rollback removed the Clay-only new entries. This is not proof of a permission failure. The next controlled build changes only `pchIconFile` to the canonical DLL's full UTF-16 path; it still needs a same-token runtime retest.

```powershell
clay-registrar.exe --status
clay-registrar.exe --probe C:\absolute\path\clay_tip.dll
clay-registrar.exe --register C:\absolute\path\clay_tip.dll
clay-registrar.exe --enable
clay-registrar.exe --unregister
```

`--probe` loads the supplied DLL (therefore executing its code), creates its COM class factory, creates `ITfTextInputProcessorEx`, queries `ITfTextInputProcessor` and `ITfKeyEventSink`, then releases interfaces before unloading the DLL. This is **basic COM only**, not registration, system TIP activation, composition or translation. Only probe a locally built trusted DLL. Dependency lookup includes the DLL directory and standard safe Windows locations, not the current working directory.

`--probe-activate <dll>` is a separate developer diagnostic that manually passes an application client ID to TIP `ActivateEx`. This is **not system activation**, and Windows can reject the application ID at `AdviseKeyEventSink` with `E_INVALIDARG`. That result does not prove that normal system activation would fail and must not be used as an installation gate. Actual TIP activation needs TSF to activate the registered profile.

`--register` verifies an x64 PE DLL header without loading it, refuses existing Clay COM/profile registration, writes only the Clay CLSID under `HKCU\Software\Classes`, then invokes `ITfInputProcessorProfileMgr::RegisterProfile` and the keyboard-category API. It enables the profile for the current user but never activates it or makes it default. TSF APIs decide their own registry behavior; if they require privileges on this Windows version, the command reports the failure and attempts rollback instead of elevating. Per-user visibility must be verified on the target Windows runtime.

`--enable` explicitly calls `InstallLayoutOrTip` with only the Clay profile string and **flags=0** to add it to the current user's enabled input-method list. It never passes `ILOT_DEFPROFILE`, `ILOT_DEFUSER4`, or `ILOT_CLEANINSTALL`, never replaces the complete list, and never writes other IME default registry values. Restarting affected applications or signing out may be necessary to refresh Win+Space.

`--unregister` removes only Clay from the enabled list (`ILOT_UNINSTALL`), unregisters the fixed Clay profile/category identifiers, and removes the current-user COM key. Loaded DLLs can remain mapped until host apps exit. It reports cleanup errors. Do not remove or replace a DLL while applications are still using this input method.

`--status` is read-only. A failed description lookup means the profile is **not confirmed**; the enabled-state API alone is not proof that the profile exists (observed to return true even before installation).

## Explicit temporary session activation

```powershell
clay-registrar.exe --activate-session C:\Users\t1573\Documents\workspace\clay-before-session.json
clay-registrar.exe --restore-session C:\Users\t1573\Documents\workspace\clay-before-session.json
```

These commands temporarily change the input method for all threads on the **current desktop**, using only `TF_IPPMF_FORSESSION`. They do not set a default or use enable/disable flags. They require an explicit absolute `.json` path inside this build's workspace. Activation obtains the previous keyboard profile through `GetActiveProfile`, validates all identities, writes every `TF_INPUTPROCESSORPROFILE` field to a new file with `create_new` (never overwrites), and flushes the file before requesting Clay activation. A failed activation retains the recovery file. An already existing path blocks activation.

Restore rejects unknown JSON fields, invalid schema/purpose/type/language/category/GUID/HKL combinations, oversized files and profiles no longer confirmed installed. It uses only validated profile identity/layout fields, never executes snapshot-supplied activation flags. Captured capabilities/flags are informational. `S_FALSE` is explicitly treated as failure, not success. The snapshot is retained after restore. Language mismatches can cause Windows to reject activation; the commands do not change the user's language/default configuration to work around it.

An activation `S_OK` is not proof that every host loaded the TIP, nor that text entry or translation works. Verify in an actual target application and restore promptly after testing.

## Explicit versioned DLL-pointer upgrade

```powershell
clay-registrar.exe --upgrade-dll C:\Clay\0.2.1\clay_tip.dll C:\Clay\0.2.0\clay_tip.dll C:\Users\t1573\Documents\workspace\clay-upgrade-backup.json
clay-registrar.exe --rollback-dll C:\Users\t1573\Documents\workspace\clay-upgrade-backup.json
```

Use immutable version directories. Upgrade confirms the fixed installed Clay CLSID/profile/language/category, checks that the current canonical HKCU COM DLL path exactly matches the explicitly supplied old path, probes the new DLL's basic COM interfaces, and saves a new durable JSON backup before touching the pointer. The backup records the original raw DLL path, both canonical paths, `Apartment` threading model, fixed identities and the current process token user's binary SID (hex encoding). The backup must be a new absolute workspace `.json` file; an existing file aborts the operation.

Only the default value of the fixed Clay `HKCU\Software\Classes\CLSID\...\InprocServer32` key changes. No TSF registration/category/profile, default input method, enabled list or other IME entry changes. A final expected-match check precedes the single registry-value write, followed by readback/basic COM validation. Failure attempts restoring the old raw pointer only if the current pointer still equals the new path; concurrent unrelated changes are not overwritten.

Rollback requires the same token user SID, strict backup schema, valid fixed identities and DLL paths, a still-installed Clay profile, a successful old-DLL probe, unchanged threading model, and the current pointer matching the backed-up new path. It restores only the old raw DLL pointer. It does not unregister or rebuild profiles and retains the backup.

This is a single-pointer commit with compensating rollback, **not a multi-process/system transaction** or registry compare-and-swap. Other tools editing the key can race. Existing hosts can retain old loaded DLLs until they exit; do not delete either version directory while it may be in use. No DLL upgrade command automatically elevates.

## Fixed identities

- CLSID: `{B8D7A560-7E4F-4AA8-9CF4-68A214E1F715}`
- Profile GUID: `{54DF4125-6C30-4B0F-A5B2-9C29D41AA793}`
- LANGID: `0x0804`
- Category: `GUID_TFCAT_TIP_KEYBOARD`

API references: [Microsoft text service registration](https://learn.microsoft.com/en-us/windows/win32/tsf/text-service-registration), [ITfInputProcessorProfiles](https://learn.microsoft.com/en-us/windows/win32/api/msctf/nn-msctf-itfinputprocessorprofiles), [ITfCategoryMgr::RegisterCategory](https://learn.microsoft.com/en-us/windows/win32/api/msctf/nf-msctf-itfcategorymgr-registercategory).

## Capability categories: intentionally conservative

`GUID_TFCAT_TIP_KEYBOARD` identifies a keyboard TIP; it does not certify app-container or modern shell compatibility. The registrar also prepares `GUID_TFCAT_DISPLAYATTRIBUTEPROVIDER` for the native TIP's implemented display-attribute provider; deploy matching binaries together.

| Category | Meaning | Clay declaration |
| --- | --- | --- |
| `GUID_TFCAT_TIPCAP_IMMERSIVESUPPORT` | Runs correctly in Windows Store/app-container hosts | Not registered: dictionary ACL, IPC restrictions, candidate ownership and app-container runtime need validation |
| `GUID_TFCAT_TIPCAP_SYSTRAYSUPPORT` | Compatible with system tray while not declaring immersive support | Not registered until branding/mode and shell behavior are implemented and tested |
| `GUID_TFCAT_TIPCAP_UIELEMENTENABLED` | Supports TSF UIElement/UILess protocol | Not registered: a Win32 candidate popup alone is not UIElement support |
| `GUID_TFCAT_TIPCAP_SECUREMODE` | Supports secure mode | Not registered; translation must not operate in protected fields |
| `GUID_TFCAT_TIPCAP_INPUTMODECOMPARTMENT` | Supports input-mode compartment | Not registered without the actual compartment implementation |

Do not add capability categories merely to make an input-switch entry appear. Microsoft documents app-container restrictions on dictionaries, networking and IPC, owned candidate windows, IME visibility events, and DPI behavior. Windows 11 shell behavior still needs actual installation/runtime verification; API success alone is not an end-to-end input test.

Official references: [Custom IME requirements](https://learn.microsoft.com/en-us/windows/apps/develop/input/input-method-editor-requirements), [Predefined category values](https://learn.microsoft.com/en-us/windows/win32/tsf/predefined-category-values), [InstallLayoutOrTip](https://learn.microsoft.com/en-us/windows/win32/tsf/installlayoutortip).
