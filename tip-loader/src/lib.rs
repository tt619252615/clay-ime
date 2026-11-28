//! Hot-update loader for the Clay input method (`clay_tip_loader.dll`).
//!
//! Registered once as the input method's COM server in place of clay_tip.dll.
//! Each activation loads the real input method from the DLL named in
//! `HKCU\Software\ClayIME\HotTip` (value `Dll`; default: the clay_tip.dll next
//! to this loader) and forwards TSF activation to it.
//!
//! `clay-registrar --hot-switch` points `Dll` at a new package and increments
//! `Generation`. Every thread running Clay checks `Generation` once a second
//! and, as soon as nothing is being typed or translated there, deactivates the
//! old input method and activates the new one with the same thread manager and
//! client id. Running applications pick up a new build without a restart.
//!
//! A loaded DLL is never unloaded (its threads and window classes may outlive
//! its COM objects), so each update costs an old process a few MB until it
//! exits. Elevated processes ignore the per-user pointer and always use the
//! DLL next to the loader.
#![allow(non_snake_case)]

use std::{
    cell::RefCell,
    ffi::{c_void, OsString},
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
    rc::{Rc, Weak},
    sync::{
        atomic::{AtomicUsize, Ordering},
        OnceLock,
    },
};
use windows::{
    core::{implement, Error, IUnknown, Interface, Ref, Result, BOOL, GUID, HRESULT},
    Win32::{
        Foundation::{
            CLASS_E_CLASSNOTAVAILABLE, CLASS_E_NOAGGREGATION, E_FAIL, E_POINTER, LPARAM, S_FALSE,
            WPARAM,
        },
        System::Com::{IClassFactory, IClassFactory_Impl},
        UI::TextServices::*,
    },
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, GetLastError, HANDLE, HMODULE, HWND, LRESULT},
    Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY},
    System::{
        LibraryLoader::{
            GetModuleFileNameW, GetModuleHandleExW, GetProcAddress, LoadLibraryExW,
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_PIN,
            LOAD_LIBRARY_SEARCH_DEFAULT_DIRS, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR,
        },
        Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RRF_RT_REG_SZ},
        Threading::{GetCurrentProcess, OpenProcessToken},
    },
    UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, KillTimer, RegisterClassW, SetTimer,
        HWND_MESSAGE, WNDCLASSW,
    },
};

pub const CLSID_CLAY: GUID = GUID::from_u128(0xb8d7a560_7e4f_4aa8_9cf4_68a214e1f715);
const POINTER_KEY: &str = "Software\\ClayIME\\HotTip";
const TIP_DLL: &str = "clay_tip.dll";
const CHECK_MS: u32 = 1000;

static OBJECTS: AtomicUsize = AtomicUsize::new(0);
static LOCKS: AtomicUsize = AtomicUsize::new(0);
struct ObjectCount;
impl ObjectCount {
    fn new() -> Self {
        OBJECTS.fetch_add(1, Ordering::SeqCst);
        Self
    }
}
impl Drop for ObjectCount {
    fn drop(&mut self) {
        OBJECTS.fetch_sub(1, Ordering::SeqCst);
    }
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(Some(0)).collect()
}

/// This DLL, pinned: its thread-locals and timer callbacks must never outlive
/// the code, and the input methods it loads are never unloaded either.
fn this_module() -> HMODULE {
    static PINNED: OnceLock<usize> = OnceLock::new();
    *PINNED.get_or_init(|| {
        let mut module = std::ptr::null_mut();
        unsafe {
            GetModuleHandleExW(
                GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_PIN,
                this_module as *const () as *const u16,
                &mut module,
            );
        }
        module as usize
    }) as HMODULE
}

/// Package folder name (the version), never the full path or any input.
fn version_of(dll: &Path) -> String {
    dll.parent()
        .and_then(Path::file_name)
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Rare events only (activation failures, swaps), appended to the same file
/// the input method writes.
fn log(code: &str, detail: &str) {
    use std::io::Write;
    let Some(base) = std::env::var_os("LOCALAPPDATA") else {
        return;
    };
    let folder = PathBuf::from(base).join("ClayIME");
    let _ = std::fs::create_dir_all(&folder);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(folder.join("diagnostics.log"))
    {
        let _ = writeln!(
            file,
            "{now} pid={} loader_{code} {detail}",
            std::process::id()
        );
    }
}

fn read_dword(name: &str) -> Option<u32> {
    let (key, name) = (wide(POINTER_KEY), wide(name));
    let mut value = 0u32;
    let mut size = std::mem::size_of::<u32>() as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            &mut value as *mut u32 as *mut c_void,
            &mut size,
        )
    };
    (status == 0).then_some(value)
}

fn read_path(name: &str) -> Option<PathBuf> {
    let (key, name) = (wide(POINTER_KEY), wide(name));
    let mut buffer = vec![0u16; 2048];
    let mut size = (buffer.len() * 2) as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buffer.as_mut_ptr() as *mut c_void,
            &mut size,
        )
    };
    if status != 0 {
        return None;
    }
    let len = buffer.iter().position(|c| *c == 0).unwrap_or(0);
    (len > 0).then(|| PathBuf::from(OsString::from_wide(&buffer[..len])))
}

/// An elevated process must not load a DLL that a normal process can choose
/// through HKCU. Fails closed.
fn elevated() -> bool {
    static ELEVATED: OnceLock<bool> = OnceLock::new();
    *ELEVATED.get_or_init(|| unsafe {
        let mut token: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return true;
        }
        let mut elevation = TOKEN_ELEVATION { TokenIsElevated: 0 };
        let mut size = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            &mut elevation as *mut TOKEN_ELEVATION as *mut c_void,
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut size,
        ) != 0;
        CloseHandle(token);
        !ok || elevation.TokenIsElevated != 0
    })
}

fn loader_folder() -> Option<PathBuf> {
    let mut buffer = vec![0u16; 2048];
    let len = unsafe { GetModuleFileNameW(this_module(), buffer.as_mut_ptr(), buffer.len() as u32) }
        as usize;
    if len == 0 || len >= buffer.len() {
        return None;
    }
    PathBuf::from(OsString::from_wide(&buffer[..len]))
        .parent()
        .map(Path::to_path_buf)
}

/// The input method shipped in the same package as this loader.
fn bundled() -> Option<PathBuf> {
    loader_folder()
        .map(|folder| folder.join(TIP_DLL))
        .filter(|dll| dll.is_file())
}

fn usable(dll: &Path) -> bool {
    dll.is_absolute()
        && dll
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case(TIP_DLL))
        && dll.is_file()
}

/// The input method to run now, and the pointer generation it came from.
fn target() -> Option<(PathBuf, u32)> {
    let generation = read_dword("Generation").unwrap_or(0);
    let hot = if elevated() {
        None
    } else {
        read_path("Dll").filter(|dll| usable(dll))
    };
    hot.or_else(bundled).map(|dll| (dll, generation))
}

type GetClassObject =
    unsafe extern "system" fn(*const GUID, *const GUID, *mut *mut c_void) -> HRESULT;
/// Exported by clay_tip.dll: is this thread composing, translating or showing
/// a card? Older builds lack it; the TSF composition check still applies.
type BusyProbe = unsafe extern "system" fn() -> BOOL;

struct Inner {
    tip: ITfTextInputProcessorEx,
    dll: PathBuf,
    generation: u32,
    busy: Option<BusyProbe>,
}

/// Load `dll` (never freed, see the module notes) and create its input method.
fn create(dll: &Path) -> Result<(ITfTextInputProcessorEx, Option<BusyProbe>)> {
    let path: Vec<u16> = dll.as_os_str().encode_wide().chain(Some(0)).collect();
    let module = unsafe {
        LoadLibraryExW(
            path.as_ptr(),
            std::ptr::null_mut(),
            LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS,
        )
    };
    if module.is_null() {
        let code = unsafe { GetLastError() };
        log("load_failed", &format!("{} error={code}", version_of(dll)));
        return Err(E_FAIL.into());
    }
    let entry = unsafe { GetProcAddress(module, b"DllGetClassObject\0".as_ptr()) }
        .ok_or_else(|| Error::from(E_FAIL))?;
    let get_class_object: GetClassObject = unsafe { std::mem::transmute(entry) };
    let busy = unsafe { GetProcAddress(module, b"ClayTipBusy\0".as_ptr()) }
        .map(|probe| unsafe { std::mem::transmute::<_, BusyProbe>(probe) });
    let mut raw = std::ptr::null_mut();
    unsafe { get_class_object(&CLSID_CLAY, &IClassFactory::IID, &mut raw) }.ok()?;
    let factory = unsafe { IClassFactory::from_raw(raw) };
    let mut tip = std::ptr::null_mut();
    unsafe {
        (Interface::vtable(&factory).CreateInstance)(
            factory.as_raw(),
            std::ptr::null_mut(),
            &ITfTextInputProcessorEx::IID,
            &mut tip,
        )
    }
    .ok()?;
    Ok((unsafe { ITfTextInputProcessorEx::from_raw(tip) }, busy))
}

fn start(
    manager: &ITfThreadMgr,
    tid: u32,
    flags: u32,
    dll: &Path,
    generation: u32,
) -> Result<Inner> {
    let (tip, busy) = create(dll)?;
    unsafe { tip.ActivateEx(manager, tid, flags) }?;
    Ok(Inner {
        tip,
        dll: dll.to_path_buf(),
        generation,
        busy,
    })
}

/// Text being composed in the focused context (any input method's).
fn composing(manager: &ITfThreadMgr) -> bool {
    unsafe {
        let Ok(document) = manager.GetFocus() else {
            return false;
        };
        let Ok(context) = document.GetTop() else {
            return false;
        };
        let Ok(compositions) = context.cast::<ITfContextComposition>() else {
            return false;
        };
        let Ok(list) = compositions.EnumCompositions() else {
            return false;
        };
        let mut views = [None];
        let mut fetched = 0u32;
        let _ = list.Next(&mut views, &mut fetched);
        fetched > 0
    }
}

#[derive(Default)]
struct State {
    manager: Option<ITfThreadMgr>,
    tid: u32,
    flags: u32,
    inner: Option<Inner>,
    /// Message-only window whose timer checks for updates (0: none).
    window: usize,
}

thread_local! {
    static LOADERS: RefCell<Vec<(usize, Weak<RefCell<State>>)>> = const { RefCell::new(Vec::new()) };
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    msg: u32,
    wparam: windows_sys::Win32::Foundation::WPARAM,
    lparam: windows_sys::Win32::Foundation::LPARAM,
) -> LRESULT {
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

/// A real (message-only) window: a NULL-window thread timer is dropped by
/// message loops that filter thread messages.
fn create_window() -> HWND {
    static CLASS: OnceLock<u16> = OnceLock::new();
    let class = wide("ClayTipLoaderWindow");
    let module = this_module();
    unsafe {
        let atom = *CLASS.get_or_init(|| {
            let mut wc: WNDCLASSW = std::mem::zeroed();
            wc.lpfnWndProc = Some(window_proc);
            wc.hInstance = module;
            wc.lpszClassName = class.as_ptr();
            RegisterClassW(&wc)
        });
        if atom == 0 {
            return std::ptr::null_mut();
        }
        CreateWindowExW(
            0,
            class.as_ptr(),
            std::ptr::null(),
            0,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            std::ptr::null_mut(),
            module,
            std::ptr::null(),
        )
    }
}

unsafe extern "system" fn tick(hwnd: HWND, _msg: u32, _id: usize, _time: u32) {
    // Never unwind into the host application's message loop.
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let state = LOADERS.with(|loaders| {
            loaders.try_borrow().ok().and_then(|loaders| {
                loaders
                    .iter()
                    .find(|(window, _)| *window == hwnd as usize)
                    .and_then(|(_, state)| state.upgrade())
            })
        });
        if let Some(state) = state {
            check_update(&state);
        }
    }));
}

/// Swap to the DLL the pointer names now, once the thread is idle.
fn check_update(state: &Rc<RefCell<State>>) {
    let generation = read_dword("Generation").unwrap_or(0);
    let (manager, tid, flags, busy) = {
        let Ok(s) = state.try_borrow() else {
            return;
        };
        let (Some(manager), Some(inner)) = (s.manager.clone(), s.inner.as_ref()) else {
            return;
        };
        if inner.generation == generation {
            return;
        }
        (manager, s.tid, s.flags, inner.busy)
    };
    // Never pull the DLL out from under a draft, a translation or a card:
    // try again next second.
    if busy.is_some_and(|probe| unsafe { probe() }.as_bool()) || composing(&manager) {
        return;
    }
    let Some((dll, generation)) = target() else {
        return;
    };
    let Some(old) = state.try_borrow_mut().ok().and_then(|mut s| s.inner.take()) else {
        return;
    };
    if old.dll == dll {
        // Already running it (elevated process, or a rollback to this build).
        state.borrow_mut().inner = Some(Inner { generation, ..old });
        return;
    }
    let from = version_of(&old.dll);
    let _ = unsafe { old.tip.Deactivate() };
    let inner = match start(&manager, tid, flags, &dll, generation) {
        Ok(inner) => {
            log(
                "hot_update_applied",
                &format!("{from} -> {}", version_of(&dll)),
            );
            Some(inner)
        }
        Err(error) => {
            log(
                "hot_update_failed",
                &format!("{from} -> {} {:08X}", version_of(&dll), error.code().0),
            );
            // Keep typing on the old build; this generation is not retried.
            match unsafe { old.tip.ActivateEx(&manager, tid, flags) } {
                Ok(()) => Some(Inner { generation, ..old }),
                Err(_) => None,
            }
        }
    };
    if let Ok(mut s) = state.try_borrow_mut() {
        s.inner = inner;
    }
}

fn deactivate(state: &Rc<RefCell<State>>) -> Result<()> {
    let (inner, window) = {
        let mut s = state
            .try_borrow_mut()
            .map_err(|_| Error::from(TF_E_LOCKED))?;
        s.manager = None;
        (s.inner.take(), std::mem::take(&mut s.window))
    };
    if window != 0 {
        unsafe {
            KillTimer(window as HWND, 1);
            DestroyWindow(window as HWND);
        }
        LOADERS.with(|loaders| {
            if let Ok(mut loaders) = loaders.try_borrow_mut() {
                loaders.retain(|(w, state)| *w != window && state.strong_count() > 0);
            }
        });
    }
    match inner {
        Some(inner) => unsafe { inner.tip.Deactivate() },
        None => Ok(()),
    }
}

#[implement(ITfTextInputProcessorEx, ITfDisplayAttributeProvider, ITfKeyEventSink)]
struct Loader {
    state: Rc<RefCell<State>>,
    _count: ObjectCount,
}

impl ITfTextInputProcessor_Impl for Loader_Impl {
    fn Activate(&self, ptim: Ref<'_, ITfThreadMgr>, tid: u32) -> Result<()> {
        self.ActivateEx(ptim, tid, 0)
    }
    fn Deactivate(&self) -> Result<()> {
        deactivate(&self.state)
    }
}

impl ITfTextInputProcessorEx_Impl for Loader_Impl {
    fn ActivateEx(&self, ptim: Ref<'_, ITfThreadMgr>, tid: u32, flags: u32) -> Result<()> {
        deactivate(&self.state)?;
        let manager = ptim.as_ref().ok_or_else(|| Error::from(E_POINTER))?.clone();
        let (dll, generation) = target().ok_or_else(|| Error::from(CLASS_E_CLASSNOTAVAILABLE))?;
        let inner = match start(&manager, tid, flags, &dll, generation) {
            Ok(inner) => inner,
            Err(error) => {
                log(
                    "activate_failed",
                    &format!("{} {:08X}", version_of(&dll), error.code().0),
                );
                // A broken update must not take the keyboard away: fall back
                // to the build shipped with this loader.
                let fallback = bundled().filter(|bundled| *bundled != dll).ok_or(error)?;
                start(&manager, tid, flags, &fallback, generation)?
            }
        };
        let mut window = create_window();
        if !window.is_null() && unsafe { SetTimer(window, 1, CHECK_MS, Some(tick)) } == 0 {
            unsafe {
                DestroyWindow(window);
            }
            window = std::ptr::null_mut();
        }
        if !window.is_null() {
            LOADERS.with(|loaders| {
                loaders
                    .borrow_mut()
                    .push((window as usize, Rc::downgrade(&self.state)));
            });
        }
        let mut s = self
            .state
            .try_borrow_mut()
            .map_err(|_| Error::from(TF_E_LOCKED))?;
        s.manager = Some(manager);
        s.tid = tid;
        s.flags = flags;
        s.inner = Some(inner);
        s.window = window as usize;
        Ok(())
    }
}

/// TSF also creates the class just to read display attributes (underline).
fn provider(state: &Rc<RefCell<State>>) -> Result<ITfDisplayAttributeProvider> {
    let running = state
        .try_borrow()
        .ok()
        .and_then(|s| s.inner.as_ref().map(|inner| inner.tip.clone()));
    let tip = match running {
        Some(tip) => tip,
        None => {
            let (dll, _) = target().ok_or_else(|| Error::from(CLASS_E_CLASSNOTAVAILABLE))?;
            create(&dll)?.0
        }
    };
    tip.cast()
}

impl ITfDisplayAttributeProvider_Impl for Loader_Impl {
    fn EnumDisplayAttributeInfo(&self) -> Result<IEnumTfDisplayAttributeInfo> {
        unsafe { provider(&self.state)?.EnumDisplayAttributeInfo() }
    }
    fn GetDisplayAttributeInfo(&self, guid: *const GUID) -> Result<ITfDisplayAttributeInfo> {
        unsafe { provider(&self.state)?.GetDisplayAttributeInfo(guid) }
    }
}

/// TSF talks to the key sink the input method advises itself; this forwarding
/// copy only exists so the object answers like a TIP (registrar probe).
fn key_sink(state: &Rc<RefCell<State>>) -> Option<ITfKeyEventSink> {
    state
        .try_borrow()
        .ok()
        .and_then(|s| s.inner.as_ref().and_then(|inner| inner.tip.cast().ok()))
}

impl ITfKeyEventSink_Impl for Loader_Impl {
    fn OnSetFocus(&self, foreground: BOOL) -> Result<()> {
        match key_sink(&self.state) {
            Some(sink) => unsafe { sink.OnSetFocus(foreground.as_bool()) },
            None => Ok(()),
        }
    }
    fn OnTestKeyDown(&self, context: Ref<'_, ITfContext>, w: WPARAM, l: LPARAM) -> Result<BOOL> {
        match key_sink(&self.state) {
            Some(sink) => unsafe { sink.OnTestKeyDown(context.as_ref(), w, l) },
            None => Ok(false.into()),
        }
    }
    fn OnTestKeyUp(&self, context: Ref<'_, ITfContext>, w: WPARAM, l: LPARAM) -> Result<BOOL> {
        match key_sink(&self.state) {
            Some(sink) => unsafe { sink.OnTestKeyUp(context.as_ref(), w, l) },
            None => Ok(false.into()),
        }
    }
    fn OnKeyDown(&self, context: Ref<'_, ITfContext>, w: WPARAM, l: LPARAM) -> Result<BOOL> {
        match key_sink(&self.state) {
            Some(sink) => unsafe { sink.OnKeyDown(context.as_ref(), w, l) },
            None => Ok(false.into()),
        }
    }
    fn OnKeyUp(&self, context: Ref<'_, ITfContext>, w: WPARAM, l: LPARAM) -> Result<BOOL> {
        match key_sink(&self.state) {
            Some(sink) => unsafe { sink.OnKeyUp(context.as_ref(), w, l) },
            None => Ok(false.into()),
        }
    }
    fn OnPreservedKey(&self, context: Ref<'_, ITfContext>, guid: *const GUID) -> Result<BOOL> {
        match key_sink(&self.state) {
            Some(sink) => unsafe { sink.OnPreservedKey(context.as_ref(), guid) },
            None => Ok(false.into()),
        }
    }
}

#[implement(IClassFactory)]
struct Factory {
    _count: ObjectCount,
}

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(
        &self,
        outer: Ref<'_, IUnknown>,
        iid: *const GUID,
        out: *mut *mut c_void,
    ) -> Result<()> {
        if out.is_null() || iid.is_null() {
            return Err(E_POINTER.into());
        }
        unsafe {
            *out = std::ptr::null_mut();
        }
        if outer.is_some() {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        this_module();
        let loader: ITfTextInputProcessorEx = Loader {
            state: Rc::new(RefCell::new(State::default())),
            _count: ObjectCount::new(),
        }
        .into();
        unsafe { loader.query(iid, out).ok() }
    }
    fn LockServer(&self, lock: BOOL) -> Result<()> {
        if lock.as_bool() {
            LOCKS.fetch_add(1, Ordering::SeqCst);
        } else {
            let mut current = LOCKS.load(Ordering::SeqCst);
            while current > 0 {
                match LOCKS.compare_exchange(
                    current,
                    current - 1,
                    Ordering::SeqCst,
                    Ordering::SeqCst,
                ) {
                    Ok(_) => break,
                    Err(actual) => current = actual,
                }
            }
        }
        Ok(())
    }
}

/// Standard COM class-factory export.
///
/// # Safety
/// Non-null GUID pointers must be readable, and `out` must point to writable
/// pointer storage. The caller owns and must release a successful COM result.
#[no_mangle]
pub unsafe extern "system" fn DllGetClassObject(
    clsid: *const GUID,
    iid: *const GUID,
    out: *mut *mut c_void,
) -> HRESULT {
    if clsid.is_null() || iid.is_null() || out.is_null() {
        return E_POINTER;
    }
    *out = std::ptr::null_mut();
    if *clsid != CLSID_CLAY {
        return CLASS_E_CLASSNOTAVAILABLE;
    }
    let factory: IClassFactory = Factory {
        _count: ObjectCount::new(),
    }
    .into();
    factory.query(iid, out)
}

/// Never: this module is pinned (see `this_module`).
#[no_mangle]
pub extern "system" fn DllCanUnloadNow() -> HRESULT {
    S_FALSE
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_an_absolute_clay_tip_dll_is_loaded() {
        assert!(!usable(Path::new(r"clay_tip.dll")));
        assert!(!usable(Path::new(r"C:\clay\0.3.0\clay_tip_loader.dll")));
        assert!(!usable(Path::new(r"C:\clay\0.3.0\evil.dll")));
        assert_eq!(
            version_of(Path::new(r"C:\clay\dist\native\0.3.1\clay_tip.dll")),
            "0.3.1"
        );
    }
}
