use clay_translation_client::Target;
use std::{
    path::PathBuf,
    sync::mpsc,
    time::{Duration, Instant},
};
use windows_sys::Win32::System::LibraryLoader::{
    GetModuleFileNameW, GetModuleHandleExW, GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS,
    GET_MODULE_HANDLE_EX_FLAG_PIN,
};

/// Ollama keeps a model loaded for `keep_alive` (5 min); do not re-warm sooner.
const WARM_INTERVAL: Duration = Duration::from_secs(240);
/// Someone who translated this recently is likely to translate the next draft.
const RECENT_USE: Duration = Duration::from_secs(15 * 60);

/// Language a draft (or just-typed Chinese) is translated into: Ctrl+Enter
/// English, Ctrl+Shift+Enter Japanese.
pub fn draft_target(shift: bool) -> Target {
    if shift {
        Target::Japanese
    } else {
        Target::English
    }
}
/// The key that asks for `target` again, shown in retry hints.
pub fn draft_shortcut(target: Target) -> &'static str {
    if target == Target::Japanese {
        "Ctrl+Shift+Enter"
    } else {
        "Ctrl+Enter"
    }
}
/// Same for selected text: Ctrl+Alt+T goes between Chinese and English, adding
/// Shift asks for Japanese.
pub fn selection_shortcut(target: Target) -> &'static str {
    if target == Target::Japanese {
        "Ctrl+Alt+Shift+T"
    } else {
        "Ctrl+Alt+T"
    }
}
pub fn language_name(target: Target) -> &'static str {
    match target {
        Target::English => "英文",
        Target::Chinese => "中文",
        Target::Japanese => "日文",
    }
}

pub struct TranslationWorker {
    pending: Option<(u64, clay_translation_client::TranslationJob)>,
    warmed: Option<Instant>,
    used: Option<Instant>,
}

impl TranslationWorker {
    pub fn new() -> Self {
        Self {
            pending: None,
            warmed: None,
            used: None,
        }
    }
    /// Fire-and-forget model load. Sends no user text; failures are ignored
    /// here and reported by the real translation request instead.
    pub fn warm_up(&mut self) {
        if self.warmed.is_some_and(|at| at.elapsed() < WARM_INTERVAL) {
            return;
        }
        if let Ok(worker) = Self::worker_path() {
            self.warmed = Some(Instant::now());
            clay_translation_client::warm_up(worker);
        }
    }
    /// A new draft starts: keep the model loaded while the user is translating
    /// (a request in the last 15 minutes), so Ctrl+Enter does not also pay the
    /// load time. Never loads the model for someone who only types Chinese.
    pub fn keep_warm(&mut self) {
        if self.used.is_some_and(|at| at.elapsed() < RECENT_USE) {
            self.warm_up();
        }
    }
    pub fn start(&mut self, generation: u64, text: String, target: Target) -> Result<(), String> {
        let worker = Self::worker_path()?;
        self.warmed = Some(Instant::now());
        self.used = self.warmed;
        self.pending = Some((
            generation,
            clay_translation_client::start_to(worker, generation, text, target),
        ));
        Ok(())
    }
    fn worker_path() -> Result<PathBuf, String> {
        // Address identifies THIS module, not the foreground application exe.
        let mut module = std::ptr::null_mut();
        // A worker may outlive a COM object or profile activation. Pin this DLL
        // for process lifetime rather than allow code to unload under a thread.
        let ok = unsafe {
            GetModuleHandleExW(
                GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_PIN,
                Self::new as *const () as *const u16,
                &mut module,
            )
        };
        if ok == 0 {
            return Err("无法定位输入法 DLL".into());
        }
        let mut buffer = vec![0u16; 32768];
        let len = unsafe { GetModuleFileNameW(module, buffer.as_mut_ptr(), buffer.len() as u32) }
            as usize;
        if len == 0 || len >= buffer.len() {
            return Err("无法读取输入法安装路径".into());
        }
        let dll = PathBuf::from(String::from_utf16_lossy(&buffer[..len]));
        let worker = dll
            .parent()
            .ok_or("输入法目录缺失")?
            .join("clay-translate.exe");
        if !worker.is_file() {
            return Err("缺少 clay-translate.exe，请重新安装完整输入法包".into());
        }
        Ok(worker)
    }
    pub fn poll(&mut self) -> Option<(u64, Result<String, String>)> {
        let (generation, receiver) = self.pending.as_ref()?;
        let generation = *generation;
        match receiver.try_recv() {
            Ok(result) => {
                self.pending = None;
                Some((result.id, result.result))
            }
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => {
                self.pending = None;
                Some((
                    generation,
                    Err("后台翻译线程已退出；中文已保留，请重试或取消".into()),
                ))
            }
        }
    }
    pub fn cancel(&mut self) {
        self.pending = None;
    }
}
