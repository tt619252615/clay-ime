#![allow(non_snake_case)]

mod candidate_ui;
mod diagnostics;
mod display_attributes;
mod input_mode;
mod keymap;
#[allow(dead_code)] // shared with clay-mascot.exe, which decodes
mod mascot_protocol;
mod rime_bridge;
mod selection;
mod translation;
use rime_bridge::Engine;

use candidate_ui::{CandidateUi, InputMode, UiAction};
use clay_translation_client::Target;
use std::{
    cell::RefCell,
    collections::HashMap,
    ffi::c_void,
    rc::{Rc, Weak},
    sync::atomic::{AtomicUsize, Ordering},
};
use translation::TranslationWorker;
use windows::{
    core::{implement, IUnknown, Interface, Ref, Result, BOOL, GUID, HRESULT},
    Win32::{
        Foundation::{
            CLASS_E_CLASSNOTAVAILABLE, CLASS_E_NOAGGREGATION, E_POINTER, LPARAM, RECT, S_FALSE,
            S_OK, WPARAM,
        },
        System::Com::{IClassFactory, IClassFactory_Impl},
        UI::{
            Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL, VK_MENU, VK_SHIFT},
            TextServices::*,
        },
    },
};
use windows_core::IUnknownImpl;
use windows_sys::Win32::UI::WindowsAndMessaging::{KillTimer, SetTimer};

pub const CLSID_CLAY: GUID = GUID::from_u128(0xb8d7a560_7e4f_4aa8_9cf4_68a214e1f715);
pub const PROFILE_CLAY: GUID = GUID::from_u128(0x54df4125_6c30_4b0f_a5b2_9c29d41aa793);
const GUID_TOGGLE_NORMAL: GUID = GUID::from_u128(0x3ef0c840_ea6d_4593_9fc6_37d610c8472f);
fn normal_preserved_key() -> TF_PRESERVEDKEY {
    TF_PRESERVEDKEY {
        uVKey: 32,
        uModifiers: TF_MOD_CONTROL,
    }
}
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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Mode {
    #[default]
    Chinese,
    English,
    Translate,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum NormalMode {
    #[default]
    Chinese,
    English,
}
impl NormalMode {
    fn mode(self) -> Mode {
        match self {
            Self::Chinese => Mode::Chinese,
            Self::English => Mode::English,
        }
    }
    fn toggled(self) -> Self {
        match self {
            Self::Chinese => Self::English,
            Self::English => Self::Chinese,
        }
    }
}
impl Mode {
    fn ui(self) -> InputMode {
        match self {
            Self::Chinese => InputMode::Chinese,
            Self::English => InputMode::English,
            Self::Translate => InputMode::Translate,
        }
    }
}
#[derive(Clone, Copy)]
struct ShiftTap {
    key: u16,
    since_ms: u64,
    context: usize,
}
#[derive(Default)]
struct ShiftTracker {
    pressed: std::collections::HashSet<u16>,
    pending: Option<ShiftTap>,
    release: Option<(u16, usize)>,
}
impl ShiftTracker {
    fn reset(&mut self) {
        self.pressed.clear();
        self.pending = None;
        self.release = None;
    }
    fn down(
        &mut self,
        key: u16,
        shift: bool,
        now_ms: u64,
        context: usize,
        other_held: bool,
        repeat: bool,
    ) {
        self.release = None;
        if !self.pressed.insert(key) {
            return;
        }
        if shift && !other_held && self.pressed.len() == 1 && !repeat {
            self.pending = Some(ShiftTap {
                key,
                since_ms: now_ms,
                context,
            });
        } else {
            self.pending = None;
        }
    }
    fn test_up(&mut self, key: u16, now_ms: u64, context: usize, modifiers_held: bool) -> bool {
        self.pressed.remove(&key);
        if self.release == Some((key, context)) {
            return true;
        }
        let tap = self.pending.take();
        let eligible = tap.is_some_and(|tap| {
            tap.key == key
                && tap.context == context
                && now_ms.saturating_sub(tap.since_ms) <= 350
                && !modifiers_held
                && self.pressed.is_empty()
        });
        if eligible {
            self.release = Some((key, context));
        }
        eligible
    }
    fn take_release(&mut self, key: u16, context: usize) -> bool {
        if self.release == Some((key, context)) {
            self.release = None;
            true
        } else {
            false
        }
    }
}
struct State {
    manager: Option<ITfThreadMgr>,
    keys: Option<ITfKeystrokeMgr>,
    source: Option<(ITfSource, u32)>,
    client_id: u32,
    context: Option<ITfContext>,
    composition: Option<ITfComposition>,
    generation: u64,
    sentence: String,
    preedit: String,
    candidates: Vec<String>,
    highlighted: usize,
    has_prev_page: bool,
    has_next_page: bool,
    busy: bool,
    active: bool,
    /// TIMERS key: the message window address, or the id of a fallback thread timer.
    timer: usize,
    message_window: windows_sys::Win32::Foundation::HWND,
    worker: TranslationWorker,
    ui: CandidateUi,
    engine: Option<Engine>,
    status: String,
    display_atom: Option<u32>,
    mode: Mode,
    normal_mode: NormalMode,
    pending_mode_hint: Option<NormalMode>,
    shift_tracker: ShiftTracker,
    key_epoch: std::time::Instant,
    mode_subscription: Option<input_mode::InputModeSubscription>,
    published_mode: Option<input_mode::NormalInputMode>,
    normal_shortcut_latched: bool,
    preserved_normal: bool,
    /// Ctrl+Alt+T "translate selected text" card (Ctrl+Alt+Shift+T: Japanese),
    /// independent of composition.
    selection: Option<selection::SelectionJob>,
    /// Chinese committed contiguously since the last Enter / caret move / mode
    /// switch; Ctrl+Enter translates it. Survives `clear()` between commits.
    recent: Option<selection::RecentRun>,
    /// Ctrl+Enter while composing: translate the run once the commit lands.
    translate_after_commit: bool,
    /// Language of the translation last asked for: Ctrl+Enter English,
    /// Ctrl+Shift+Enter Japanese. Set by the key, read when the job starts
    /// and when its result is output.
    target: Target,
    /// Raw-letter commits (Enter, mode switch) end the run.
    commit_ends_run: bool,
    /// settings.json "translate_typed" (default false): Ctrl+Enter also
    /// translates Chinese already committed in the current run.
    translate_typed: bool,
    /// settings.json "commit_on_select" (default false): Chinese input is a
    /// draft. Space/digit selections accumulate in it, a Shift tap switches the
    /// draft between Chinese and English without ending it, Enter outputs it
    /// and Ctrl+Enter outputs its English translation (Ctrl+Shift+Enter: Japanese).
    /// true: every selection is output at once, like most IMEs; only the pinyin
    /// being typed is a draft, and Shift outputs it before switching.
    commit_on_select: bool,
}
impl State {
    fn new() -> Self {
        Self {
            manager: None,
            keys: None,
            source: None,
            client_id: 0,
            context: None,
            composition: None,
            generation: 0,
            sentence: String::new(),
            preedit: String::new(),
            candidates: vec![],
            highlighted: 0,
            has_prev_page: false,
            has_next_page: false,
            busy: false,
            active: false,
            timer: 0,
            message_window: std::ptr::null_mut(),
            worker: TranslationWorker::new(),
            ui: CandidateUi::new(),
            engine: None,
            status: String::new(),
            display_atom: None,
            mode: Mode::Chinese,
            normal_mode: NormalMode::Chinese,
            pending_mode_hint: None,
            shift_tracker: ShiftTracker::default(),
            key_epoch: std::time::Instant::now(),
            mode_subscription: None,
            published_mode: None,
            normal_shortcut_latched: false,
            preserved_normal: false,
            selection: None,
            recent: None,
            translate_after_commit: false,
            target: Target::English,
            commit_ends_run: false,
            translate_typed: candidate_ui::settings()
                .and_then(|s| s["translate_typed"].as_bool())
                .unwrap_or(false),
            commit_on_select: candidate_ui::settings()
                .and_then(|s| s["commit_on_select"].as_bool())
                .unwrap_or(false),
        }
    }
    fn draft(&self) -> String {
        format!("{}{}", self.sentence, self.preedit)
    }
    /// Every activation starts in Chinese, the mode users type in most. A newly
    /// opened app, a switch back from another keyboard or input method and a hot
    /// update all activate the TIP, and the keyboard compartments then hold what
    /// the app, Windows or the previous input method left there (often closed or
    /// alphanumeric). That is not a choice made in Clay, so it is not adopted;
    /// the next synchronize_input_mode publishes Chinese instead.
    fn start_in_chinese(&mut self) {
        self.normal_mode = NormalMode::Chinese;
        self.mode = Mode::Chinese;
        self.pending_mode_hint = None;
        self.published_mode = None;
        if let Some(subscription) = &self.mode_subscription {
            let _ = subscription.take_change();
        }
        self.ui.set_input_mode(InputMode::Chinese);
    }
    fn clear(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.worker.cancel();
        self.busy = false;
        self.mode = self.normal_mode.mode();
        self.pending_mode_hint = None;
        self.ui.set_input_mode(self.mode.ui());
        self.context = None;
        self.composition = None;
        self.sentence.clear();
        self.preedit.clear();
        self.candidates.clear();
        self.highlighted = 0;
        self.has_prev_page = false;
        self.has_next_page = false;
        self.selection = None;
        self.translate_after_commit = false;
        self.commit_ends_run = false;
        self.ui.hide();
        if let Some(engine) = self.engine.as_mut() {
            engine.clear();
        }
    }
    fn apply(&mut self, out: rime_bridge::EngineOutput) {
        self.sentence.push_str(&out.commit);
        self.preedit = out.preedit;
        self.highlighted = out.highlighted;
        self.candidates = out.candidates;
        self.has_prev_page = out.has_prev_page;
        self.has_next_page = out.has_next_page;
    }
    fn render(&mut self) {
        self.ui.set_input_mode(self.mode.ui());
        let draft = self.draft();
        if draft.is_empty() {
            self.ui.hide();
        } else {
            self.ui.set_highlighted(self.highlighted);
            self.ui.set_paging(self.has_prev_page, self.has_next_page);
            // "Enter 输出 nihao" only when Enter outputs exactly those letters.
            let raw = if self.sentence.is_empty() {
                rime_bridge::raw_from_preedit(&self.preedit)
            } else {
                String::new()
            };
            self.ui.set_raw_preview(&raw);
            self.ui.show(&draft, &self.candidates, &self.status);
        }
    }
}
thread_local! { static TIMERS: RefCell<HashMap<usize,Weak<RefCell<State>>>> = RefCell::new(HashMap::new()); }
/// TIP-owned message-only window. Its WM_TIMER is addressed to a real HWND, so
/// it is dispatched by every ordinary message loop; a NULL-hwnd thread timer is
/// dropped by loops that filter thread messages, which would leave translation
/// results undelivered while Chinese/English input (no timer needed) still work.
fn create_message_window() -> windows_sys::Win32::Foundation::HWND {
    use windows_sys::Win32::{System::LibraryLoader::*, UI::WindowsAndMessaging::*};
    static CLASS: std::sync::OnceLock<u16> = std::sync::OnceLock::new();
    let class: Vec<u16> = "ClayTipMessageWindow\0".encode_utf16().collect();
    unsafe {
        let mut module = std::ptr::null_mut();
        if GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            create_message_window as *const () as *const u16,
            &mut module,
        ) == 0
        {
            return std::ptr::null_mut();
        }
        if *CLASS.get_or_init(|| {
            let mut wc: WNDCLASSW = std::mem::zeroed();
            wc.lpfnWndProc = Some(message_proc);
            wc.hInstance = module;
            wc.lpszClassName = class.as_ptr();
            RegisterClassW(&wc)
        }) == 0
        {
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
/// Clicks on the candidate card arrive here as posted messages, so they are
/// handled outside any key event or RefCell borrow, like a timer tick.
unsafe extern "system" fn message_proc(
    hwnd: windows_sys::Win32::Foundation::HWND,
    msg: u32,
    wparam: usize,
    lparam: isize,
) -> isize {
    if msg != candidate_ui::WM_CLAY_UI {
        return windows_sys::Win32::UI::WindowsAndMessaging::DefWindowProcW(
            hwnd, msg, wparam, lparam,
        );
    }
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let state = TIMERS.with(|timers| {
            timers
                .borrow()
                .get(&(hwnd as usize))
                .and_then(Weak::upgrade)
        });
        if let (Some(state), Some(action)) = (state, UiAction::decode(wparam, lparam)) {
            on_ui_action(&state, action);
        }
    }));
    0
}
fn on_ui_action(state: &Rc<RefCell<State>>, action: UiAction) {
    if action == UiAction::Accept {
        let _ = selection::accept(state);
        return;
    }
    if action == UiAction::ToggleMode {
        toggle_from_mascot(state);
        return;
    }
    let context = {
        let Ok(s) = state.try_borrow() else {
            return;
        };
        if !s.active || s.busy || s.engine.is_none() || s.draft().is_empty() {
            return;
        }
        match s.context.clone() {
            Some(context) if focused(&s, &context) => context,
            _ => return,
        }
    };
    // Same keys a keyboard user would press: digits select on the current page
    // (Rime select_keys), Page_Up/Page_Down turn pages.
    let key = match action {
        UiAction::Candidate(index) => 0x31 + index as u32,
        UiAction::PrevPage => 0xff55,
        UiAction::NextPage => 0xff56,
        UiAction::Accept | UiAction::ToggleMode => return,
    };
    diagnostics::event("candidate_clicked", &format!("{action:?}"));
    let _ = feed_key(state, &context, Some((key, 0)));
}
/// The desktop mascot's 中/英 badge: same as a Shift tap in the focused
/// document (an open draft stays open and switches language).
fn toggle_from_mascot(state: &Rc<RefCell<State>>) {
    let (context, target) = {
        let Ok(s) = state.try_borrow() else {
            return;
        };
        if !s.active {
            return;
        }
        let context = s
            .manager
            .as_ref()
            .and_then(|manager| unsafe { manager.GetFocus().ok() })
            .and_then(|document| unsafe { document.GetTop().ok() });
        (context, s.normal_mode.toggled())
    };
    diagnostics::event("mascot_toggle_mode", "");
    match context {
        Some(context) => {
            let _ = switch_normal_mode(state, &context, target);
        }
        None => {
            // No document has focus (e.g. the desktop): just remember the mode.
            if let Ok(mut s) = state.try_borrow_mut() {
                s.normal_mode = target;
                if s.draft().is_empty() && s.composition.is_none() {
                    s.mode = target.mode();
                    let mode = s.mode.ui();
                    s.ui.set_input_mode(mode);
                }
            }
        }
    }
}
unsafe extern "system" fn timer_proc(
    hwnd: windows_sys::Win32::Foundation::HWND,
    _msg: u32,
    id: usize,
    _time: u32,
) {
    // Callback never unwinds into the host application's message loop.
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let key = if hwnd.is_null() { id } else { hwnd as usize };
        let state = TIMERS.with(|timers| timers.borrow().get(&key).and_then(Weak::upgrade));
        let Some(state) = state else {
            return;
        };
        synchronize_input_mode(&state);
        let result = {
            let Ok(mut s) = state.try_borrow_mut() else {
                return;
            };
            s.worker.poll()
        };
        if let Some((generation, result)) = result {
            if selection::on_result(&state, generation, &result) {
                return;
            }
            let context = {
                let Ok(mut s) = state.try_borrow_mut() else {
                    return;
                };
                if generation != s.generation || !s.active || !s.busy || s.mode != Mode::Translate {
                    diagnostics::event("translation_stale", "");
                    return;
                }
                match result {
                    Ok(text) if !text.trim().is_empty() => {
                        diagnostics::event("translation_success", "");
                        if let Some(ctx) = s.context.clone() {
                            Some((ctx, text))
                        } else {
                            s.busy = false;
                            None
                        }
                    }
                    Ok(_) => {
                        diagnostics::event("translation_empty", "");
                        s.busy = false;
                        s.status = "模型未返回译文；可重试或 Esc 取消".into();
                        s.render();
                        None
                    }
                    Err(error) => {
                        // Error strings are fixed messages from this project, never draft text.
                        diagnostics::event("translation_failed", &error);
                        s.busy = false;
                        s.status =
                            format!("{error} · {} 重试", translation::draft_shortcut(s.target));
                        s.render();
                        None
                    }
                }
            };
            if let Some((ctx, text)) = context {
                let has_focus = {
                    let Ok(s) = state.try_borrow() else {
                        return;
                    };
                    focused(&s, &ctx)
                };
                if has_focus {
                    let _ = request_edit(&state, &ctx, text, EditKind::Finish);
                } else {
                    diagnostics::event("translation_focus_changed", "");
                    release_composition(&state);
                }
            }
        }
    }));
}
fn focused(s: &State, context: &ITfContext) -> bool {
    unsafe {
        s.manager
            .as_ref()
            .and_then(|m| m.GetFocus().ok())
            .and_then(|d| d.GetTop().ok())
            .map(|c| c.as_raw() == context.as_raw())
            .unwrap_or(false)
    }
}
fn synchronize_input_mode(state: &Rc<RefCell<State>>) {
    use input_mode::NormalInputMode as Published;
    let external = {
        let Ok(mut s) = state.try_borrow_mut() else {
            return;
        };
        if !s.active {
            return;
        }
        if unsafe { GetKeyState(32) } >= 0 {
            s.normal_shortcut_latched = false;
        }
        s.mode_subscription
            .as_ref()
            .and_then(|subscription| match subscription.take_change() {
                Ok(change) => change,
                Err(error) => {
                    diagnostics::event(
                        "input_mode_read_failed",
                        &format!("{:08X}", error.code().0),
                    );
                    None
                }
            })
    };
    if let Some(external) = external {
        let transition = {
            let Ok(s) = state.try_borrow() else {
                return;
            };
            let target = match external {
                Published::Chinese => NormalMode::Chinese,
                Published::English => NormalMode::English,
            };
            // Translate is already native Chinese; ordinary native-mode refresh
            // notifications must not silently leave temporary translation mode.
            let same = s.normal_mode == target && s.mode != Mode::Translate
                || (s.mode == Mode::Translate && external == Published::Chinese);
            if same {
                None
            } else {
                s.manager
                    .as_ref()
                    .and_then(|manager| unsafe { manager.GetFocus().ok() })
                    .and_then(|document| unsafe { document.GetTop().ok() })
                    .map(|context| (context, target))
            }
        };
        if let Some((context, target)) = transition {
            // Set by Windows, the app or the taskbar indicator, not by Shift,
            // Ctrl+Space or the mascot badge; logged to tell what switches
            // Clay to English.
            diagnostics::event(
                "input_mode_external",
                if target == NormalMode::English {
                    "english"
                } else {
                    "chinese"
                },
            );
            let _ = switch_normal_mode(state, &context, target);
        }
    }
    let publish = {
        let Ok(s) = state.try_borrow() else {
            return;
        };
        let desired = if s.mode == Mode::English {
            Published::English
        } else {
            Published::Chinese
        };
        if s.published_mode == Some(desired) || s.pending_mode_hint.is_some() {
            None
        } else {
            s.manager
                .clone()
                .map(|manager| (manager, s.client_id, desired))
        }
    };
    if let Some((manager, tid, desired)) = publish {
        // SetValue can synchronously notify sinks. No core RefCell borrow is held.
        let published = match input_mode::write_normal_mode(&manager, tid, desired) {
            Ok(()) => true,
            Err(error) => {
                diagnostics::event(
                    "input_mode_publish_failed",
                    &format!("{:08X}", error.code().0),
                );
                false
            }
        };
        if let Ok(mut s) = state.try_borrow_mut() {
            if published {
                s.published_mode = Some(desired);
            }
            if let Some(subscription) = &s.mode_subscription {
                let _ = subscription.take_change();
            }
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EditKind {
    Update,
    Translate,
    Finish,
    /// Final commit of the draft as shown (Chinese and/or raw letters), no model.
    CommitChinese,
    Cancel,
}
impl EditKind {
    fn name(self) -> &'static str {
        match self {
            Self::Update => "update",
            Self::Translate => "translate",
            Self::Finish => "finish",
            Self::CommitChinese => "commit",
            Self::Cancel => "cancel",
        }
    }
}
fn confirms_as(mode: Mode, ctrl: bool) -> EditKind {
    if mode == Mode::Translate && ctrl {
        EditKind::Translate
    } else {
        EditKind::CommitChinese
    }
}
fn requires_model(mode: Mode, kind: EditKind) -> bool {
    mode == Mode::Translate && kind == EditKind::Translate
}
/// How a Rime update reaches the document. By default selections stay in the
/// underlined draft until Enter (as typed) or Ctrl+Enter (English). With
/// `commit_on_select`, confirmed Chinese is output at once and only the pinyin
/// still being typed is the draft.
/// `direct`: typed with no draft and produced finished text only (a lone
/// "，"/"。"), which is output at once either way.
fn candidate_edit_kind(
    mode: Mode,
    has_confirmed_text: bool,
    commit_on_select: bool,
    direct: bool,
) -> EditKind {
    if mode == Mode::Chinese && has_confirmed_text && (commit_on_select || direct) {
        EditKind::CommitChinese
    } else {
        EditKind::Update
    }
}
fn normal_toggle_shortcut(key: usize, ctrl: bool, alt: bool, shift: bool, win: bool) -> bool {
    key == 32 && ctrl && !alt && !shift && !win
}
/// The draft keeps the 中/英 choice of each part: Shift switches languages
/// without ending it (draft input), or outputs it first (`commit_on_select`).
fn shift_keeps_draft(commit_on_select: bool) -> bool {
    !commit_on_select
}
/// English inside an open draft (Shift tapped while composing): printable keys
/// write into the draft; Enter/Ctrl+Enter/Esc/Backspace edit it, and caret
/// keys are swallowed so the caret stays at the end of the draft.
fn english_draft_key(
    busy: bool,
    key: usize,
    ctrl: bool,
    alt: bool,
    shift: bool,
    win: bool,
) -> bool {
    if alt || win {
        return false;
    }
    if ctrl {
        return key == 13;
    }
    if busy {
        return !matches!(key, 16 | 17 | 18 | 91 | 92 | 160 | 161);
    }
    keymap::typed_char(key, shift, false).is_some() || matches!(key, 8 | 13 | 27 | 33..=40 | 46)
}
#[allow(clippy::too_many_arguments)]
fn capture_key(
    mode: Mode,
    engine_ready: bool,
    busy: bool,
    has_draft: bool,
    key: usize,
    ctrl: bool,
    alt: bool,
    shift: bool,
    win: bool,
) -> bool {
    if !win && normal_toggle_shortcut(key, ctrl, alt, shift, win) {
        return true;
    }
    // Translate selected text works in every mode, but not mid-composition.
    if !win && !has_draft && !busy && selection::is_shortcut(key, ctrl, alt) {
        return true;
    }
    if mode == Mode::English {
        // Without a draft English is plain pass-through.
        return has_draft && english_draft_key(busy, key, ctrl, alt, shift, win);
    }
    if !engine_ready {
        return false;
    }
    if busy {
        return (mode == Mode::Translate && ctrl && !alt && key == 13)
            || (!ctrl && !alt && !matches!(key, 16 | 17 | 18 | 91 | 92 | 160 | 161));
    }
    if alt || win {
        return false;
    }
    if ctrl {
        // Ctrl+Enter translates the draft being composed (temporary translation
        // mode, or a one-shot translation of the current Chinese composition).
        // Every other Ctrl chord belongs to the application.
        return key == 13 && has_draft;
    }
    let punctuation = matches!(key, 186..=192 | 219..=222) || (shift && (48..=57).contains(&key));
    if !has_draft {
        // Letters start a composition and Chinese mode emits Chinese punctuation
        // (，。！？). Enter, Space, Backspace, digits and navigation stay the
        // application's. Esc leaves an empty temporary translation mode.
        return (65..=90).contains(&key) || punctuation || (mode == Mode::Translate && key == 27);
    }
    (65..=90).contains(&key)
        || punctuation
        || matches!(
            key,
            8 | 13 | 27 | 32 | 33 | 34 | 37 | 38 | 39 | 40 | 46 | 48..=57
        )
}
fn flash_normal_hint(state: &Rc<RefCell<State>>, target: Option<NormalMode>) {
    if let Some(target) = target {
        if let Ok(mut s) = state.try_borrow_mut() {
            if s.mode == target.mode() && s.composition.is_none() && s.draft().is_empty() {
                s.ui.flash_input_mode_hint(target.mode().ui());
            }
        }
    }
}
fn switch_normal_mode(
    state: &Rc<RefCell<State>>,
    context: &ITfContext,
    target: NormalMode,
) -> Result<()> {
    let changed = state.try_borrow().ok().is_some_and(|s| {
        s.context
            .as_ref()
            .is_some_and(|old| old.as_raw() != context.as_raw())
    });
    if changed {
        release_composition(state);
    }
    let (draft, kind) = {
        let mut s = state
            .try_borrow_mut()
            .map_err(|_| windows::core::Error::from_hresult(TF_E_LOCKED))?;
        if let Some(subscription) = &s.mode_subscription {
            let _ = subscription.take_change();
        }
        let has_draft = !s.draft().is_empty() || s.composition.is_some();
        if has_draft && shift_keeps_draft(s.commit_on_select) {
            // The draft stays open; only the language of the next keys changes
            // (我明天用 + Shift + Python + Shift + 写代码 is one draft).
            s.recent = None;
            s.normal_mode = target;
            if s.busy {
                // A translation or commit is in flight and finishes as asked;
                // clear() then applies the new mode.
                if s.mode != Mode::Translate {
                    s.mode = target.mode();
                }
                return Ok(());
            }
            s.context = Some(context.clone());
            if target == NormalMode::English {
                // Pinyin not converted yet becomes the letters typed, like
                // Microsoft Pinyin: "python" + Shift -> python.
                commit_raw_input(&mut s);
            }
            s.mode = target.mode();
            s.generation = s.generation.wrapping_add(1);
            s.status.clear();
            diagnostics::event(
                "draft_language_switched",
                if target == NormalMode::English {
                    "english"
                } else {
                    "chinese"
                },
            );
            let text = s.draft();
            drop(s);
            return request_edit(state, context, text, EditKind::Update);
        }
        s.worker.cancel();
        s.generation = s.generation.wrapping_add(1);
        s.busy = false;
        s.recent = None;
        s.normal_mode = target;
        s.pending_mode_hint = Some(target);
        s.context = Some(context.clone());
        if s.draft().is_empty() && s.composition.is_none() {
            s.clear();
            s.ui.flash_input_mode_hint(target.mode().ui());
            return Ok(());
        }
        // Do not enable English pass-through before the owned draft has actually
        // been committed. Like Microsoft Pinyin/Sogou, switching modes while
        // composing outputs what was typed: confirmed Chinese stays Chinese and
        // unconverted pinyin is committed as the letters typed (nihao -> nihao).
        if s.mode == Mode::English {
            s.mode = Mode::Chinese;
        }
        commit_raw_input(&mut s);
        s.commit_ends_run = true;
        s.busy = true;
        s.status.clear();
        let text = s.draft();
        s.render();
        (text, EditKind::CommitChinese)
    };
    request_edit(state, context, draft, kind)
}
fn edit_is_current(
    current: u64,
    expected: u64,
    active: bool,
    has_focus: bool,
    kind: EditKind,
) -> bool {
    current == expected && (kind == EditKind::Cancel || (active && has_focus))
}
fn finish_failed(state: &Rc<RefCell<State>>, generation: u64, message: &str) {
    if let Ok(mut s) = state.try_borrow_mut() {
        if s.generation == generation {
            s.busy = false;
            // The commit did not land: a later commit must not start translating.
            s.translate_after_commit = false;
            s.status = message.into();
            s.render();
        }
    }
}
fn request_edit(
    state: &Rc<RefCell<State>>,
    context: &ITfContext,
    text: String,
    kind: EditKind,
) -> Result<()> {
    let (tid, generation, owned) = {
        let s = state
            .try_borrow()
            .map_err(|_| windows::core::Error::from_hresult(TF_E_LOCKED))?;
        (
            s.client_id,
            s.generation,
            if kind == EditKind::Cancel {
                s.composition.clone()
            } else {
                None
            },
        )
    };
    let edit: ITfEditSession = EditSession {
        state: state.clone(),
        context: context.clone(),
        generation,
        text,
        kind,
        owned,
        _count: ObjectCount::new(),
    }
    .into();
    let flags = if matches!(kind, EditKind::Finish | EditKind::Cancel) {
        TF_ES_ASYNC | TF_ES_READWRITE
    } else {
        TF_ES_ASYNCDONTCARE | TF_ES_READWRITE
    };
    let session_hr = match unsafe { context.RequestEditSession(tid, &edit, flags) } {
        Ok(hr) => hr,
        Err(e) => {
            diagnostics::event("edit_request_failed", &format!("{:08X}", e.code().0));
            if matches!(
                kind,
                EditKind::Finish | EditKind::Translate | EditKind::CommitChinese
            ) {
                finish_failed(state, generation, "文档暂时无法提交；中文已保留，请重试");
            }
            return Err(e);
        }
    };
    if session_hr.is_err() {
        diagnostics::event("edit_session_failed", &format!("{:08X}", session_hr.0));
        if matches!(
            kind,
            EditKind::Finish | EditKind::Translate | EditKind::CommitChinese
        ) {
            finish_failed(state, generation, "文档拒绝编辑；中文已保留，请重试");
        }
    }
    session_hr.ok()
}
/// Esc: discard the composition (draft and pinyin).
fn cancel_composition(state: &Rc<RefCell<State>>) {
    end_composition(state, false);
}
/// Focus, window or context change: never delete a draft the user did not
/// cancel. The confirmed Chinese stays (pinyin as the letters typed) as plain
/// text; a pending translation is dropped.
fn release_composition(state: &Rc<RefCell<State>>) {
    end_composition(state, true);
}
fn end_composition(state: &Rc<RefCell<State>>, keep: bool) {
    let keep_text = if keep {
        state
            .try_borrow()
            .map(|s| {
                format!(
                    "{}{}",
                    s.sentence,
                    rime_bridge::raw_from_preedit(&s.preedit)
                )
            })
            .unwrap_or_default()
    } else {
        String::new()
    };
    if !keep_text.is_empty() {
        diagnostics::event("composition_kept", "");
    }
    let owned = {
        let Ok(mut s) = state.try_borrow_mut() else {
            return;
        };
        s.generation = s.generation.wrapping_add(1);
        s.worker.cancel();
        s.busy = false;
        s.ui.hide();
        if let (Some(ctx), Some(composition)) = (s.context.clone(), s.composition.clone()) {
            Some((ctx, composition))
        } else {
            s.clear();
            None
        }
    };
    if let Some((ctx, composition)) = owned {
        let _ = request_edit(state, &ctx, keep_text, EditKind::Cancel);
        // Detach immediately: queued old cancellation carries its own COM range,
        // and must not cause new input to reuse that range or stale sentence.
        clear_owned(state, &composition);
    }
}
fn keyboard_disabled(context: &ITfContext) -> bool {
    use windows::Win32::System::Variant::*;
    let Ok(compartments) = context.cast::<ITfCompartmentMgr>() else {
        return false;
    };
    for guid in [
        GUID_COMPARTMENT_KEYBOARD_DISABLED,
        GUID_COMPARTMENT_EMPTYCONTEXT,
    ] {
        unsafe {
            if let Ok(mut value) = compartments
                .GetCompartment(&guid)
                .and_then(|c| c.GetValue())
            {
                let raw = &value.Anonymous.Anonymous;
                let disabled = (raw.vt == VT_I4 && raw.Anonymous.lVal != 0)
                    || (raw.vt == VT_BOOL && raw.Anonymous.boolVal.0 != 0);
                let _ = VariantClear(&mut value);
                if disabled {
                    return true;
                }
            }
        }
    }
    false
}
unsafe fn private_scope(context: &ITfContext, ec: u32, range: &ITfRange) -> bool {
    use windows::Win32::System::{Com::CoTaskMemFree, Variant::*};
    let Ok(property) = context.GetAppProperty(&GUID_PROP_INPUTSCOPE) else {
        return false;
    };
    let Ok(mut value) = property.GetValue(ec, range) else {
        return false;
    };
    let mut private = false;
    if value.Anonymous.Anonymous.vt == VT_UNKNOWN {
        if let Some(unknown) = value.Anonymous.Anonymous.Anonymous.punkVal.as_ref() {
            if let Ok(scopes) = unknown.cast::<ITfInputScope>() {
                let mut list = std::ptr::null_mut();
                let mut count = 0;
                if scopes.GetInputScopes(&mut list, &mut count).is_ok() && !list.is_null() {
                    private = std::slice::from_raw_parts(list, count.min(256) as usize)
                        .iter()
                        .any(|v| matches!(*v, IS_PASSWORD | IS_NUMERIC_PASSWORD | IS_PRIVATE));
                    CoTaskMemFree(Some(list as *const c_void));
                }
            }
        }
    }
    let _ = VariantClear(&mut value);
    private
}
#[implement(ITfEditSession)]
struct EditSession {
    state: Rc<RefCell<State>>,
    context: ITfContext,
    generation: u64,
    text: String,
    kind: EditKind,
    owned: Option<ITfComposition>,
    _count: ObjectCount,
}
impl ITfEditSession_Impl for EditSession_Impl {
    fn DoEditSession(&self, ec: u32) -> Result<()> {
        let result = self.run(ec);
        if result.is_err()
            && matches!(
                self.kind,
                EditKind::Finish | EditKind::Translate | EditKind::CommitChinese
            )
        {
            finish_failed(
                &self.state,
                self.generation,
                "提交未完成；中文已保留，请重试或取消",
            );
        }
        result
    }
}
unsafe fn selection_at_end(context: &ITfContext, ec: u32, range: &ITfRange) -> Result<bool> {
    let mut selected = [TF_SELECTION::default()];
    let mut fetched = 0;
    let result = context.GetSelection(ec, TF_DEFAULT_SELECTION, &mut selected, &mut fetched);
    let equal = result.is_ok()
        && fetched == 1
        && selected[0].range.as_ref().is_some_and(|selection| {
            selection
                .IsEqualStart(ec, range, TF_ANCHOR_END)
                .map(|v| v.as_bool())
                .unwrap_or(false)
                && selection
                    .IsEqualEnd(ec, range, TF_ANCHOR_END)
                    .map(|v| v.as_bool())
                    .unwrap_or(false)
        });
    std::mem::ManuallyDrop::drop(&mut selected[0].range);
    result?;
    Ok(equal)
}
impl EditSession_Impl {
    fn run(&self, ec: u32) -> Result<()> {
        let current = if self.kind == EditKind::Cancel {
            // Old async cancellation owns its captured range, never a new range.
            if self.owned.is_none() {
                return Ok(());
            }
            self.owned.clone()
        } else {
            let s = self
                .state
                .try_borrow()
                .map_err(|_| windows::core::Error::from_hresult(TF_E_LOCKED))?;
            let has_focus = if self.kind == EditKind::Cancel {
                false
            } else {
                focused(&s, &self.context)
            };
            if !edit_is_current(
                s.generation,
                self.generation,
                s.active,
                has_focus,
                self.kind,
            ) {
                let cancel = s.generation == self.generation;
                drop(s);
                if cancel {
                    release_composition(&self.state);
                }
                return Ok(());
            }
            // A session owns exactly the context captured when it was requested.
            if s.context
                .as_ref()
                .is_none_or(|ctx| ctx.as_raw() != self.context.as_raw())
            {
                return Ok(());
            }
            if matches!(self.kind, EditKind::Finish | EditKind::Translate)
                && s.mode != Mode::Translate
            {
                return Ok(());
            }
            if self.kind == EditKind::Finish && s.composition.is_none() {
                drop(s);
                finish_failed(
                    &self.state,
                    self.generation,
                    "原组合已结束；译文未写入其他位置",
                );
                return Ok(());
            }
            s.composition.clone()
        };
        unsafe {
            let existing = current.is_some();
            let composition = if let Some(c) = current {
                c
            } else {
                if self.kind == EditKind::Cancel || self.text.is_empty() {
                    return Ok(());
                }
                let insert: ITfInsertAtSelection = self.context.cast()?;
                let range = insert.InsertTextAtSelection(ec, TF_IAS_QUERYONLY, &[])?;
                if keyboard_disabled(&self.context) || private_scope(&self.context, ec, &range) {
                    if let Ok(mut s) = self.state.try_borrow_mut() {
                        s.clear();
                    }
                    return Ok(());
                }
                let compositions: ITfContextComposition = self.context.cast()?;
                let sink: ITfCompositionSink = CompositionSink {
                    state: Rc::downgrade(&self.state),
                    _count: ObjectCount::new(),
                }
                .into();
                let c = compositions.StartComposition(ec, &range, &sink)?;
                diagnostics::event("composition_started", "");
                self.state
                    .try_borrow_mut()
                    .map_err(|_| windows::core::Error::from_hresult(TF_E_LOCKED))?
                    .composition = Some(c.clone());
                c
            };
            let range = composition.GetRange()?;
            // On cancellation and selection drift, never move the user's new caret.
            // This applies to EVERY update, not only the final English replacement.
            let selection_moved = existing
                && self.kind != EditKind::Cancel
                && !selection_at_end(&self.context, ec, &range)?;
            let forbidden = self.kind != EditKind::Cancel
                && (keyboard_disabled(&self.context) || private_scope(&self.context, ec, &range));
            let mode_hint = if self.kind == EditKind::CommitChinese {
                self.state
                    .try_borrow()
                    .ok()
                    .and_then(|s| s.pending_mode_hint)
            } else {
                None
            };
            if selection_moved && !forbidden {
                // The caret/selection moved away from our composition (mouse click,
                // app shortcut, ...). Never delete the user's work: finalize the
                // owned range in place and leave their new caret where it is.
                // Pinyin that was not converted yet is kept as the letters typed;
                // a pending translation is abandoned and the Chinese draft kept.
                diagnostics::event("composition_selection_changed", self.kind.name());
                let text = if self.kind == EditKind::Update {
                    self.state
                        .try_borrow()
                        .map(|s| {
                            format!(
                                "{}{}",
                                s.sentence,
                                rime_bridge::raw_from_preedit(&s.preedit)
                            )
                        })
                        .unwrap_or_else(|_| self.text.clone())
                } else {
                    self.text.clone()
                };
                range.SetText(ec, 0, &text.encode_utf16().collect::<Vec<_>>())?;
                let _ = display_attributes::clear(&self.context, ec, &range);
                composition.EndComposition(ec)?;
                clear_owned(&self.state, &composition);
                if let Ok(mut s) = self.state.try_borrow_mut() {
                    s.recent = None;
                }
                flash_normal_hint(&self.state, mode_hint);
                return Ok(());
            }
            if self.kind == EditKind::Cancel || forbidden || self.text.is_empty() {
                let _ = display_attributes::clear(&self.context, ec, &range);
                // A released draft (focus change) is kept as plain text; Esc,
                // empty drafts and private input scopes leave nothing behind.
                let kept: Vec<u16> = if self.kind == EditKind::Cancel && !forbidden {
                    self.text.encode_utf16().collect()
                } else {
                    vec![]
                };
                range.SetText(ec, 0, &kept)?;
                composition.EndComposition(ec)?;
                clear_owned(&self.state, &composition);
                flash_normal_hint(&self.state, mode_hint);
                return Ok(());
            }
            range.SetText(ec, 0, &self.text.encode_utf16().collect::<Vec<_>>())?;
            if !matches!(self.kind, EditKind::Finish | EditKind::CommitChinese) {
                let atom = self.state.try_borrow().ok().and_then(|s| s.display_atom);
                if let Some(atom) = atom {
                    if let Err(error) = display_attributes::apply(&self.context, ec, &range, atom) {
                        diagnostics::event(
                            "display_attribute_failed",
                            &format!("{:08X}", error.code().0),
                        );
                    }
                }
            }
            let caret = range.Clone()?;
            caret.Collapse(ec, TF_ANCHOR_END)?;
            let mut selection = TF_SELECTION {
                range: std::mem::ManuallyDrop::new(Some(caret)),
                style: TF_SELECTIONSTYLE {
                    ase: TF_AE_NONE,
                    fInterimChar: false.into(),
                },
            };
            let set_result = self
                .context
                .SetSelection(ec, std::slice::from_ref(&selection));
            std::mem::ManuallyDrop::drop(&mut selection.range);
            set_result?;
            if let Ok(view) = self.context.GetActiveView() {
                let mut rect = RECT::default();
                let mut clipped = BOOL::default();
                if view.GetTextExt(ec, &range, &mut rect, &mut clipped).is_ok() {
                    if let Ok(mut s) = self.state.try_borrow_mut() {
                        s.ui.set_anchor(rect.left, rect.top, rect.bottom);
                    }
                }
            }
            if matches!(self.kind, EditKind::Finish | EditKind::CommitChinese) {
                let _ = display_attributes::clear(&self.context, ec, &range);
                // Read before clear_owned() resets them.
                let (ends_run, translate_run) = self
                    .state
                    .try_borrow_mut()
                    .map(|mut s| {
                        (
                            std::mem::take(&mut s.commit_ends_run),
                            std::mem::take(&mut s.translate_after_commit),
                        )
                    })
                    .unwrap_or_default();
                // Confirm output when the strip hides (which may already
                // happen inside EndComposition).
                if let Ok(mut s) = self.state.try_borrow_mut() {
                    s.ui.note_output();
                }
                // Do not hold a RefCell borrow while TSF calls termination sinks.
                composition.EndComposition(ec)?;
                let target = self
                    .state
                    .try_borrow()
                    .map(|s| s.target)
                    .unwrap_or_default();
                diagnostics::event(
                    match (self.kind, target) {
                        (EditKind::Finish, Target::Japanese) => "japanese_committed",
                        (EditKind::Finish, _) => "english_committed",
                        _ => "chinese_committed",
                    },
                    "",
                );
                clear_owned(&self.state, &composition);
                // Chinese extends the typed run (Ctrl+Enter translates it);
                // English output and raw letters end it.
                selection::note_commit(
                    &self.state,
                    &self.context,
                    ec,
                    &range,
                    ends_run || self.kind == EditKind::Finish,
                    translate_run && self.kind == EditKind::CommitChinese,
                );
                flash_normal_hint(&self.state, mode_hint);
                if self.kind == EditKind::Finish {
                    if let Ok(mut s) = self.state.try_borrow_mut() {
                        if s.composition.is_none() && s.draft().is_empty() {
                            s.ui.flash_success(&format!(
                                "{}已上屏",
                                translation::language_name(target)
                            ));
                        }
                    }
                }
            } else {
                let mut s = self
                    .state
                    .try_borrow_mut()
                    .map_err(|_| windows::core::Error::from_hresult(TF_E_LOCKED))?;
                // Start external work only AFTER the guarded TSF update succeeded.
                if requires_model(s.mode, self.kind) {
                    if s.generation != self.generation || s.composition.is_none() {
                        return Ok(());
                    }
                    let sentence = s.sentence.clone();
                    let target = s.target;
                    match s.worker.start(self.generation, sentence, target) {
                        Ok(()) => {
                            diagnostics::event(
                                "translation_start",
                                &format!("target={}", target.code()),
                            );
                            s.busy = true;
                            s.status = format!(
                                "正在本机翻译成{} · Esc 停止",
                                translation::language_name(target)
                            );
                        }
                        Err(error) => {
                            diagnostics::event("translation_start_failed", &error);
                            s.busy = false;
                            s.status = error;
                        }
                    }
                }
                s.render();
            }
        }
        Ok(())
    }
}
#[implement(ITfCompositionSink)]
struct CompositionSink {
    state: Weak<RefCell<State>>,
    _count: ObjectCount,
}
fn clear_owned(state: &Rc<RefCell<State>>, composition: &ITfComposition) {
    if let Ok(mut s) = state.try_borrow_mut() {
        if s.composition
            .as_ref()
            .is_some_and(|current| current.as_raw() == composition.as_raw())
        {
            s.clear();
        }
    }
}
impl ITfCompositionSink_Impl for CompositionSink_Impl {
    fn OnCompositionTerminated(&self, _ec: u32, _c: Ref<'_, ITfComposition>) -> Result<()> {
        if let (Some(state), Some(composition)) = (self.state.upgrade(), _c.as_ref()) {
            clear_owned(&state, composition);
        }
        Ok(())
    }
}
#[implement(ITfThreadMgrEventSink)]
struct ThreadEvents {
    state: Weak<RefCell<State>>,
    _count: ObjectCount,
}
impl ThreadEvents {
    fn cancel_if_unfocused(&self) {
        if let Some(state) = self.state.upgrade() {
            let cancel = {
                let Ok(s) = state.try_borrow() else {
                    return;
                };
                s.context.as_ref().is_some_and(|ctx| !focused(&s, ctx))
                    || s.selection
                        .as_ref()
                        .is_some_and(|job| !focused(&s, job.context()))
            };
            if cancel {
                if let Ok(mut s) = state.try_borrow_mut() {
                    s.shift_tracker.reset();
                    s.recent = None;
                }
                release_composition(&state);
            }
        }
    }
}
impl ITfThreadMgrEventSink_Impl for ThreadEvents_Impl {
    fn OnInitDocumentMgr(&self, _doc: Ref<'_, ITfDocumentMgr>) -> Result<()> {
        Ok(())
    }
    fn OnUninitDocumentMgr(&self, _doc: Ref<'_, ITfDocumentMgr>) -> Result<()> {
        self.cancel_if_unfocused();
        Ok(())
    }
    fn OnSetFocus(
        &self,
        _doc: Ref<'_, ITfDocumentMgr>,
        _old: Ref<'_, ITfDocumentMgr>,
    ) -> Result<()> {
        if let Some(state) = self.state.upgrade() {
            if let Ok(mut s) = state.try_borrow_mut() {
                s.shift_tracker.reset();
                s.ui.pet_follow_focus();
            }
        }
        self.cancel_if_unfocused();
        Ok(())
    }
    fn OnPushContext(&self, _context: Ref<'_, ITfContext>) -> Result<()> {
        self.cancel_if_unfocused();
        Ok(())
    }
    fn OnPopContext(&self, _context: Ref<'_, ITfContext>) -> Result<()> {
        self.cancel_if_unfocused();
        Ok(())
    }
}

#[implement(
    ITfTextInputProcessorEx,
    ITfKeyEventSink,
    ITfCompositionSink,
    ITfDisplayAttributeProvider
)]
struct ClayTip {
    state: Rc<RefCell<State>>,
    _count: ObjectCount,
}
impl ClayTip {
    fn new() -> Self {
        Self {
            state: Rc::new(RefCell::new(State::new())),
            _count: ObjectCount::new(),
        }
    }
}
impl ITfTextInputProcessor_Impl for ClayTip_Impl {
    fn Activate(&self, ptim: Ref<'_, ITfThreadMgr>, tid: u32) -> Result<()> {
        self.ActivateEx(ptim, tid, 0)
    }
    fn Deactivate(&self) -> Result<()> {
        release_composition(&self.state);
        let (keys, source, tid, timer, window, preserved) = {
            let Ok(mut s) = self.state.try_borrow_mut() else {
                return Err(TF_E_LOCKED.into());
            };
            s.active = false;
            s.recent = None;
            s.shift_tracker.reset();
            s.worker.cancel();
            s.busy = false;
            s.ui.hide();
            let out = (
                s.keys.take(),
                s.source.take(),
                s.client_id,
                s.timer,
                s.message_window,
                s.preserved_normal,
            );
            s.message_window = std::ptr::null_mut();
            s.ui.set_owner(std::ptr::null_mut());
            s.ui.pet_deactivate();
            s.manager = None;
            s.timer = 0;
            s.engine = None;
            s.mode_subscription = None;
            s.published_mode = None;
            s.normal_shortcut_latched = false;
            s.preserved_normal = false;
            out
        };
        if !window.is_null() {
            unsafe {
                KillTimer(window, 1);
                windows_sys::Win32::UI::WindowsAndMessaging::DestroyWindow(window);
            }
        } else if timer != 0 {
            unsafe {
                KillTimer(std::ptr::null_mut(), timer);
            }
        }
        if timer != 0 {
            TIMERS.with(|t| {
                t.borrow_mut().remove(&timer);
            });
        }
        if let Some((source, cookie)) = source {
            unsafe {
                let _ = source.UnadviseSink(cookie);
            }
        }
        if let Some(keys) = keys {
            unsafe {
                if preserved {
                    let _ = keys.UnpreserveKey(&GUID_TOGGLE_NORMAL, &normal_preserved_key());
                }
                keys.UnadviseKeyEventSink(tid)?;
            }
        }
        Ok(())
    }
}
impl ITfTextInputProcessorEx_Impl for ClayTip_Impl {
    fn ActivateEx(&self, ptim: Ref<'_, ITfThreadMgr>, tid: u32, flags: u32) -> Result<()> {
        self.Deactivate()?;
        diagnostics::event("activate", &format!("flags={flags:08X}"));
        if flags & (TF_TMAE_SECUREMODE | TF_TMAE_UIELEMENTENABLEDONLY | TF_TMAE_COMLESS) != 0 {
            diagnostics::event("activation_restricted", "");
            return Ok(());
        }
        let manager = ptim
            .as_ref()
            .ok_or_else(|| windows::core::Error::from_hresult(E_POINTER))?
            .clone();
        let keys: ITfKeystrokeMgr = manager.cast()?;
        let sink: ITfKeyEventSink = self.to_interface();
        if let Err(e) = unsafe { keys.AdviseKeyEventSink(tid, &sink, true) } {
            diagnostics::event("advise_keys_failed", &format!("{:08X}", e.code().0));
            return Err(e);
        }
        let source: ITfSource = match manager.cast() {
            Ok(s) => s,
            Err(e) => {
                unsafe {
                    let _ = keys.UnadviseKeyEventSink(tid);
                }
                return Err(e);
            }
        };
        let events: ITfThreadMgrEventSink = ThreadEvents {
            state: Rc::downgrade(&self.state),
            _count: ObjectCount::new(),
        }
        .into();
        let cookie = match unsafe { source.AdviseSink(&ITfThreadMgrEventSink::IID, &events) } {
            Ok(c) => c,
            Err(e) => {
                unsafe {
                    let _ = keys.UnadviseKeyEventSink(tid);
                }
                return Err(e);
            }
        };
        let mode_subscription = match input_mode::InputModeSubscription::attach(&manager) {
            Ok(subscription) => Some(subscription),
            Err(error) => {
                diagnostics::event(
                    "input_mode_subscribe_failed",
                    &format!("{:08X}", error.code().0),
                );
                None
            }
        };
        // Logged only: Clay starts in Chinese whatever the compartments hold.
        let left_mode = match input_mode::read_normal_mode(&manager) {
            Ok(Some(input_mode::NormalInputMode::Chinese)) => "chinese",
            Ok(Some(input_mode::NormalInputMode::English)) => "english",
            Ok(None) => "empty",
            Err(_) => "unreadable",
        };
        let preserved_normal = match unsafe {
            keys.PreserveKey(
                tid,
                &GUID_TOGGLE_NORMAL,
                &normal_preserved_key(),
                &"陶陶中英文切换".encode_utf16().collect::<Vec<_>>(),
            )
        } {
            Ok(()) => true,
            Err(error) => {
                diagnostics::event(
                    "input_mode_preserve_failed",
                    &format!("{:08X}", error.code().0),
                );
                false
            }
        };
        let mut s = self
            .state
            .try_borrow_mut()
            .map_err(|_| windows::core::Error::from_hresult(TF_E_LOCKED))?;
        s.manager = Some(manager);
        s.keys = Some(keys);
        s.source = Some((source, cookie));
        s.client_id = tid;
        s.active = true;
        s.mode_subscription = mode_subscription;
        s.preserved_normal = preserved_normal;
        s.start_in_chinese();
        diagnostics::event("input_mode_start", &format!("chinese left={left_mode}"));
        s.display_atom = unsafe { display_attributes::register_atom() }.ok();
        match Engine::load() {
            Ok(engine) => {
                diagnostics::event("engine_bridge_ready", "");
                s.engine = Some(engine)
            }
            Err(error) => {
                diagnostics::event("engine_failed", &error);
                s.status = error
            }
        }
        let window = create_message_window();
        if !window.is_null() && unsafe { SetTimer(window, 1, 60, Some(timer_proc)) } != 0 {
            s.message_window = window;
            s.timer = window as usize;
            s.ui.set_owner(window);
        } else {
            if !window.is_null() {
                unsafe {
                    windows_sys::Win32::UI::WindowsAndMessaging::DestroyWindow(window);
                }
            }
            diagnostics::event("message_window_unavailable", "");
            s.timer = unsafe { SetTimer(std::ptr::null_mut(), 0, 60, Some(timer_proc)) };
        }
        if s.timer != 0 {
            TIMERS.with(|t| {
                t.borrow_mut().insert(s.timer, Rc::downgrade(&self.state));
            });
        }
        let mode = s.mode.ui();
        s.ui.set_input_mode(mode);
        s.ui.pet_activate();
        drop(s);
        // Publish Chinese now, so the app and the taskbar indicator do not keep
        // showing the old state until the first timer tick.
        synchronize_input_mode(&self.state);
        Ok(())
    }
}
fn modifiers() -> (bool, bool, bool) {
    unsafe {
        (
            GetKeyState(VK_CONTROL.0 as i32) < 0,
            GetKeyState(VK_MENU.0 as i32) < 0,
            GetKeyState(VK_SHIFT.0 as i32) < 0,
        )
    }
}
/// Enter / mode switch: output what the user typed. Confirmed Chinese segments
/// stay Chinese and unconverted pinyin is output as the letters typed. Never
/// fails: if Rime is unavailable the visible letters are used and the session is
/// reset, so the user's input is not lost.
fn commit_raw_input(s: &mut State) {
    if s.preedit.is_empty() {
        return;
    }
    match s.engine.as_mut().map(Engine::commit_raw) {
        Some(Ok(out)) => s.apply(out),
        Some(Err(error)) => diagnostics::event("rime_commit_raw_failed", &error),
        None => (),
    }
    if !s.preedit.is_empty() {
        let raw = rime_bridge::raw_from_preedit(&s.preedit);
        s.sentence.push_str(&raw);
        s.preedit.clear();
        s.candidates.clear();
        s.highlighted = 0;
        if let Some(engine) = s.engine.as_mut() {
            engine.clear();
        }
    }
}
/// Apply one Rime key to the composition (`None`: Backspace over confirmed
/// Chinese) and update the document. Keyboard and candidate clicks share it.
fn feed_key(state: &Rc<RefCell<State>>, ctx: &ITfContext, key: Option<(u32, u32)>) -> Result<()> {
    let Ok(mut s) = state.try_borrow_mut() else {
        return Ok(());
    };
    s.translate_after_commit = false;
    let fresh_draft = s.draft().is_empty();
    if let Some((key, mask)) = key {
        let fresh = s.draft().is_empty();
        let Some(engine) = s.engine.as_mut() else {
            return Ok(());
        };
        let output = if fresh {
            engine.key_fresh(key, mask)
        } else {
            engine.key(key, mask)
        };
        match output {
            Ok(out) => s.apply(out),
            Err(e) => {
                diagnostics::event("rime_key_failed", &e);
                if s.draft().is_empty() {
                    // key_fresh already retried once on a fresh session; this is
                    // a host that is not running. Later keys retry by themselves.
                    s.status = e;
                    let mode = s.mode.ui();
                    s.ui.set_input_mode(mode);
                    s.ui.flash_error("拼音服务未就绪", "稍后自动重试 · Shift 切到英文");
                } else {
                    // Mid-composition the key may or may not have reached Rime,
                    // so it is never replayed. Enter still outputs the letters.
                    s.status = "拼音服务中断 · Enter 按字母上屏 · Esc 取消".into();
                    s.render();
                }
                return Ok(());
            }
        }
    } else {
        s.sentence.pop();
    }
    s.generation = s.generation.wrapping_add(1);
    // Normal composing: the candidate bar shows mode-specific key hints.
    s.status.clear();
    let direct = fresh_draft && s.preedit.is_empty();
    if fresh_draft && !direct {
        s.worker.keep_warm();
    }
    let kind = candidate_edit_kind(s.mode, !s.sentence.is_empty(), s.commit_on_select, direct);
    if kind == EditKind::CommitChinese {
        s.busy = true;
    }
    let draft = s.draft();
    drop(s);
    request_edit(state, ctx, draft, kind)
}
/// English written inside a draft: the character joins the draft as typed
/// (`None`: Backspace). Rime is not involved, so this works without it.
fn feed_text(state: &Rc<RefCell<State>>, ctx: &ITfContext, typed: Option<char>) -> Result<()> {
    let Ok(mut s) = state.try_borrow_mut() else {
        return Ok(());
    };
    match typed {
        Some(character) => s.sentence.push(character),
        None => {
            s.sentence.pop();
        }
    }
    s.generation = s.generation.wrapping_add(1);
    s.status.clear();
    // An emptied draft ends the composition; English is pass-through again.
    let draft = s.draft();
    drop(s);
    request_edit(state, ctx, draft, EditKind::Update)
}
fn caps_lock_on() -> bool {
    unsafe { GetKeyState(0x14) & 1 != 0 }
}
fn confirm_all_candidates(s: &mut State) -> bool {
    if s.preedit.is_empty() {
        return true;
    }
    let Some(engine) = s.engine.as_mut() else {
        s.status = "中文引擎不可用；草稿已保留，切换未完成".into();
        return false;
    };
    match engine.confirm_all() {
        Ok(output) => s.apply(output),
        Err(error) => {
            s.status = error;
            return false;
        }
    }
    if s.preedit.is_empty() {
        true
    } else {
        s.status = "还有拼音未转换；请先空格选词".into();
        false
    }
}
fn normalized_key(key: usize, lparam: LPARAM) -> u16 {
    if key == 16 {
        if ((lparam.0 as usize >> 16) & 0xff) == 0x36 {
            161
        } else {
            160
        }
    } else {
        key as u16
    }
}
fn is_shift_key(key: u16) -> bool {
    matches!(key, 160 | 161)
}
fn win_held() -> bool {
    unsafe { GetKeyState(0x5b) < 0 || GetKeyState(0x5c) < 0 }
}
fn other_keyboard_key_held(shift: u16) -> bool {
    let mut keys = [0u8; 256];
    if unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetKeyboardState(&mut keys) }.is_err()
    {
        return true;
    }
    keys.iter().enumerate().any(|(index, value)| {
        index >= 8 && index != 16 && index != shift as usize && value & 0x80 != 0
    })
}
fn context_keyboard_allowed(context: &ITfContext) -> bool {
    !keyboard_disabled(context)
        && unsafe {
            context
                .GetStatus()
                .map(|v| v.dwDynamicFlags & TF_SD_READONLY == 0)
                .unwrap_or(false)
        }
}
fn observe_key_down(
    state: &Rc<RefCell<State>>,
    context: &Ref<'_, ITfContext>,
    key: usize,
    lparam: LPARAM,
) {
    let Some(ctx) = context.as_ref() else {
        return;
    };
    let Ok(mut s) = state.try_borrow_mut() else {
        return;
    };
    if !s.active || !context_keyboard_allowed(ctx) {
        s.shift_tracker.reset();
        return;
    }
    let normalized = normalized_key(key, lparam);
    let shift = is_shift_key(normalized);
    let held = shift && other_keyboard_key_held(normalized);
    let now = s.key_epoch.elapsed().as_millis().min(u64::MAX as u128) as u64;
    s.shift_tracker.down(
        normalized,
        shift,
        now,
        ctx.as_raw() as usize,
        held,
        (lparam.0 as usize) & (1 << 30) != 0,
    );
}
fn test_key_up(
    state: &Rc<RefCell<State>>,
    context: &Ref<'_, ITfContext>,
    key: usize,
    lparam: LPARAM,
) -> bool {
    let Some(ctx) = context.as_ref() else {
        return false;
    };
    let Ok(mut s) = state.try_borrow_mut() else {
        return false;
    };
    if key == 32 {
        s.normal_shortcut_latched = false;
    }
    if !s.active || !context_keyboard_allowed(ctx) {
        s.shift_tracker.reset();
        return false;
    }
    let now = s.key_epoch.elapsed().as_millis().min(u64::MAX as u128) as u64;
    let (ctrl, alt, _) = modifiers();
    s.shift_tracker.test_up(
        normalized_key(key, lparam),
        now,
        ctx.as_raw() as usize,
        ctrl || alt || win_held(),
    )
}
fn can_eat(state: &Rc<RefCell<State>>, context: &Ref<'_, ITfContext>, key: usize) -> bool {
    let (ctrl, alt, shift) = modifiers();
    let card_key = state
        .try_borrow()
        .ok()
        .and_then(|s| selection::pending_key(&s, key, ctrl, alt, shift));
    match card_key {
        Some(selection::SelectionKey::Ignore) => return false,
        // Typing on closes the card; the key then behaves as usual.
        Some(selection::SelectionKey::Dismiss) => selection::close(state),
        Some(_) => return context.as_ref().is_some_and(context_keyboard_allowed),
        None => (),
    }
    let Ok(s) = state.try_borrow() else {
        return false;
    };
    if !s.active {
        return false;
    }
    let Some(ctx) = context.as_ref() else {
        return false;
    };
    if !context_keyboard_allowed(ctx) {
        return false;
    }
    if key == 27 && s.mode != Mode::English && s.engine.as_ref().is_some_and(Engine::needs_reset) {
        return true;
    }
    let has_run = s.commit_on_select
        && s.translate_typed
        && s.recent
            .as_ref()
            .is_some_and(|run| run.context.as_raw() == ctx.as_raw());
    if selection::takes_ctrl_enter(
        s.mode,
        has_run,
        !s.draft().is_empty(),
        s.busy,
        key,
        ctrl,
        alt,
        win_held(),
    ) {
        return true;
    }
    capture_key(
        s.mode,
        s.engine.is_some(),
        s.busy,
        !s.draft().is_empty(),
        key,
        ctrl,
        alt,
        shift,
        win_held(),
    )
}
impl ITfKeyEventSink_Impl for ClayTip_Impl {
    fn OnSetFocus(&self, foreground: BOOL) -> Result<()> {
        if !foreground.as_bool() {
            if let Ok(mut s) = self.state.try_borrow_mut() {
                s.shift_tracker.reset();
                s.recent = None;
            }
            release_composition(&self.state);
        } else if let Ok(mut s) = self.state.try_borrow_mut() {
            // Keystrokes now come to this thread.
            s.ui.pet_follow_focus();
        }
        Ok(())
    }
    fn OnTestKeyDown(&self, context: Ref<'_, ITfContext>, w: WPARAM, l: LPARAM) -> Result<BOOL> {
        observe_key_down(&self.state, &context, w.0, l);
        let eat = can_eat(&self.state, &context, w.0);
        selection::note_key(&self.state, w.0, eat);
        Ok(eat.into())
    }
    fn OnTestKeyUp(&self, context: Ref<'_, ITfContext>, w: WPARAM, l: LPARAM) -> Result<BOOL> {
        Ok(test_key_up(&self.state, &context, w.0, l).into())
    }
    fn OnKeyDown(&self, context: Ref<'_, ITfContext>, w: WPARAM, l: LPARAM) -> Result<BOOL> {
        observe_key_down(&self.state, &context, w.0, l);
        if !can_eat(&self.state, &context, w.0) {
            selection::note_key(&self.state, w.0, false);
            return Ok(false.into());
        }
        let ctx = context.as_ref().unwrap().clone();
        let (ctrl, alt, shift) = modifiers();
        let card_key = self
            .state
            .try_borrow()
            .ok()
            .and_then(|s| selection::pending_key(&s, w.0, ctrl, alt, shift));
        match card_key {
            Some(selection::SelectionKey::Accept) => {
                selection::accept(&self.state)?;
                return Ok(true.into());
            }
            Some(selection::SelectionKey::Copy) => {
                selection::copy_result(&self.state);
                return Ok(true.into());
            }
            Some(selection::SelectionKey::Close) => {
                selection::close(&self.state);
                return Ok(true.into());
            }
            Some(selection::SelectionKey::Retry) => {
                selection::start(&self.state, &ctx, shift)?;
                return Ok(true.into());
            }
            _ => (),
        }
        if selection::is_shortcut(w.0, ctrl, alt) && !win_held() {
            if (l.0 as usize) & (1 << 30) == 0 {
                selection::start(&self.state, &ctx, shift)?;
            }
            return Ok(true.into());
        }
        if normal_toggle_shortcut(w.0, ctrl, alt, shift, win_held()) {
            let switch = {
                let Ok(mut s) = self.state.try_borrow_mut() else {
                    return Ok(false.into());
                };
                let switch = !s.normal_shortcut_latched && (l.0 as usize) & (1 << 30) == 0;
                s.normal_shortcut_latched = true;
                switch
            };
            if switch {
                let target = self
                    .state
                    .try_borrow()
                    .map(|s| s.normal_mode.toggled())
                    .unwrap_or(NormalMode::Chinese);
                switch_normal_mode(&self.state, &ctx, target)?;
            }
            return Ok(true.into());
        }
        if w.0 == 27 {
            if let Ok(mut s) = self.state.try_borrow_mut() {
                if s.busy && s.mode == Mode::Translate && s.composition.is_some() {
                    // First Esc only stops the model and returns to editing the
                    // Chinese draft; a second Esc cancels the composition.
                    s.worker.cancel();
                    s.generation = s.generation.wrapping_add(1);
                    s.busy = false;
                    s.status = format!(
                        "已停止翻译 · {} 重试 · Enter 中文上屏 · Esc 取消",
                        translation::draft_shortcut(s.target)
                    );
                    s.render();
                    diagnostics::event("translation_stopped", "");
                    return Ok(true.into());
                }
                if !s.busy && !s.preedit.is_empty() && !s.sentence.is_empty() {
                    // First Esc drops only the pinyin being typed; the Chinese
                    // already in the draft stays. A second Esc cancels the draft.
                    if let Some(engine) = s.engine.as_mut() {
                        engine.clear();
                    }
                    s.preedit.clear();
                    s.candidates.clear();
                    s.highlighted = 0;
                    s.has_prev_page = false;
                    s.has_next_page = false;
                    s.status.clear();
                    s.generation = s.generation.wrapping_add(1);
                    s.context = Some(ctx.clone());
                    let draft = s.draft();
                    drop(s);
                    request_edit(&self.state, &ctx, draft, EditKind::Update)?;
                    return Ok(true.into());
                }
            }
            cancel_composition(&self.state);
            return Ok(true.into());
        }
        let context_changed = self.state.try_borrow().ok().is_some_and(|s| {
            s.context
                .as_ref()
                .is_some_and(|c| c.as_raw() != ctx.as_raw())
        });
        if context_changed {
            release_composition(&self.state);
        }
        let Ok(mut s) = self.state.try_borrow_mut() else {
            return Ok(false.into());
        };
        if s.busy {
            // Plain Enter is an explicit Chinese commit even while a model job
            // or English edit is pending; invalidate that work before continuing.
            if w.0 == 13 && !ctrl {
                s.worker.cancel();
                s.generation = s.generation.wrapping_add(1);
                s.busy = false;
            } else {
                return Ok(true.into());
            }
        }
        s.context = Some(ctx.clone());
        if w.0 == 13 {
            if s.draft().is_empty() {
                if ctrl
                    && s.mode == Mode::Chinese
                    && s.commit_on_select
                    && s.translate_typed
                    && s.recent.is_some()
                {
                    // Ctrl+Enter right after typing Chinese: translate the run.
                    s.target = translation::draft_target(shift);
                    drop(s);
                    selection::translate_recent(&self.state, &ctx)?;
                    return Ok(true.into());
                }
                // Nothing composed (e.g. empty translation mode): Enter is the app's.
                return Ok(false.into());
            }
            let translate = ctrl;
            if translate {
                s.target = translation::draft_target(shift);
            }
            if translate && s.mode == Mode::Chinese && s.commit_on_select && s.translate_typed {
                // Plain Chinese mode: commit what is composed as Chinese, then
                // translate the whole run it ends (Chinese typed just before it
                // included) and replace it with the translation. No draft mode
                // needed, and the Chinese stays in the document until then.
                if !confirm_all_candidates(&mut s) {
                    s.render();
                    return Ok(true.into());
                }
                s.translate_after_commit = true;
            } else if translate {
                // Ctrl+Enter translates the whole draft. In normal Chinese mode this
                // is a one-shot translation of the pinyin being composed; the
                // normal mode is restored after the translation is committed.
                s.mode = Mode::Translate;
                if !confirm_all_candidates(&mut s) {
                    s.render();
                    return Ok(true.into());
                }
            } else {
                // Plain Enter never calls the model. It outputs what was typed:
                // confirmed Chinese stays, unconverted pinyin as letters (nihao).
                commit_raw_input(&mut s);
                s.commit_ends_run = true;
            }
            if s.sentence.is_empty() {
                drop(s);
                cancel_composition(&self.state);
                return Ok(true.into());
            }
            s.generation = s.generation.wrapping_add(1);
            let kind = confirms_as(s.mode, translate);
            s.busy = true;
            s.status = if kind == EditKind::Translate {
                "正在确认中文草稿 · Esc 停止".into()
            } else {
                String::new()
            };
            let draft = s.draft();
            s.render();
            drop(s);
            request_edit(&self.state, &ctx, draft, kind)?;
            return Ok(true.into());
        }
        if s.mode == Mode::English {
            // English inside the draft (Shift was tapped while composing).
            let typed = if w.0 == 8 {
                None
            } else {
                match keymap::typed_char(w.0, shift, caps_lock_on()) {
                    Some(character) => Some(character),
                    // Caret keys: swallowed, the caret stays at the draft end.
                    None => return Ok(true.into()),
                }
            };
            drop(s);
            feed_text(&self.state, &ctx, typed)?;
            return Ok(true.into());
        }
        let key = if w.0 == 8 && s.preedit.is_empty() {
            None
        } else {
            let Some(key) = keymap::rime_key(w.0, shift) else {
                return Ok(false.into());
            };
            Some((key, if shift { 1 } else { 0 }))
        };
        drop(s);
        feed_key(&self.state, &ctx, key)?;
        Ok(true.into())
    }
    fn OnKeyUp(&self, context: Ref<'_, ITfContext>, w: WPARAM, l: LPARAM) -> Result<BOOL> {
        let _ = test_key_up(&self.state, &context, w.0, l);
        if let Some(ctx) = context.as_ref() {
            let toggle = {
                let Ok(mut s) = self.state.try_borrow_mut() else {
                    return Ok(false.into());
                };
                s.shift_tracker
                    .take_release(normalized_key(w.0, l), ctx.as_raw() as usize)
            };
            if toggle {
                let target = self
                    .state
                    .try_borrow()
                    .map(|s| s.normal_mode.toggled())
                    .unwrap_or(NormalMode::Chinese);
                switch_normal_mode(&self.state, ctx, target)?;
            }
        }
        // Shift-down was forwarded so capitals/shortcuts work normally. Forward
        // the paired key-up too; only the mode change is handled by this service.
        Ok(false.into())
    }
    fn OnPreservedKey(&self, context: Ref<'_, ITfContext>, guid: *const GUID) -> Result<BOOL> {
        if guid.is_null() || unsafe { *guid } != GUID_TOGGLE_NORMAL {
            return Ok(false.into());
        }
        let Some(ctx) = context.as_ref() else {
            return Ok(false.into());
        };
        let (ctrl, alt, shift) = modifiers();
        if !normal_toggle_shortcut(32, ctrl, alt, shift, win_held())
            || !context_keyboard_allowed(ctx)
        {
            return Ok(false.into());
        }
        let target = {
            let Ok(mut s) = self.state.try_borrow_mut() else {
                return Ok(false.into());
            };
            if !s.active {
                return Ok(false.into());
            }
            if s.normal_shortcut_latched {
                return Ok(true.into());
            }
            s.normal_shortcut_latched = true;
            s.shift_tracker.pending = None;
            s.normal_mode.toggled()
        };
        switch_normal_mode(&self.state, ctx, target)?;
        Ok(true.into())
    }
}
impl ITfCompositionSink_Impl for ClayTip_Impl {
    fn OnCompositionTerminated(
        &self,
        _ec: u32,
        composition: Ref<'_, ITfComposition>,
    ) -> Result<()> {
        if let Some(composition) = composition.as_ref() {
            clear_owned(&self.state, composition);
        }
        Ok(())
    }
}
impl ITfDisplayAttributeProvider_Impl for ClayTip_Impl {
    fn EnumDisplayAttributeInfo(&self) -> Result<IEnumTfDisplayAttributeInfo> {
        Ok(display_attributes::enumerator())
    }
    fn GetDisplayAttributeInfo(&self, guid: *const GUID) -> Result<ITfDisplayAttributeInfo> {
        if guid.is_null() {
            return Err(E_POINTER.into());
        }
        if unsafe { *guid } != display_attributes::GUID_DISPLAY_CLAY {
            return Err(windows::Win32::Foundation::E_INVALIDARG.into());
        }
        Ok(display_attributes::info())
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
        let tip: ITfTextInputProcessorEx = ClayTip::new().into();
        unsafe { tip.query(iid, out).ok() }
    }
    fn LockServer(&self, lock: BOOL) -> Result<()> {
        if lock.as_bool() {
            LOCKS.fetch_add(1, Ordering::SeqCst);
        } else {
            let _ = LOCKS.fetch_update(Ordering::SeqCst, Ordering::SeqCst, |v| v.checked_sub(1));
        }
        Ok(())
    }
}
#[no_mangle]
/// Standard COM class-factory export.
///
/// # Safety
/// Non-null GUID pointers must be readable, and `out` must point to writable
/// pointer storage. The caller owns and must release a successful COM result.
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
/// For the hot-update loader (clay_tip_loader.dll): whether Clay on this
/// thread is composing, translating or showing a card, which swapping to a
/// new DLL would interrupt. The loader retries a second later.
#[no_mangle]
pub extern "system" fn ClayTipBusy() -> BOOL {
    TIMERS
        .with(|timers| {
            let Ok(timers) = timers.try_borrow() else {
                return true;
            };
            timers.values().filter_map(Weak::upgrade).any(|state| {
                state
                    .try_borrow()
                    .map(|s| s.composition.is_some() || s.busy || s.selection.is_some())
                    .unwrap_or(true)
            })
        })
        .into()
}
#[no_mangle]
pub extern "system" fn DllCanUnloadNow() -> HRESULT {
    if OBJECTS.load(Ordering::SeqCst) == 0 && LOCKS.load(Ordering::SeqCst) == 0 {
        S_OK
    } else {
        S_FALSE
    }
}

#[cfg(test)]
mod edit_state_tests {
    use super::*;
    #[test]
    fn stale_edits_and_focus_changes_cannot_apply() {
        assert!(edit_is_current(7, 7, true, true, EditKind::Update));
        assert!(edit_is_current(7, 7, true, true, EditKind::Translate));
        assert!(edit_is_current(7, 7, true, true, EditKind::Finish));
        for kind in [EditKind::Update, EditKind::Translate, EditKind::Finish] {
            assert!(!edit_is_current(8, 7, true, true, kind));
            assert!(!edit_is_current(7, 7, true, false, kind));
            assert!(!edit_is_current(7, 7, false, true, kind));
        }
    }
    #[test]
    fn failed_old_finish_cannot_unlock_a_new_translation() {
        let state = Rc::new(RefCell::new(State::new()));
        {
            let mut s = state.borrow_mut();
            s.generation = 8;
            s.busy = true;
        }
        finish_failed(&state, 7, "stale");
        assert!(state.borrow().busy);
        finish_failed(&state, 8, "retry");
        assert!(!state.borrow().busy);
        assert_eq!(state.borrow().status, "retry");
    }
    #[test]
    fn reentrant_cancellation_and_failure_do_not_panic() {
        let state = Rc::new(RefCell::new(State::new()));
        let guard = state.borrow_mut();
        cancel_composition(&state);
        finish_failed(&state, 0, "reentrant");
        assert_eq!(guard.generation, 0);
    }
    #[test]
    fn clear_invalidates_pending_results_and_unlocks() {
        let mut state = State::new();
        state.generation = 4;
        state.busy = true;
        state.sentence = "你好".into();
        state.preedit = "shi jie".into();
        state.clear();
        assert_eq!(state.generation, 5);
        assert!(!state.busy);
        assert!(state.draft().is_empty());
    }
    #[test]
    fn default_chinese_and_plain_enter_never_request_a_model() {
        assert_eq!(Mode::default(), Mode::Chinese);
        assert_eq!(State::new().mode, Mode::Chinese);
        for mode in [Mode::Chinese, Mode::Translate] {
            let action = confirms_as(mode, false);
            assert_eq!(action, EditKind::CommitChinese);
            assert!(!requires_model(mode, action));
        }
        let default_actions = [
            EditKind::Update,
            confirms_as(Mode::Chinese, false),
            confirms_as(Mode::Chinese, true),
        ];
        let model_calls = default_actions
            .into_iter()
            .filter(|action| requires_model(Mode::Chinese, *action))
            .count();
        assert_eq!(model_calls, 0);
    }
    #[test]
    fn only_ctrl_enter_translates() {
        // Chinese input is the draft: the old draft-mode keys (F8,
        // Ctrl+Alt+E, Ctrl+Shift+F12) belong to the application again.
        for mode in [Mode::Chinese, Mode::English] {
            for has_draft in [false, true] {
                for (key, ctrl, alt, shift) in [
                    (0x77, false, false, false),
                    (0x45, true, true, false),
                    (0x7b, true, false, true),
                ] {
                    assert!(!capture_key(
                        mode, true, false, has_draft, key, ctrl, alt, shift, false
                    ));
                }
            }
        }
        assert_eq!(confirms_as(Mode::Translate, true), EditKind::Translate);
        assert!(requires_model(
            Mode::Translate,
            confirms_as(Mode::Translate, true)
        ));
        assert!(!requires_model(Mode::Chinese, EditKind::Translate));
    }
    #[test]
    fn cancel_restores_default_mode_and_invalidates_late_english() {
        let mut state = State::new();
        state.mode = Mode::Translate;
        state.busy = true;
        state.generation = 9;
        state.clear();
        assert_eq!(state.mode, Mode::Chinese);
        assert!(!state.busy);
        assert!(!edit_is_current(
            state.generation,
            9,
            true,
            true,
            EditKind::Finish
        ));
    }
}

#[cfg(test)]
mod english_mode_tests {
    use super::*;
    #[test]
    fn english_is_true_pass_through_for_printable_and_editing_keys() {
        for key in 0..=255 {
            for (ctrl, alt, shift, win) in [
                (false, false, false, false),
                (false, false, true, false),
                (true, false, false, false),
                (false, true, false, false),
                (true, false, true, false),
                (false, false, false, true),
            ] {
                let captured = capture_key(
                    Mode::English,
                    true,
                    false,
                    false,
                    key,
                    ctrl,
                    alt,
                    shift,
                    win,
                );
                let shortcut = !win && normal_toggle_shortcut(key, ctrl, alt, shift, win);
                assert_eq!(
                    captured, shortcut,
                    "key {key} must be forwarded unless it is an explicit mode shortcut"
                );
            }
        }
        for kind in [
            EditKind::Update,
            EditKind::Translate,
            EditKind::Finish,
            EditKind::CommitChinese,
        ] {
            assert!(!requires_model(Mode::English, kind));
        }
    }
    #[test]
    fn short_shift_only_changes_mode_when_it_was_a_solo_tap() {
        for key in [160, 161] {
            for duration in [0, 120, 350] {
                let mut tap = ShiftTracker::default();
                tap.down(key, true, 100, 7, false, false);
                assert!(tap.test_up(key, 100 + duration, 7, false));
                assert!(tap.take_release(key, 7));
                assert!(!tap.take_release(key, 7));
            }
            let mut held = ShiftTracker::default();
            held.down(key, true, 0, 7, false, false);
            assert!(!held.test_up(key, 351, 7, false));
            let mut changed = ShiftTracker::default();
            changed.down(key, true, 0, 7, false, false);
            assert!(!changed.test_up(key, 100, 8, false));
        }
    }
    #[test]
    fn uppercase_symbols_and_modifier_chords_never_toggle() {
        for other in [0x41, 0x31, 0xba, 0x11, 0x12, 0x5b, 161] {
            let mut tap = ShiftTracker::default();
            tap.down(160, true, 0, 7, false, false);
            tap.down(other, other == 161, 50, 7, false, false);
            assert!(!tap.test_up(160, 100, 7, false));
        }
        for other_held in [true] {
            let mut tap = ShiftTracker::default();
            tap.down(160, true, 0, 7, other_held, false);
            assert!(!tap.test_up(160, 100, 7, false));
        }
        let mut tap = ShiftTracker::default();
        tap.down(160, true, 0, 7, false, false);
        assert!(!tap.test_up(160, 100, 7, true));
        let mut repeat = ShiftTracker::default();
        repeat.down(160, true, 0, 7, false, true);
        assert!(!repeat.test_up(160, 100, 7, false));
    }
    #[test]
    fn repeats_do_not_restart_the_tap_timer_and_focus_reset_disarms_it() {
        let mut tap = ShiftTracker::default();
        tap.down(160, true, 0, 7, false, false);
        tap.down(160, true, 300, 7, false, true);
        assert!(!tap.test_up(160, 400, 7, false));
        tap.down(161, true, 500, 7, false, false);
        tap.reset();
        assert!(!tap.test_up(161, 550, 7, false));
    }
    #[test]
    fn temporary_translation_and_clear_restore_the_chosen_normal_mode() {
        let mut state = State::new();
        state.normal_mode = NormalMode::English;
        state.mode = Mode::Translate;
        state.busy = true;
        state.generation = 50;
        state.sentence = "保留中文".into();
        state.clear();
        assert_eq!(state.mode, Mode::English);
        assert_eq!(state.normal_mode, NormalMode::English);
        assert!(!state.busy);
        assert!(!edit_is_current(
            state.generation,
            50,
            true,
            true,
            EditKind::Finish
        ));
        state.clear();
        assert_eq!(state.mode, Mode::English);
        state.normal_mode = NormalMode::Chinese;
        state.clear();
        assert_eq!(state.mode, Mode::Chinese);
    }
    #[test]
    fn activation_starts_in_chinese_after_english() {
        // A reactivated TIP (rollback after a failed hot update, or TSF reusing
        // the object) also starts in Chinese and republishes it.
        let mut state = State::new();
        state.normal_mode = NormalMode::English;
        state.mode = Mode::English;
        state.pending_mode_hint = Some(NormalMode::English);
        state.published_mode = Some(input_mode::NormalInputMode::English);
        state.start_in_chinese();
        assert_eq!(state.normal_mode, NormalMode::Chinese);
        assert_eq!(state.mode, Mode::Chinese);
        assert_eq!(state.pending_mode_hint, None);
        assert_eq!(state.published_mode, None);
        state.clear();
        assert_eq!(state.mode, Mode::Chinese);
    }
    #[test]
    fn shift_and_ctrl_space_normal_switches_do_not_start_translation() {
        assert!(normal_toggle_shortcut(32, true, false, false, false));
        assert!(!normal_toggle_shortcut(32, true, false, true, false));
        assert!(!normal_toggle_shortcut(32, true, true, false, false));
        assert!(!normal_toggle_shortcut(32, true, false, false, true));
        assert_eq!(NormalMode::English.toggled(), NormalMode::Chinese);
        assert_eq!(NormalMode::Chinese.toggled(), NormalMode::English);
        assert!(!requires_model(Mode::Translate, EditKind::CommitChinese));
    }
}

#[cfg(test)]
mod interaction_tests {
    use super::*;
    #[test]
    fn english_inside_a_draft_writes_into_it() {
        // Shift tapped while composing: printable keys extend the draft, even
        // without the pinyin engine; caret keys stay with the draft.
        for key in [
            0x41, 0x5a, 0x30, 0x39, 32, 0xbe, 0xbc, 0xde, 0x60, 8, 13, 27, 37, 39, 46,
        ] {
            for shift in [false, true] {
                assert!(
                    capture_key(
                        Mode::English,
                        false,
                        false,
                        true,
                        key,
                        false,
                        false,
                        shift,
                        false
                    ),
                    "{key} shift={shift}"
                );
            }
        }
        // Ctrl+Enter translates the mixed draft; other chords stay the app's.
        assert!(capture_key(
            Mode::English,
            true,
            false,
            true,
            13,
            true,
            false,
            false,
            false
        ));
        for (key, ctrl, alt, win) in [
            (0x41, true, false, false),
            (0x43, true, false, false),
            (0x41, false, true, false),
            (0x41, false, false, true),
            (9, false, false, false),
            (0x70, false, false, false),
            (0x77, false, false, false),
        ] {
            assert!(
                !capture_key(Mode::English, true, false, true, key, ctrl, alt, false, win),
                "{key}"
            );
        }
        // No draft: English stays pass-through.
        assert!(!capture_key(
            Mode::English,
            true,
            false,
            false,
            0x41,
            false,
            false,
            false,
            false
        ));
        // Default draft input keeps the draft across Shift; commit_on_select
        // outputs it first.
        assert!(shift_keeps_draft(false));
        assert!(!shift_keeps_draft(true));
    }
    #[test]
    fn candidate_confirmation_keeps_the_draft_open() {
        // Default: a selection stays in the Chinese draft.
        assert_eq!(
            candidate_edit_kind(Mode::Chinese, true, false, false),
            EditKind::Update
        );
        // A lone punctuation mark with no draft is output at once.
        assert_eq!(
            candidate_edit_kind(Mode::Chinese, true, false, true),
            EditKind::CommitChinese
        );
        // settings.json "commit_on_select": true restores commit-per-selection.
        assert_eq!(
            candidate_edit_kind(Mode::Chinese, true, true, false),
            EditKind::CommitChinese
        );
        assert_eq!(
            candidate_edit_kind(Mode::Chinese, false, true, true),
            EditKind::Update
        );
        for (commit_on_select, direct) in [(false, false), (true, true)] {
            assert_eq!(
                candidate_edit_kind(Mode::Translate, true, commit_on_select, direct),
                EditKind::Update
            );
        }
    }
    fn captured(mode: Mode, has_draft: bool, key: usize, ctrl: bool, shift: bool) -> bool {
        capture_key(mode, true, false, has_draft, key, ctrl, false, shift, false)
    }
    #[test]
    fn enter_belongs_to_the_app_unless_something_is_composed() {
        for mode in [Mode::Chinese, Mode::Translate] {
            assert!(!captured(mode, false, 13, false, false), "{mode:?}");
            assert!(captured(mode, true, 13, false, false), "{mode:?}");
        }
        // Esc still leaves an empty temporary translation mode.
        assert!(captured(Mode::Translate, false, 27, false, false));
        assert!(!captured(Mode::Chinese, false, 27, false, false));
    }
    #[test]
    fn ctrl_enter_translates_any_chinese_composition_but_nothing_else() {
        assert!(captured(Mode::Chinese, true, 13, true, false));
        assert!(captured(Mode::Translate, true, 13, true, false));
        assert!(!captured(Mode::Chinese, false, 13, true, false));
        // English written inside a draft translates with it; plain English
        // (no draft) leaves Ctrl+Enter to the application.
        assert!(captured(Mode::English, true, 13, true, false));
        assert!(!captured(Mode::English, false, 13, true, false));
        // Ctrl+A/C/V/Backspace stay the application's. (Ctrl+Space is not in
        // this list: it is the 中/英 toggle and is always taken.)
        for key in [0x41, 0x43, 0x56, 8] {
            assert!(
                !captured(Mode::Chinese, true, key, true, false),
                "Ctrl+{key}"
            );
        }
        assert!(captured(Mode::Chinese, true, 32, true, false));
        assert_eq!(confirms_as(Mode::Translate, true), EditKind::Translate);
        assert_eq!(confirms_as(Mode::Translate, false), EditKind::CommitChinese);
    }
    #[test]
    fn shift_picks_japanese_and_nothing_else_about_ctrl_enter_changes() {
        assert_eq!(State::new().target, Target::English);
        assert_eq!(translation::draft_target(false), Target::English);
        assert_eq!(translation::draft_target(true), Target::Japanese);
        for target in [Target::English, Target::Japanese] {
            let shift = translation::draft_shortcut(target).contains("Shift");
            assert_eq!(translation::draft_target(shift), target);
        }
        // Taken with a draft only; otherwise Ctrl+Shift+Enter is the app's.
        for mode in [Mode::Chinese, Mode::English, Mode::Translate] {
            assert!(captured(mode, true, 13, true, true), "{mode:?}");
            assert!(!captured(mode, false, 13, true, true), "{mode:?}");
        }
        // Shift+Enter without Ctrl never asks for a translation.
        assert_eq!(confirms_as(Mode::Chinese, false), EditKind::CommitChinese);
    }
    #[test]
    fn translate_selection_shortcut_works_in_every_mode_but_not_mid_composition() {
        for mode in [Mode::Chinese, Mode::English, Mode::Translate] {
            assert!(capture_key(
                mode, true, false, false, 0x54, true, true, false, false
            ));
            // With Shift (Japanese) too, under the same conditions.
            assert!(capture_key(
                mode, true, false, false, 0x54, true, true, true, false
            ));
            assert!(!capture_key(
                mode, true, false, true, 0x54, true, true, true, false
            ));
            // Even without a pinyin engine (English-only fallback).
            assert!(capture_key(
                mode, false, false, false, 0x54, true, true, false, false
            ));
            // Composing or committing: Ctrl+Alt+T stays the application's.
            assert!(!capture_key(
                mode, true, false, true, 0x54, true, true, false, false
            ));
            assert!(!capture_key(
                mode, true, true, false, 0x54, true, true, false, false
            ));
            // Win held, or plain Ctrl+T (new tab), is never taken.
            assert!(!capture_key(
                mode, true, false, false, 0x54, true, true, false, true
            ));
            assert!(!capture_key(
                mode, true, false, false, 0x54, true, false, false, false
            ));
        }
    }
    #[test]
    fn chinese_mode_emits_chinese_punctuation_without_a_draft() {
        for key in [0xbc, 0xbe, 0xba, 0xbf, 0xde, 0xdb] {
            assert!(captured(Mode::Chinese, false, key, false, false), "{key}");
        }
        assert!(
            captured(Mode::Chinese, false, 0x31, false, true),
            "Shift+1 is !"
        );
        assert!(
            !captured(Mode::Chinese, false, 0x31, false, false),
            "plain digits pass"
        );
        for key in [32, 8, 9, 37, 46] {
            assert!(!captured(Mode::Chinese, false, key, false, false), "{key}");
        }
    }
    #[test]
    fn raw_commit_falls_back_to_visible_letters_without_an_engine() {
        let mut state = State::new();
        state.preedit = "ni hao".into();
        commit_raw_input(&mut state);
        assert_eq!(state.sentence, "nihao");
        assert!(state.preedit.is_empty());
        let mut partial = State::new();
        partial.preedit = "你好shi jie".into();
        commit_raw_input(&mut partial);
        assert_eq!(partial.sentence, "你好shijie");
    }
}

#[cfg(test)]
mod shift_message_tests {
    use super::*;
    #[test]
    fn real_generic_vk_shift_messages_keep_left_and_right_separate() {
        let left_down = LPARAM(0x002a0001);
        let right_down = LPARAM(0x00360001);
        let left_up = LPARAM(0xc02a0001u32 as isize);
        let right_up = LPARAM(0xc0360001u32 as isize);
        assert_eq!(normalized_key(16, left_down), 160);
        assert_eq!(normalized_key(16, right_down), 161);
        assert_eq!(normalized_key(16, left_up), 160);
        assert_eq!(normalized_key(16, right_up), 161);
        let mut tracker = ShiftTracker::default();
        tracker.down(normalized_key(16, left_down), true, 0, 7, false, false);
        tracker.down(normalized_key(16, right_down), true, 10, 7, true, false);
        assert!(!tracker.test_up(normalized_key(16, left_up), 100, 7, false));
        assert!(!tracker.test_up(normalized_key(16, right_up), 110, 7, false));
    }
    #[test]
    fn normal_english_does_not_depend_on_rime_readiness() {
        assert!(!capture_key(
            Mode::English,
            false,
            false,
            false,
            0x41,
            false,
            false,
            false,
            false
        ));
        assert!(capture_key(
            Mode::English,
            false,
            false,
            false,
            32,
            true,
            false,
            false,
            false
        ));
        assert!(!capture_key(
            Mode::English,
            false,
            false,
            false,
            0x45,
            true,
            true,
            false,
            false
        ));
        assert!(capture_key(
            Mode::Chinese,
            false,
            false,
            false,
            32,
            true,
            false,
            false,
            false
        ));
    }
}
