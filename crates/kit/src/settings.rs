//! Everything the user can change, with its default and its limits. Plain data, no Windows calls.
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// The welcome screen has been seen.
    pub welcomed: bool,
    pub form: Form,
    pub music: Music,
    pub claude: Claude,
}

/// What all cards on the taskbar share, so that a stack of them looks like one thing.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Form {
    pub kind: Kind,
    /// Corner radius in our own look.
    pub roundness: f32,
    /// A card is never narrower than this, if the taskbar has the room.
    pub least: f32,
    /// A card is never wider than this. Only a request of Claude may be, so that the command can be read.
    pub width: f32,
}

impl Form {
    /// The two limits push each other, so the smallest is never above the greatest.
    pub fn set_least(&mut self, w: f32) { self.least = w; self.width = self.width.max(w); }
    pub fn set_width(&mut self, w: f32) { self.width = w; self.least = self.least.min(w); }
}

impl Default for Form { fn default() -> Self { Self { kind: Kind::Own, roundness: 10.0, least: 200.0, width: 320.0 } } }

/// Where a feature shows. Every feature has its own.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Place {
    /// Empty: the main monitor, whichever that is.
    pub monitors: Vec<Monitor>,
    pub covered: Covered,
    pub unplugged: Unplugged,
}

impl Default for Place { fn default() -> Self { Self { monitors: vec![], covered: Covered::Free, unplugged: Unplugged::Hide } } }

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Music {
    pub on: bool,
    pub arrange: Arrange,
    pub background: Background,
    /// For `Background::Own`. Kept while another background is chosen.
    pub color: Rgb,
    pub artist: bool,
    pub album: Album,
    pub buttons: Buttons,
    pub scroll: Scroll,
    /// How fast long text scrolls, in DIP per second.
    pub pace: f32,
    /// Seconds between two rounds of scrolling.
    pub rest: f32,
    /// Minutes until a paused card goes away. 0: it stays.
    pub paused: u32,
    pub place: Place,
}

impl Default for Music {
    fn default() -> Self {
        Self {
            on: true, arrange: Arrange::Beside, background: Background::Cover, color: Rgb([0x2F, 0x4B, 0x45]), artist: true, album: Album::Card, buttons: Buttons::Small,
            scroll: Scroll::Always, pace: 32.0, rest: 2.5, paused: 0, place: Place::default(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Claude {
    /// Off until the user wants it, because it needs a few lines in Claude Code's own settings.
    pub on: bool,
    pub meter: Meter,
    /// Colour of the logo.
    pub color: Rgb,
    /// Colour of the plan usage, as long as it is not tight.
    pub bars: Rgb,
    pub ground: Ground,
    /// For `Ground::Own`. Kept while another ground is chosen.
    pub back: Rgb,
    pub limit: Limit,
    pub count: Count,
    /// How the overview says when a limit starts over.
    pub reset: Reset,
    /// From this percentage on the plan usage is yellow, and later red. 0: only red, when nothing is left.
    pub tight: u8,
    /// The card says what Claude is doing, not only that it is.
    pub doing: bool,
    pub when: When,
    /// Colours of the edge.
    pub edge: Edges,
    /// Stays when no session is open.
    pub idle: bool,
    pub unknown: Unknown,
    /// New numbers with every answer of Claude. Claude Code then shows an empty line below its input field.
    pub live: bool,
    pub place: Place,
}

impl Default for Claude {
    fn default() -> Self {
        Self {
            on: false, meter: Meter::Bars, color: CLAY, bars: BLUE, ground: Ground::Grey, back: Rgb([0x2E, 0x3F, 0x57]), limit: Limit::Both, count: Count::Used, reset: Reset::Clock,
            tight: 80, doing: true, when: When::default(), edge: Edges::default(), idle: true, unknown: Unknown::Hold, live: false, place: Place::default(),
        }
    }
}

const CLAY: Rgb = Rgb([0xD9, 0x77, 0x57]);
/// Blue 400 of claude.ai's style sheet.
const BLUE: Rgb = Rgb([0x39, 0x87, 0xE5]);

pub const ROUNDNESS: (f32, f32) = (0.0, 20.0);
pub const LEAST: (f32, f32) = (120.0, 480.0);
pub const WIDTH: (f32, f32) = (200.0, 480.0);
pub const PACE: (f32, f32) = (16.0, 80.0);
pub const REST: (f32, f32) = (0.0, 10.0);
pub const PAUSED: [u32; 4] = [0, 1, 10, 30];
pub const TIGHT: [u8; 4] = [0, 70, 80, 90];

/// Where the buttons of the music card are.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Arrange {
    /// Title above artist, buttons on the right.
    Beside,
    /// Title and artist in one line, buttons below.
    Below,
}

/// The corners of the album cover.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Album {
    /// They follow the corners of the card.
    Card, Round, Square }

/// How the Claude card shows the plan usage.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Meter {
    /// The logo, and a bar for each limit.
    Bars,
    /// The logo in two rings: outside the session, inside the week.
    Rings,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Ground { Grey, Own,
    /// The taskbar itself.
    None }

/// Which limits the card shows. The overview above it always shows both.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Limit { Both, Session, Week }

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Count { Used,
    /// Not "left" in the file: an old finished look wrote that without the user asking for it.
    #[serde(rename = "remaining")]
    Left }

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Reset { Clock, Span }

/// Everything that can be going on with Claude.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Moment {
    /// Wants to run, change or open something.
    Command,
    /// Asks something in the terminal, or waits there.
    Question,
    /// Signed out, or a problem with the payment.
    Account,
    Finished,
    /// Stopped with an error.
    Failed,
    /// Almost at a limit.
    Tight,
    Reached,
    /// A limit that was almost used up starts over.
    Reset,
    Working,
    /// Nobody works and nobody waits.
    Idle,
}

impl Moment {
    /// Claude cannot go on without the user.
    pub fn waits(self) -> bool { matches!(self, Self::Command | Self::Question | Self::Account) }
    /// It goes on until something changes. Everything else has just happened, and is old once it was seen.
    pub fn lasts(self) -> bool { self.waits() || matches!(self, Self::Working | Self::Idle) }
}

/// What the Claude card does while another card is in front of it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Show { Front,
    /// Only a coloured edge sticks out above the front card.
    Edge,
    Behind }

/// One value for every moment.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, bound(deserialize = "T: Deserialize<'de>, Each<T>: Default"))]
pub struct Each<T> { pub command: T, pub question: T, pub account: T, pub finished: T, pub failed: T, pub tight: T, pub reached: T, pub reset: T, pub working: T, pub idle: T }

pub type When = Each<Show>;
pub type Edges = Each<Rgb>;

impl Default for When {
    fn default() -> Self {
        use Show::*;
        Self { command: Front, question: Front, account: Front, finished: Edge, failed: Edge, tight: Edge, reached: Edge, reset: Edge, working: Behind, idle: Behind }
    }
}

/// Look out, all is well, something went wrong, or nothing special.
impl Default for Edges {
    fn default() -> Self {
        let (look, well, wrong) = (Rgb([0xE3, 0xB3, 0x41]), Rgb([0x5F, 0xA9, 0x7C]), Rgb([0xD6, 0x5A, 0x4A]));
        Self { command: look, question: look, account: wrong, finished: well, failed: wrong, tight: look, reached: wrong, reset: well, working: CLAY, idle: Rgb([0x8A, 0x8F, 0x96]) }
    }
}

impl<T: Copy> Each<T> {
    pub fn get(&self, m: Moment) -> T {
        match m {
            Moment::Command => self.command, Moment::Question => self.question, Moment::Account => self.account, Moment::Finished => self.finished, Moment::Failed => self.failed,
            Moment::Tight => self.tight, Moment::Reached => self.reached, Moment::Reset => self.reset, Moment::Working => self.working, Moment::Idle => self.idle,
        }
    }
}

/// Commands nobody can classify: is one click on Allow enough?
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Unknown { Hold, Click }

/// Every surface has two looks.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind { Windows, Own }

/// Size of previous, play and next.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Buttons { Small, Medium, Large }

impl Buttons {
    pub fn icon(self) -> f32 { match self { Self::Small => 12.0, Self::Medium => 14.0, Self::Large => 16.0 } }
    /// Side of the plate behind the icon. The area to click is as wide, and as high as the card.
    pub fn side(self) -> f32 { match self { Self::Small => 28.0, Self::Medium => 30.0, Self::Large => 32.0 } }
    /// All three.
    pub fn row(self) -> f32 { 3.0 * self.side() }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Scroll {
    /// Again and again while music plays.
    Always,
    /// Once per song, and when the mouse comes.
    Once,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Unplugged {
    /// Until the monitor is back.
    Hide,
    /// Goes to the main monitor meanwhile.
    Main,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Background {
    /// The taskbar itself.
    None,
    /// The strongest colour of the cover.
    CoverColor,
    /// The cover, very blurred.
    Cover,
    /// `Music::color`.
    Own,
}

/// Written as "#1E90FF". Reads "1e90ff" and "#19f" too.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Rgb(pub [u8; 3]);

impl TryFrom<String> for Rgb {
    type Error = String;
    fn try_from(text: String) -> Result<Self, String> {
        let s = text.trim().trim_start_matches('#');
        let v = if s.bytes().all(|b| b.is_ascii_hexdigit()) { u32::from_str_radix(s, 16).ok() } else { None };
        match (s.len(), v) {
            (6, Some(v)) => Ok(Self([(v >> 16) as u8, (v >> 8) as u8, v as u8])),
            (3, Some(v)) => Ok(Self([(v >> 8) as u8 & 15, (v >> 4) as u8 & 15, v as u8 & 15].map(|d| d * 17))),
            _ => Err(text),
        }
    }
}

impl From<Rgb> for String { fn from(Rgb([r, g, b]): Rgb) -> String { format!("#{r:02X}{g:02X}{b:02X}") } }

/// Stands for one monitor on one connection, across restarts. A number made from Windows' device path, so the
/// settings file says nothing about the hardware.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Id(pub u64);

impl Id {
    /// FNV-1a.
    pub fn of(path: &str) -> Self { Self(path.bytes().fold(0xcbf29ce484222325, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3))) }
}

impl TryFrom<String> for Id {
    type Error = String;
    fn try_from(s: String) -> Result<Self, String> { u64::from_str_radix(&s, 16).map(Self).map_err(|_| s) }
}

impl From<Id> for String { fn from(i: Id) -> String { format!("{:016x}", i.0) } }

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Monitor {
    pub id: Id,
    /// To recognise it in the settings while it is not connected.
    pub name: String,
}

/// What a feature does when a full-screen app covers every monitor it was put on.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum Covered {
    Hide,
    /// Goes to the first free monitor.
    Free,
    /// Goes to this one, or to the first free one if that is covered too.
    To(Id),
}

impl TryFrom<String> for Covered {
    type Error = String;
    fn try_from(s: String) -> Result<Self, String> {
        Ok(match s.as_str() { "hide" => Self::Hide, "free" => Self::Free, _ => Self::To(s.try_into()?) })
    }
}

impl From<Covered> for String {
    fn from(c: Covered) -> String { match c { Covered::Hide => "hide".into(), Covered::Free => "free".into(), Covered::To(id) => id.into() } }
}

impl Settings {
    /// Reads a settings file. None if it is not JSON at all. A value that is missing, unknown or out of range
    /// costs only itself: everything else in the file still counts.
    pub fn parse(text: &str) -> Option<Self> {
        let file: Value = serde_json::from_str(text).ok()?;
        let mut all = serde_json::to_value(Self::default()).ok()?;
        take(&mut all, &mut vec![], &file);
        Some(serde_json::from_value::<Self>(all).ok()?.within_limits())
    }

    pub fn text(&self) -> String { serde_json::to_string_pretty(self).unwrap_or_default() }

    fn within_limits(mut self) -> Self {
        let (f, m) = (&mut self.form, &mut self.music);
        for (v, (min, max)) in [(&mut f.roundness, ROUNDNESS), (&mut f.width, WIDTH), (&mut f.least, LEAST), (&mut m.pace, PACE), (&mut m.rest, REST)] { *v = v.clamp(min, max); }
        f.least = f.least.min(f.width);
        m.paused = m.paused.min(24 * 60);
        self.claude.tight = self.claude.tight.min(100);
        self
    }
}

/// Copies every value of the file that still gives valid settings.
fn take(all: &mut Value, path: &mut Vec<String>, from: &Value) {
    let pointer = |path: &[String]| path.iter().map(|p| format!("/{p}")).collect::<String>();
    if let (Value::Object(new), Some(Value::Object(_))) = (from, all.pointer(&pointer(path))) {
        for (k, v) in new {
            path.push(k.clone());
            take(all, path, v);
            path.pop();
        }
    } else if let Some(place) = all.pointer_mut(&pointer(path)) {
        let old = std::mem::replace(place, from.clone());
        if serde_json::from_value::<Settings>(all.clone()).is_err() && let Some(place) = all.pointer_mut(&pointer(path)) { *place = old; }
    }
}

/// A finished look: an arrangement and corners. Everything else stays as the user has it.
pub struct Finished { pub name: &'static str, put: fn(&mut Settings) }

impl Finished {
    pub fn on(&self, s: &Settings) -> Settings { let mut s = s.clone(); (self.put)(&mut s); s }
    pub fn is(&self, s: &Settings) -> bool { self.on(s) == *s }
}

const SOFT: f32 = 10.0;
const ROUND: f32 = 20.0;
const SQUARE: f32 = 4.0;

fn corners(s: &mut Settings, roundness: f32) { (s.form.kind, s.form.roundness) = (Kind::Own, roundness); }
fn music(s: &mut Settings, arrange: Arrange, roundness: f32, album: Album) { corners(s, roundness); (s.music.arrange, s.music.album) = (arrange, album); }
fn claude(s: &mut Settings, meter: Meter, roundness: f32) { corners(s, roundness); s.claude.meter = meter; }

/// All cards share their corners, so looks in the same place of both lists have the same ones.
pub const MUSIC: [Finished; 6] = [
    Finished { name: "Right, soft", put: |s| music(s, Arrange::Beside, SOFT, Album::Card) },
    Finished { name: "Right, round", put: |s| music(s, Arrange::Beside, ROUND, Album::Round) },
    Finished { name: "Right, square", put: |s| music(s, Arrange::Beside, SQUARE, Album::Square) },
    Finished { name: "Below, soft", put: |s| music(s, Arrange::Below, SOFT, Album::Card) },
    Finished { name: "Below, round", put: |s| music(s, Arrange::Below, ROUND, Album::Round) },
    Finished { name: "Below, square", put: |s| music(s, Arrange::Below, SQUARE, Album::Square) },
];

pub const CLAUDE: [Finished; 6] = [
    Finished { name: "Bars, soft", put: |s| claude(s, Meter::Bars, SOFT) },
    Finished { name: "Bars, round", put: |s| claude(s, Meter::Bars, ROUND) },
    Finished { name: "Bars, square", put: |s| claude(s, Meter::Bars, SQUARE) },
    Finished { name: "Rings, soft", put: |s| claude(s, Meter::Rings, SOFT) },
    Finished { name: "Rings, round", put: |s| claude(s, Meter::Rings, ROUND) },
    Finished { name: "Rings, square", put: |s| claude(s, Meter::Rings, SQUARE) },
];

/// The first choice there is.
pub const STYLES: [Finished; 2] = [Finished { name: "Our own style", put: |s| s.form.kind = Kind::Own }, Finished { name: "Windows style", put: |s| s.form.kind = Kind::Windows }];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn survives_a_round_trip() {
        let mut s = Settings::default();
        s.music.background = Background::Own;
        s.music.color = Rgb([0x1E, 0x90, 0xFF]);
        s.music.place.covered = Covered::To(Id(7));
        s.claude.place.monitors = vec![Monitor { id: Id::of("a"), name: "Left \"one\"".into() }];
        assert_eq!(Settings::parse(&s.text()), Some(s));
    }

    /// An old finished look wrote "left" without the user asking for it, and they took the number for what is used.
    #[test]
    fn the_old_left_is_not_taken_over() {
        let read = |count: &str| Settings::parse(&format!(r#"{{"claude":{{"on":true,"count":"{count}"}}}}"#)).unwrap().claude;
        assert_eq!((read("left").count, read("left").on), (Count::Used, true));
        assert_eq!(read("remaining").count, Count::Left);
    }

    #[test]
    fn one_bad_value_costs_only_itself() {
        let s = Settings::parse(r#"{"form":{"width":250,"kind":3},"music":{"background":"sparkles","scroll":7,"later":true,"artist":false},"flyouts":{}}"#).unwrap();
        assert_eq!(s, Settings { form: Form { width: 250.0, ..Default::default() }, music: Music { artist: false, ..Default::default() }, ..Default::default() });
    }

    #[test]
    fn stays_within_limits() {
        let s = Settings::parse(r#"{"form":{"width":9999,"roundness":-3},"music":{"pace":0}}"#).unwrap();
        assert_eq!((s.form.width, s.form.roundness, s.music.pace), (WIDTH.1, ROUNDNESS.0, PACE.0));
    }

    #[test]
    fn half_a_file_is_not_settings() {
        let text = Settings::default().text();
        for n in 0..text.len() - 1 { assert_eq!(Settings::parse(&text[..n]), None, "cut after {n}"); }
        assert!(Settings::parse(&text).is_some());
    }

    #[test]
    fn reads_colours_the_way_people_type_them() {
        let color = |s: &str| Rgb::try_from(s.to_string()).ok();
        assert_eq!(color(" #1e90FF "), Some(Rgb([0x1E, 0x90, 0xFF])));
        assert_eq!(color("19f"), Some(Rgb([0x11, 0x99, 0xFF])));
        for wrong in ["", "#", "12345", "#12345G", "+12345", "blue", "ä12"] { assert_eq!(color(wrong), None, "{wrong}"); }
    }

    /// One click must never cost the user their colours or anything else they have set.
    #[test]
    fn a_finished_look_changes_only_arrangement_and_corners() {
        let mut s = Settings::default();
        (s.form.width, s.music.background, s.music.pace, s.claude.color, s.claude.ground) = (400.0, Background::Own, 40.0, Rgb([1, 2, 3]), Ground::None);
        for f in MUSIC.iter().chain(&CLAUDE) {
            let mut n = f.on(&s);
            assert!(f.is(&n), "{}", f.name);
            (n.form.roundness, n.music.arrange, n.music.album, n.claude.meter) = (s.form.roundness, s.music.arrange, s.music.album, s.claude.meter);
            assert_eq!(n, s, "{}", f.name);
        }
        for all in [&MUSIC, &CLAUDE] {
            assert!(all[0].is(&Settings::default()), "the default is the first finished look");
            for (i, a) in all.iter().enumerate() { assert!(all[..i].iter().all(|b| !b.is(&a.on(&s))), "{} looks like another one", a.name); }
        }
    }

    /// All cards share one form, so a look must not break the one beside it.
    #[test]
    fn looks_come_in_pairs() {
        for (m, c) in MUSIC.iter().zip(&CLAUDE) { assert_eq!(m.on(&Settings::default()).form, c.on(&Settings::default()).form, "{} and {}", m.name, c.name); }
    }
}
