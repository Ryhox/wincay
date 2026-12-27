//! What the window shows and changes, with undo. Plain logic, no Windows calls.
use kit::settings::Settings;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Model {
    pub settings: Settings,
    /// Lives in Windows' own list of start-up programs, not in our file.
    pub autostart: bool,
    /// Claude Code tells the card what it does. Lives in Claude Code's own settings.
    pub connected: bool,
}

impl Model {
    /// A connection without a card would do nothing, so the card comes with it.
    pub fn connect(&mut self, on: bool) {
        self.connected = on && claude::connect::installed();
        if self.connected { self.settings.claude.on = true; }
    }

    /// One switch does everything. Off leaves nothing behind in Claude Code.
    pub fn show_claude(&mut self, on: bool) {
        self.settings.claude.on = on;
        self.connect(on);
    }
}

/// Every change can be taken back. One drag of a slider is one step.
#[derive(Default)]
pub struct History { back: Vec<Model>, forth: Vec<Model> }

const STEPS: usize = 200;

impl History {
    /// Remembers what was before a change.
    pub fn changed(&mut self, before: Model) {
        self.forth.clear();
        self.back.push(before);
        if self.back.len() > STEPS { self.back.remove(0); }
    }

    pub fn undo(&mut self, now: &Model) -> Option<Model> {
        let m = self.back.pop()?;
        self.forth.push(now.clone());
        Some(m)
    }

    pub fn redo(&mut self, now: &Model) -> Option<Model> {
        let m = self.forth.pop()?;
        self.back.push(now.clone());
        Some(m)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wide(w: f32) -> Model { let mut m = Model::default(); m.settings.form.width = w; m }

    #[test]
    fn back_and_forth() {
        let mut h = History::default();
        assert!(h.undo(&wide(1.0)).is_none());
        h.changed(wide(1.0));
        h.changed(wide(2.0));
        let now = h.undo(&wide(3.0)).unwrap();
        assert_eq!(now, wide(2.0));
        let now = h.undo(&now).unwrap();
        assert_eq!(now, wide(1.0));
        let now = h.redo(&now).unwrap();
        assert_eq!(h.redo(&now), Some(wide(3.0)));
    }

    #[test]
    fn a_new_change_ends_the_way_forward() {
        let mut h = History::default();
        h.changed(wide(1.0));
        let now = h.undo(&wide(2.0)).unwrap();
        h.changed(now);
        assert!(h.redo(&wide(9.0)).is_none());
    }

    #[test]
    fn memory_stays_limited() {
        let mut h = History::default();
        for i in 0..STEPS + 50 { h.changed(wide(i as f32)); }
        assert_eq!(h.back.len(), STEPS);
        assert_eq!(h.back[0], wide(50.0));
    }
}
