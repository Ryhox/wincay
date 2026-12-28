//! All settings with their names, as data. The pages, the search and the reset buttons are made from this list.
use crate::model::Model;
use crate::spot::{Go, Page};
use kit::screens::Monitor;
use kit::stack::Which;
use kit::settings::{self, Album, Arrange, Background, Buttons, Corners, COVER, Count, Covered, Ground, Kind, LEAST, Limit, Meter, PACE, PAUSED, REST, ROUNDNESS, Reset, Rgb, Scroll, Show, TIGHT, Unknown, Unplugged, WIDTH};

pub struct Row {
    /// Only there while this is so. None: always. Such rows are the last ones under an "Advanced".
    pub when: Option<fn(&Model) -> bool>,
    pub title: &'static str,
    pub hint: &'static str,
    /// Other words people may search for.
    pub also: &'static str,
    pub group: Group,
    /// Rarely needed, so it lies under the "Advanced" of its section.
    pub advanced: bool,
    /// Compares with the defaults, and brings them back. None: there is nothing to take back.
    pub own: Option<Own>,
    pub part: Part,
    /// The state of Claude this is about. The preview shows it while the mouse is here.
    pub state: Option<&'static str>,
    pub edge: Option<Edge>,
}

/// The colour of the edge for one state, and how to make sure that the preview shows it.
#[derive(Clone, Copy)]
pub struct Edge { pub colors: Colors, pub seen: fn(&mut Model) }

/// The sections of a page, from top to bottom. Each has its everyday settings and, below them, its own "Advanced".
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Group {
    /// The connection to Claude Code. Always on top, because without it the rest does little.
    First,
    /// How the card is built, shown as pictures, and the style that all cards share.
    Arrange,
    /// The ready corners, shown as pictures, and the shape in detail.
    Corners,
    /// How this card looks.
    Look,
    /// What it says and does.
    Content,
    /// Where it shows.
    Screens,
    /// What happens while another card is in front.
    States,
    /// What fits no other section.
    Other,
}

impl Group {
    pub fn heading(self, page: Page) -> Option<(&'static str, &'static str)> {
        match (self, page) {
            (Self::Look, Page::Claude) => Some(("Colours", "")),
            (Self::Look, Page::Music) => Some(("Look", "")),
            (Self::Content, Page::Claude) => Some(("What it shows", "")),
            (Self::Content, Page::Music) => Some(("Text and pausing", "")),
            (Self::Screens, _) => Some(("Monitors", "")),
            (Self::States, _) => Some(("While another card is in front", "Point at an option to see it above")),
            (Self::Other, _) => Some(("Other", "")),
            _ => None,
        }
    }
}

#[derive(Clone, Copy)]
pub struct Own { pub changed: fn(&Model) -> bool, pub reset: fn(&mut Model) }

pub struct One { pub name: String, pub on: Box<dyn Fn(&Model) -> bool>, pub set: Box<dyn Fn(&mut Model)> }

/// One option of a choice that is shown as the real card in small.
pub struct Tile { pub one: One, pub which: Which }

pub enum Part {
    Tiles(Vec<Tile>),
    Switch(fn(&Model) -> bool, fn(&mut Model, bool)),
    Choice(Vec<One>),
    Slider { range: (f32, f32), step: f32, get: fn(&Model) -> f32, set: fn(&mut Model, f32), text: fn(f32) -> String },
    Colors(Colors),
    Monitors(fn(&mut Model) -> &mut Vec<settings::Monitor>),
    Buttons(Vec<(&'static str, Go)>),
    /// Nothing to change, only to read.
    Note,
}

/// Some colours that work well, and a field for any other one.
#[derive(Clone, Copy)]
pub struct Colors {
    pub some: &'static [(&'static str, [u8; 3])],
    pub get: fn(&Model) -> Rgb,
    pub set: fn(&mut Model, Rgb),
    /// The colour can be seen right now, and is not only kept for later.
    pub used: fn(&Model) -> bool,
}

/// Calm colours for a background.
const BACKS: [(&str, [u8; 3]); 7] = [
    ("Dark green", [0x2F, 0x4B, 0x45]), ("Slate blue", [0x2E, 0x3F, 0x57]), ("Dark red", [0x5A, 0x34, 0x3A]), ("Brown", [0x6B, 0x4E, 0x2E]),
    ("Sand", [0xE4, 0xD8, 0xC0]), ("Pale green", [0xC9, 0xD6, 0xCF]), ("Black", [0x16, 0x16, 0x16]),
];

/// Colours for the logo and the plan usage. None of them looks like the ones that warn.
const METERS: [(&str, [u8; 3]); 7] = [
    ("Clay", [0xD9, 0x77, 0x57]), ("Blue", [0x39, 0x87, 0xE5]), ("Green", [0x6F, 0xA8, 0x94]), ("Sand", [0xE4, 0xD8, 0xC0]),
    ("Rose", [0xC2, 0x7C, 0x8E]), ("Olive", [0x9A, 0xA3, 0x5C]), ("Grey", [0x9A, 0xA0, 0xA6]),
];

/// Colours that warn. The first and the fourth are the defaults.
const WARNS: [(&str, [u8; 3]); 7] = [
    ("Yellow", [0xFA, 0xB2, 0x19]), ("Orange", [0xE0, 0x7B, 0x39]), ("Clay", [0xD9, 0x77, 0x57]), ("Red", [0xE3, 0x49, 0x48]),
    ("Rose", [0xC2, 0x7C, 0x8E]), ("Blue", [0x39, 0x87, 0xE5]), ("Grey", [0x9A, 0xA0, 0xA6]),
];

/// Colours for the edge.
const EDGES: [(&str, [u8; 3]); 7] = [
    ("Yellow", [0xE3, 0xB3, 0x41]), ("Green", [0x5F, 0xA9, 0x7C]), ("Red", [0xD6, 0x5A, 0x4A]), ("Clay", [0xD9, 0x77, 0x57]),
    ("Blue", [0x5E, 0x93, 0xBF]), ("Rose", [0xC2, 0x7C, 0x8E]), ("Grey", [0x8A, 0x8F, 0x96]),
];

macro_rules! own {
    ($($field:ident).+) => { Some(Own { changed: |m| m.$($field).+ != Model::default().$($field).+, reset: |m| m.$($field).+ = Model::default().$($field).+ }) };
}

/// One option of a choice that stands for a fixed value.
macro_rules! one {
    ($name:expr, $($field:ident).+ = $value:expr) => {{ let v = $value; One { name: $name.into(), on: Box::new(move |m| m.$($field).+ == v), set: Box::new(move |m| m.$($field).+ = v) } }};
}

/// Where a card shows. Every card has its own answers to the same questions.
macro_rules! place {
    ($card:ident, $monitors:expr) => {{
        let mut covered = vec![one!("Hide", settings.$card.place.covered = Covered::Hide), one!("Any free monitor", settings.$card.place.covered = Covered::Free)];
        let mut sorted: Vec<_> = $monitors.iter().collect();
        sorted.sort_by_key(|m| m.number);
        if sorted.len() > 1 { covered.extend(sorted.iter().map(|m| one!(monitor_name(m), settings.$card.place.covered = Covered::To(m.id)))); }
        (
            row(Group::Screens, "Monitors", "Moves to a free one while a game or video fills it", "screen display where place position second", own!(settings.$card.place.monitors), Part::Monitors(|m| &mut m.settings.$card.place.monitors)),
            advanced(row(Group::Screens, "During full screen", "When a game or video fills its monitor", "game video fullscreen movie youtube hide move", own!(settings.$card.place.covered), Part::Choice(covered))),
            advanced(row(Group::Screens, "When its monitor is unplugged", "", "disconnect screen laptop dock missing", own!(settings.$card.place.unplugged),
                Part::Choice(vec![one!("Hide until it is back", settings.$card.place.unplugged = Unplugged::Hide), one!("Use the main monitor", settings.$card.place.unplugged = Unplugged::Main)]))),
        )
    }};
}

fn row(group: Group, title: &'static str, hint: &'static str, also: &'static str, own: Option<Own>, part: Part) -> Row { Row { title, hint, also, group, advanced: false, own, part, state: None, edge: None, when: None } }

fn advanced(r: Row) -> Row { Row { advanced: true, ..r } }

/// Section by section in the order of `Group`, in each the everyday settings first. Otherwise the order stays as written.
fn sorted(mut all: Vec<Row>) -> Vec<Row> {
    all.sort_by_key(|r| (r.group as u8, r.advanced));
    all
}

pub fn title(p: Page) -> &'static str {
    match p { Page::Welcome => "Welcome", Page::Overview => "Overview", Page::Music => "Music", Page::Claude => "Claude", Page::General => "General" }
}

/// What a page is about, for the search.
pub fn also(p: Page) -> &'static str {
    match p {
        Page::Welcome => "",
        Page::Overview => "home start features",
        Page::Music => "song player media spotify card taskbar track sound",
        Page::Claude => "code ai anthropic session usage limit card taskbar terminal",
        Page::General => "app about program",
    }
}

pub fn monitor_name(m: &Monitor) -> String { format!("Monitor {}", m.number) }

pub fn rows(page: Page, monitors: &[Monitor]) -> Vec<Row> {
    match page { Page::Music => music(monitors), Page::Claude => claude(monitors), Page::General => general(), Page::Welcome | Page::Overview => vec![] }
}

/// The first settings on the page of every card.
fn shared(title: &str) -> bool { form().iter().any(|r| r.title == title) }

fn form() -> Vec<Row> {
    let number = |v: f32| format!("{v:.0}");
    vec![
        row(Group::Arrange, "Style", "The same for every card", "look design theme native appearance", own!(settings.form.kind),
            Part::Choice(vec![one!("Our own", settings.form.kind = Kind::Own), one!("Windows", settings.form.kind = Kind::Windows)])),
        advanced(row(Group::Corners, "Round corners", "The same for every card", "roundness radius edge shape", own!(settings.form.roundness),
            Part::Slider { range: ROUNDNESS, step: 1.0, get: |m| m.settings.form.roundness, set: |m, v| m.settings.form.roundness = v, text: number })),
        advanced(row(Group::Arrange, "Smallest width", "The same for every card", "size wide narrow minimum min small length",
            Some(Own { changed: |m| m.settings.form.least != settings::Form::default().least, reset: |m| m.settings.form.set_least(settings::Form::default().least) }),
            Part::Slider { range: LEAST, step: 10.0, get: |m| m.settings.form.least, set: |m, v| m.settings.form.set_least(v), text: number })),
        advanced(row(Group::Arrange, "Greatest width", "The same for every card. Longer text scrolls", "size wide maximum max big length",
            Some(Own { changed: |m| m.settings.form.width != settings::Form::default().width, reset: |m| m.settings.form.set_width(settings::Form::default().width) }),
            Part::Slider { range: WIDTH, step: 10.0, get: |m| m.settings.form.width, set: |m, v| m.settings.form.set_width(v), text: number })),
    ]
}

/// The three ready corners. They have no reset of their own, because every one of them is a click away.
fn corners(cover: bool, which: Which) -> Row {
    let tiles = Corners::ALL.into_iter().map(|c| Tile {
        one: One { name: format!("{c:?}"), on: Box::new(move |m| m.settings.has_corners(c, cover)), set: Box::new(move |m| m.settings.set_corners(c, cover)) },
        which,
    });
    row(Group::Corners, "Corners", "", "soft round square shape", None, Part::Tiles(tiles.collect()))
}

fn music(monitors: &[Monitor]) -> Vec<Row> {
    use Group::{Content, Look};
    let (screens, covered, unplugged) = place!(music, monitors);
    let mut all = vec![
        row(Group::Arrange, "Design", "", "layout position controls right below under line place arrange design", own!(settings.music.arrange), Part::Tiles(vec![
            Tile { one: one!("Right", settings.music.arrange = Arrange::Beside), which: Which::Music },
            Tile { one: one!("Below", settings.music.arrange = Arrange::Below), which: Which::Music },
        ])),
        corners(true, Which::Music),
    ];
    all.extend(form());
    all.extend([
        row(Look, "Background", "", "colour color cover blur transparent image", own!(settings.music.background),
            Part::Choice(vec![
                one!("Blurred cover", settings.music.background = Background::Cover), one!("Colour of the cover", settings.music.background = Background::CoverColor),
                one!("Own colour", settings.music.background = Background::Own), one!("None", settings.music.background = Background::None),
            ])),
        row(Look, "Own colour", "", "color background paint hex rgb pick", own!(settings.music.color),
            Part::Colors(Colors { some: &BACKS, get: |m| m.settings.music.color, set: |m, c| { m.settings.music.color = c; m.settings.music.background = Background::Own; }, used: |m| m.settings.music.background == Background::Own })),
        advanced(row(Group::Corners, "Corners of the cover", "", "album art round square edge radius picture", own!(settings.music.album),
            Part::Choice(vec![one!("Like the card", settings.music.album = Album::Card), one!("Custom", settings.music.album = Album::Own)]))),
        Row { when: Some(|m| m.settings.music.album == Album::Own), ..advanced(row(Group::Corners, "Cover roundness", "", "album art round square edge radius picture", own!(settings.music.cover),
            Part::Slider { range: COVER, step: 1.0, get: |m| m.settings.music.cover, set: |m, v| m.settings.music.cover = v, text: |v| format!("{v:.0}") })) },
        row(Content, "Long titles", "", "scroll scrolling text marquee move ticker", own!(settings.music.scroll),
            Part::Choice(vec![one!("Keep scrolling", settings.music.scroll = Scroll::Always), one!("Scroll once", settings.music.scroll = Scroll::Once)])),
        screens,
        row(Look, "Artist", "", "band singer second line name", own!(settings.music.artist),
            Part::Switch(|m| m.settings.music.artist, |m, on| m.settings.music.artist = on)),
        advanced(row(Group::Arrange, "Button size", "", "icons controls small big large skip pause media", own!(settings.music.buttons),
            Part::Choice(vec![one!("Small", settings.music.buttons = Buttons::Small), one!("Medium", settings.music.buttons = Buttons::Medium), one!("Large", settings.music.buttons = Buttons::Large)]))),
        advanced(row(Content, "Scrolling speed", "", "fast slow text tempo", own!(settings.music.pace),
            Part::Slider { range: PACE, step: 4.0, get: |m| m.settings.music.pace, set: |m, v| m.settings.music.pace = v, text: |v| format!("{v:.0}") })),
        advanced(row(Content, "Rest between two rounds", "", "pause wait delay scroll text", own!(settings.music.rest),
            Part::Slider { range: REST, step: 0.5, get: |m| m.settings.music.rest, set: |m, v| m.settings.music.rest = v, text: |v| format!("{v:.1} s") })),
        row(Content, "When music is paused", "How long the card stays", "stop hide disappear minutes away", own!(settings.music.paused),
            Part::Choice(PAUSED.iter().map(|&n| one!(if n == 0 { "Always".to_string() } else { format!("{n} min") }, settings.music.paused = n)).collect())),
        covered, unplugged,
    ]);
    sorted(all)
}

const CONNECT: &str = "Shows what Claude is doing, and lets you answer on the card. This adds a few lines to Claude Code's own settings. Switching it off takes them out again";
const MISSING: &str = "Claude Code was not found on this PC";

fn claude(monitors: &[Monitor]) -> Vec<Row> {
    use Group::{Content, First, Look, States};
    let (screens, covered, unplugged) = place!(claude, monitors);
    let mut all = vec![
        row(First, "Connect with Claude Code", if claude::connect::installed() { CONNECT } else { MISSING }, "link account hook session setup install", None,
            Part::Switch(|m| m.connected, |m, on| m.connect(on))),
        row(Group::Arrange, "Design", "", "meter ring rings bar bars layout", own!(settings.claude.meter), Part::Tiles(vec![
            Tile { one: one!("Bars", settings.claude.meter = Meter::Bars), which: Which::Claude },
            Tile { one: one!("Rings", settings.claude.meter = Meter::Rings), which: Which::Claude },
        ])),
        corners(false, Which::Claude),
    ];
    all.extend(form());
    all.extend([
        row(Content, "Plan usage", "", "limit percent quota session week five hours weekly", own!(settings.claude.limit),
            Part::Choice(vec![one!("Session and week", settings.claude.limit = Limit::Both), one!("Session", settings.claude.limit = Limit::Session), one!("Week", settings.claude.limit = Limit::Week)])),
        row(Content, "While Claude works", "", "working task activity detail tool doing status", own!(settings.claude.doing),
            Part::Choice(vec![one!("The task", settings.claude.doing = true), one!("Only \"Working\"", settings.claude.doing = false)])),
        row(Look, "Background", "", "colour color transparent plate", own!(settings.claude.ground),
            Part::Choice(vec![one!("Grey", settings.claude.ground = Ground::Grey), one!("Own colour", settings.claude.ground = Ground::Own), one!("None", settings.claude.ground = Ground::None)])),
        row(Look, "Own colour", "", "color background paint hex rgb pick", own!(settings.claude.back),
            Part::Colors(Colors { some: &BACKS, get: |m| m.settings.claude.back, set: |m, c| { m.settings.claude.back = c; m.settings.claude.ground = Ground::Own; }, used: |m| m.settings.claude.ground == Ground::Own })),
        screens,
    ]);
    macro_rules! when {
        ($title:expr, $also:expr, $field:ident, $state:expr) => {
            Row { advanced: true, when: None, state: Some($state), edge: Some(Edge {
                colors: Colors { some: &EDGES, get: |m| m.settings.claude.edge.$field, set: |m, c| m.settings.claude.edge.$field = c, used: |_| true },
                seen: |m| m.settings.claude.when.$field = Show::Edge,
            }), ..row(States, $title, "", $also, Some(Own {
                changed: |m| { let (c, d) = (&m.settings.claude, settings::Claude::default()); (c.when.$field, c.edge.$field) != (d.when.$field, d.edge.$field) },
                reset: |m| { let (c, d) = (&mut m.settings.claude, settings::Claude::default()); (c.when.$field, c.edge.$field) = (d.when.$field, d.edge.$field); },
            }), Part::Choice(vec![
                one!("To the front", settings.claude.when.$field = Show::Front), one!("Coloured edge", settings.claude.when.$field = Show::Edge), one!("Nothing", settings.claude.when.$field = Show::Behind),
            ])) }
        };
    }
    all.extend([
        when!("Wants to run or change something", "command permission allow deny request approve", command, "asks-plain"),
        when!("Asks a question", "needs input waiting answer", question, "question"),
        when!("Sign-in or payment problem", "signed out login account", account, "signed-out"),
        when!("Finished", "done complete ready notification", finished, "finished"),
        when!("Stopped with an error", "failed crash problem server", failed, "error"),
        when!("Almost at the limit", "usage warning tight", tight, "plan-tight"),
        when!("Limit reached", "usage blocked out", reached, "limit"),
        when!("Limit starts over", "reset renew usage", reset, "plan-reset"),
        when!("Working", "busy running thinking", working, "working"),
        when!("Nothing going on", "idle ready quiet", idle, "idle"),
    ]);
    all.extend([
        advanced(row(Look, "Colour of the plan usage", "While there is enough left", "color meter ring bar hex rgb blue limit", own!(settings.claude.bars),
            Part::Colors(Colors { some: &METERS, get: |m| m.settings.claude.bars, set: |m, c| m.settings.claude.bars = c, used: |_| true }))),
        advanced(row(Look, "Colour when it gets tight", "", "color yellow warning limit usage hex rgb", own!(settings.claude.warn),
            Part::Colors(Colors { some: &WARNS, get: |m| m.settings.claude.warn, set: |m, c| m.settings.claude.warn = c, used: |_| true }))),
        advanced(row(Look, "Colour when almost full", "", "color red critical limit usage hex rgb", own!(settings.claude.critical),
            Part::Colors(Colors { some: &WARNS, get: |m| m.settings.claude.critical, set: |m, c| m.settings.claude.critical = c, used: |_| true }))),
        advanced(row(Look, "Tight from", "The last colour follows half way from there to 100%", "tight percent warning colour color threshold red", own!(settings.claude.tight),
            Part::Choice(TIGHT.iter().map(|&n| one!(if n == 0 { "Never".to_string() } else { format!("{n}%") }, settings.claude.tight = n)).collect()))),
        row(Look, "Colour of the logo", "", "color icon hex rgb accent", own!(settings.claude.color),
            Part::Colors(Colors { some: &METERS, get: |m| m.settings.claude.color, set: |m, c| m.settings.claude.color = c, used: |_| true })),
        advanced(row(Content, "Percent", "", "number count used left remaining", own!(settings.claude.count),
            Part::Choice(vec![one!("Used", settings.claude.count = Count::Used), one!("Left", settings.claude.count = Count::Left)]))),
        advanced(row(Content, "Reset time", "In the overview", "clock countdown remaining", own!(settings.claude.reset),
            Part::Choice(vec![one!("Time of day", settings.claude.reset = Reset::Clock), one!("Time left", settings.claude.reset = Reset::Span)]))),
        advanced(row(Content, "Live plan usage", "New numbers with every answer. Claude Code then shows an empty line below its input field. Otherwise they come every 15 minutes, and when you point at the card", "status line realtime update refresh", own!(settings.claude.live),
            Part::Switch(|m| m.settings.claude.live, |m, on| m.settings.claude.live = on))),
        row(Content, "Without a session", "The card stays when no session is open", "idle hide empty closed", own!(settings.claude.idle),
            Part::Switch(|m| m.settings.claude.idle, |m, on| m.settings.claude.idle = on)),
        advanced(row(Group::Other, "Commands we do not know", "To allow them. Dangerous ones always have to be held", "unknown safety hold click allow risk", own!(settings.claude.unknown),
            Part::Choice(vec![one!("Hold", settings.claude.unknown = Unknown::Hold), one!("One click", settings.claude.unknown = Unknown::Click)]))),
        covered, unplugged,
    ]);
    sorted(all)
}

fn general() -> Vec<Row> {
    let row = |title, hint, also, part| row(Group::Look, title, hint, also, None, part);
    vec![
        row("Start with Windows", "The cards are there as soon as you sign in", "autostart boot launch login automatically", Part::Switch(|m| m.autostart, |m, on| m.autostart = on)),
        row("Reset", "Every setting goes back to how it was at the beginning. Ctrl+Z takes that back", "default defaults restore original factory", Part::Buttons(vec![("Reset everything", Go::ResetAll)])),
        row("What it does on your PC", crate::welcome::DOES, "safe safety privacy private data internet cheat anticheat security trust", Part::Note),
        row("Licence", crate::welcome::LICENCE, "legal warranty gpl free open source about version", Part::Buttons(vec![("Read the licence", Go::Licence), ("Credits", Go::Credits)])),
    ]
}

/// The pages that can be found and that have a place in the list on the left.
pub const PAGES: [Page; 4] = [Page::Overview, Page::Music, Page::Claude, Page::General];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Found { pub page: Page, pub row: Option<usize> }

/// The best matches for a query, best first.
pub fn find(query: &str, monitors: &[Monitor]) -> Vec<(String, Found)> {
    let mut all = vec![];
    for page in PAGES {
        if let Some(s) = crate::search::score(query, title(page), also(page)) { all.push((s + 5, title(page).to_string(), Found { page, row: None })); }
        for (i, r) in rows(page, monitors).iter().enumerate() {
            // The shared form is on several pages, but one place to find it is enough.
            if page != Page::Music && shared(r.title) { continue }
            if let Some(s) = crate::search::score(query, r.title, r.also) { all.push((s, r.title.to_string(), Found { page, row: Some(i) })); }
        }
    }
    // Stable, so equally good matches keep the order of the pages.
    all.sort_by_key(|a| std::cmp::Reverse(a.0));
    all.truncate(8);
    all.into_iter().map(|(_, name, found)| (name, found)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn first(q: &str) -> String { find(q, &[]).first().map(|f| f.0.clone()).unwrap_or_default() }

    /// The words from the complaint reports and from the user's own messages.
    #[test]
    fn people_find_what_they_mean() {
        for (query, wanted) in [
            ("spotify", "Music"), ("song", "Music"), ("blur", "Background"), ("hex", "Own colour"), ("anthropic", "Claude"), ("permission", "Wants to run or change something"), ("weekly", "Plan usage"), ("album", "Corners of the cover"), ("minimum", "Smallest width"), ("display", "Monitors"), ("autostart", "Start with Windows"),
            ("fullscreen", "During full screen"), ("youtube", "During full screen"), ("maximum", "Greatest width"), ("speed", "Scrolling speed"),
            ("default", "Reset"), ("gpl", "Licence"), ("privacy", "What it does on your PC"), ("radius", "Round corners"), ("cheat", "What it does on your PC"),
            ("unplug", "When its monitor is unplugged"), ("backgruond", "Background"), ("style", "Style"), ("artist", "Artist"), ("button", "Button size"),
        ] { assert_eq!(first(query), wanted, "{query}"); }
    }

    /// Both are right, so both have to be near the top.
    #[test]
    fn some_words_mean_two_things() {
        for (query, both) in [("screen", ["Monitors", "During full screen"]), ("scroll", ["Long titles", "Scrolling speed"])] {
            let top: Vec<_> = find(query, &[]).into_iter().take(3).map(|f| f.0).collect();
            assert!(both.iter().all(|b| top.iter().any(|t| t == b)), "{query}: {top:?}");
        }
    }

    #[test]
    fn nonsense_finds_nothing() { assert!(find("qwertz", &[]).is_empty()); }

    /// The page can only make room for them there.
    #[test]
    fn rows_that_come_and_go_are_last_under_advanced() {
        for page in PAGES {
            for w in rows(page, &[]).windows(2).filter(|w| w[0].when.is_some()) { assert!(w[0].group != w[1].group || w[1].when.is_some(), "{}", w[0].title); }
            assert!(rows(page, &[]).iter().all(|r| r.when.is_none() || r.advanced), "{page:?}");
        }
    }

    /// The first view stays small, so that the few settings that matter are found at once.
    #[test]
    fn every_group_stays_small() {
        for page in PAGES { for g in [Group::First, Group::Arrange, Group::Corners] { assert!(rows(page, &[]).iter().filter(|r| r.group == g && !r.advanced).count() <= 6, "{page:?} {g:?}"); } }
    }

    #[test]
    fn rows_come_in_the_order_of_their_groups() {
        for page in PAGES { assert!(rows(page, &[]).windows(2).all(|w| (w[0].group as u8, w[0].advanced) <= (w[1].group as u8, w[1].advanced)), "{page:?}"); }
    }

    /// Whoever knows one card knows all of them.
    #[test]
    fn shared_settings_are_the_same_on_every_card() {
        let names = |p| rows(p, &[]).iter().map(|r| r.title).filter(|t| shared(t)).collect::<Vec<_>>();
        assert_eq!(names(Page::Music), names(Page::Claude));
    }

    #[test]
    fn every_state_can_be_shown() {
        let all: Vec<_> = kit::words::samples(&settings::Claude::default(), 1_800_000_000_000).iter().map(|s| s.0).collect();
        for r in rows(Page::Claude, &[]) { if let Some(s) = r.state { assert!(all.contains(&s), "{s}"); } }
    }

    #[test]
    fn resetting_every_row_gives_the_defaults() {
        use settings::{Claude, Each, Form, Id, Music, Place, When};
        let place = Place { monitors: vec![settings::Monitor { id: Id(1), name: String::new() }], covered: Covered::Hide, unplugged: Unplugged::Main };
        let mut m = Model::default();
        m.settings.form = Form { kind: Kind::Windows, roundness: 1.0, least: 300.0, width: 400.0 };
        m.settings.music = Music { on: true, arrange: Arrange::Below, background: Background::None, color: Rgb([1; 3]), artist: false, album: Album::Own, cover: 3.0, buttons: Buttons::Large, scroll: Scroll::Once, pace: 17.0, rest: 1.0, paused: 1, place: place.clone() };
        let (b, c) = (Show::Behind, Rgb([1; 3]));
        m.settings.claude = Claude {
            on: false, meter: Meter::Rings, color: Rgb([1; 3]), bars: Rgb([1; 3]), warn: Rgb([1; 3]), critical: Rgb([1; 3]), ground: Ground::None, back: Rgb([1; 3]), limit: Limit::Week, count: Count::Left, reset: Reset::Span, tight: 0, doing: false, idle: false, live: true, unknown: Unknown::Click, place,
            when: When { command: b, question: b, account: b, finished: b, failed: b, tight: b, reached: b, reset: b, working: Show::Edge, idle: Show::Edge },
            edge: Each { command: c, question: c, account: c, finished: c, failed: c, tight: c, reached: c, reset: c, working: c, idle: c },
        };
        for page in [Page::Music, Page::Claude] {
            for r in rows(page, &[]).into_iter().filter(|r| r.group != Group::First && (page == Page::Music || !shared(r.title))) {
                let Some(own) = r.own else { assert_eq!(r.title, "Corners"); continue };
                assert!((own.changed)(&m), "{}", r.title);
                (own.reset)(&mut m);
                assert!(!(own.changed)(&m), "{}", r.title);
            }
        }
        assert_eq!(m, Model::default(), "a setting has no row");
    }

    #[test]
    fn exactly_one_option_is_chosen_by_default() {
        for page in PAGES {
            for r in rows(page, &[]) {
                let all: Vec<&One> = match &r.part { Part::Choice(all) => all.iter().collect(), Part::Tiles(all) => all.iter().map(|t| &t.one).collect(), _ => continue };
                assert_eq!(all.iter().filter(|o| (o.on)(&Model::default())).count(), 1, "{}", r.title);
            }
        }
    }
}
