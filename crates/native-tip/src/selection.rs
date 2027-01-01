//! Translating text that is already in the document.
//!
//! * Typed run (Ctrl+Enter): the Chinese this IME just committed, contiguous in
//!   the focused field, is remembered as a range. Ctrl+Enter (after committing
//!   any pinyin still being composed) translates the whole run and replaces it
//!   with English, Ctrl+Shift+Enter with Japanese. No mode has to be entered
//!   first; Space/digit selection commits as usual. The run ends at Enter, caret
//!   movement, a mode switch or focus change.
//! * Selection (Ctrl+Alt+T): select text, read the result in the card, then
//!   Enter (or a click) replaces the selection, Ctrl+C copies it, Esc closes.
//!   Chinese goes to English and English to Chinese; Ctrl+Alt+Shift+T goes to
//!   Japanese from either.
//!
//! The Chinese stays in the document until the translation replaces it in one
//! edit, and nothing is replaced if that text changed in the meantime.
use super::*;
use candidate_ui::{Direction, SelectionView};

/// Longest selection sent to the local model, in UTF-16 units.
const MAX_SELECTION: usize = 2000;
/// TS_CHAR_EMBEDDED: an embedded object (image, table cell marker) in a range.
const EMBEDDED: char = '\u{FFFC}';

/// Chinese committed by this IME, contiguous, caret expected at its end.
pub(super) struct RecentRun {
    pub(super) context: ITfContext,
    range: ITfRange,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum JobKind {
    /// Ctrl+Alt+(Shift+)T: show the result, replace only when the user accepts.
    Selection,
    /// Ctrl+(Shift+)Enter on the typed run: replace as soon as the result arrives.
    Run,
}
pub(super) struct SelectionJob {
    kind: JobKind,
    context: ITfContext,
    range: ITfRange,
    /// Exact document text when the job started; must still match to replace.
    raw: String,
    /// Normalised text shown and sent to the model.
    source: String,
    line_break: &'static str,
    target: Target,
    /// English follows English/ASCII text directly: insert a separating space.
    lead_space: bool,
    generation: u64,
    result: Option<String>,
    error: Option<String>,
}
impl SelectionJob {
    pub(super) fn context(&self) -> &ITfContext {
        &self.context
    }
    fn view(&self) -> SelectionView {
        SelectionView {
            source: self.source.clone(),
            direction: match self.target {
                Target::English => Direction::ChineseToEnglish,
                Target::Chinese => Direction::EnglishToChinese,
                Target::Japanese if translate_to_chinese(&self.source) => {
                    Direction::EnglishToJapanese
                }
                Target::Japanese => Direction::ChineseToJapanese,
            },
            result: self.result.clone(),
            error: self.error.clone(),
            run: self.kind == JobKind::Run,
        }
    }
    fn into_recent(self) -> RecentRun {
        RecentRun {
            context: self.context,
            range: self.range,
        }
    }
}

/// Ctrl+Alt+T, or Ctrl+Alt+Shift+T for Japanese (see `selection_target`).
pub(super) fn is_shortcut(key: usize, ctrl: bool, alt: bool) -> bool {
    key == 0x54 && ctrl && alt
}

/// What a key does while the selection card is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SelectionKey {
    Accept,
    Copy,
    Close,
    Retry,
    /// Modifier on its own: keep the card, let the application see the key.
    Ignore,
    /// Anything else closes the card and is handled normally (typing goes on).
    Dismiss,
}
pub(super) fn key_action(
    ready: bool,
    key: usize,
    ctrl: bool,
    alt: bool,
    shift: bool,
) -> SelectionKey {
    match key {
        16 | 17 | 18 | 91 | 92 | 160..=165 => SelectionKey::Ignore,
        27 => SelectionKey::Close,
        13 if ready && !ctrl && !alt && !shift => SelectionKey::Accept,
        0x43 if ready && ctrl && !alt && !shift => SelectionKey::Copy,
        _ if is_shortcut(key, ctrl, alt) => SelectionKey::Retry,
        _ => SelectionKey::Dismiss,
    }
}
pub(super) fn pending_key(
    s: &State,
    key: usize,
    ctrl: bool,
    alt: bool,
    shift: bool,
) -> Option<SelectionKey> {
    // A typed-run result is applied automatically: Enter/Ctrl+C are not taken.
    s.selection.as_ref().map(|job| {
        key_action(
            job.kind == JobKind::Selection && job.result.is_some(),
            key,
            ctrl,
            alt,
            shift,
        )
    })
}

/// Ctrl+Enter (English) or Ctrl+Shift+Enter (Japanese) with nothing composed
/// translates the typed run (normal Chinese mode only, and only while the run
/// is still fresh).
#[allow(clippy::too_many_arguments)]
pub(super) fn takes_ctrl_enter(
    mode: Mode,
    has_run: bool,
    has_draft: bool,
    busy: bool,
    key: usize,
    ctrl: bool,
    alt: bool,
    win: bool,
) -> bool {
    mode == Mode::Chinese && has_run && !has_draft && !busy && key == 13 && ctrl && !alt && !win
}
/// Keys the application handles without leaving the sentence: modifiers on
/// their own, Backspace (the range shrinks with the text), and digits/space
/// typed inline (明天3点; the next commit joins across them). Everything else
/// the IME does not take (Enter, Tab, arrows, Home/End, shortcuts) ends the run.
pub(super) fn key_keeps_run(key: usize, chord: bool) -> bool {
    matches!(key, 8 | 16 | 17 | 18 | 20 | 91 | 92 | 160..=165)
        || (!chord && matches!(key, 32 | 0x30..=0x39 | 0x60..=0x69 | 0x6E))
}
pub(super) fn note_key(state: &Rc<RefCell<State>>, key: usize, eaten: bool) {
    let (ctrl, alt, _) = modifiers();
    if !eaten && !key_keeps_run(key, ctrl || alt || win_held()) {
        if let Ok(mut s) = state.try_borrow_mut() {
            s.recent = None;
        }
    }
}
/// English directly after English/ASCII text gets a separating space.
fn needs_lead_space(before: Option<char>, english: &str) -> bool {
    before.is_some_and(|c| c.is_ascii_alphanumeric() || ".,;:!?)]}\"'".contains(c))
        && english
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphanumeric() || "\"'([".contains(c))
}
fn has_chinese(text: &str) -> bool {
    text.chars()
        .any(|c| matches!(c as u32, 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF))
}

/// Mostly Chinese text goes to English; anything else (English, code) to Chinese.
/// Roughly one CJK character per English word of five letters.
fn translate_to_chinese(text: &str) -> bool {
    let cjk = text
        .chars()
        .filter(|c| matches!(*c as u32, 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF))
        .count();
    let letters = text.chars().filter(char::is_ascii_alphabetic).count();
    cjk < letters.div_ceil(5).max(1)
}
/// Without Shift the language follows the text; with Shift it is Japanese.
fn selection_target(source: &str, to_japanese: bool) -> Target {
    if to_japanese {
        Target::Japanese
    } else if translate_to_chinese(source) {
        Target::Chinese
    } else {
        Target::English
    }
}
/// Text as sent to the model, plus the document's own line-break style so an
/// accepted multi-line translation is written back the way the editor expects.
fn normalise(raw: &str) -> (String, &'static str) {
    let line_break = if raw.contains("\r\n") {
        "\r\n"
    } else if raw.contains('\r') {
        "\r"
    } else {
        "\n"
    };
    let text = raw
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace(EMBEDDED, "");
    (text.trim().to_string(), line_break)
}
fn with_line_breaks(text: &str, line_break: &str) -> String {
    text.replace("\r\n", "\n").replace('\n', line_break)
}

fn run_output_title(target: Target) -> String {
    format!("{}已上屏 · Ctrl+Z 撤销", translation::language_name(target))
}

fn render(s: &mut State) {
    if let Some(view) = s.selection.as_ref().map(SelectionJob::view) {
        s.ui.show_selection(view);
    }
}
fn locked() -> windows::core::Error {
    windows::core::Error::from_hresult(TF_E_LOCKED)
}

/// Ctrl+Alt+(Shift+)T: read the current selection in an edit session, then
/// translate it.
pub(super) fn start(
    state: &Rc<RefCell<State>>,
    context: &ITfContext,
    to_japanese: bool,
) -> Result<()> {
    {
        let mut s = state.try_borrow_mut().map_err(|_| locked())?;
        s.worker.cancel();
        s.generation = s.generation.wrapping_add(1);
        s.selection = None;
        // Translation is about to be requested: load the model meanwhile.
        s.worker.warm_up();
    }
    request(state, context, Step::Read { to_japanese })
}
pub(super) fn close(state: &Rc<RefCell<State>>) {
    if let Ok(mut s) = state.try_borrow_mut() {
        if let Some(job) = s.selection.take() {
            s.worker.cancel();
            s.generation = s.generation.wrapping_add(1);
            s.ui.hide();
            diagnostics::event("selection_closed", "");
            // A stopped/failed typed-run translation keeps its Chinese and can
            // be retried with Ctrl+Enter.
            if job.kind == JobKind::Run {
                s.recent = Some(job.into_recent());
            }
        }
    }
}
/// Remember Chinese just committed by a composition (called inside the commit
/// edit session, after the text is in place). Extends the run when the new
/// text directly follows it; then optionally translates the whole run.
pub(super) unsafe fn note_commit(
    state: &Rc<RefCell<State>>,
    context: &ITfContext,
    ec: u32,
    committed: &ITfRange,
    ends_run: bool,
    translate: bool,
) {
    {
        let Ok(mut s) = state.try_borrow_mut() else {
            return;
        };
        let previous = s.recent.take();
        if ends_run {
            return;
        }
        let Ok(range) = committed.Clone() else {
            return;
        };
        // Text typed at either edge later is not part of this commit.
        let _ = range.SetGravity(ec, TF_GRAVITY_FORWARD, TF_GRAVITY_BACKWARD);
        let extended = previous.filter(|run| {
            run.context.as_raw() == context.as_raw()
                && joins(&run.range, &range, ec)
                && run.range.ShiftEndToRange(ec, &range, TF_ANCHOR_END).is_ok()
        });
        s.recent = Some(extended.unwrap_or(RecentRun {
            context: context.clone(),
            range,
        }));
    }
    if translate {
        let _ = begin_run(state, context, ec);
    }
}
/// The new commit continues the run: it starts where the run ends, or after a
/// short single-line gap the app inserted directly (digits, spaces: 明天3点).
unsafe fn joins(run: &ITfRange, next: &ITfRange, ec: u32) -> bool {
    if run
        .IsEqualEnd(ec, next, TF_ANCHOR_START)
        .is_ok_and(|v| v.as_bool())
    {
        return true;
    }
    if !run
        .CompareEnd(ec, next, TF_ANCHOR_START)
        .is_ok_and(|order| order < 0)
    {
        return false;
    }
    let Ok(gap) = run.Clone() else {
        return false;
    };
    if gap.Collapse(ec, TF_ANCHOR_END).is_err()
        || gap.ShiftEndToRange(ec, next, TF_ANCHOR_START).is_err()
    {
        return false;
    }
    let mut buffer = [0u16; MAX_GAP + 1];
    let mut len = 0u32;
    if gap.GetText(ec, 0, &mut buffer, &mut len).is_err() {
        return false;
    }
    inline_gap(&String::from_utf16_lossy(
        &buffer[..(len as usize).min(buffer.len())],
    ))
}
const MAX_GAP: usize = 32;
/// Text typed straight into the app inside a Chinese sentence.
fn inline_gap(text: &str) -> bool {
    !text.is_empty()
        && text.chars().count() <= MAX_GAP
        && text.chars().all(|c| c == ' ' || c.is_ascii_graphic())
}
/// Ctrl+Enter with nothing composed: translate the typed run.
pub(super) fn translate_recent(state: &Rc<RefCell<State>>, context: &ITfContext) -> Result<()> {
    {
        let mut s = state.try_borrow_mut().map_err(|_| locked())?;
        s.worker.cancel();
        s.generation = s.generation.wrapping_add(1);
        s.selection = None;
    }
    request(state, context, Step::Run)
}
/// Read the run (caret must still be at its end) and start translating it.
unsafe fn begin_run(state: &Rc<RefCell<State>>, context: &ITfContext, ec: u32) -> Result<()> {
    let run = {
        let mut s = state.try_borrow_mut().map_err(|_| locked())?;
        s.recent
            .take()
            .filter(|run| run.context.as_raw() == context.as_raw())
    };
    let Some(run) = run else {
        return nothing_to_translate(state);
    };
    let at_end = current_selection(context, ec)?.is_some_and(|caret| {
        caret.IsEmpty(ec).is_ok_and(|v| v.as_bool())
            && caret
                .IsEqualStart(ec, &run.range, TF_ANCHOR_END)
                .is_ok_and(|v| v.as_bool())
    });
    if !at_end {
        diagnostics::event("run_caret_moved", "");
        if let Ok(mut s) = state.try_borrow_mut() {
            s.ui.flash_error(
                "光标已离开刚输入的中文",
                "再按一次交给应用 · 选中文字可 Ctrl+Alt+T",
            );
        }
        return Ok(());
    }
    let raw = range_text(&run.range, ec)?;
    if raw.encode_utf16().count() > MAX_SELECTION {
        if let Ok(mut s) = state.try_borrow_mut() {
            s.ui.flash_error(
                "这段中文太长",
                &format!("一次最多翻译 {MAX_SELECTION} 字；选中一部分后 Ctrl+Alt+T"),
            );
        }
        return Ok(());
    }
    let (source, line_break) = normalise(&raw);
    if !has_chinese(&source) {
        return nothing_to_translate(state);
    }
    let lead_space = needs_lead_space(char_before(&run.range, ec), "A");
    let anchor = text_rect(context, ec, &run.range);
    let mut s = state.try_borrow_mut().map_err(|_| locked())?;
    match anchor {
        Some(rect) => s.ui.set_anchor(rect.left, rect.top, rect.bottom),
        None => s.ui.anchor_to_caret(),
    }
    let generation = s.generation;
    let target = s.target;
    let started = s.worker.start(generation, source.clone(), target);
    diagnostics::event(
        "run_translation_start",
        &format!("chars={} target={}", source.chars().count(), target.code()),
    );
    s.selection = Some(SelectionJob {
        kind: JobKind::Run,
        context: context.clone(),
        range: run.range,
        raw,
        source,
        line_break,
        target,
        lead_space,
        generation,
        result: None,
        error: started.err(),
    });
    render(&mut s);
    Ok(())
}
fn nothing_to_translate(state: &Rc<RefCell<State>>) -> Result<()> {
    if let Ok(mut s) = state.try_borrow_mut() {
        s.ui.flash_error(
            "没有可翻译的中文",
            "打完中文按 Ctrl+Enter · 或选中文字按 Ctrl+Alt+T",
        );
    }
    Ok(())
}
unsafe fn char_before(range: &ITfRange, ec: u32) -> Option<char> {
    let probe = range.Clone().ok()?;
    probe.Collapse(ec, TF_ANCHOR_START).ok()?;
    let mut moved = 0;
    probe
        .ShiftStart(ec, -1, &mut moved, std::ptr::null())
        .ok()?;
    if moved != -1 {
        return None;
    }
    let mut buffer = [0u16; 2];
    let mut len = 0u32;
    probe.GetText(ec, 0, &mut buffer, &mut len).ok()?;
    if len == 0 {
        return None;
    }
    char::from_u32(buffer[0] as u32)
}
unsafe fn text_rect(context: &ITfContext, ec: u32, range: &ITfRange) -> Option<RECT> {
    let view = context.GetActiveView().ok()?;
    let mut rect = RECT::default();
    let mut clipped = BOOL::default();
    view.GetTextExt(ec, range, &mut rect, &mut clipped).ok()?;
    Some(rect)
}
pub(super) fn accept(state: &Rc<RefCell<State>>) -> Result<()> {
    let context = {
        let s = state.try_borrow().map_err(|_| locked())?;
        match s.selection.as_ref() {
            Some(job) if job.result.is_some() => job.context.clone(),
            _ => return Ok(()),
        }
    };
    request(state, &context, Step::Replace)
}
pub(super) fn copy_result(state: &Rc<RefCell<State>>) {
    let Ok(mut s) = state.try_borrow_mut() else {
        return;
    };
    let Some(text) = s
        .selection
        .as_ref()
        .and_then(|job| job.result.as_ref().map(|r| with_line_breaks(r, "\r\n")))
    else {
        return;
    };
    if copy_to_clipboard(s.message_window, &text) {
        diagnostics::event("selection_copied", "");
        s.selection = None;
        s.ui.flash_success("译文已复制");
    } else {
        diagnostics::event("selection_copy_failed", "");
        s.selection = None;
        s.ui.flash_error("剪贴板被占用，未复制", "稍后再选中文字按 Ctrl+Alt+T");
    }
}
/// Deliver a worker result. Returns false when it belongs to something else.
pub(super) fn on_result(
    state: &Rc<RefCell<State>>,
    generation: u64,
    result: &std::result::Result<String, String>,
) -> bool {
    let Ok(mut s) = state.try_borrow_mut() else {
        return false;
    };
    let Some(job) = s.selection.as_mut() else {
        return false;
    };
    if job.generation != generation || job.result.is_some() || job.error.is_some() {
        return false;
    }
    match result {
        Ok(text) if !text.trim().is_empty() => {
            diagnostics::event("selection_translated", "");
            job.result = Some(text.trim().to_string());
            if job.kind == JobKind::Run {
                drop(s);
                let _ = accept(state);
                return true;
            }
        }
        Ok(_) => {
            diagnostics::event("selection_translation_empty", "");
            job.error = Some("模型没有返回译文".into());
        }
        Err(error) => {
            // Fixed project messages only, never document text.
            diagnostics::event("selection_translation_failed", error);
            job.error = Some(error.clone());
        }
    }
    render(&mut s);
    true
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    Read { to_japanese: bool },
    Run,
    Replace,
}
fn request(state: &Rc<RefCell<State>>, context: &ITfContext, step: Step) -> Result<()> {
    let (tid, generation) = {
        let s = state.try_borrow().map_err(|_| locked())?;
        (s.client_id, s.generation)
    };
    let session: ITfEditSession = SelectionSession {
        state: state.clone(),
        context: context.clone(),
        generation,
        step,
        _count: ObjectCount::new(),
    }
    .into();
    let flags = match step {
        Step::Read { .. } | Step::Run => TF_ES_ASYNCDONTCARE | TF_ES_READ,
        Step::Replace => TF_ES_ASYNCDONTCARE | TF_ES_READWRITE,
    };
    match unsafe { context.RequestEditSession(tid, &session, flags) } {
        Ok(hr) if hr.is_ok() => Ok(()),
        Ok(hr) => {
            diagnostics::event("selection_edit_refused", &format!("{:08X}", hr.0));
            fail(state, "文档暂时不允许读取或修改；请稍后重试");
            Ok(())
        }
        Err(error) => {
            diagnostics::event("selection_edit_failed", &format!("{:08X}", error.code().0));
            fail(state, "文档暂时不允许读取或修改；请稍后重试");
            Err(error)
        }
    }
}
fn fail(state: &Rc<RefCell<State>>, message: &str) {
    if let Ok(mut s) = state.try_borrow_mut() {
        match s.selection.as_mut() {
            Some(job) => {
                job.result = None;
                job.error = Some(message.into());
                render(&mut s);
            }
            None => s.ui.flash_error("无法翻译选中文字", message),
        }
    }
}

#[implement(ITfEditSession)]
struct SelectionSession {
    state: Rc<RefCell<State>>,
    context: ITfContext,
    generation: u64,
    step: Step,
    _count: ObjectCount,
}
impl ITfEditSession_Impl for SelectionSession_Impl {
    fn DoEditSession(&self, ec: u32) -> Result<()> {
        let current = self.state.try_borrow().is_ok_and(|s| {
            s.active && s.generation == self.generation && focused(&s, &self.context)
        });
        if !current {
            return Ok(());
        }
        unsafe {
            match self.step {
                Step::Read { to_japanese } => self.read(ec, to_japanese),
                Step::Run => begin_run(&self.state, &self.context, ec),
                Step::Replace => self.replace(ec),
            }
        }
    }
}
/// The default selection as a range, or None when there is none.
unsafe fn current_selection(context: &ITfContext, ec: u32) -> Result<Option<ITfRange>> {
    let mut selected = [TF_SELECTION::default()];
    let mut fetched = 0;
    let result = context.GetSelection(ec, TF_DEFAULT_SELECTION, &mut selected, &mut fetched);
    let range = std::mem::ManuallyDrop::take(&mut selected[0].range);
    result?;
    Ok(if fetched == 1 { range } else { None })
}
/// Up to MAX_SELECTION + 1 UTF-16 units of `range` (one more than allowed, so
/// an over-long selection is detected instead of silently cut).
unsafe fn range_text(range: &ITfRange, ec: u32) -> Result<String> {
    let mut buffer = vec![0u16; MAX_SELECTION + 1];
    let mut len = 0u32;
    range.GetText(ec, 0, &mut buffer, &mut len)?;
    Ok(String::from_utf16_lossy(
        &buffer[..(len as usize).min(buffer.len())],
    ))
}
impl SelectionSession_Impl {
    unsafe fn read(&self, ec: u32, to_japanese: bool) -> Result<()> {
        let Some(range) = current_selection(&self.context, ec)? else {
            return self.nothing_selected();
        };
        if range.IsEmpty(ec)?.as_bool() {
            return self.nothing_selected();
        }
        if keyboard_disabled(&self.context) || private_scope(&self.context, ec, &range) {
            // Password and private fields are never read or sent anywhere.
            diagnostics::event("selection_private_scope", "");
            return Ok(());
        }
        let raw = range_text(&range, ec)?;
        if raw.encode_utf16().count() > MAX_SELECTION {
            let mut s = self.state.try_borrow_mut().map_err(|_| locked())?;
            s.ui.flash_error(
                "选中的文字太长",
                &format!("一次最多翻译 {MAX_SELECTION} 字，请分段选中"),
            );
            return Ok(());
        }
        let (source, line_break) = normalise(&raw);
        if source.is_empty() {
            return self.nothing_selected();
        }
        let anchor = text_rect(&self.context, ec, &range);
        let target = selection_target(&source, to_japanese);
        let mut s = self.state.try_borrow_mut().map_err(|_| locked())?;
        match anchor {
            Some(rect) => s.ui.set_anchor(rect.left, rect.top, rect.bottom),
            None => s.ui.anchor_to_caret(),
        }
        let started = s.worker.start(self.generation, source.clone(), target);
        diagnostics::event(
            "selection_translation_start",
            &format!("chars={} target={}", source.chars().count(), target.code()),
        );
        s.selection = Some(SelectionJob {
            kind: JobKind::Selection,
            context: self.context.clone(),
            range,
            raw,
            source,
            line_break,
            target,
            lead_space: false,
            generation: self.generation,
            result: None,
            error: started.err(),
        });
        render(&mut s);
        Ok(())
    }
    fn nothing_selected(&self) -> Result<()> {
        if let Ok(mut s) = self.state.try_borrow_mut() {
            s.ui.flash_error(
                "先选中要翻译的文字",
                "选中后按 Ctrl+Alt+T 中英互译 · 加 Shift 译成日文",
            );
        }
        Ok(())
    }
    unsafe fn replace(&self, ec: u32) -> Result<()> {
        let (kind, target, range, raw, text) = {
            let s = self.state.try_borrow().map_err(|_| locked())?;
            let Some(job) = s.selection.as_ref() else {
                return Ok(());
            };
            if job.context.as_raw() != self.context.as_raw() {
                return Ok(());
            }
            let Some(result) = job.result.as_ref() else {
                return Ok(());
            };
            let translated = with_line_breaks(result, job.line_break);
            (
                job.kind,
                job.target,
                job.range.clone(),
                job.raw.clone(),
                if job.lead_space && needs_lead_space(Some('a'), &translated) {
                    format!(" {translated}")
                } else {
                    translated
                },
            )
        };
        // Only replace exactly what was translated, holding the same text (and,
        // for a selection, still selected). Otherwise keep the document as is.
        let selection = current_selection(&self.context, ec)?;
        let caret_at_end = selection.as_ref().is_some_and(|caret| {
            caret.IsEmpty(ec).is_ok_and(|v| v.as_bool())
                && caret
                    .IsEqualStart(ec, &range, TF_ANCHOR_END)
                    .is_ok_and(|v| v.as_bool())
        });
        let still_selected = selection.as_ref().is_some_and(|selected| {
            selected
                .IsEqualStart(ec, &range, TF_ANCHOR_START)
                .is_ok_and(|v| v.as_bool())
                && selected
                    .IsEqualEnd(ec, &range, TF_ANCHOR_END)
                    .is_ok_and(|v| v.as_bool())
        });
        let unchanged = (kind == JobKind::Run || still_selected) && range_text(&range, ec)? == raw;
        if !unchanged {
            diagnostics::event("selection_changed_before_replace", "");
            let mut s = self.state.try_borrow_mut().map_err(|_| locked())?;
            if let Some(job) = s.selection.as_mut() {
                job.result = None;
                job.error = Some(if kind == JobKind::Run {
                    format!(
                        "这段中文已被改动，未替换；{} 重新翻译",
                        translation::draft_shortcut(target)
                    )
                } else {
                    format!(
                        "选中的文字已变化，未替换；请重新选中后 {}",
                        translation::selection_shortcut(target)
                    )
                });
            }
            render(&mut s);
            return Ok(());
        }
        range.SetText(ec, 0, &text.encode_utf16().collect::<Vec<_>>())?;
        if kind == JobKind::Run && !caret_at_end {
            // The user moved on: leave their caret where it is.
            diagnostics::event("run_replaced", "caret_elsewhere");
            let mut s = self.state.try_borrow_mut().map_err(|_| locked())?;
            s.selection = None;
            s.generation = s.generation.wrapping_add(1);
            s.ui.flash_success(&run_output_title(target));
            return Ok(());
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
        let _ = self
            .context
            .SetSelection(ec, std::slice::from_ref(&selection));
        std::mem::ManuallyDrop::drop(&mut selection.range);
        diagnostics::event(
            if kind == JobKind::Run {
                "run_replaced"
            } else {
                "selection_replaced"
            },
            "",
        );
        let mut s = self.state.try_borrow_mut().map_err(|_| locked())?;
        s.selection = None;
        s.recent = None;
        s.generation = s.generation.wrapping_add(1);
        if kind == JobKind::Run {
            s.ui.flash_success(&run_output_title(target));
        } else {
            s.ui.flash_success("译文已替换 · Ctrl+Z 撤销");
        }
        Ok(())
    }
}

fn copy_to_clipboard(owner: windows_sys::Win32::Foundation::HWND, text: &str) -> bool {
    use windows_sys::Win32::{
        Foundation::GlobalFree,
        System::{DataExchange::*, Memory::*},
    };
    const CF_UNICODETEXT: u32 = 13;
    let utf16: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
    unsafe {
        // A NULL owner makes SetClipboardData fail after EmptyClipboard.
        if owner.is_null() || OpenClipboard(owner) == 0 {
            return false;
        }
        let mut ok = false;
        if EmptyClipboard() != 0 {
            let memory = GlobalAlloc(GMEM_MOVEABLE, utf16.len() * 2);
            if !memory.is_null() {
                let target = GlobalLock(memory) as *mut u16;
                if target.is_null() {
                    GlobalFree(memory);
                } else {
                    std::ptr::copy_nonoverlapping(utf16.as_ptr(), target, utf16.len());
                    GlobalUnlock(memory);
                    ok = !SetClipboardData(CF_UNICODETEXT, memory).is_null();
                    if !ok {
                        GlobalFree(memory);
                    }
                }
            }
        }
        CloseClipboard();
        ok
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shortcut_is_ctrl_alt_t_only() {
        assert!(is_shortcut(0x54, true, true));
        assert!(!is_shortcut(0x54, true, false));
        assert!(!is_shortcut(0x54, false, true));
        assert!(!is_shortcut(0x45, true, true));
    }
    #[test]
    fn shift_sends_any_selection_to_japanese_and_nothing_else_does() {
        for source in ["请把会议纪要发给我", "Ship it after lunch."] {
            assert_eq!(selection_target(source, true), Target::Japanese);
            assert_ne!(selection_target(source, false), Target::Japanese);
        }
        assert_eq!(selection_target("明天见", false), Target::English);
        assert_eq!(selection_target("See you", false), Target::Chinese);
    }
    #[test]
    fn card_keys_accept_copy_close_and_let_typing_through() {
        use SelectionKey::*;
        assert_eq!(key_action(true, 13, false, false, false), Accept);
        assert_eq!(key_action(true, 0x43, true, false, false), Copy);
        assert_eq!(key_action(true, 27, false, false, false), Close);
        assert_eq!(key_action(false, 27, false, false, false), Close);
        assert_eq!(key_action(true, 0x54, true, true, false), Retry);
        // With Shift: the same selection again, into Japanese.
        assert_eq!(key_action(true, 0x54, true, true, true), Retry);
        // Nothing to accept yet: Enter belongs to the application again.
        assert_eq!(key_action(false, 13, false, false, false), Dismiss);
        assert_eq!(key_action(false, 0x43, true, false, false), Dismiss);
        // Shift+Enter, letters and navigation close the card and act normally.
        assert_eq!(key_action(true, 13, false, false, true), Dismiss);
        assert_eq!(key_action(true, 0x41, false, false, false), Dismiss);
        assert_eq!(key_action(true, 37, false, false, false), Dismiss);
        for modifier in [16, 17, 18, 160, 161, 162, 163, 164, 165, 91, 92] {
            assert_eq!(key_action(true, modifier, false, false, false), Ignore);
        }
    }
    #[test]
    fn direction_follows_the_dominant_language() {
        assert!(!translate_to_chinese("请把会议纪要发给我"));
        assert!(!translate_to_chinese("这个 API 很好用"));
        assert!(translate_to_chinese("Ship it after lunch."));
        assert!(translate_to_chinese(
            "Hello 世界 is the usual first program"
        ));
        assert!(translate_to_chinese("OK"));
        assert!(translate_to_chinese("fn main() {}"));
    }
    #[test]
    fn ctrl_enter_takes_the_typed_run_only_in_plain_chinese_mode() {
        let take = |mode, run, draft, busy, ctrl, alt, win| {
            takes_ctrl_enter(mode, run, draft, busy, 13, ctrl, alt, win)
        };
        assert!(take(Mode::Chinese, true, false, false, true, false, false));
        // No fresh run: Ctrl+Enter is the application's (send, submit...).
        assert!(!take(
            Mode::Chinese,
            false,
            false,
            false,
            true,
            false,
            false
        ));
        // Composing: the composition path handles it (and includes the run).
        assert!(!take(Mode::Chinese, true, true, false, true, false, false));
        assert!(!take(Mode::Chinese, true, false, true, true, false, false));
        assert!(!take(Mode::English, true, false, false, true, false, false));
        assert!(!take(
            Mode::Translate,
            true,
            false,
            false,
            true,
            false,
            false
        ));
        assert!(!take(
            Mode::Chinese,
            true,
            false,
            false,
            false,
            false,
            false
        ));
        assert!(!take(Mode::Chinese, true, false, false, true, true, false));
        assert!(!take(Mode::Chinese, true, false, false, true, false, true));
        assert!(!takes_ctrl_enter(
            Mode::Chinese,
            true,
            false,
            false,
            0x41,
            true,
            false,
            false
        ));
    }
    #[test]
    fn editing_inside_the_sentence_keeps_the_run_and_navigation_ends_it() {
        for key in [8, 16, 17, 18, 20, 91, 92, 160, 161, 162, 163, 164, 165] {
            assert!(key_keeps_run(key, false), "{key}");
        }
        // 明天3点 / 2026 年: digits, numpad digits and spaces typed inline.
        for key in [32, 0x30, 0x33, 0x39, 0x60, 0x69, 0x6E] {
            assert!(key_keeps_run(key, false), "{key}");
            assert!(!key_keeps_run(key, true), "Ctrl/Alt+{key}");
        }
        // Enter, Tab, Esc, arrows, Home/End, Delete, letters, Ctrl+C.
        for key in [13, 9, 27, 37, 38, 39, 40, 36, 35, 46, 0x41, 0x43] {
            assert!(!key_keeps_run(key, false), "{key}");
            assert!(!key_keeps_run(key, true), "{key}");
        }
    }
    #[test]
    fn only_short_single_line_ascii_gaps_join_a_run() {
        assert!(inline_gap("3"));
        assert!(inline_gap(" 2026 "));
        assert!(inline_gap("v1.2"));
        assert!(!inline_gap(""));
        assert!(!inline_gap("\n"));
        assert!(!inline_gap("3\r\n"));
        assert!(!inline_gap("。"));
        assert!(!inline_gap(&"9".repeat(MAX_GAP + 1)));
    }
    #[test]
    fn english_after_english_gets_one_space() {
        assert!(needs_lead_space(Some('.'), "See you."));
        assert!(needs_lead_space(Some('d'), "and then"));
        assert!(!needs_lead_space(None, "Hello"));
        assert!(!needs_lead_space(Some(' '), "Hello"));
        assert!(!needs_lead_space(Some('\n'), "Hello"));
        assert!(!needs_lead_space(Some('，'), "Hello"));
        assert!(!needs_lead_space(Some('.'), " Hello"));
        assert!(!needs_lead_space(Some('.'), ", then"));
        assert!(has_chinese("会议 at 3pm"));
        assert!(!has_chinese("nihao, OK"));
    }
    #[test]
    fn line_breaks_round_trip_in_the_editor_style() {
        let (text, br) = normalise("第一段\r\n第二段\u{FFFC}  ");
        assert_eq!(text, "第一段\n第二段");
        assert_eq!(br, "\r\n");
        assert_eq!(with_line_breaks("One\nTwo", br), "One\r\nTwo");
        let (_, br) = normalise("段落\r下一段");
        assert_eq!(with_line_breaks("One\nTwo", br), "One\rTwo");
        let (_, br) = normalise("single line");
        assert_eq!(with_line_breaks("一\n二", br), "一\n二");
    }
}
