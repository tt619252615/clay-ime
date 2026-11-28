//! Messages between the input method (clay_tip.dll, inside each app) and the
//! desktop mascot (clay-mascot.exe, one per user session).
//!
//! The input method posts `WM_CLAY_MASCOT` to the window of class
//! `MASCOT_CLASS`: WPARAM is an encoded `Report`, LPARAM the input method's
//! message window. Clicking the mascot's 中/英 badge posts `WM_CLAY_UI` /
//! `UI_TOGGLE_MODE` back to the message window of the foreground app.
//! Reports carry the mode and what the input method is doing, never text.

pub const MASCOT_CLASS: &str = "ClayDesktopMascot";
/// WM_APP + 0x41.
pub const WM_CLAY_MASCOT: u32 = 0x8000 + 0x41;
/// WM_APP + 0x31, the input method's own UI message (candidate_ui.rs).
pub const WM_CLAY_UI: u32 = 0x8000 + 0x31;
pub const UI_TOGGLE_MODE: usize = 5;

/// What the input method is doing, as far as the mascot shows it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Activity {
    #[default]
    Idle,
    Typing,
    Translating,
    Done,
    Failed,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub english: bool,
    pub activity: Activity,
    /// A keystroke reached the draft, or it was committed: small hop.
    pub poke: bool,
    /// This app just came to the foreground; its window is the one to toggle.
    pub focus: bool,
    /// Clay stopped in this app (another input method, or the app closed).
    pub gone: bool,
}

impl Report {
    pub fn encode(self) -> usize {
        let activity = match self.activity {
            Activity::Idle => 0,
            Activity::Typing => 1,
            Activity::Translating => 2,
            Activity::Done => 3,
            Activity::Failed => 4,
        };
        (self.english as usize)
            | (self.poke as usize) << 1
            | (self.focus as usize) << 2
            | (self.gone as usize) << 3
            | activity << 4
    }
    pub fn decode(value: usize) -> Option<Self> {
        let activity = match value >> 4 {
            0 => Activity::Idle,
            1 => Activity::Typing,
            2 => Activity::Translating,
            3 => Activity::Done,
            4 => Activity::Failed,
            _ => return None,
        };
        Some(Self {
            english: value & 1 != 0,
            poke: value & 2 != 0,
            focus: value & 4 != 0,
            gone: value & 8 != 0,
            activity,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reports_round_trip_and_reject_garbage() {
        for activity in [
            Activity::Idle,
            Activity::Typing,
            Activity::Translating,
            Activity::Done,
            Activity::Failed,
        ] {
            for bits in 0..16 {
                let report = Report {
                    english: bits & 1 != 0,
                    poke: bits & 2 != 0,
                    focus: bits & 4 != 0,
                    gone: bits & 8 != 0,
                    activity,
                };
                assert_eq!(Report::decode(report.encode()), Some(report));
            }
        }
        assert_eq!(Report::decode(0x70), None);
    }
}
