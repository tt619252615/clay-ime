//! "Translate selected text" (Ctrl+Alt+T): a separate operation from pinyin
//! composition. Select text in any editable field, press the shortcut, read the
//! result in the card, then Enter (or a click) replaces the selection, Ctrl+C
//! copies it and Esc closes. Chinese is translated to English and English to
//! Chinese. Nothing is written to the document before the user accepts, and
//! nothing is written if the selection changed in the meantime.
use super::*;
use candidate_ui::SelectionView;

/// Longest selection sent to the local model, in UTF-16 units.
const MAX_SELECTION: usize = 2000;
/// TS_CHAR_EMBEDDED: an embedded object (image, table cell marker) in a range.
const EMBEDDED: char = '\u{FFFC}';

pub(super) struct SelectionJob {
    context: ITfContext,
    range: ITfRange,
    /// Exact document text when the job started; must still match to replace.
    raw: String,
    /// Normalised text shown and sent to the model.
    source: String,
    line_break: &'static str,
    to_chinese: bool,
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
            to_chinese: self.to_chinese,
            result: self.result.clone(),
            error: self.error.clone(),
        }
    }
}

pub(super) fn is_shortcut(key: usize, ctrl: bool, alt: bool, shift: bool) -> bool {
    key == 0x54 && ctrl && alt && !shift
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
        _ if is_shortcut(key, ctrl, alt, shift) => SelectionKey::Retry,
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
    s.selection
        .as_ref()
        .map(|job| key_action(job.result.is_some(), key, ctrl, alt, shift))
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

fn render(s: &mut State) {
    if let Some(view) = s.selection.as_ref().map(SelectionJob::view) {
        s.ui.show_selection(view);
    }
}
fn locked() -> windows::core::Error {
    windows::core::Error::from_hresult(TF_E_LOCKED)
}

/// Ctrl+Alt+T: read the current selection in an edit session, then translate.
pub(super) fn start(state: &Rc<RefCell<State>>, context: &ITfContext) -> Result<()> {
    {
        let mut s = state.try_borrow_mut().map_err(|_| locked())?;
        s.worker.cancel();
        s.generation = s.generation.wrapping_add(1);
        s.selection = None;
        // Translation is about to be requested: load the model meanwhile.
        s.worker.warm_up();
    }
    request(state, context, Step::Read)
}
pub(super) fn close(state: &Rc<RefCell<State>>) {
    if let Ok(mut s) = state.try_borrow_mut() {
        if s.selection.take().is_some() {
            s.worker.cancel();
            s.generation = s.generation.wrapping_add(1);
            s.ui.hide();
            diagnostics::event("selection_closed", "");
        }
    }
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
    Read,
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
        Step::Read => TF_ES_ASYNCDONTCARE | TF_ES_READ,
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
                Step::Read => self.read(ec),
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
    unsafe fn read(&self, ec: u32) -> Result<()> {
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
        let anchor = self.context.GetActiveView().ok().and_then(|view| {
            let mut rect = RECT::default();
            let mut clipped = BOOL::default();
            view.GetTextExt(ec, &range, &mut rect, &mut clipped)
                .ok()
                .map(|()| rect)
        });
        let to_chinese = translate_to_chinese(&source);
        let mut s = self.state.try_borrow_mut().map_err(|_| locked())?;
        match anchor {
            Some(rect) => s.ui.set_anchor(rect.left, rect.top, rect.bottom),
            None => s.ui.anchor_to_caret(),
        }
        let started = s
            .worker
            .start_to(self.generation, source.clone(), to_chinese);
        diagnostics::event(
            "selection_translation_start",
            &format!(
                "chars={} target={}",
                source.chars().count(),
                if to_chinese { "zh" } else { "en" }
            ),
        );
        s.selection = Some(SelectionJob {
            context: self.context.clone(),
            range,
            raw,
            source,
            line_break,
            to_chinese,
            generation: self.generation,
            result: None,
            error: started.err(),
        });
        render(&mut s);
        Ok(())
    }
    fn nothing_selected(&self) -> Result<()> {
        if let Ok(mut s) = self.state.try_borrow_mut() {
            s.ui.flash_error("先选中要翻译的文字", "选中后按 Ctrl+Alt+T · 中英自动互译");
        }
        Ok(())
    }
    unsafe fn replace(&self, ec: u32) -> Result<()> {
        let (range, raw, text) = {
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
            (
                job.range.clone(),
                job.raw.clone(),
                with_line_breaks(result, job.line_break),
            )
        };
        // Only replace exactly what was translated: the same selection, holding
        // the same text. Otherwise keep the document as it is.
        let unchanged = match current_selection(&self.context, ec)? {
            Some(selection) => {
                selection
                    .IsEqualStart(ec, &range, TF_ANCHOR_START)?
                    .as_bool()
                    && selection.IsEqualEnd(ec, &range, TF_ANCHOR_END)?.as_bool()
                    && range_text(&range, ec)? == raw
            }
            None => false,
        };
        if !unchanged {
            diagnostics::event("selection_changed_before_replace", "");
            let mut s = self.state.try_borrow_mut().map_err(|_| locked())?;
            if let Some(job) = s.selection.as_mut() {
                job.result = None;
                job.error = Some("选中的文字已变化，未替换；请重新选中后 Ctrl+Alt+T".into());
            }
            render(&mut s);
            return Ok(());
        }
        range.SetText(ec, 0, &text.encode_utf16().collect::<Vec<_>>())?;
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
        diagnostics::event("selection_replaced", "");
        let mut s = self.state.try_borrow_mut().map_err(|_| locked())?;
        s.selection = None;
        s.generation = s.generation.wrapping_add(1);
        s.ui.flash_success("译文已替换 · Ctrl+Z 可撤销");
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
        assert!(is_shortcut(0x54, true, true, false));
        assert!(!is_shortcut(0x54, true, false, false));
        assert!(!is_shortcut(0x54, true, true, true));
        assert!(!is_shortcut(0x45, true, true, false));
    }
    #[test]
    fn card_keys_accept_copy_close_and_let_typing_through() {
        use SelectionKey::*;
        assert_eq!(key_action(true, 13, false, false, false), Accept);
        assert_eq!(key_action(true, 0x43, true, false, false), Copy);
        assert_eq!(key_action(true, 27, false, false, false), Close);
        assert_eq!(key_action(false, 27, false, false, false), Close);
        assert_eq!(key_action(true, 0x54, true, true, false), Retry);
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
