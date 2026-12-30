//! Tells which files in a folder have just been downloaded, from what Windows says about the folder. Plain logic: the
//! time comes from outside, in milliseconds.
//!
//! Many programs write under a name for unfinished files first and rename the file when it is complete, so that is certain.
//! For everything else it takes a file that is new, has been left alone for a moment, and has the mark Windows gives to
//! everything from the internet. Outside the folder for downloads that mark always has to be there, because programs load
//! files for themselves all the time, and nobody waits for those. In the folder for screenshots everything new is one.

/// Where the files are.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Of {
    #[default]
    Downloads,
    /// Any other folder, so a name alone says nothing.
    Elsewhere,
    Screenshots,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event { Added(String), Changed(String), Gone(String), Renamed(String, String),
    /// Somebody has given the file the mark for everything from the internet.
    Marked(String) }

/// What that means for the list of downloads.
#[derive(Clone, Debug, PartialEq)]
pub enum Change { Gone(String), Renamed(String, String) }

/// A file to look at now. `sure`: its new name says that it is complete. Otherwise the file has to show it itself.
#[derive(Clone, Debug, PartialEq)]
pub struct Check { pub name: String, pub sure: bool,
    /// How often somebody was still writing to it.
    pub tries: u8 }

/// Without a change for this long a file may be complete.
const QUIET: u64 = 1500;
/// Outside the folder for downloads the mark comes a moment after the last name, and then nothing else is missing. And a
/// screenshot is written in one go.
const SOON: u64 = 100;
/// Somebody still writes to it. So often it is looked at again, unless Windows reports something first.
const TRIES: u8 = 5;
/// So many of our own files are remembered. Windows speaks of each one only for a moment.
const OURS: usize = 100;
/// The usual endings for downloads that are not complete. With one of them a download is noticed at once and has a line
/// of its own. A program that uses another one, or none, is noticed by what it writes, only a few seconds later.
pub const UNFINISHED: [&str; 5] = ["crdownload", "part", "partial", "filepart", "download"];
/// Programs use this one for everything that comes and goes.
const PASSING: [&str; 1] = ["tmp"];

/// This name is not the last one.
fn is_early(name: &str) -> bool { ends(name, &UNFINISHED) || ends(name, &PASSING) }

pub fn ends(name: &str, all: &[&str]) -> bool { name.rsplit_once('.').is_some_and(|(_, e)| all.iter().any(|a| e.eq_ignore_ascii_case(a))) }

/// Files that we bring ourselves, from a phone. The phone card tells about them, so they are no downloads.
#[derive(Default)]
pub struct Ours(Vec<String>);

impl Ours {
    /// Whether this is about one of them. The names may be with folders.
    pub fn is(&mut self, e: &Event) -> bool {
        let part = |n: &str| phone::is_part(n.rsplit('\\').next().unwrap_or(n));
        match e {
            Event::Renamed(old, new) if part(old) => { self.0.push(new.clone()); if self.0.len() > OURS { self.0.remove(0); } true }
            Event::Added(n) | Event::Changed(n) | Event::Marked(n) => part(n) || self.0.contains(n),
            // From now on the name belongs to somebody else.
            Event::Renamed(_, n) | Event::Gone(n) => { self.0.retain(|o| o != n); part(n) }
        }
    }
}

#[derive(Default)]
pub struct Arrivals {
    of: Of,
    /// Files that are new since the start and have not been told yet, and when to look at them.
    new: Vec<(Check, u64)>,
    /// Of these, the ones that had a name for unfinished files until now.
    named: Vec<String>,
}

impl Arrivals {
    pub fn new(of: Of) -> Self { Self { of, ..Self::default() } }
    /// A file has to come from the internet to count.
    pub fn needs_mark(&self) -> bool { self.of != Of::Screenshots }
    fn quiet(&self) -> u64 { if self.of == Of::Screenshots { SOON } else { QUIET } }

    pub fn event(&mut self, e: Event, now: u64) -> Option<Change> {
        match e {
            Event::Added(name) => { if !is_early(&name) { self.wait(Check { name, sure: false, tries: 0 }, now + self.quiet()); } None }
            Event::Changed(name) => { let at = now + self.quiet(); if let Some(f) = self.new.iter_mut().find(|f| f.0.name == name && !f.0.sure) { (f.0.tries, f.1) = (0, at); } None }
            Event::Marked(name) => {
                let soon = self.named.contains(&name);
                if !is_early(&name) { self.wait(Check { name, sure: false, tries: 0 }, now + if soon { SOON } else { QUIET }); }
                None
            }
            Event::Gone(name) => { self.new.retain(|f| f.0.name != name); Some(Change::Gone(name)) }
            Event::Renamed(old, name) => {
                self.new.retain(|f| f.0.name != old);
                match (ends(&old, &UNFINISHED), is_early(&name)) {
                    (true, false) if self.of == Of::Elsewhere => { self.named.push(name.clone()); self.wait(Check { name, sure: false, tries: 0 }, now + QUIET); None }
                    (true, false) => { self.wait(Check { name, sure: true, tries: 0 }, now); None }
                    // It is still on its way, or somebody saves a file again under the name it had.
                    (_, true) => Some(Change::Gone(old)),
                    _ => Some(Change::Renamed(old, name)),
                }
            }
        }
    }

    fn wait(&mut self, c: Check, at: u64) {
        self.new.retain(|f| f.0.name != c.name);
        self.new.push((c, at));
    }

    /// Files whose time has come. They are only told once, unless `again` is called.
    pub fn due(&mut self, now: u64) -> Vec<Check> {
        let (due, new) = std::mem::take(&mut self.new).into_iter().partition(|f| f.1 <= now);
        self.new = new;
        self.named.retain(|n| self.new.iter().any(|f| f.0.name == *n));
        due.into_iter().map(|f: (Check, u64)| f.0).collect()
    }

    /// Somebody still writes to it.
    pub fn again(&mut self, c: Check, now: u64) { if c.tries < TRIES { let at = now + self.quiet(); self.new.push((Check { tries: c.tries + 1, ..c }, at)); } }

    /// Milliseconds until a file has to be looked at. None: nothing is waiting.
    pub fn next(&self, now: u64) -> Option<u64> { self.new.iter().map(|f| f.1.saturating_sub(now)).min() }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: u64 = 1_000_000;

    /// All files that are looked at, and when, if nothing more happens.
    fn all(events: &[(u64, Event)]) -> Vec<(String, bool, u64)> {
        let (mut a, mut found, mut events) = (Arrivals::default(), vec![], events.to_vec());
        for now in (T..T + 20_000).step_by(100) {
            while events.first().is_some_and(|e| T + e.0 <= now) { a.event(events.remove(0).1, now); }
            found.extend(a.due(now).into_iter().map(|c| (c.name, c.sure, now - T)));
        }
        assert_eq!(a.next(T), None, "nothing keeps waiting");
        found
    }

    fn added(n: &str) -> Event { Event::Added(n.into()) }
    fn changed(n: &str) -> Event { Event::Changed(n.into()) }
    fn renamed(a: &str, b: &str) -> Event { Event::Renamed(a.into(), b.into()) }

    /// Seen with real browsers, for a large and a small file. The name depends on the language.
    #[test]
    fn what_a_phone_sends_is_no_download() {
        let mut o = Ours::default();
        let (part, name) = ("in\\Wincay 00ab12ff.tmp", "in\\setup.exe");
        assert!(o.is(&added(part)) && o.is(&changed(part)) && o.is(&renamed(part, name)) && o.is(&Event::Marked(name.into())));
        assert!(!o.is(&added("in\\other.exe")) && !o.is(&renamed("in\\a.crdownload", "in\\a.exe")));
        // Somebody loads a file with the same name later.
        assert!(!o.is(&Event::Gone(name.into())) && !o.is(&Event::Marked(name.into())));
        for n in 0..300 { o.is(&renamed(part, &n.to_string())); }
        assert!(o.0.len() <= OURS);
    }

    #[test]
    fn a_download_with_a_browser() {
        assert_eq!(all(&[(0, added("e7.tmp")), (100, changed("e7.tmp")), (200, renamed("e7.tmp", "Nicht bestätigt 5.crdownload")), (2500, changed("Nicht bestätigt 5.crdownload")), (2600, renamed("Nicht bestätigt 5.crdownload", "slow.zip")), (2700, changed("slow.zip"))]), [("slow.zip".into(), true, 2600)]);
        assert_eq!(all(&[(0, added("60.tmp")), (0, renamed("60.tmp", "small.png.crdownload")), (100, renamed("small.png.crdownload", "small.png")), (100, changed("small.png"))]), [("small.png".into(), true, 100)]);
    }

    /// Some put an empty file with the last name there first, and replace it in the end.
    #[test]
    fn a_download_that_keeps_its_place() {
        assert_eq!(all(&[(0, added("a.pdf")), (0, added("xY3.pdf.part")), (900, changed("xY3.pdf.part")), (1000, Event::Gone("a.pdf".into())), (1000, renamed("xY3.pdf.part", "a.pdf"))]), [("a.pdf".into(), true, 1000)]);
    }

    #[test]
    fn a_program_that_writes_straight_to_the_last_name_has_to_be_quiet_first() {
        assert_eq!(all(&[(0, added("a.zip")), (1000, changed("a.zip")), (2000, changed("a.zip"))]), [("a.zip".into(), false, 3500)]);
    }

    /// Word writes a new file and gives it the old name. Changing a file that has been there before is nothing new either.
    #[test]
    fn saving_a_document_is_no_download() {
        assert_eq!(all(&[(0, added("~WRD1.tmp")), (100, renamed("a.docx", "~WRL2.tmp")), (100, renamed("~WRD1.tmp", "a.docx")), (100, changed("a.docx")), (5000, changed("b.txt"))]), []);
    }

    /// Seen with a game that was started: it loads its own files under a name for unfinished ones.
    #[test]
    fn elsewhere_a_name_is_not_enough() {
        let mut a = Arrivals::new(Of::Elsewhere);
        a.event(added("index.json.part"), T);
        a.event(renamed("index.json.part", "index.json"), T);
        assert_eq!(a.due(T + QUIET), [Check { name: "index.json".into(), sure: false, tries: 0 }]);
    }

    /// "Save as" to any folder.
    #[test]
    fn elsewhere_a_browser_is_noticed_at_once() {
        let mut a = Arrivals::new(Of::Elsewhere);
        a.event(renamed("photo.jpg.crdownload", "photo.jpg"), T);
        a.event(Event::Marked("photo.jpg".into()), T + 80);
        assert_eq!(a.next(T + 80), Some(SOON));
        assert_eq!(a.due(T + 80 + SOON).len(), 1);
        assert!(a.named.is_empty(), "nothing is remembered for ever");
    }

    #[test]
    fn the_list_follows_the_files() {
        let mut a = Arrivals::default();
        assert_eq!(a.event(renamed("a.pdf", "b.pdf"), T), Some(Change::Renamed("a.pdf".into(), "b.pdf".into())));
        assert_eq!(a.event(Event::Gone("b.pdf".into()), T), Some(Change::Gone("b.pdf".into())));
        a.event(added("c.pdf"), T);
        a.event(Event::Gone("c.pdf".into()), T);
        assert!(a.due(T + 60_000).is_empty(), "gone before it was complete");
    }

    #[test]
    fn it_does_not_wait_for_ever() {
        let mut a = Arrivals::default();
        a.event(added("a.log"), T);
        let mut now = T;
        let mut looks = 0;
        while let Some(ms) = a.next(now) { now += ms; for c in a.due(now) { looks += 1; a.again(c, now); } }
        assert_eq!(looks, 1 + TRIES as u32);
    }

    #[test]
    fn a_screenshot_is_there_almost_at_once() {
        let mut a = Arrivals::new(Of::Screenshots);
        assert!(!a.needs_mark() && Arrivals::default().needs_mark());
        a.event(Event::Added("shot.png".into()), 1000);
        a.event(Event::Changed("shot.png".into()), 1050);
        assert_eq!((a.next(1050), a.due(1149).len()), (Some(SOON), 0));
        let c = a.due(1150).remove(0);
        a.again(c, 1150);
        assert_eq!(a.next(1150), Some(SOON), "somebody still writes to it");
    }
}
