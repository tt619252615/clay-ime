//! Explicit process-only activation of an already system-registered TIP.
use windows::{
    core::{Interface, GUID, HRESULT},
    Win32::{
        System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER},
        UI::TextServices::{
            CLSID_TF_InputProcessorProfiles, ITfInputProcessorProfileMgr, GUID_TFCAT_TIP_KEYBOARD,
            TF_INPUTPROCESSORPROFILE, TF_IPPMF_DONTCARECURRENTINPUTLANGUAGE, TF_IPPMF_FORPROCESS,
            TF_PROFILETYPE_INPUTPROCESSOR,
        },
    },
};
const CLSID: GUID = GUID::from_u128(0xb8d7a560_7e4f_4aa8_9cf4_68a214e1f715);
const PROFILE: GUID = GUID::from_u128(0x54df4125_6c30_4b0f_a5b2_9c29d41aa793);
pub fn active_profile() -> serde_json::Value {
    let result = (|| -> windows::core::Result<_> {
        unsafe {
            let manager: ITfInputProcessorProfileMgr =
                CoCreateInstance(&CLSID_TF_InputProcessorProfiles, None, CLSCTX_INPROC_SERVER)?;
            let mut p = TF_INPUTPROCESSORPROFILE::default();
            let hr = (manager.vtable().GetActiveProfile)(
                manager.as_raw(),
                &GUID_TFCAT_TIP_KEYBOARD,
                &mut p,
            );
            Ok(
                serde_json::json!({"hresult":format!("0x{:08X}",hr.0 as u32),"confirmed":hr.0==0,
            "profile_type":p.dwProfileType,"langid":p.langid,"clsid":format!("{:?}",p.clsid),
            "profile_guid":format!("{:?}",p.guidProfile),"category_guid":format!("{:?}",p.catid)}),
            )
        }
    })();
    match result {
        Ok(v) => v,
        Err(e) => serde_json::json!({"confirmed":false,"error":e.to_string()}),
    }
}
pub fn activate() -> crate::Result<serde_json::Value> {
    let manager: ITfInputProcessorProfileMgr =
        unsafe { CoCreateInstance(&CLSID_TF_InputProcessorProfiles, None, CLSCTX_INPROC_SERVER)? };
    let mut p = TF_INPUTPROCESSORPROFILE::default();
    unsafe {
        manager.GetProfile(
            TF_PROFILETYPE_INPUTPROCESSOR,
            0x0804,
            &CLSID,
            &PROFILE,
            Default::default(),
            &mut p,
        )?;
    }
    if p.clsid != CLSID
        || p.guidProfile != PROFILE
        || p.dwProfileType != TF_PROFILETYPE_INPUTPROCESSOR
    {
        return Err("--activate-clay requires the real system-registered Clay profile".into());
    }
    let previous = active_profile();
    let flags = TF_IPPMF_FORPROCESS | TF_IPPMF_DONTCARECURRENTINPUTLANGUAGE;
    let hr = unsafe {
        (manager.vtable().ActivateProfile)(
            manager.as_raw(),
            TF_PROFILETYPE_INPUTPROCESSOR,
            0x0804,
            &CLSID,
            &PROFILE,
            Default::default(),
            flags,
        )
    };
    println!("Explicit process-only Clay activation: {hr:?}; no session/system/default/enabled-list flags.");
    Ok(
        serde_json::json!({"requested":true,"scope":"current-process-only","flags":flags,
        "hresult":format!("0x{:08X}",hr.0 as u32),"s_ok":hr==HRESULT(0),
        "previous_profile":previous,"profile_after_request":active_profile(),
        "warning":"Language mismatch can defer activation; verify actual active profile and TIP diagnostics"}),
    )
}
