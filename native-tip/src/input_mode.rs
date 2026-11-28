//! Real thread-manager TSF input-mode compartments, independent of core/UI.
//!
//! Integration: attach on ActivateEx; keep the subscription until Deactivate.
//! Drain changes OUTSIDE any core RefCell borrow, then request the normal-mode
//! transition (commit/cancel an existing composition according to core policy).
//! Translate is transient and is not represented here: it remains native input.
//! No language-bar button, category registration, desktop or registry operations.
//!
//! Official contracts:
//! https://learn.microsoft.com/en-us/windows/win32/tsf/predefined-compartments
//! https://learn.microsoft.com/en-us/windows/win32/tsf/flags-for-conversion-mode
//! https://learn.microsoft.com/en-us/windows/win32/tsf/compartments
use std::{
    cell::Cell,
    rc::{Rc, Weak},
};
use windows::{
    core::{Error, Interface, Result, GUID, HRESULT},
    Win32::{
        System::Variant::{VARIANT, VT_EMPTY, VT_I4},
        UI::TextServices::{
            ITfCompartment, ITfCompartmentEventSink, ITfCompartmentEventSink_Impl,
            ITfCompartmentMgr, ITfSource, ITfThreadMgr,
            GUID_COMPARTMENT_KEYBOARD_INPUTMODE_CONVERSION, GUID_COMPARTMENT_KEYBOARD_OPENCLOSE,
            TF_CONVERSIONMODE_NATIVE,
        },
    },
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NormalInputMode {
    Chinese,
    English,
}

fn invalid(message: &str) -> Error {
    Error::new(HRESULT(0x80070057u32 as i32), message)
}

fn strict_i4(value: &VARIANT) -> Result<Option<i32>> {
    match value.vt() {
        VT_EMPTY => Ok(None),
        VT_I4 => Ok(Some(i32::try_from(value)?)),
        _ => Err(invalid(
            "TSF input-mode compartment must contain VT_I4 or VT_EMPTY",
        )),
    }
}

fn interpret(open: Option<i32>, conversion: Option<i32>) -> Option<NormalInputMode> {
    if open == Some(0) {
        return Some(NormalInputMode::English);
    }
    if let Some(conversion) = conversion {
        return Some(if conversion as u32 & TF_CONVERSIONMODE_NATIVE != 0 {
            NormalInputMode::Chinese
        } else {
            NormalInputMode::English
        });
    }
    open.map(|_| NormalInputMode::Chinese)
}

fn conversion_for(previous: i32, mode: NormalInputMode) -> i32 {
    let previous = previous as u32;
    match mode {
        NormalInputMode::Chinese => (previous | TF_CONVERSIONMODE_NATIVE) as i32,
        NormalInputMode::English => (previous & !TF_CONVERSIONMODE_NATIVE) as i32,
    }
}

fn open_for(_mode: NormalInputMode) -> i32 {
    // Both native Chinese and alphanumeric English are live modes of this TIP.
    // Do not close it when selecting English: short Shift must still reach it.
    // An external OPENCLOSE=0 is nevertheless respected by the reader as English.
    1
}

fn compartments(manager: &ITfThreadMgr) -> Result<(ITfCompartment, ITfCompartment)> {
    let compartments: ITfCompartmentMgr = manager.cast()?;
    unsafe {
        Ok((
            compartments.GetCompartment(&GUID_COMPARTMENT_KEYBOARD_OPENCLOSE)?,
            compartments.GetCompartment(&GUID_COMPARTMENT_KEYBOARD_INPUTMODE_CONVERSION)?,
        ))
    }
}

fn read_pair(
    open: &ITfCompartment,
    conversion: &ITfCompartment,
) -> Result<Option<NormalInputMode>> {
    unsafe {
        Ok(interpret(
            strict_i4(&open.GetValue()?)?,
            strict_i4(&conversion.GetValue()?)?,
        ))
    }
}

/// Does not initialize or overwrite established state. None means both values
/// are empty; the caller can retain its own documented default in that case.
/// GetCompartment can create an empty compartment object; it does not set a value.
pub fn read_normal_mode(manager: &ITfThreadMgr) -> Result<Option<NormalInputMode>> {
    let (open, conversion) = compartments(manager)?;
    read_pair(&open, &conversion)
}

/// Publish a committed normal-mode transition using the TSF-provided client ID.
/// Preserves conversion bits unrelated to NATIVE. Never use GetCurrentThreadId.
/// The two SetValue calls are not atomic and can synchronously notify sinks;
/// consumers must coalesce/drain notifications, not directly reenter core state.
pub fn write_normal_mode(
    manager: &ITfThreadMgr,
    client_id: u32,
    mode: NormalInputMode,
) -> Result<()> {
    let (open, conversion) = compartments(manager)?;
    unsafe {
        let old_open = open.GetValue()?;
        let old_conversion = conversion.GetValue()?;
        strict_i4(&old_open)?;
        let previous = strict_i4(&old_conversion)?.unwrap_or(0);
        let new_conversion = VARIANT::from(conversion_for(previous, mode));
        let new_open = VARIANT::from(open_for(mode));
        conversion.SetValue(client_id, &new_conversion)?;
        if let Err(error) = open.SetValue(client_id, &new_open) {
            let rollback = conversion.SetValue(client_id, &old_conversion);
            return Err(Error::new(
                error.code(),
                format!(
                    "Set keyboard open/close failed: {error}; conversion rollback: {rollback:?}"
                ),
            ));
        }
    }
    Ok(())
}

struct Observed {
    open: ITfCompartment,
    conversion: ITfCompartment,
    pending: Cell<Option<NormalInputMode>>,
    error: Cell<Option<HRESULT>>,
}

#[windows::core::implement(ITfCompartmentEventSink)]
struct ModeSink {
    observed: Weak<Observed>,
}
impl ITfCompartmentEventSink_Impl for ModeSink_Impl {
    fn OnChange(&self, guid: *const GUID) -> Result<()> {
        let Some(observed) = self.observed.upgrade() else {
            return Ok(());
        };
        let Some(guid) = (unsafe { guid.as_ref() }) else {
            return Err(invalid("Null compartment GUID"));
        };
        if *guid != GUID_COMPARTMENT_KEYBOARD_OPENCLOSE
            && *guid != GUID_COMPARTMENT_KEYBOARD_INPUTMODE_CONVERSION
        {
            return Ok(());
        }
        match read_pair(&observed.open, &observed.conversion) {
            Ok(Some(mode)) => observed.pending.set(Some(mode)),
            Ok(None) => (),
            Err(error) => observed.error.set(Some(error.code())),
        }
        // Never write compartments or call core/UI inside OnChange.
        Ok(())
    }
}

/// Thread-affine subscription. Sink holds only Weak<Observed>, avoiding a COM
/// ownership cycle. Drop unadvises both source cookies before releasing state.
pub struct InputModeSubscription {
    observed: Rc<Observed>,
    sink: ITfCompartmentEventSink,
    sources: Vec<(ITfSource, u32)>,
}

impl InputModeSubscription {
    pub fn attach(manager: &ITfThreadMgr) -> Result<Self> {
        let (open, conversion) = compartments(manager)?;
        let observed = Rc::new(Observed {
            open,
            conversion,
            pending: Cell::new(None),
            error: Cell::new(None),
        });
        let sink: ITfCompartmentEventSink = ModeSink {
            observed: Rc::downgrade(&observed),
        }
        .into();
        let mut subscription = Self {
            observed,
            sink,
            sources: Vec::new(),
        };
        for compartment in [
            &subscription.observed.open,
            &subscription.observed.conversion,
        ] {
            let source: ITfSource = compartment.cast()?;
            let cookie =
                unsafe { source.AdviseSink(&ITfCompartmentEventSink::IID, &subscription.sink)? };
            subscription.sources.push((source, cookie));
        }
        Ok(subscription)
    }

    /// Latest coalesced change, read without invoking any callback.
    pub fn take_change(&self) -> Result<Option<NormalInputMode>> {
        if let Some(error) = self.observed.error.take() {
            return Err(Error::from_hresult(error));
        }
        Ok(self.observed.pending.take())
    }
}

impl Drop for InputModeSubscription {
    fn drop(&mut self) {
        for (source, cookie) in self.sources.drain(..) {
            if let Err(error) = unsafe { source.UnadviseSink(cookie) } {
                eprintln!("Unadvise input-mode compartment: {error}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn maps_open_close_and_native_bit() {
        assert_eq!(interpret(None, None), None);
        assert_eq!(interpret(Some(0), Some(1)), Some(NormalInputMode::English));
        assert_eq!(interpret(Some(1), Some(1)), Some(NormalInputMode::Chinese));
        assert_eq!(interpret(Some(1), Some(0)), Some(NormalInputMode::English));
        assert_eq!(interpret(None, Some(1)), Some(NormalInputMode::Chinese));
        assert_eq!(interpret(Some(1), None), Some(NormalInputMode::Chinese));
    }
    #[test]
    fn only_native_conversion_bit_changes() {
        assert_eq!(conversion_for(0x408, NormalInputMode::Chinese), 0x409);
        assert_eq!(conversion_for(0x409, NormalInputMode::English), 0x408);
    }
    #[test]
    fn both_published_modes_keep_tip_open() {
        assert_eq!(open_for(NormalInputMode::Chinese), 1);
        assert_eq!(open_for(NormalInputMode::English), 1);
        assert_eq!(interpret(Some(0), Some(1)), Some(NormalInputMode::English));
    }
    #[test]
    fn uses_strict_i4_contract() {
        assert_eq!(strict_i4(&VARIANT::default()).unwrap(), None);
        assert_eq!(strict_i4(&VARIANT::from(1i32)).unwrap(), Some(1));
        assert!(strict_i4(&VARIANT::from(true)).is_err());
    }
}
