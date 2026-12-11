//! Messages between the input method (clay_tip.dll, inside each app) and the
//! desktop mascot (clay-mascot.exe, one per user session).
//!
//! The input method posts `WM_CLAY_MASCOT` to the window of class
//! `MASCOT_CLASS`: WPARAM is an encoded `Report`, LPARAM the input method's
//! message window. Clicking the mascot's 中/英 badge posts `WM_CLAY_UI` /
//! `UI_TOGGLE_MODE` back to the message window of the foreground app.
//! Reports carry the mode and what the input method is doing, never text.
//!
//! Before a report whose `poke` is set, the input method may post
//! `WM_CLAY_MASCOT_NUDGE` with the kind of keystroke (`Nudge`). A mascot
//! that does not know that message ignores it and still sees the poke; one
//! that does not get it (an older input method) treats the poke as a Key.
//! Reports themselves are unchanged, so both sides can be any version.

pub const MASCOT_CLASS: &str = "ClayDesktopMascot";
/// WM_APP + 0x41.
pub const WM_CLAY_MASCOT: u32 = 0x8000 + 0x41;
/// WM_APP + 0x42. WPARAM is an encoded `Nudge`; LPARAM as in WM_CLAY_MASCOT.
pub const WM_CLAY_MASCOT_NUDGE: u32 = 0x8000 + 0x42;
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

/// What kind of keystroke a poke was, so Taotao can react to it. Only the
/// kind, never the text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Nudge {
    /// A character joined the draft; also every poke without a nudge.
    #[default]
    Key,
    /// Backspace.
    Erase,
    /// A candidate was picked into the draft.
    Pick,
    /// The draft was output into the document.
    Commit,
}
impl Nudge {
    pub fn encode(self) -> usize {
        match self {
            Nudge::Key => 0,
            Nudge::Erase => 1,
            Nudge::Pick => 2,
            Nudge::Commit => 3,
        }
    }
    pub fn decode(value: usize) -> Option<Self> {
        Some(match value {
            0 => Nudge::Key,
            1 => Nudge::Erase,
            2 => Nudge::Pick,
            3 => Nudge::Commit,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub english: bool,
    pub activity: Activity,
    /// A keystroke reached the draft, or it was output: she reacts (see
    /// `Nudge` for the kind).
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
    #[test]
    fn nudges_round_trip_and_reject_garbage() {
        for nudge in [Nudge::Key, Nudge::Erase, Nudge::Pick, Nudge::Commit] {
            assert_eq!(Nudge::decode(nudge.encode()), Some(nudge));
        }
        assert_eq!(Nudge::decode(4), None);
        // Reports keep their old encoding: what an older mascot accepts.
        let poke = Report {
            poke: true,
            activity: Activity::Typing,
            ..Default::default()
        };
        assert_eq!(poke.encode(), 2 | 1 << 4);
    }
}
