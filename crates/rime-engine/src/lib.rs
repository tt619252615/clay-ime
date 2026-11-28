//! A narrow, thread-affine wrapper around the versioned librime 1.x C ABI.
//! The exact upstream header is retained at `vendor/rime/rime_api.h` (1.17.0).
//! This library does not implement TSF; its caller owns the native composition.
use libloading::Library;
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::marker::PhantomData;
use std::mem::size_of;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Mutex, MutexGuard};

static RUNTIME: Mutex<Option<Runtime>> = Mutex::new(None);
type Bool = c_int;
type SessionId = usize;
type UnusedFn = Option<unsafe extern "C" fn()>;

#[repr(C)]
struct Traits {
    data_size: c_int,
    shared_data_dir: *const c_char,
    user_data_dir: *const c_char,
    distribution_name: *const c_char,
    distribution_code_name: *const c_char,
    distribution_version: *const c_char,
    app_name: *const c_char,
    modules: *const *const c_char,
    min_log_level: c_int,
    log_dir: *const c_char,
    prebuilt_data_dir: *const c_char,
    staging_dir: *const c_char,
}
#[repr(C)]
#[derive(Default)]
struct Composition {
    length: c_int,
    cursor_pos: c_int,
    sel_start: c_int,
    sel_end: c_int,
    preedit: *mut c_char,
}
#[repr(C)]
struct RawCandidate {
    text: *mut c_char,
    comment: *mut c_char,
    reserved: *mut c_void,
}
#[repr(C)]
#[derive(Default)]
struct Menu {
    page_size: c_int,
    page_no: c_int,
    is_last_page: Bool,
    highlighted_candidate_index: c_int,
    num_candidates: c_int,
    candidates: *mut RawCandidate,
    select_keys: *mut c_char,
}
#[repr(C)]
#[derive(Default)]
struct RawContext {
    data_size: c_int,
    composition: Composition,
    menu: Menu,
    commit_text_preview: *mut c_char,
    select_labels: *mut *mut c_char,
}
#[repr(C)]
#[derive(Default)]
struct RawCommit {
    data_size: c_int,
    text: *mut c_char,
}

// Exact RimeApi prefix through select_schema. Unused slots retain pointer width
// and ordering, and are never called. We check data_size before taking a reference.
#[repr(C)]
struct Api {
    data_size: c_int,
    setup: Option<unsafe extern "C" fn(*mut Traits)>,
    set_notification_handler: UnusedFn,
    initialize: Option<unsafe extern "C" fn(*mut Traits)>,
    finalize: Option<unsafe extern "C" fn()>,
    start_maintenance: Option<unsafe extern "C" fn(Bool) -> Bool>,
    is_maintenance_mode: UnusedFn,
    join_maintenance_thread: Option<unsafe extern "C" fn()>,
    deployer_initialize: UnusedFn,
    prebuild: UnusedFn,
    deploy: UnusedFn,
    deploy_schema: Option<unsafe extern "C" fn(*const c_char) -> Bool>,
    deploy_config_file: UnusedFn,
    sync_user_data: UnusedFn,
    create_session: Option<unsafe extern "C" fn() -> SessionId>,
    find_session: UnusedFn,
    destroy_session: Option<unsafe extern "C" fn(SessionId) -> Bool>,
    cleanup_stale_sessions: UnusedFn,
    cleanup_all_sessions: UnusedFn,
    process_key: Option<unsafe extern "C" fn(SessionId, c_int, c_int) -> Bool>,
    commit_composition: Option<unsafe extern "C" fn(SessionId) -> Bool>,
    clear_composition: Option<unsafe extern "C" fn(SessionId)>,
    get_commit: Option<unsafe extern "C" fn(SessionId, *mut RawCommit) -> Bool>,
    free_commit: Option<unsafe extern "C" fn(*mut RawCommit) -> Bool>,
    get_context: Option<unsafe extern "C" fn(SessionId, *mut RawContext) -> Bool>,
    free_context: Option<unsafe extern "C" fn(*mut RawContext) -> Bool>,
    get_status: UnusedFn,
    free_status: UnusedFn,
    set_option: Option<unsafe extern "C" fn(SessionId, *const c_char, Bool)>,
    get_option: UnusedFn,
    set_property: UnusedFn,
    get_property: UnusedFn,
    get_schema_list: UnusedFn,
    free_schema_list: UnusedFn,
    get_current_schema: UnusedFn,
    select_schema: Option<unsafe extern "C" fn(SessionId, *const c_char) -> Bool>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Candidate {
    pub text: String,
    pub comment: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Context {
    pub preedit: String,
    /// UTF-8 byte position, matching the librime ABI; not a UTF-16 TSF offset.
    pub cursor_pos: usize,
    pub selection_start: usize,
    pub selection_end: usize,
    pub candidates: Vec<Candidate>,
    pub highlighted: usize,
    pub page_no: usize,
    pub page_size: usize,
    pub is_last_page: bool,
    pub commit_preview: String,
}

struct Runtime {
    // All API access, initialization/finalization, and DLL unload use RUNTIME.
    _library: Library,
    api: *const Api,
    _strings: Vec<CString>,
    paths: (PathBuf, PathBuf, PathBuf),
    sessions: usize,
}
// The C API table and its backing DLL/strings stay alive under RUNTIME. No raw
// pointers or C-owned context escape the mutex; every C API call is serialized.
unsafe impl Send for Runtime {}

pub struct RimeEngine {
    session: SessionId,
    _thread_affinity: PhantomData<Rc<()>>,
}

fn runtime_lock() -> MutexGuard<'static, Option<Runtime>> {
    RUNTIME
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn cstring(value: &str) -> Result<CString, String> {
    CString::new(value).map_err(|_| "Rime 参数包含 NUL 字符".to_owned())
}
unsafe fn copy_cstr(value: *const c_char) -> String {
    if value.is_null() {
        String::new()
    } else {
        CStr::from_ptr(value).to_string_lossy().into_owned()
    }
}

impl RimeEngine {
    /// Loads a trusted local librime DLL and initializes one session.
    /// Sessions share a process-wide runtime, and every C call is serialized.
    /// Do not initialize librime independently elsewhere in the same process.
    /// First-run deployment blocks; the installer should predeploy the user dir.
    pub fn load(dll: &Path, shared: &Path, user: &Path, schema: &str) -> Result<Self, String> {
        let dll = dll
            .canonicalize()
            .map_err(|e| format!("找不到 librime DLL：{e}"))?;
        let shared = shared
            .canonicalize()
            .map_err(|e| format!("找不到 Rime 共享数据目录：{e}"))?;
        std::fs::create_dir_all(user).map_err(|e| format!("无法创建 Rime 用户目录：{e}"))?;
        let user = user
            .canonicalize()
            .map_err(|e| format!("无法定位 Rime 用户目录：{e}"))?;
        let schema = cstring(schema)?;
        let mut guard = runtime_lock();
        let paths = (dll, shared, user);
        if let Some(runtime) = guard.as_ref() {
            if runtime.paths != paths {
                return Err("本进程的 Rime 已使用其他数据目录初始化".into());
            }
        } else {
            *guard = Some(Runtime::initialize(paths)?);
        }
        let runtime = guard.as_mut().unwrap();
        unsafe {
            let a = &*runtime.api;
            let session = (a.create_session.unwrap())();
            if session == 0 {
                if runtime.sessions == 0 {
                    (a.finalize.unwrap())();
                    *guard = None;
                }
                return Err("Rime 无法创建会话".into());
            }
            if (a.select_schema.unwrap())(session, schema.as_ptr()) == 0 {
                (a.destroy_session.unwrap())(session);
                if runtime.sessions == 0 {
                    (a.finalize.unwrap())();
                    *guard = None;
                }
                return Err("Rime 拼音方案加载失败；请检查共享数据及部署结果".into());
            }
            (a.set_option.unwrap())(session, c"ascii_mode".as_ptr(), 0);
            (a.set_option.unwrap())(session, c"simplification".as_ptr(), 1);
            runtime.sessions += 1;
            Ok(Self {
                session,
                _thread_affinity: PhantomData,
            })
        }
    }

    /// Keycodes and modifiers use X11/Rime values, NOT Windows VK codes.
    /// ASCII letters map directly; Return=0xff0d, BackSpace=0xff08, Escape=0xff1b.
    pub fn process_key(&mut self, keycode: i32, modifiers: i32) -> bool {
        let guard = runtime_lock();
        let a = unsafe { &*guard.as_ref().unwrap().api };
        unsafe { (a.process_key.unwrap())(self.session, keycode, modifiers) != 0 }
    }
    pub fn clear_composition(&mut self) {
        let guard = runtime_lock();
        let a = unsafe { &*guard.as_ref().unwrap().api };
        unsafe {
            (a.clear_composition.unwrap())(self.session);
        }
    }
    pub fn commit_composition(&mut self) -> bool {
        let guard = runtime_lock();
        let a = unsafe { &*guard.as_ref().unwrap().api };
        unsafe { (a.commit_composition.unwrap())(self.session) != 0 }
    }
    pub fn take_commit(&mut self) -> Option<String> {
        let guard = runtime_lock();
        let a = unsafe { &*guard.as_ref().unwrap().api };
        let mut commit = RawCommit {
            data_size: (size_of::<RawCommit>() - size_of::<c_int>()) as c_int,
            ..Default::default()
        };
        unsafe {
            if (a.get_commit.unwrap())(self.session, &mut commit) == 0 {
                return None;
            }
            let text = copy_cstr(commit.text);
            (a.free_commit.unwrap())(&mut commit);
            if text.is_empty() {
                None
            } else {
                Some(text)
            }
        }
    }
    pub fn context(&mut self) -> Result<Context, String> {
        let guard = runtime_lock();
        let a = unsafe { &*guard.as_ref().unwrap().api };
        let mut raw = RawContext {
            data_size: (size_of::<RawContext>() - size_of::<c_int>()) as c_int,
            ..Default::default()
        };
        unsafe {
            if (a.get_context.unwrap())(self.session, &mut raw) == 0 {
                return Err("读取 Rime 上下文失败".into());
            }
            let count = raw.menu.num_candidates.clamp(0, 1000) as usize;
            let candidates = if raw.menu.candidates.is_null() {
                Vec::new()
            } else {
                std::slice::from_raw_parts(raw.menu.candidates, count)
                    .iter()
                    .map(|c| Candidate {
                        text: copy_cstr(c.text),
                        comment: copy_cstr(c.comment),
                    })
                    .collect()
            };
            let context = Context {
                preedit: copy_cstr(raw.composition.preedit),
                cursor_pos: raw.composition.cursor_pos.max(0) as usize,
                selection_start: raw.composition.sel_start.max(0) as usize,
                selection_end: raw.composition.sel_end.max(0) as usize,
                candidates,
                highlighted: raw.menu.highlighted_candidate_index.max(0) as usize,
                page_no: raw.menu.page_no.max(0) as usize,
                page_size: raw.menu.page_size.max(0) as usize,
                is_last_page: raw.menu.is_last_page != 0,
                commit_preview: copy_cstr(raw.commit_text_preview),
            };
            (a.free_context.unwrap())(&mut raw);
            Ok(context)
        }
    }
}

impl Runtime {
    // Called with RUNTIME held, including all setup/maintenance API calls.
    fn initialize(paths: (PathBuf, PathBuf, PathBuf)) -> Result<Self, String> {
        let (dll, shared, user) = (&paths.0, &paths.1, &paths.2);
        // librime takes UTF-8 paths, not Rust's Windows verbatim-path prefix.
        let normalize = |path: &Path| {
            path.to_string_lossy()
                .trim_start_matches(r"\\?\")
                .to_owned()
        };
        let strings = vec![
            cstring(&normalize(&shared))?,
            cstring(&normalize(&user))?,
            cstring("Clay Input")?,
            cstring("clay-ime")?,
            cstring("0.1.0")?,
            cstring("rime.clay")?,
            cstring("")?,
        ];
        let mut traits = Traits {
            data_size: (size_of::<Traits>() - size_of::<c_int>()) as c_int,
            shared_data_dir: strings[0].as_ptr(),
            user_data_dir: strings[1].as_ptr(),
            distribution_name: strings[2].as_ptr(),
            distribution_code_name: strings[3].as_ptr(),
            distribution_version: strings[4].as_ptr(),
            app_name: strings[5].as_ptr(),
            modules: std::ptr::null(),
            min_log_level: 2,
            log_dir: strings[6].as_ptr(),
            prebuilt_data_dir: std::ptr::null(),
            staging_dir: std::ptr::null(),
        };
        unsafe {
            #[cfg(windows)]
            let library: Library = libloading::os::windows::Library::load_with_flags(
                &dll,
                0x00000100 | 0x00001000, // DLL_LOAD_DIR | DEFAULT_DIRS
            )
            .map_err(|e| format!("加载 librime 失败：{e}"))?
            .into();
            #[cfg(not(windows))]
            let library = Library::new(&dll).map_err(|e| format!("加载 librime 失败：{e}"))?;
            let get_api = library
                .get::<unsafe extern "C" fn() -> *const Api>(b"rime_get_api\0")
                .map_err(|e| format!("缺少 rime_get_api：{e}"))?;
            let api = get_api();
            if api.is_null() || (*api).data_size < (size_of::<Api>() - size_of::<c_int>()) as c_int
            {
                return Err("librime API 版本过旧或 ABI 不兼容".into());
            }
            let a = &*api;
            if a.setup.is_none()
                || a.initialize.is_none()
                || a.finalize.is_none()
                || a.start_maintenance.is_none()
                || a.join_maintenance_thread.is_none()
                || a.create_session.is_none()
                || a.destroy_session.is_none()
                || a.process_key.is_none()
                || a.commit_composition.is_none()
                || a.clear_composition.is_none()
                || a.get_commit.is_none()
                || a.free_commit.is_none()
                || a.get_context.is_none()
                || a.free_context.is_none()
                || a.set_option.is_none()
                || a.select_schema.is_none()
            {
                return Err("librime 缺少所需 C API".into());
            }
            (a.setup.unwrap())(&mut traits);
            (a.initialize.unwrap())(&mut traits);
            if (a.start_maintenance.unwrap())(0) != 0 {
                (a.join_maintenance_thread.unwrap())();
            }
            Ok(Self {
                _library: library,
                api,
                _strings: strings,
                paths,
                sessions: 0,
            })
        }
    }
}
impl Drop for RimeEngine {
    fn drop(&mut self) {
        let mut guard = runtime_lock();
        let Some(runtime) = guard.as_mut() else {
            return;
        };
        unsafe {
            let a = &*runtime.api;
            (a.destroy_session.unwrap())(self.session);
            runtime.sessions -= 1;
            if runtime.sessions == 0 {
                (a.finalize.unwrap())();
                // Unload the DLL and its API table while still holding RUNTIME.
                *guard = None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::offset_of;
    #[test]
    #[cfg(target_pointer_width = "64")]
    fn official_x64_abi_layout() {
        assert_eq!(size_of::<Traits>(), 96);
        assert_eq!(size_of::<Composition>(), 24);
        assert_eq!(size_of::<RawCandidate>(), 24);
        assert_eq!(size_of::<Menu>(), 40);
        assert_eq!(size_of::<RawContext>(), 88);
        assert_eq!(size_of::<RawCommit>(), 16);
        assert_eq!(offset_of!(RawContext, composition), 8);
        assert_eq!(offset_of!(RawContext, menu), 32);
        assert_eq!(offset_of!(Api, process_key), 8 + 18 * 8);
        assert_eq!(offset_of!(Api, select_schema), 8 + 34 * 8);
        assert_eq!(size_of::<Api>(), 288);
    }
    #[test]
    fn reject_nul() {
        assert!(cstring("a\0b").is_err());
    }
}
