//! A keyboard shortcut that works everywhere in Windows. Written as "Ctrl+Alt+T". Plain data, no Windows calls.
use serde::{Deserialize, Serialize};

/// `key` is one of Windows' virtual key codes.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Shortcut { pub ctrl: bool, pub alt: bool, pub shift: bool, pub win: bool, pub key: u16 }

/// Keys with a name of their own.
const NAMED: [(u16, &str); 11] = [
    (0x20, "Space"), (0x21, "Page Up"), (0x22, "Page Down"), (0x23, "End"), (0x24, "Home"), (0x25, "Left"), (0x26, "Up"), (0x27, "Right"), (0x28, "Down"), (0x2D, "Insert"), (0x13, "Pause"),
];

fn name(key: u16) -> Option<String> {
    match key {
        // Digits and letters.
        0x30..=0x39 | 0x41..=0x5A => Some((key as u8 as char).to_string()),
        0x70..=0x87 => Some(format!("F{}", key - 0x6F)),
        _ => NAMED.iter().find(|n| n.0 == key).map(|n| n.1.into()),
    }
}

impl Shortcut {
    /// None if it would take something away that other programs need: letters, but also Ctrl+C, F5 or Alt+F4. So it takes
    /// two held keys, or the Windows key. F13 to F24 are only on keyboards with keys to assign.
    pub fn new(ctrl: bool, alt: bool, shift: bool, win: bool, key: u16) -> Option<Self> {
        let safe = win || [ctrl, alt, shift].into_iter().filter(|h| *h).count() > 1 || (0x7C..=0x87).contains(&key);
        (safe && name(key).is_some()).then_some(Self { ctrl, alt, shift, win, key })
    }
}

impl From<Shortcut> for String {
    fn from(s: Shortcut) -> String {
        let held = [(s.win, "Win"), (s.ctrl, "Ctrl"), (s.alt, "Alt"), (s.shift, "Shift")].into_iter().filter(|h| h.0).map(|h| h.1.to_string());
        held.chain(name(s.key)).collect::<Vec<_>>().join("+")
    }
}

impl TryFrom<String> for Shortcut {
    type Error = String;
    fn try_from(text: String) -> Result<Self, String> {
        let mut all: Vec<_> = text.split('+').map(|p| p.trim().to_lowercase()).collect();
        let last = all.pop().unwrap_or_default();
        let key = (0..=0xFF).find(|k| name(*k).is_some_and(|n| n.to_lowercase() == last));
        let has = |n: &str| all.iter().any(|a| a == n);
        let known = all.iter().all(|a| ["win", "ctrl", "alt", "shift"].contains(&a.as_str()));
        key.filter(|_| known).and_then(|k| Self::new(has("ctrl"), has("alt"), has("shift"), has("win"), k)).ok_or(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_it_writes() {
        for text in ["Ctrl+Alt+T", "Win+Shift+F5", "F13", "Win+Ctrl+Alt+Shift+Page Up", "Alt+Shift+0", "Win+0"] { assert_eq!(String::from(Shortcut::try_from(text.to_string()).unwrap()), text); }
        assert_eq!(String::from(Shortcut::try_from(" shift + ctrl+t".to_string()).unwrap()), "Ctrl+Shift+T");
    }

    #[test]
    fn keys_that_others_need_stay_free() {
        for text in ["T", "Shift+T", "Shift+Space", "Ctrl+C", "F5", "Alt+F4", "", "Ctrl", "Ctrl+", "Ctrl+Alt+Enter", "Hyper+T", "Ctrl+Alt+TT"] { assert!(Shortcut::try_from(text.to_string()).is_err(), "{text}"); }
    }
}
