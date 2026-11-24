//! Read only the focused test control's live TSF composition in a read edit session.
use std::{cell::RefCell, rc::Rc};
use windows::{core::Interface, Win32::UI::TextServices::*};
#[windows::core::implement(ITfEditSession)]
struct ReadComposition {
    context: ITfContext,
    output: Rc<RefCell<serde_json::Value>>,
}
impl ITfEditSession_Impl for ReadComposition_Impl {
    fn DoEditSession(&self, ec: u32) -> windows::core::Result<()> {
        let result = (|| -> windows::core::Result<_> {
            unsafe {
                let compositions: ITfContextComposition = self.context.cast()?;
                let enumeration = compositions.EnumCompositions()?;
                let mut items = Vec::new();
                for _ in 0..32 {
                    let mut view = [None];
                    let mut fetched = 0;
                    enumeration.Next(&mut view, &mut fetched)?;
                    if fetched == 0 {
                        break;
                    }
                    if let Some(view) = view[0].take() {
                        let range = view.GetRange()?;
                        let mut buf = vec![0u16; 32768];
                        let mut n = 0;
                        range.GetText(ec, 0, &mut buf, &mut n)?;
                        items.push(
                            serde_json::json!({"owner_clsid":format!("{:?}",view.GetOwnerClsid()?),
                        "text":String::from_utf16_lossy(&buf[..(n as usize).min(buf.len())]),
                        "possibly_truncated":n as usize==buf.len()}),
                        );
                    }
                }
                Ok(
                    serde_json::json!({"available":true,"items":items,"method":"TSF synchronous read edit session"}),
                )
            }
        })();
        *self.output.borrow_mut() = match result {
            Ok(v) => v,
            Err(e) => serde_json::json!({"available":false,"error":e.to_string()}),
        };
        Ok(())
    }
}
pub fn status(manager: &ITfThreadMgr, client_id: u32) -> serde_json::Value {
    let output = Rc::new(RefCell::new(
        serde_json::json!({"available":false,"reason":"read session not invoked"}),
    ));
    let result = (|| -> windows::core::Result<_> {
        unsafe {
            let context = manager.GetFocus()?.GetTop()?;
            let session: ITfEditSession = ReadComposition {
                context: context.clone(),
                output: output.clone(),
            }
            .into();
            context.RequestEditSession(client_id, &session, TF_ES_SYNC | TF_ES_READ)
        }
    })();
    match result {
        Ok(hr) if hr.0 == 0 => {}
        Ok(hr) => {
            return serde_json::json!({"available":false,"edit_session_hresult":format!("0x{:08X}",hr.0 as u32)})
        }
        Err(e) => return serde_json::json!({"available":false,"error":e.to_string()}),
    }
    let value = output.borrow().clone();
    value
}
