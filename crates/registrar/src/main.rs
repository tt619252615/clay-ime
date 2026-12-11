//! Explicit HKCU COM and Windows TSF registration. TSF APIs may require UAC.
//! No command modifies default input methods or automatically elevates.
use std::{error::Error, ffi::OsString, path::Path};
use windows::{
    core::{s, w, Interface, BOOL, GUID, HRESULT, PCWSTR},
    Win32::{
        Foundation::{FreeLibrary, HMODULE},
        System::{
            Com::{
                CoCreateInstance, CoInitializeEx, CoUninitialize, IClassFactory,
                CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
            },
            LibraryLoader::{
                GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_DEFAULT_DIRS,
                LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32,
            },
        },
        UI::TextServices::{
            CLSID_TF_CategoryMgr, CLSID_TF_InputProcessorProfiles, CLSID_TF_ThreadMgr,
            ITfCategoryMgr, ITfInputProcessorProfileMgr, ITfInputProcessorProfiles,
            ITfKeyEventSink, ITfTextInputProcessor, ITfTextInputProcessorEx, ITfThreadMgr,
            GUID_TFCAT_DISPLAYATTRIBUTEPROVIDER, GUID_TFCAT_TIP_KEYBOARD, TF_INPUTPROCESSORPROFILE,
            TF_IPPMF_FORSESSION, TF_PROFILETYPE_INPUTPROCESSOR, TF_PROFILETYPE_KEYBOARDLAYOUT,
        },
    },
};
use winreg::{
    enums::{HKEY_CURRENT_USER, KEY_READ, KEY_WRITE},
    RegKey,
};

const SERVICE: GUID = GUID::from_u128(0xb8d7a560_7e4f_4aa8_9cf4_68a214e1f715);
const PROFILE: GUID = GUID::from_u128(0x54df4125_6c30_4b0f_a5b2_9c29d41aa793);
const LANG: u16 = 0x0804;
const CLSID_KEY: &str = r"Software\Classes\CLSID\{B8D7A560-7E4F-4AA8-9CF4-68A214E1F715}";
/// Read by clay_tip_loader.dll: which clay_tip.dll running apps should use.
const HOT_KEY: &str = r"Software\ClayIME\HotTip";
type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn current_user_sid() -> Result<String> {
    use windows::Win32::{
        Foundation::{CloseHandle, HANDLE},
        Security::{
            GetLengthSid, GetTokenInformation, IsValidSid, TokenUser, TOKEN_QUERY, TOKEN_USER,
        },
        System::Threading::{GetCurrentProcess, OpenProcessToken},
    };
    struct Token(HANDLE);
    impl Drop for Token {
        fn drop(&mut self) {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
    let mut handle = HANDLE::default();
    unsafe {
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut handle)
            .map_err(|e| format!("OpenProcessToken for user SID: {e}"))?;
    }
    let token = Token(handle);
    let mut needed = 0;
    unsafe {
        let _ = GetTokenInformation(token.0, TokenUser, None, 0, &mut needed);
    }
    if needed < std::mem::size_of::<TOKEN_USER>() as u32 || needed > 65536 {
        return Err("Invalid TokenUser buffer size".into());
    }
    // usize allocation gives TOKEN_USER its required pointer alignment.
    let mut storage = vec![0usize; (needed as usize).div_ceil(std::mem::size_of::<usize>())];
    unsafe {
        GetTokenInformation(
            token.0,
            TokenUser,
            Some(storage.as_mut_ptr().cast()),
            needed,
            &mut needed,
        )
        .map_err(|e| format!("GetTokenInformation TokenUser: {e}"))?;
        let info = &*storage.as_ptr().cast::<TOKEN_USER>();
        if !IsValidSid(info.User.Sid).as_bool() {
            return Err("Invalid token user SID".into());
        }
        let len = GetLengthSid(info.User.Sid) as usize;
        if len == 0 || len > needed as usize {
            return Err("Invalid SID length".into());
        }
        let bytes = std::slice::from_raw_parts(info.User.Sid.0.cast::<u8>(), len);
        Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
    }
}

fn compare_user_sid(expected: &str, actual: &str) -> Result<()> {
    if !(16..=136).contains(&expected.len())
        || expected.len() % 2 != 0
        || !expected.bytes().all(|c| c.is_ascii_hexdigit())
    {
        return Err(
            "--expected-user-sid must be a canonical binary SID hex value from --user-sid".into(),
        );
    }
    if !expected.eq_ignore_ascii_case(actual) {
        return Err("Windows token user SID does not match the installer user; refusing all registration/unregistration actions".into());
    }
    Ok(())
}

fn guard_user_sid(expected: &std::ffi::OsStr) -> Result<()> {
    compare_user_sid(
        expected
            .to_str()
            .ok_or("Expected user SID is not valid Unicode")?,
        &current_user_sid()?,
    )
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct DllUpgradeBackup {
    schema: u32,
    purpose: String,
    clsid: String,
    profile_guid: String,
    langid: u16,
    user_sid_hex: String,
    old_value: String,
    old_canonical: String,
    new_canonical: String,
    threading_model: String,
}

impl DllUpgradeBackup {
    fn validate(&self, user_sid: &str) -> Result<()> {
        if self.schema != 1
            || self.purpose != "clay-ime-dll-pointer-upgrade"
            || parse_guid(&self.clsid)? != SERVICE
            || parse_guid(&self.profile_guid)? != PROFILE
            || self.langid != LANG
            || self.threading_model != "Apartment"
        {
            return Err("Invalid Clay DLL upgrade backup protocol/identity".into());
        }
        if self.user_sid_hex != user_sid {
            return Err("Backup belongs to a different Windows user SID".into());
        }
        for value in [&self.old_value, &self.old_canonical, &self.new_canonical] {
            if !Path::new(value).is_absolute() || value.contains('\0') {
                return Err("Backup DLL paths must be absolute and contain no NUL".into());
            }
        }
        if canonical_dll(Path::new(&self.old_value))?
            != canonical_dll(Path::new(&self.old_canonical))?
        {
            return Err("Backup old raw/canonical DLL paths disagree".into());
        }
        if canonical_dll(Path::new(&self.old_canonical))?
            == canonical_dll(Path::new(&self.new_canonical))?
        {
            return Err("Backup old and new DLL paths are identical".into());
        }
        Ok(())
    }
}

fn canonical_dll(path: &Path) -> Result<std::path::PathBuf> {
    if !path.is_absolute() {
        return Err("DLL path must be absolute".into());
    }
    let path = path
        .canonicalize()
        .map_err(|e| format!("Canonicalize DLL {}: {e}", path.display()))?;
    if path
        .extension()
        .is_none_or(|e| !e.eq_ignore_ascii_case("dll"))
    {
        return Err("Expected a DLL path".into());
    }
    validate_dll(&std::fs::read(&path)?)?;
    Ok(path)
}

fn confirm_clay_profile() -> Result<()> {
    let (profiles, _) = objects()?;
    let modern: ITfInputProcessorProfileMgr = profiles.cast()?;
    let mut p = TF_INPUTPROCESSORPROFILE::default();
    unsafe {
        modern
            .GetProfile(
                TF_PROFILETYPE_INPUTPROCESSOR,
                LANG,
                &SERVICE,
                &PROFILE,
                Default::default(),
                &mut p,
            )
            .map_err(|e| format!("Confirm installed Clay profile: {e}"))?;
    }
    if p.dwProfileType != TF_PROFILETYPE_INPUTPROCESSOR
        || p.langid != LANG
        || p.clsid != SERVICE
        || p.guidProfile != PROFILE
        || p.catid != GUID_TFCAT_TIP_KEYBOARD
    {
        return Err(
            "Installed profile identity does not match fixed Clay CLSID/profile/language/category"
                .into(),
        );
    }
    Ok(())
}

fn current_pointer(key: &RegKey) -> Result<(OsString, std::path::PathBuf)> {
    let raw: OsString = key
        .get_value("")
        .map_err(|e| format!("Read HKCU Clay InprocServer32: {e}"))?;
    let canonical = canonical_dll(Path::new(&raw))?;
    Ok((raw, canonical))
}

fn expect_pointer(key: &RegKey, expected: &Path) -> Result<()> {
    let (_, current) = current_pointer(key)?;
    expect_path(&current, expected)
}

fn expect_path(current: &Path, expected: &Path) -> Result<()> {
    if current != expected {
        return Err(format!(
            "DLL pointer expected-match failed: current={}, expected={}",
            current.display(),
            expected.display()
        )
        .into());
    }
    Ok(())
}

fn upgrade_dll(new: &Path, expected_old: &Path, backup: &Path) -> Result<()> {
    use std::io::Write;
    let new = canonical_dll(new)?;
    let old = canonical_dll(expected_old)?;
    if new == old {
        return Err("New DLL must use a different immutable version path".into());
    }
    let backup_path = snapshot_path(backup, false)?;
    let user_sid = current_user_sid()?;
    confirm_clay_profile()?;
    let root = RegKey::predef(HKEY_CURRENT_USER);
    let key =
        root.open_subkey_with_flags(format!(r"{CLSID_KEY}\InprocServer32"), KEY_READ | KEY_WRITE)?;
    expect_pointer(&key, &old)?;
    let threading: String = key.get_value("ThreadingModel")?;
    if threading != "Apartment" {
        return Err("Clay COM ThreadingModel is not Apartment".into());
    }
    probe(&new, false).map_err(|e| format!("New DLL basic COM probe: {e}"))?;
    let (raw, _) = current_pointer(&key)?;
    let data = DllUpgradeBackup {
        schema: 1,
        purpose: "clay-ime-dll-pointer-upgrade".into(),
        clsid: format!("{SERVICE:?}"),
        profile_guid: format!("{PROFILE:?}"),
        langid: LANG,
        user_sid_hex: user_sid.clone(),
        old_value: raw
            .to_str()
            .ok_or("Old DLL path is not valid Unicode")?
            .into(),
        old_canonical: old
            .to_str()
            .ok_or("Old canonical path is not Unicode")?
            .into(),
        new_canonical: new
            .to_str()
            .ok_or("New canonical path is not Unicode")?
            .into(),
        threading_model: threading,
    };
    data.validate(&user_sid)?;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&backup_path)
        .map_err(|e| {
            format!(
                "Create immutable upgrade backup {}: {e}",
                backup_path.display()
            )
        })?;
    file.write_all(&serde_json::to_vec_pretty(&data)?)?;
    file.write_all(b"\n")?;
    file.sync_all()?;
    // Recheck after probing and durable backup; no TSF/profile/list writes occur.
    expect_pointer(&key, &old)?;
    key.set_value("", &new.as_os_str())
        .map_err(|e| format!("Set HKCU Clay DLL pointer: {e}"))?;
    let verification = expect_pointer(&key, &new).and_then(|_| probe(&new, false));
    if let Err(e) = verification {
        if expect_pointer(&key, &new).is_ok() {
            key.set_value("", &data.old_value).map_err(|restore| {
                format!(
                    "Upgrade verification failed ({e}); restoring old pointer failed: {restore}"
                )
            })?;
            expect_pointer(&key, &old)?;
            return Err(
                format!("Upgrade verification failed; old DLL pointer restored: {e}").into(),
            );
        }
        return Err(format!("Upgrade verification failed ({e}); pointer changed concurrently, refusing to overwrite it").into());
    }
    println!("Updated only HKCU Clay InprocServer32 DLL pointer. TSF profiles, categories, enabled lists and defaults unchanged.");
    println!(
        "Backup: {}. Already-running hosts can keep the old DLL; retain the old package.",
        backup_path.display()
    );
    Ok(())
}

fn rollback_dll(path: &Path) -> Result<()> {
    let path = snapshot_path(path, true)?;
    if std::fs::metadata(&path)?.len() > 65536 {
        return Err("Upgrade backup too large".into());
    }
    let data: DllUpgradeBackup = serde_json::from_slice(&std::fs::read(&path)?)?;
    data.validate(&current_user_sid()?)?;
    confirm_clay_profile()?;
    let old = canonical_dll(Path::new(&data.old_canonical))?;
    let new = canonical_dll(Path::new(&data.new_canonical))?;
    probe(&old, false).map_err(|e| format!("Rollback old DLL basic COM probe: {e}"))?;
    let root = RegKey::predef(HKEY_CURRENT_USER);
    let key =
        root.open_subkey_with_flags(format!(r"{CLSID_KEY}\InprocServer32"), KEY_READ | KEY_WRITE)?;
    let threading: String = key.get_value("ThreadingModel")?;
    if threading != data.threading_model {
        return Err("ThreadingModel changed since backup; refusing rollback".into());
    }
    expect_pointer(&key, &new)?;
    key.set_value("", &data.old_value)
        .map_err(|e| format!("Restore HKCU Clay DLL pointer: {e}"))?;
    expect_pointer(&key, &old).map_err(|e| format!("Rollback pointer readback: {e}"))?;
    println!("Restored only the same user's HKCU Clay DLL pointer. Other input methods and TSF registration unchanged.");
    Ok(())
}

struct ComApartment;
impl ComApartment {
    fn new() -> Result<Self> {
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        }
        Ok(Self)
    }
}
impl Drop for ComApartment {
    fn drop(&mut self) {
        unsafe {
            CoUninitialize();
        }
    }
}

fn objects() -> Result<(ITfInputProcessorProfiles, ITfCategoryMgr)> {
    unsafe {
        Ok((
            CoCreateInstance(&CLSID_TF_InputProcessorProfiles, None, CLSCTX_INPROC_SERVER)?,
            CoCreateInstance(&CLSID_TF_CategoryMgr, None, CLSCTX_INPROC_SERVER)?,
        ))
    }
}

/// The single Clay profile, never the complete list of enabled keyboards.
const PROFILE_SPEC: &str =
    "0x0804:{B8D7A560-7E4F-4AA8-9CF4-68A214E1F715}{54DF4125-6C30-4B0F-A5B2-9C29D41AA793}";
fn change_enabled_list(remove: bool) -> Result<()> {
    let module = LoadedModule(unsafe {
        LoadLibraryExW(w!("input.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32)?
    });
    type InstallLayoutOrTip = unsafe extern "system" fn(PCWSTR, u32) -> BOOL;
    let proc = unsafe { GetProcAddress(module.0, s!("InstallLayoutOrTip")) }
        .ok_or("System input.dll has no InstallLayoutOrTip export")?;
    let install: InstallLayoutOrTip = unsafe { std::mem::transmute(proc) };
    let wide: Vec<u16> = PROFILE_SPEC.encode_utf16().chain(Some(0)).collect();
    // Never use DEFPROFILE (2), DEFUSER4 (4), or CLEANINSTALL (0x40).
    let flags = if remove {
        1 /* ILOT_UNINSTALL: Clay profile only */
    } else {
        0
    };
    if !unsafe { install(PCWSTR(wide.as_ptr()), flags) }.as_bool() {
        return Err("InstallLayoutOrTip returned FALSE (no default change requested)".into());
    }
    Ok(())
}

fn enable() -> Result<()> {
    let root = RegKey::predef(HKEY_CURRENT_USER);
    root.open_subkey_with_flags(format!(r"{CLSID_KEY}\InprocServer32"), KEY_READ)?;
    let (profiles, _) = objects()?;
    unsafe {
        profiles.GetLanguageProfileDescription(&SERVICE, LANG, &PROFILE)?;
    }
    change_enabled_list(false)?;
    println!(
        "Added only Clay to the current user's enabled input list. Default input method unchanged."
    );
    Ok(())
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct SessionSnapshot {
    schema: u32,
    purpose: String,
    profile_type: u32,
    langid: u16,
    clsid: String,
    profile_guid: String,
    category_guid: String,
    hkl_substitute: u64,
    capabilities: u32,
    hkl: u64,
    profile_flags: u32,
}

impl SessionSnapshot {
    fn capture(p: &TF_INPUTPROCESSORPROFILE) -> Self {
        Self {
            schema: 1,
            purpose: "clay-ime-session-restore".into(),
            profile_type: p.dwProfileType,
            langid: p.langid,
            clsid: format!("{:?}", p.clsid),
            profile_guid: format!("{:?}", p.guidProfile),
            category_guid: format!("{:?}", p.catid),
            hkl_substitute: p.hklSubstitute.0 as usize as u64,
            capabilities: p.dwCaps,
            hkl: p.hkl.0 as usize as u64,
            profile_flags: p.dwFlags,
        }
    }
    fn validate(&self) -> Result<(GUID, GUID)> {
        if self.schema != 1 || self.purpose != "clay-ime-session-restore" || self.langid == 0 {
            return Err("Invalid Clay session snapshot schema/purpose/language".into());
        }
        let clsid = parse_guid(&self.clsid)?;
        let profile = parse_guid(&self.profile_guid)?;
        let category = parse_guid(&self.category_guid)?;
        if category != GUID_TFCAT_TIP_KEYBOARD {
            return Err("Snapshot is not a keyboard profile".into());
        }
        match self.profile_type {
            TF_PROFILETYPE_INPUTPROCESSOR
                if clsid != GUID::zeroed() && profile != GUID::zeroed() =>
            {
                ()
            }
            TF_PROFILETYPE_KEYBOARDLAYOUT
                if clsid == GUID::zeroed() && profile == GUID::zeroed() && self.hkl != 0 =>
            {
                ()
            }
            _ => return Err("Invalid snapshot type/CLSID/profile/HKL combination".into()),
        }
        if self.hkl > usize::MAX as u64 || self.hkl_substitute > usize::MAX as u64 {
            return Err("Snapshot HKL does not fit this architecture".into());
        }
        Ok((clsid, profile))
    }
}

fn parse_guid(value: &str) -> Result<GUID> {
    if value.len() != 36
        || !value.bytes().enumerate().all(|(i, c)| {
            if [8, 13, 18, 23].contains(&i) {
                c == b'-'
            } else {
                c.is_ascii_hexdigit()
            }
        })
    {
        return Err("GUID must have canonical 8-4-4-4-12 hexadecimal form".into());
    }
    Ok(GUID::from_u128(u128::from_str_radix(
        &value.replace('-', ""),
        16,
    )?))
}

fn snapshot_path(path: &Path, existing: bool) -> Result<std::path::PathBuf> {
    // Explicit challenge workspace scope; callers must supply an existing parent.
    // crates/registrar -> crates -> repository -> the folder holding it.
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .ok_or("No crates folder")?
        .parent()
        .ok_or("No project parent")?
        .parent()
        .ok_or("No workspace parent")?
        .canonicalize()?;
    if !path.is_absolute()
        || path
            .extension()
            .is_none_or(|e| !e.eq_ignore_ascii_case("json"))
    {
        return Err("Snapshot path must be an absolute workspace .json path".into());
    }
    let resolved = if existing {
        path.canonicalize()?
    } else {
        path.parent()
            .ok_or("No snapshot parent")?
            .canonicalize()?
            .join(path.file_name().ok_or("No snapshot filename")?)
    };
    if !resolved.starts_with(&workspace) {
        return Err("Snapshot must remain inside the workspace".into());
    }
    Ok(resolved)
}

fn active_profile(manager: &ITfInputProcessorProfileMgr) -> Result<TF_INPUTPROCESSORPROFILE> {
    let mut p = TF_INPUTPROCESSORPROFILE::default();
    // Preserve S_FALSE; generated Result<()> helpers intentionally flatten it.
    let hr = unsafe {
        (manager.vtable().GetActiveProfile)(manager.as_raw(), &GUID_TFCAT_TIP_KEYBOARD, &mut p)
    };
    if hr != HRESULT(0) {
        return Err(format!("GetActiveProfile did not return S_OK: {hr:?}").into());
    }
    SessionSnapshot::capture(&p).validate()?;
    Ok(p)
}

fn activate_exact(
    manager: &ITfInputProcessorProfileMgr,
    kind: u32,
    lang: u16,
    clsid: &GUID,
    profile: &GUID,
    hkl: u64,
) -> Result<()> {
    let layout =
        windows::Win32::UI::Input::KeyboardAndMouse::HKL(hkl as usize as *mut std::ffi::c_void);
    let hr = unsafe {
        (manager.vtable().ActivateProfile)(
            manager.as_raw(),
            kind,
            lang,
            clsid,
            profile,
            layout,
            TF_IPPMF_FORSESSION,
        )
    };
    if hr != HRESULT(0) {
        return Err(format!("ActivateProfile did not return S_OK: {hr:?}").into());
    }
    Ok(())
}

fn activate_session(path: &Path) -> Result<()> {
    use std::io::Write;
    let path = snapshot_path(path, false)?;
    let (profiles, _) = objects()?;
    let manager: ITfInputProcessorProfileMgr = profiles.cast()?;
    unsafe {
        profiles.GetLanguageProfileDescription(&SERVICE, LANG, &PROFILE)?;
    }
    let previous = active_profile(&manager)?;
    let snapshot = SessionSnapshot::capture(&previous);
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)?;
    file.write_all(&serde_json::to_vec_pretty(&snapshot)?)?;
    file.write_all(b"\n")?;
    file.sync_all()?;
    println!(
        "Saved previous profile before activation: {}",
        path.display()
    );
    eprintln!("Temporarily changing the current desktop session input method to Clay. Default and enabled-list flags are not modified.");
    activate_exact(
        &manager,
        TF_PROFILETYPE_INPUTPROCESSOR,
        LANG,
        &SERVICE,
        &PROFILE,
        0,
    )?;
    println!("ActivateProfile returned S_OK. This is not proof that every host activated or translated successfully.");
    println!(
        "Restore with: clay-registrar --restore-session \"{}\"",
        path.display()
    );
    Ok(())
}

fn restore_session(path: &Path) -> Result<()> {
    let path = snapshot_path(path, true)?;
    if std::fs::metadata(&path)?.len() > 65536 {
        return Err("Snapshot too large".into());
    }
    let snapshot: SessionSnapshot = serde_json::from_slice(&std::fs::read(&path)?)?;
    let (clsid, profile) = snapshot.validate()?;
    let (profiles, _) = objects()?;
    let manager: ITfInputProcessorProfileMgr = profiles.cast()?;
    let hkl = if snapshot.profile_type == TF_PROFILETYPE_KEYBOARDLAYOUT {
        snapshot.hkl
    } else {
        0
    };
    // Validate it is still an installed profile; no snapshot flags can enable,
    // disable, change defaults, or expand activation beyond the current desktop.
    let mut registered = TF_INPUTPROCESSORPROFILE::default();
    unsafe {
        manager.GetProfile(
            snapshot.profile_type,
            snapshot.langid,
            &clsid,
            &profile,
            windows::Win32::UI::Input::KeyboardAndMouse::HKL(hkl as usize as *mut std::ffi::c_void),
            &mut registered,
        )?;
    }
    if registered.dwProfileType != snapshot.profile_type
        || registered.langid != snapshot.langid
        || registered.clsid != clsid
        || registered.guidProfile != profile
    {
        return Err("Snapshot profile could not be confirmed as still installed".into());
    }
    eprintln!("Temporarily restoring the current desktop session input method from the validated snapshot. Defaults are unchanged.");
    activate_exact(
        &manager,
        snapshot.profile_type,
        snapshot.langid,
        &clsid,
        &profile,
        hkl,
    )?;
    println!(
        "Session restore ActivateProfile returned S_OK; snapshot retained: {}",
        path.display()
    );
    Ok(())
}

struct LoadedModule(HMODULE);
impl Drop for LoadedModule {
    fn drop(&mut self) {
        unsafe {
            let _ = FreeLibrary(self.0);
        }
    }
}

fn probe(path: &Path, manual_activation: bool) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    let path = path.canonicalize()?;
    validate_dll(&std::fs::read(&path)?)?;
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let module = LoadedModule(unsafe {
        LoadLibraryExW(
            PCWSTR(wide.as_ptr()),
            None,
            LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS,
        )
        .map_err(|e| format!("LoadLibraryExW: {e}"))?
    });
    type GetClassObject =
        unsafe extern "system" fn(*const GUID, *const GUID, *mut *mut std::ffi::c_void) -> HRESULT;
    let proc = unsafe { GetProcAddress(module.0, s!("DllGetClassObject")) }
        .ok_or("DLL does not export DllGetClassObject")?;
    let get_class: GetClassObject = unsafe { std::mem::transmute(proc) };
    let mut raw = std::ptr::null_mut();
    unsafe {
        get_class(&SERVICE, &IClassFactory::IID, &mut raw)
            .ok()
            .map_err(|e| format!("DllGetClassObject: {e}"))?;
    }
    if raw.is_null() {
        return Err("DllGetClassObject returned a null factory".into());
    }
    let factory = unsafe { IClassFactory::from_raw(raw) };
    let tip: ITfTextInputProcessorEx = unsafe {
        factory
            .CreateInstance(None)
            .map_err(|e| format!("IClassFactory::CreateInstance: {e}"))?
    };
    let base: ITfTextInputProcessor = tip
        .cast()
        .map_err(|e| format!("QueryInterface ITfTextInputProcessor: {e}"))?;
    let sink: ITfKeyEventSink = tip
        .cast()
        .map_err(|e| format!("QueryInterface ITfKeyEventSink: {e}"))?;
    drop(sink);
    drop(base);
    if !manual_activation {
        drop(tip);
        drop(factory);
        drop(module);
        println!("Basic COM probe passed: DLL load, class factory, TIP creation and required QueryInterface calls succeeded.");
        println!("Basic COM only: no registration, system TIP activation, composition or translation tested.");
        return Ok(());
    }
    eprintln!("Developer diagnostic: manually passing an application client ID is NOT system TIP activation; AdviseKeyEventSink may reject it.");
    let manager: ITfThreadMgr = unsafe {
        CoCreateInstance(&CLSID_TF_ThreadMgr, None, CLSCTX_INPROC_SERVER)
            .map_err(|e| format!("Create TSF thread manager: {e}"))?
    };
    let client_id = unsafe {
        manager
            .Activate()
            .map_err(|e| format!("ITfThreadMgr::Activate: {e}"))?
    };
    let activation = unsafe { tip.ActivateEx(&manager, client_id, 0) };
    let deactivation = if activation.is_ok() {
        unsafe { tip.Deactivate() }
    } else {
        Ok(())
    };
    let manager_deactivation = unsafe { manager.Deactivate() };
    activation.map_err(|e| format!("ITfTextInputProcessorEx::ActivateEx: {e}"))?;
    deactivation.map_err(|e| format!("ITfTextInputProcessor::Deactivate: {e}"))?;
    manager_deactivation.map_err(|e| format!("ITfThreadMgr::Deactivate: {e}"))?;
    // COM objects drop before module: executable vtables must stay mapped.
    drop(manager);
    drop(tip);
    drop(factory);
    drop(module);
    println!("Manual activation diagnostic passed (not a system TIP activation test).");
    println!("No registration performed. This does not test composing text or Ollama translation.");
    Ok(())
}

fn register(path: &Path) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    let path = path.canonicalize()?;
    if !path.is_file()
        || path
            .extension()
            .is_none_or(|e| !e.eq_ignore_ascii_case("dll"))
    {
        return Err("--register requires an existing DLL file".into());
    }
    // Verify this is an x64 PE DLL, without loading untrusted code into registrar.
    let bytes = std::fs::read(&path)?;
    validate_dll(&bytes)?;
    let root = RegKey::predef(HKEY_CURRENT_USER);
    match root.open_subkey_with_flags(CLSID_KEY, KEY_READ) {
        Ok(_) => return Err("Clay CLSID already exists for this user; inspect --status, then --unregister before reinstalling".into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
        Err(e) => return Err(e.into()),
    }
    let (profiles, categories) = objects()?;
    let modern: ITfInputProcessorProfileMgr = profiles.cast()?;
    if unsafe { profiles.GetLanguageProfileDescription(&SERVICE, LANG, &PROFILE) }.is_ok() {
        return Err(
            "Clay TSF profile already exists; inspect --status and unregister before reinstalling"
                .into(),
        );
    }
    let (key, _) = root.create_subkey(CLSID_KEY)?;
    let setup = (|| -> Result<()> {
        key.set_value("", &"Clay · 本地中英输入法")?;
        let (server, _) = key.create_subkey("InprocServer32")?;
        server.set_value("", &path.as_os_str())?;
        server.set_value("ThreadingModel", &"Apartment")?;
        let desc: Vec<u16> = "Clay · 本地中英输入法".encode_utf16().collect();
        // RegisterProfile expects a full module path, even when the development
        // module has no icon resource and Windows must use its fallback icon.
        let icon_file: Vec<u16> = path.as_os_str().encode_wide().collect();
        unsafe {
            modern
                .RegisterProfile(
                    &SERVICE,
                    LANG,
                    &PROFILE,
                    &desc,
                    &icon_file,
                    0,
                    Default::default(),
                    0,
                    false,
                    0,
                )
                .map_err(|e| format!("ITfInputProcessorProfileMgr::RegisterProfile: {e}"))?;
            categories
                .RegisterCategory(&SERVICE, &GUID_TFCAT_TIP_KEYBOARD, &SERVICE)
                .map_err(|e| format!("ITfCategoryMgr::RegisterCategory KEYBOARD: {e}"))?;
            categories
                .RegisterCategory(&SERVICE, &GUID_TFCAT_DISPLAYATTRIBUTEPROVIDER, &SERVICE)
                .map_err(|e| {
                    format!("ITfCategoryMgr::RegisterCategory DISPLAYATTRIBUTEPROVIDER: {e}")
                })?;
            profiles
                .EnableLanguageProfile(&SERVICE, LANG, &PROFILE, true)
                .map_err(|e| format!("ITfInputProcessorProfiles::EnableLanguageProfile: {e}"))?;
        }
        Ok(())
    })();
    if let Err(e) = setup {
        eprintln!("Registration failed; rolling back Clay-only new entries: {e}");
        unsafe {
            let _ = categories.UnregisterCategory(&SERVICE, &GUID_TFCAT_TIP_KEYBOARD, &SERVICE);
            let _ = categories.UnregisterCategory(
                &SERVICE,
                &GUID_TFCAT_DISPLAYATTRIBUTEPROVIDER,
                &SERVICE,
            );
            let _ = modern.UnregisterProfile(&SERVICE, LANG, &PROFILE, 0);
        }
        drop(key);
        if let Err(cleanup) = root.delete_subkey_all(CLSID_KEY) {
            eprintln!("Warning: COM rollback failed: {cleanup}");
        }
        return Err(e);
    }
    println!("Registered Clay COM under HKCU and registered its Windows TSF profile; LANGID=0x0804. Not activated or made default.");
    println!("DLL: {}", path.display());
    println!("Run --enable to add Clay to Win+Space without changing the default. A new app session may be required.");
    Ok(())
}

fn unregister() -> Result<()> {
    let (profiles, categories) = objects()?;
    let modern: ITfInputProcessorProfileMgr = profiles.cast()?;
    // Attempt every cleanup, reporting failures rather than hiding stale entries.
    let mut failures = Vec::new();
    if let Err(e) = change_enabled_list(true) {
        failures.push(format!("Remove Clay from enabled list: {e}"));
    }
    unsafe {
        if let Err(e) = profiles.EnableLanguageProfile(&SERVICE, LANG, &PROFILE, false) {
            eprintln!("Disable profile (may already be absent): {e}");
        }
        if let Err(e) = categories.UnregisterCategory(&SERVICE, &GUID_TFCAT_TIP_KEYBOARD, &SERVICE)
        {
            eprintln!("Remove keyboard category (may already be absent): {e}");
        }
        if let Err(e) =
            categories.UnregisterCategory(&SERVICE, &GUID_TFCAT_DISPLAYATTRIBUTEPROVIDER, &SERVICE)
        {
            eprintln!("Remove display-attribute provider category (may already be absent): {e}");
        }
        if let Err(e) = modern.UnregisterProfile(&SERVICE, LANG, &PROFILE, 0) {
            failures.push(format!("TSF UnregisterProfile: {e}"));
        }
    }
    let root = RegKey::predef(HKEY_CURRENT_USER);
    match root.delete_subkey_all(CLSID_KEY) {
        Ok(()) => (),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
        Err(e) => failures.push(format!("COM key removal: {e}")),
    }
    if !failures.is_empty() {
        return Err(failures.join("; ").into());
    }
    println!("Removed Clay TSF profile and HKCU COM registration. Running apps may retain the DLL until closed.");
    Ok(())
}

fn status() -> Result<()> {
    let root = RegKey::predef(HKEY_CURRENT_USER);
    match root.open_subkey_with_flags(format!(r"{CLSID_KEY}\InprocServer32"), KEY_READ) {
        Ok(key) => {
            let dll: OsString = key.get_value("")?;
            let threading: String = key.get_value("ThreadingModel")?;
            println!("Current-user COM DLL: {}", Path::new(&dll).display());
            println!(
                "DLL exists: {}; ThreadingModel: {threading}",
                Path::new(&dll).is_file()
            );
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            println!("Current-user COM registration: absent")
        }
        Err(e) => return Err(e.into()),
    }
    let (profiles, _) = objects()?;
    match unsafe { profiles.GetLanguageProfileDescription(&SERVICE, LANG, &PROFILE) } {
        Ok(desc) => {
            println!("TSF profile description: {desc}");
            match unsafe { profiles.IsEnabledLanguageProfile(&SERVICE, LANG, &PROFILE) } {
                Ok(enabled) => println!("TSF profile enabled: {}", enabled.as_bool()),
                Err(e) => println!("TSF enable state unavailable: {e}"),
            }
        }
        Err(e) => println!("TSF profile not confirmed (description unavailable): {e}"),
    }
    Ok(())
}

fn file_named(path: &Path, name: &str) -> bool {
    path.file_name()
        .is_some_and(|file| file.eq_ignore_ascii_case(name))
}

/// Hot update: point the registered loader at another clay_tip.dll. Every
/// running app switches within about a second, once nothing is being typed
/// there. Switching to an older package is the rollback.
fn hot_switch(dll: &Path) -> Result<()> {
    let dll = canonical_dll(dll)?;
    if !file_named(&dll, "clay_tip.dll") {
        return Err("Expected the clay_tip.dll of a package".into());
    }
    confirm_clay_profile()?;
    let root = RegKey::predef(HKEY_CURRENT_USER);
    let server = root.open_subkey_with_flags(format!(r"{CLSID_KEY}\InprocServer32"), KEY_READ)?;
    let (_, registered) = current_pointer(&server)?;
    if !file_named(&registered, "clay_tip_loader.dll") {
        return Err("Hot updates are not enabled: the registered DLL is not clay_tip_loader.dll (scripts\\hot-update.ps1 switches to it once)".into());
    }
    probe(&dll, false).map_err(|e| format!("New DLL basic COM probe: {e}"))?;
    let (key, _) = root.create_subkey(HOT_KEY)?;
    let previous: Option<OsString> = key.get_value("Dll").ok();
    let generation: u32 = key.get_value("Generation").unwrap_or(0);
    if let Some(previous) = &previous {
        key.set_value("Previous", previous)?;
    }
    key.set_value("Dll", &dll.as_os_str())?;
    // Written last: running apps react to the generation, not to the path.
    key.set_value("Generation", &generation.wrapping_add(1))?;
    println!("Hot update pointer: {}", dll.display());
    if let Some(previous) = previous {
        println!("Previous: {}", Path::new(&previous).display());
    }
    println!("Running apps switch within about a second once idle; nothing else changed.");
    Ok(())
}

fn hot_status() -> Result<()> {
    let root = RegKey::predef(HKEY_CURRENT_USER);
    match root.open_subkey_with_flags(HOT_KEY, KEY_READ) {
        Ok(key) => {
            let dll: OsString = key.get_value("Dll")?;
            let generation: u32 = key.get_value("Generation").unwrap_or(0);
            println!(
                "Hot update DLL: {} (generation {generation})",
                Path::new(&dll).display()
            );
            if let Ok(previous) = key.get_value::<OsString, _>("Previous") {
                println!("Previous: {}", Path::new(&previous).display());
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            println!("Hot update pointer: absent (the loader uses the clay_tip.dll next to it)")
        }
        Err(e) => return Err(e.into()),
    }
    Ok(())
}

fn validate_dll(bytes: &[u8]) -> Result<()> {
    if bytes.get(..2) != Some(b"MZ") {
        return Err("Not a PE image".into());
    }
    let raw: [u8; 4] = bytes
        .get(0x3c..0x40)
        .ok_or("Truncated DOS header")?
        .try_into()?;
    let pe = u32::from_le_bytes(raw) as usize;
    let hdr = bytes
        .get(pe..pe.saturating_add(24))
        .ok_or("Truncated PE header")?;
    if &hdr[..4] != b"PE\0\0" || u16::from_le_bytes([hdr[4], hdr[5]]) != 0x8664 {
        return Err("Expected an x64 Windows PE image".into());
    }
    if u16::from_le_bytes([hdr[22], hdr[23]]) & 0x2000 == 0 {
        return Err("PE image is not marked as a DLL".into());
    }
    Ok(())
}

fn run() -> Result<()> {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    if args.len() == 1 && (args[0] == "--help" || args[0] == "-h") {
        println!("clay-registrar --user-sid | --register <dll-path> [--expected-user-sid <hex>] | --enable | --unregister [--expected-user-sid <hex>] | --status | --probe <dll-path> | --probe-activate <dll-path> | --activate-session <workspace-json> | --restore-session <workspace-json> | --upgrade-dll <new-dll> <expected-old-dll> <workspace-backup.json> | --rollback-dll <workspace-backup.json> | --hot-switch <clay_tip.dll> | --hot-status\nHKCU COM; TSF profile registration may require administrator permission. No default changes or automatic elevation.");
        return Ok(());
    }
    if args.as_slice() == [OsString::from("--user-sid")] {
        println!("{}", current_user_sid()?);
        return Ok(());
    }
    // This guard runs before COM initialization and before any HKCU/TSF action.
    match args.as_slice() {
        [cmd, _, flag, sid] if cmd == "--register" && flag == "--expected-user-sid" => {
            guard_user_sid(sid)?
        }
        [cmd, flag, sid] if cmd == "--unregister" && flag == "--expected-user-sid" => {
            guard_user_sid(sid)?
        }
        _ => (),
    }
    let _com = ComApartment::new()?;
    match args.as_slice() {
        [cmd, path, flag, _] if cmd == "--register" && flag == "--expected-user-sid" => register(Path::new(path)),
        [cmd, flag, _] if cmd == "--unregister" && flag == "--expected-user-sid" => unregister(),
        [cmd, path] if cmd == "--register" => register(Path::new(path)),
        [cmd, path] if cmd == "--probe" => probe(Path::new(path), false),
        [cmd, path] if cmd == "--probe-activate" => probe(Path::new(path), true),
        [cmd, path] if cmd == "--activate-session" => activate_session(Path::new(path)),
        [cmd, path] if cmd == "--restore-session" => restore_session(Path::new(path)),
        [cmd, new, old, backup] if cmd == "--upgrade-dll" => upgrade_dll(Path::new(new), Path::new(old), Path::new(backup)),
        [cmd, backup] if cmd == "--rollback-dll" => rollback_dll(Path::new(backup)),
        [cmd] if cmd == "--unregister" => unregister(),
        [cmd] if cmd == "--enable" => enable(),
        [cmd] if cmd == "--status" => status().and_then(|_| hot_status()),
        [cmd, path] if cmd == "--hot-switch" => hot_switch(Path::new(path)),
        [cmd] if cmd == "--hot-status" => hot_status(),
        _ => Err("Usage: clay-registrar --register <dll-path> | --unregister [--expected-user-sid <hex>] | --status | --probe <dll-path>".into()),
    }
}

fn main() {
    if let Err(e) = run() {
        eprintln!("Clay registrar: {e}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_non_pe() {
        assert!(validate_dll(b"not a DLL").is_err());
    }
    #[test]
    fn expected_pointer_requires_exact_canonical_path() {
        assert!(expect_path(
            Path::new(r"C:\Clay\0.2.0\clay_tip.dll"),
            Path::new(r"C:\Clay\0.2.0\clay_tip.dll")
        )
        .is_ok());
        assert!(expect_path(
            Path::new(r"C:\Clay\0.2.1\clay_tip.dll"),
            Path::new(r"C:\Clay\0.2.0\clay_tip.dll")
        )
        .is_err());
    }
    #[test]
    fn upgrade_backup_rejects_wrong_identity_user_and_unknown_fields() {
        let mut backup = DllUpgradeBackup {
            schema: 1,
            purpose: "clay-ime-dll-pointer-upgrade".into(),
            clsid: format!("{SERVICE:?}"),
            profile_guid: format!("{PROFILE:?}"),
            langid: LANG,
            user_sid_hex: "user-a".into(),
            old_value: r"C:\old.dll".into(),
            old_canonical: r"C:\old.dll".into(),
            new_canonical: r"C:\new.dll".into(),
            threading_model: "Apartment".into(),
        };
        assert!(backup
            .validate("user-b")
            .unwrap_err()
            .to_string()
            .contains("different Windows user SID"));
        backup.schema = 99;
        assert!(backup
            .validate("user-a")
            .unwrap_err()
            .to_string()
            .contains("protocol/identity"));
        let mut json = serde_json::to_value(&backup).unwrap();
        json.as_object_mut()
            .unwrap()
            .insert("activation_flags".into(), serde_json::json!(0x40));
        assert!(serde_json::from_value::<DllUpgradeBackup>(json).is_err());
    }
    #[test]
    fn current_sid_is_stable_and_well_formed() {
        let a = current_user_sid().unwrap();
        assert_eq!(a, current_user_sid().unwrap());
        assert!(a.len() >= 16 && a.len() % 2 == 0 && a.bytes().all(|c| c.is_ascii_hexdigit()));
    }
    #[test]
    fn installer_sid_guard_rejects_bad_and_different_user() {
        let sid = "01050000000000051500000012345678";
        assert!(compare_user_sid(sid, sid).is_ok());
        assert!(compare_user_sid(&sid.to_uppercase(), sid).is_ok());
        assert!(compare_user_sid(sid, "01050000000000051500000087654321").is_err());
        assert!(compare_user_sid("not-a-sid", sid).is_err());
        assert!(compare_user_sid("", sid).is_err());
    }
    #[test]
    fn snapshot_guids_roundtrip_and_reject_bad_values() {
        let mut p = TF_INPUTPROCESSORPROFILE::default();
        p.dwProfileType = TF_PROFILETYPE_INPUTPROCESSOR;
        p.langid = LANG;
        p.clsid = SERVICE;
        p.guidProfile = PROFILE;
        p.catid = GUID_TFCAT_TIP_KEYBOARD;
        let snapshot = SessionSnapshot::capture(&p);
        assert_eq!(snapshot.validate().unwrap(), (SERVICE, PROFILE));
        assert!(parse_guid("not-a-guid").is_err());
        let mut bad = snapshot;
        bad.profile_type = 42;
        assert!(bad.validate().is_err());
    }
    #[test]
    fn keyboard_snapshot_requires_null_guids_and_layout() {
        let mut p = TF_INPUTPROCESSORPROFILE::default();
        p.dwProfileType = TF_PROFILETYPE_KEYBOARDLAYOUT;
        p.langid = 0x0409;
        p.catid = GUID_TFCAT_TIP_KEYBOARD;
        assert!(SessionSnapshot::capture(&p).validate().is_err());
        p.hkl = windows::Win32::UI::Input::KeyboardAndMouse::HKL(0x04090409usize as *mut _);
        assert!(SessionSnapshot::capture(&p).validate().is_ok());
    }
    #[test]
    fn validates_x64_dll_header() {
        let mut bytes = vec![0; 0x98];
        bytes[..2].copy_from_slice(b"MZ");
        bytes[0x3c..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        bytes[0x80..0x84].copy_from_slice(b"PE\0\0");
        bytes[0x84..0x86].copy_from_slice(&0x8664u16.to_le_bytes());
        bytes[0x96..0x98].copy_from_slice(&0x2000u16.to_le_bytes());
        assert!(validate_dll(&bytes).is_ok());
        bytes[0x96..0x98].fill(0);
        assert!(validate_dll(&bytes).is_err());
    }
}
