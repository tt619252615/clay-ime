//! TSF composition appearance, independent of candidate UI / UI-less support.
use super::ObjectCount;
use std::{
    cell::Cell,
    sync::{Mutex, OnceLock},
};
use windows::{
    core::{implement, Result, BSTR, GUID},
    Win32::{
        Foundation::{COLORREF, E_INVALIDARG, E_POINTER, S_FALSE},
        System::{
            Com::{CoCreateInstance, CLSCTX_INPROC_SERVER},
            Variant::*,
        },
        UI::TextServices::*,
    },
};

pub const GUID_DISPLAY_CLAY: GUID = GUID::from_u128(0xcdb02d41_76e3_49c8_a3ce_da47577ed69a);
fn default_attribute() -> TF_DISPLAYATTRIBUTE {
    TF_DISPLAYATTRIBUTE {
        crText: TF_DA_COLOR::default(),
        crBk: TF_DA_COLOR::default(),
        lsStyle: TF_LS_SOLID,
        fBoldLine: false.into(),
        crLine: TF_DA_COLOR {
            r#type: TF_CT_COLORREF,
            Anonymous: TF_DA_COLOR_0 {
                cr: COLORREF(0x005376c7),
            },
        },
        bAttr: TF_ATTR_INPUT,
    }
}
fn attributes() -> &'static Mutex<TF_DISPLAYATTRIBUTE> {
    static ATTR: OnceLock<Mutex<TF_DISPLAYATTRIBUTE>> = OnceLock::new();
    ATTR.get_or_init(|| Mutex::new(default_attribute()))
}
fn get_attribute() -> TF_DISPLAYATTRIBUTE {
    *attributes().lock().unwrap_or_else(|e| e.into_inner())
}
fn set_attribute(value: TF_DISPLAYATTRIBUTE) {
    *attributes().lock().unwrap_or_else(|e| e.into_inner()) = value;
}
pub fn info() -> ITfDisplayAttributeInfo {
    DisplayInfo {
        _count: ObjectCount::new(),
    }
    .into()
}
pub fn enumerator() -> IEnumTfDisplayAttributeInfo {
    DisplayEnumerator {
        position: Cell::new(0),
        _count: ObjectCount::new(),
    }
    .into()
}

#[implement(ITfDisplayAttributeInfo)]
struct DisplayInfo {
    _count: ObjectCount,
}
impl ITfDisplayAttributeInfo_Impl for DisplayInfo_Impl {
    fn GetGUID(&self) -> Result<GUID> {
        Ok(GUID_DISPLAY_CLAY)
    }
    fn GetDescription(&self) -> Result<BSTR> {
        Ok(BSTR::from("Clay · 中文草稿（暖橙下划线）"))
    }
    fn GetAttributeInfo(&self, out: *mut TF_DISPLAYATTRIBUTE) -> Result<()> {
        if out.is_null() {
            return Err(E_POINTER.into());
        }
        unsafe {
            *out = get_attribute();
        }
        Ok(())
    }
    fn SetAttributeInfo(&self, input: *const TF_DISPLAYATTRIBUTE) -> Result<()> {
        if input.is_null() {
            return Err(E_POINTER.into());
        }
        let value = unsafe { *input };
        // Accept the documented enum domains only; no raw references escape COM.
        if !(0..=4).contains(&value.lsStyle.0)
            || !(-1..=5).contains(&value.bAttr.0)
            || [&value.crText, &value.crBk, &value.crLine]
                .iter()
                .any(|c| !(0..=2).contains(&c.r#type.0))
        {
            return Err(E_INVALIDARG.into());
        }
        set_attribute(value);
        Ok(())
    }
    fn Reset(&self) -> Result<()> {
        set_attribute(default_attribute());
        Ok(())
    }
}
#[implement(IEnumTfDisplayAttributeInfo)]
struct DisplayEnumerator {
    position: Cell<u32>,
    _count: ObjectCount,
}
impl IEnumTfDisplayAttributeInfo_Impl for DisplayEnumerator_Impl {
    fn Clone(&self) -> Result<IEnumTfDisplayAttributeInfo> {
        Ok(DisplayEnumerator {
            position: Cell::new(self.position.get()),
            _count: ObjectCount::new(),
        }
        .into())
    }
    fn Next(
        &self,
        count: u32,
        out: *mut Option<ITfDisplayAttributeInfo>,
        fetched: *mut u32,
    ) -> Result<()> {
        if !fetched.is_null() {
            unsafe {
                *fetched = 0;
            }
        }
        if count == 0 {
            return Ok(());
        }
        if out.is_null() || (fetched.is_null() && count != 1) {
            return Err(E_POINTER.into());
        }
        let available = if self.position.get() == 0 {
            unsafe {
                out.write(Some(info()));
            }
            self.position.set(1);
            1
        } else {
            0
        };
        if !fetched.is_null() {
            unsafe {
                *fetched = available;
            }
        }
        // Result<()> normally maps Ok to S_OK. Preserve COM's successful partial
        // enumeration HRESULT S_FALSE explicitly instead of returning E_FAIL.
        if available < count {
            Err(windows::core::Error::from_hresult(S_FALSE))
        } else {
            Ok(())
        }
    }
    fn Reset(&self) -> Result<()> {
        self.position.set(0);
        Ok(())
    }
    fn Skip(&self, count: u32) -> Result<()> {
        let remaining = 1 - self.position.get();
        self.position
            .set((self.position.get() + count.min(1)).min(1));
        if count > remaining {
            Err(windows::core::Error::from_hresult(S_FALSE))
        } else {
            Ok(())
        }
    }
}

pub unsafe fn register_atom() -> Result<u32> {
    let manager: ITfCategoryMgr =
        CoCreateInstance(&CLSID_TF_CategoryMgr, None, CLSCTX_INPROC_SERVER)?;
    manager.RegisterGUID(&GUID_DISPLAY_CLAY)
}
pub unsafe fn apply(context: &ITfContext, ec: u32, range: &ITfRange, atom: u32) -> Result<()> {
    let property = context.GetProperty(&GUID_PROP_ATTRIBUTE)?;
    let value = VARIANT {
        Anonymous: VARIANT_0 {
            Anonymous: std::mem::ManuallyDrop::new(VARIANT_0_0 {
                vt: VT_I4,
                Anonymous: VARIANT_0_0_0 { lVal: atom as i32 },
                ..Default::default()
            }),
        },
    };
    let result = property.SetValue(ec, range, &value);
    if let Err(error) = &result {
        // Property::SetValue rejects empty ranges. Record only structural state,
        // not document text, to distinguish this from an invalid VARIANT/atom.
        let empty = range.IsEmpty(ec).map(|v| v.as_bool());
        super::diagnostics::event(
            "display_attribute_context",
            &format!("hr={:08X} empty={empty:?} atom={atom}", error.code().0),
        );
    }
    result
}
pub unsafe fn clear(context: &ITfContext, ec: u32, range: &ITfRange) -> Result<()> {
    context.GetProperty(&GUID_PROP_ATTRIBUTE)?.Clear(ec, range)
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::core::Interface;
    #[test]
    fn enumeration_reports_partial_success_and_clones_cursor() {
        let e = enumerator();
        let mut item: Option<ITfDisplayAttributeInfo> = None;
        let mut n = 99;
        let raw = unsafe {
            (e.vtable().Next)(
                e.as_raw(),
                1,
                &mut item as *mut _ as *mut *mut std::ffi::c_void,
                &mut n,
            )
        };
        assert_eq!(raw.0, 0);
        assert_eq!(n, 1);
        assert_eq!(
            unsafe { item.as_ref().unwrap().GetGUID().unwrap() },
            GUID_DISPLAY_CLAY
        );
        let clone = unsafe { e.Clone().unwrap() };
        let mut empty: Option<ITfDisplayAttributeInfo> = None;
        let raw = unsafe {
            (clone.vtable().Next)(
                clone.as_raw(),
                1,
                &mut empty as *mut _ as *mut *mut std::ffi::c_void,
                &mut n,
            )
        };
        assert_eq!(raw, S_FALSE);
        assert_eq!(n, 0);
        unsafe {
            e.Reset().unwrap();
        }
        let mut items: [Option<ITfDisplayAttributeInfo>; 2] = [None, None];
        let raw = unsafe {
            (e.vtable().Next)(
                e.as_raw(),
                2,
                items.as_mut_ptr() as *mut *mut std::ffi::c_void,
                &mut n,
            )
        };
        assert_eq!(raw, S_FALSE);
        assert_eq!(n, 1);
    }
    #[test]
    fn default_uses_warm_underline_without_changing_text_background() {
        let a = default_attribute();
        assert_eq!(a.lsStyle, TF_LS_SOLID);
        assert_eq!(a.crText.r#type, TF_CT_NONE);
        assert_eq!(a.crBk.r#type, TF_CT_NONE);
        assert_eq!(unsafe { a.crLine.Anonymous.cr.0 }, 0x005376c7);
    }
}
