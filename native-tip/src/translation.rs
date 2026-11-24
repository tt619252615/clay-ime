use std::{path::PathBuf, sync::mpsc};
use windows_sys::Win32::System::LibraryLoader::{
    GetModuleFileNameW, GetModuleHandleExW, GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS,
    GET_MODULE_HANDLE_EX_FLAG_PIN,
};

pub struct TranslationWorker {
    pending: Option<(u64, clay_translation_client::TranslationJob)>,
}

impl TranslationWorker {
    pub fn new() -> Self {
        Self { pending: None }
    }
    pub fn start(&mut self, generation: u64, text: String) -> Result<(), String> {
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
        self.pending = Some((
            generation,
            clay_translation_client::start(worker, generation, text),
        ));
        Ok(())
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
