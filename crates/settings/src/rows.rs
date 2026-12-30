//! All settings with their names, as data. The pages, the search and the reset buttons are made from this list.
use crate::model::Model;
use crate::release::Release;
use crate::spot::{Go, Page};
use kit::screens::Monitor;
use kit::stack::Which;
use kit::settings::{self, Album, Arrange, Background, Badge, Buttons, Click, Corners, COVER, Count, Covered, Dial, Ground, Kind, LEAST, Limit, Meter, PACE, PAUSED, Parcel, REST, ROUNDNESS, Ready, Reset, Rgb, Ring, STAY, Scroll, Show, Side, Sign, TIGHT, Unknown, Unplugged, WIDTH};
use kit::shortcut::Shortcut;
use std::borrow::Cow;

/// What the rows depend on besides the settings.
#[derive(Default)]
pub struct Here { pub monitors: Vec<Monitor>, pub release: Release,
    /// The problem log is in the clipboard.
    pub copied: bool }

pub struct Row {
    /// Only there while this is so. None: always. Such rows are the last ones under an "Advanced".
    pub when: Option<fn(&Model) -> bool>,
    pub title: Cow<'static, str>,
    pub hint: Cow<'static, str>,
    /// Other words people may search for.
    pub also: &'static str,
    pub group: Group,
    /// Rarely needed, so it lies under the "Advanced" of its section.
    pub advanced: bool,
    /// Compares with the defaults, and brings them back. None: the way back is one of the options.
    pub own: Option<Own>,
    pub part: Part,
    /// The state of Claude this is about, or "download". The preview shows it while the mouse is here.
    pub state: Option<&'static str>,
    pub edge: Option<Edge>,
}

/// The colour the sign for news has for one state, and how to make sure that the preview shows it.
#[derive(Clone, Copy)]
pub struct Edge { pub colors: Colors, pub seen: fn(&mut Model) }

/// The sections of a page, from top to bottom. Each has its everyday settings and, below them, its own "Advanced".
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Group {
    /// The connection to Claude Code. Always on top, because without it the rest does little.
    First,
    /// How the card is built, shown as pictures. For all cards together: their corners, the sign for news and the style.
    Arrange,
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
    // The page "General", after what stands on top of it.
    Updates,
    /// When something is wrong.
    Help,
    About,
}

impl Group {
    pub fn heading(self, page: Page) -> Option<(&'static str, &'static str)> {
        match (self, page) {
            (Self::Arrange, Page::Cards) => Some(("Design", "The same for every card")),
            (Self::Arrange, _) => Some(("Design", "")),
            (Self::Look, Page::Claude | Page::Timer | Page::Downloads | Page::Phone) => Some(("Colours", "")),
            (Self::Look, Page::Music) => Some(("Look", "")),
            (Self::Content, Page::Claude | Page::Downloads | Page::Phone) => Some(("What it shows", "")),
            (Self::Content, Page::Music) => Some(("Text and pausing", "")),
            (Self::Content, Page::Timer) => Some(("Starting and ringing", "")),
            (Self::Screens, Page::Cards) => Some(("On the taskbar", "")),
            (Self::Screens, _) => Some(("Where it shows", "")),
            (Self::States, _) => Some(("While another card is in front", "Point at an option to see it above")),
            (Self::Other, _) => Some(("Other", "")),
            (Self::Updates, _) => Some(("Updates", "")),
            (Self::Help, _) => Some(("Help", "")),
            (Self::About, _) => Some(("About", "")),
            _ => None,
        }
    }
}

#[derive(Clone, Copy)]
pub struct Own { pub changed: fn(&Model) -> bool, pub reset: fn(&mut Model) }

pub struct One { pub name: String, pub on: Box<dyn Fn(&Model) -> bool>, pub set: Box<dyn Fn(&mut Model)> }

/// One option of a choice that is shown as the real card in small.
/// `news`: another card has news, so the sign for it can be seen as well.
pub struct Tile { pub one: One, pub which: Which, pub news: bool }

pub enum Part {
    Tiles(Vec<Tile>),
    Switch(fn(&Model) -> bool, fn(&mut Model, bool)),
    Choice(Vec<One>),
    Slider { range: (f32, f32), step: f32, get: fn(&Model) -> f32, set: fn(&mut Model, f32), text: fn(f32) -> String },
    Colors(Colors),
    Monitors(fn(&mut Model) -> &mut Vec<settings::Monitor>),
    /// A field of this width to type in. What it does not understand changes nothing.
    Typed(f32, fn(&Model) -> String, fn(&mut Model, &str) -> bool),
    /// A keyboard shortcut.
    Keys(fn(&Model) -> Option<Shortcut>, fn(&mut Model, Option<Shortcut>)),
    /// The folder that is watched. A click opens Windows' own dialog.
    Folder(fn(&Model) -> String),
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

/// Colours for the sign for news.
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

fn row(group: Group, title: &'static str, hint: &'static str, also: &'static str, own: Option<Own>, part: Part) -> Row { Row { title: title.into(), hint: hint.into(), also, group, advanced: false, own, part, state: None, edge: None, when: None } }

fn tile(one: One, which: Which) -> Tile { Tile { one, which, news: false } }

fn advanced(r: Row) -> Row { Row { advanced: true, ..r } }

/// Section by section in the order of `Group`, in each the everyday settings first. Otherwise the order stays as written.
fn sorted(mut all: Vec<Row>) -> Vec<Row> {
    all.sort_by_key(|r| (r.group as u8, r.advanced));
    all
}

pub fn title(p: Page) -> &'static str {
    match p { Page::Welcome => "Welcome", Page::Overview => "Overview", Page::Cards => "Cards", Page::Music => "Music", Page::Claude => "Claude", Page::Timer => "Timer", Page::Downloads => "Downloads", Page::Phone => "Phone", Page::General => "General" }
}

/// What a page is about, for the search.
pub fn also(p: Page) -> &'static str {
    match p {
        Page::Welcome => "",
        Page::Overview => "home start features",
        Page::Cards => "all every widget widgets common shared design stack taskbar",
        Page::Music => "song player media card taskbar track sound",
        Page::Claude => "code ai anthropic session usage limit card taskbar terminal",
        Page::Timer => "countdown stopwatch alarm clock minutes egg kitchen pomodoro card taskbar",
        Page::Downloads => "file files browser saved card taskbar",
        Page::Phone => "file files android iphone ios samsung mobile handy send receive transfer share airdrop drag drop card taskbar",
        Page::General => "app about program",
    }
}

pub fn monitor_name(m: &Monitor) -> String { format!("Monitor {}", m.number) }

pub fn rows(page: Page, here: &Here) -> Vec<Row> {
    let monitors = &here.monitors;
    match page { Page::Cards => cards(monitors), Page::Music => music(monitors), Page::Claude => claude(monitors), Page::Timer => timer(monitors), Page::Downloads => downloads(monitors), Page::Phone => phone(monitors), Page::General => general(here.release, here.copied), Page::Welcome | Page::Overview => vec![] }
}

/// Where on the taskbar the cards sit, for all monitors and for single ones.
fn sides(monitors: &[Monitor]) -> Vec<Row> {
    const ALSO: &str = "position left middle center centre right side align move where sit";
    const ALL: [(&str, Side); 4] = [("Automatic", Side::Auto), ("Left", Side::Left), ("Middle", Side::Middle), ("Right", Side::Right)];
    let own = Own { changed: |m| m.settings.form.side != Side::Auto || !m.settings.form.apart.is_empty(), reset: |m| (m.settings.form.side, m.settings.form.apart) = (Side::Auto, vec![]) };
    let all = ALL.map(|(name, side)| one!(name, settings.form.side = side)).into();
    let mut rows = vec![row(Group::Screens, "Place on the taskbar", "Automatic: on the left, or in the middle if your icons are on the left", ALSO, Some(own), Part::Choice(all))];
    if monitors.len() < 2 { return rows }
    let mut sorted: Vec<_> = monitors.iter().collect();
    sorted.sort_by_key(|m| m.number);
    for m in sorted {
        let id = m.id;
        let all = [("Same as above", None)].into_iter().chain(ALL.map(|(name, side)| (name, Some(side))))
            .map(|(name, side)| One { name: name.into(), on: Box::new(move |m| m.settings.form.apart(id) == side), set: Box::new(move |m| m.settings.form.set_apart(id, side)) });
        rows.push(Row { title: format!("Place on monitor {}", m.number).into(), ..advanced(row(Group::Screens, "", "", ALSO, None, Part::Choice(all.collect()))) });
    }
    rows
}

/// What all cards share.
fn cards(monitors: &[Monitor]) -> Vec<Row> {
    let number = |v: f32| format!("{v:.0}");
    // They have no reset of their own, because every one of them is a click away.
    let corners = Corners::ALL.into_iter().map(|c| tile(One { name: format!("{c:?}"), on: Box::new(move |m| m.settings.has_corners(c)), set: Box::new(move |m| m.settings.set_corners(c)) }, Which::Music));
    let mut all = vec![
        row(Group::Arrange, "Corners", "", "soft round square shape", None, Part::Tiles(corners.collect())),
        row(Group::Arrange, "Sign for news", "When another card has something to say. Without room beside the card it is a line below it", "notification indicator badge ring drop line dot edge behind finished progress", own!(settings.form.sign), Part::Tiles(vec![
            Tile { news: true, ..tile(one!("Beside the card", settings.form.sign = Sign::Beside), Which::Music) },
            Tile { news: true, ..tile(one!("Behind the card", settings.form.sign = Sign::Behind), Which::Music) },
        ])),
        row(Group::Arrange, "Style", "", "look design theme native appearance", own!(settings.form.kind),
            Part::Choice(vec![one!("Our own", settings.form.kind = Kind::Own), one!("Windows", settings.form.kind = Kind::Windows)])),
        row(Group::Arrange, "Settings of a single card", "What only this one has", "", None, Part::Buttons([Page::Music, Page::Claude, Page::Timer, Page::Downloads, Page::Phone].map(|p| (title(p), Go::To(p))).into())),
        advanced(row(Group::Arrange, "Round corners", "", "roundness radius edge shape", own!(settings.form.roundness),
            Part::Slider { range: ROUNDNESS, step: 1.0, get: |m| m.settings.form.roundness, set: |m, v| m.settings.form.roundness = v, text: number })),
        advanced(row(Group::Arrange, "Smallest width", "", "size wide narrow minimum min small length",
            Some(Own { changed: |m| m.settings.form.least != settings::Form::default().least, reset: |m| m.settings.form.set_least(settings::Form::default().least) }),
            Part::Slider { range: LEAST, step: 10.0, get: |m| m.settings.form.least, set: |m, v| m.settings.form.set_least(v), text: number })),
        advanced(row(Group::Arrange, "Greatest width", "Longer text scrolls", "size wide maximum max big length",
            Some(Own { changed: |m| m.settings.form.width != settings::Form::default().width, reset: |m| m.settings.form.set_width(settings::Form::default().width) }),
            Part::Slider { range: WIDTH, step: 10.0, get: |m| m.settings.form.width, set: |m, v| m.settings.form.set_width(v), text: number })),
        row(Group::Screens, "My choice stays", "Also when music starts. On every monitor but the main one it always does. Claude still comes up when it needs you", "front keep lock always pin priority order switch music", own!(settings.form.stays),
            Part::Switch(|m| m.settings.form.stays, |m, on| m.settings.form.stays = on)),
    ];
    all.extend(sides(monitors));
    sorted(all)
}

/// Leads from a card to what it shares with the others.
fn shared() -> Row { row(Group::Arrange, "Corners, style, width and place", "The same for every card", "", None, Part::Buttons(vec![("All cards", Go::To(Page::Cards))])) }

fn music(monitors: &[Monitor]) -> Vec<Row> {
    use Group::{Content, Look};
    let (screens, covered, unplugged) = place!(music, monitors);
    let mut all = vec![
        row(Group::Arrange, "Layout", "", "position controls right below under line place arrange design", own!(settings.music.arrange), Part::Tiles(vec![
            tile(one!("Right", settings.music.arrange = Arrange::Beside), Which::Music),
            tile(one!("Below", settings.music.arrange = Arrange::Below), Which::Music),
        ])),
        shared(),
    ];
    all.extend([
        row(Look, "Background", "", "colour color cover blur transparent image", own!(settings.music.background),
            Part::Choice(vec![
                one!("Blurred cover", settings.music.background = Background::Cover), one!("Colour of the cover", settings.music.background = Background::CoverColor),
                one!("Own colour", settings.music.background = Background::Own), one!("None", settings.music.background = Background::None),
            ])),
        row(Look, "Own colour", "", "color background paint hex rgb pick", own!(settings.music.color),
            Part::Colors(Colors { some: &BACKS, get: |m| m.settings.music.color, set: |m, c| { m.settings.music.color = c; m.settings.music.background = Background::Own; }, used: |m| m.settings.music.background == Background::Own })),
        advanced(row(Group::Arrange, "Button size", "", "icons controls small big large skip pause media", own!(settings.music.buttons),
            Part::Choice(vec![one!("Small", settings.music.buttons = Buttons::Small), one!("Medium", settings.music.buttons = Buttons::Medium), one!("Large", settings.music.buttons = Buttons::Large)]))),
        advanced(row(Group::Arrange, "Corners of the cover", "", "album art round square edge radius picture", own!(settings.music.album),
            Part::Choice(vec![one!("Like the card", settings.music.album = Album::Card), one!("Custom", settings.music.album = Album::Own)]))),
        Row { when: Some(|m| m.settings.music.album == Album::Own), ..advanced(row(Group::Arrange, "Cover roundness", "", "album art round square edge radius picture", own!(settings.music.cover),
            Part::Slider { range: COVER, step: 1.0, get: |m| m.settings.music.cover, set: |m, v| m.settings.music.cover = v, text: |v| format!("{v:.0}") })) },
        row(Content, "When you click the card", "The small player has every button your music app offers", "open small mini big player app source click shuffle repeat seek", own!(settings.music.click),
            Part::Choice(vec![one!("Small player", settings.music.click = Click::Player), one!("Music app", settings.music.click = Click::App)])),
        row(Content, "Long titles", "", "scroll scrolling text marquee move ticker", own!(settings.music.scroll),
            Part::Choice(vec![one!("Keep scrolling", settings.music.scroll = Scroll::Always), one!("Scroll once", settings.music.scroll = Scroll::Once)])),
        screens,
        row(Look, "Artist", "", "band singer second line name", own!(settings.music.artist),
            Part::Switch(|m| m.settings.music.artist, |m, on| m.settings.music.artist = on)),
        row(Content, "App icon on the cover", "Shows which app the music comes from", "source player browser several switch logo always", own!(settings.music.badge),
            Part::Choice(vec![one!("Always", settings.music.badge = Badge::Always), one!("With several apps", settings.music.badge = Badge::Several), one!("Never", settings.music.badge = Badge::Never)])),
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
        row(Group::Arrange, "Layout", "", "meter ring rings bar bars arrange design", own!(settings.claude.meter), Part::Tiles(vec![
            tile(one!("Bars", settings.claude.meter = Meter::Bars), Which::Claude),
            tile(one!("Rings", settings.claude.meter = Meter::Rings), Which::Claude),
        ])),
        shared(),
    ];
    if !claude::connect::signed_in() {
        all.push(row(First, "No plan usage yet", "Only Claude Code knows it. Install it and sign in once", "limit percent quota session week install setup login", None, Part::Buttons(vec![("Get Claude Code", Go::Install)])));
    }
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
                one!("To the front", settings.claude.when.$field = Show::Front), one!("For 4 seconds", settings.claude.when.$field = Show::Brief), one!("Only the sign", settings.claude.when.$field = Show::Edge), one!("Nothing", settings.claude.when.$field = Show::Behind),
            ])) }
        };
    }
    all.extend([
        when!("Asks for permission", "command run change wants permission allow deny request approve", command, "asks-plain"),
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
        advanced(row(Content, "Live plan usage", "New numbers with every answer. Claude Code then shows them too, below its input field. Otherwise they come every 15 minutes, and when you point at the card", "status line realtime update refresh", own!(settings.claude.live),
            Part::Switch(|m| m.settings.claude.live, |m, on| m.settings.claude.live = on))),
        row(Content, "Without a session", "The card stays when no session is open", "idle hide empty closed", own!(settings.claude.idle),
            Part::Switch(|m| m.settings.claude.idle, |m, on| m.settings.claude.idle = on)),
        advanced(row(Group::Other, "Commands we do not know", "To allow them. Dangerous ones always have to be held", "unknown safety hold click allow risk", own!(settings.claude.unknown),
            Part::Choice(vec![one!("Hold", settings.claude.unknown = Unknown::Hold), one!("One click", settings.claude.unknown = Unknown::Click)]))),
        covered, unplugged,
    ]);
    sorted(all)
}

fn timer(monitors: &[Monitor]) -> Vec<Row> {
    use Group::{Content, Look};
    let (screens, covered, unplugged) = place!(timer, monitors);
    let mut all = vec![
        row(Group::Arrange, "Layout", "", "ring circle fill filling arrange design progress", own!(settings.timer.dial), Part::Tiles(vec![
            tile(one!("Large time", settings.timer.dial = Dial::Fill), Which::Timer),
            tile(one!("Ring", settings.timer.dial = Dial::Ring), Which::Timer),
        ])),
        shared(),
    ];
    all.extend([
        row(Look, "Colour of the time", "What is left, and the sign for news", "color ring progress hex rgb accent", own!(settings.timer.color),
            Part::Colors(Colors { some: &METERS, get: |m| m.settings.timer.color, set: |m, c| m.settings.timer.color = c, used: |_| true })),
        row(Look, "Background", "", "colour color transparent plate", own!(settings.timer.ground),
            Part::Choice(vec![one!("Grey", settings.timer.ground = Ground::Grey), one!("Own colour", settings.timer.ground = Ground::Own), one!("None", settings.timer.ground = Ground::None)])),
        row(Look, "Own colour", "", "color background paint hex rgb pick", own!(settings.timer.back),
            Part::Colors(Colors { some: &BACKS, get: |m| m.settings.timer.back, set: |m, c| { m.settings.timer.back = c; m.settings.timer.ground = Ground::Own; }, used: |m| m.settings.timer.ground == Ground::Own })),
        row(Content, "Ready times", "Three times in minutes, to start with one click", "buttons minutes presets quick start pomodoro", own!(settings.timer.ready),
            Part::Typed(120.0, |m| m.settings.timer.ready.into(), |m, t| Ready::try_from(t.to_string()).map(|r| m.settings.timer.ready = r).is_ok())),
        row(Content, "Keyboard shortcut", "Opens the timer from anywhere. Click the field and press the new keys, or Backspace for none", "hotkey keys combination open", own!(settings.timer.keys),
            Part::Keys(|m| m.settings.timer.keys, |m, k| m.settings.timer.keys = k)),
        row(Content, "Card without a timer", "If it is off, the card comes when you start one with the shortcut or from the icon beside the clock. Drag it to the left or right to put it away until the time is over", "always empty stack switch hide show idle swipe drag remove", own!(settings.timer.always),
            Part::Switch(|m| m.settings.timer.always, |m, on| m.settings.timer.always = on)),
        row(Content, "When it is over", "The card comes to the front in any case", "ring sound alarm bell noise silent mute repeat twice loud", own!(settings.timer.ring),
            Part::Choice(vec![one!("Ring twice", settings.timer.ring = Ring::Twice), one!("Ring until I click", settings.timer.ring = Ring::Repeat), one!("No sound", settings.timer.ring = Ring::Silent)])),
        screens, covered, unplugged,
    ]);
    sorted(all)
}

fn phone(monitors: &[Monitor]) -> Vec<Row> {
    use Group::{Content, First, Look};
    let (screens, covered, unplugged) = place!(phone, monitors);
    let mut all = vec![
        row(First, "Connect a phone", "Scan the code with its camera. Both have to be in the same network", "qr scan pair link iphone android samsung add new remove forget", None, Part::Buttons(vec![("QR code", Go::Code), ("Forget all phones", Go::Forget)])),
        shared(),
    ];
    all.extend([
        row(Look, "While files are on their way", "And while you hold some over the card", "color drag drop hex rgb accent progress", own!(settings.phone.color),
            Part::Colors(Colors { some: &EDGES, get: |m| m.settings.phone.color, set: |m, c| m.settings.phone.color = c, used: |_| true })),
        row(Look, "Background", "", "colour color transparent plate", own!(settings.phone.ground),
            Part::Choice(vec![one!("Grey", settings.phone.ground = Ground::Grey), one!("Own colour", settings.phone.ground = Ground::Own), one!("None", settings.phone.ground = Ground::None)])),
        row(Look, "Own colour", "", "color background paint hex rgb pick", own!(settings.phone.back),
            Part::Colors(Colors { some: &BACKS, get: |m| m.settings.phone.back, set: |m, c| { m.settings.phone.back = c; m.settings.phone.ground = Ground::Own; }, used: |m| m.settings.phone.ground == Ground::Own })),
        row(Content, "To the phone", "Always through the page that the QR code opens. Drag files onto any card, they wait until the page is open", "drag drop add send hold copy give", None, Part::Note),
        row(Content, "From the phone", "Hold the card until it lifts, then drag everything on it anywhere. For a single file click the card and drag it out of the list", "drag drop hold move copy desktop folder pull out receive", None, Part::Note),
        row(Content, "Folder", "What phones send is saved here", "directory path location drive save where", own!(settings.phone.folder), Part::Folder(|m| folder(&m.settings.phone.folder))),
        row(Content, "Goes once you have seen it", "10 seconds after the mouse was on the card. The files stay in the list, a click on the card opens it", "hover point look automatic by itself disappear hide clear seconds", own!(settings.phone.seen),
            Part::Switch(|m| m.settings.phone.seen, |m, on| m.settings.phone.seen = on)),
        row(Content, "Show pictures", "The picture itself, and not only the icon for its kind", "photo image thumbnail preview icon", own!(settings.phone.photos),
            Part::Switch(|m| m.settings.phone.photos, |m, on| m.settings.phone.photos = on)),
        screens, covered, unplugged,
    ]);
    sorted(all)
}

/// How a folder is shown. None: Windows' own one for downloads.
fn folder(f: &Option<std::path::PathBuf>) -> String { f.as_ref().map_or("Downloads".into(), |f| f.file_name().unwrap_or(f.as_os_str()).to_string_lossy().into()) }

fn downloads(monitors: &[Monitor]) -> Vec<Row> {
    use Group::{Content, Look, States};
    let (screens, covered, unplugged) = place!(downloads, monitors);
    let minutes = |n: u32| match n { 0 => "Until I remove it".to_string(), 60 => "1 hour".into(), n => format!("{n} min") };
    let mut all = vec![
        row(Group::Arrange, "Layout", "", "buttons open folder arrange design", own!(settings.downloads.parcel), Part::Tiles(vec![
            tile(one!("With buttons", settings.downloads.parcel = Parcel::Buttons), Which::Downloads),
            tile(one!("Only the name", settings.downloads.parcel = Parcel::Name), Which::Downloads),
        ])),
        shared(),
    ];
    all.extend([
        row(Look, "Background", "", "colour color transparent plate", own!(settings.downloads.ground),
            Part::Choice(vec![one!("Grey", settings.downloads.ground = Ground::Grey), one!("Own colour", settings.downloads.ground = Ground::Own), one!("None", settings.downloads.ground = Ground::None)])),
        row(Look, "Own colour", "", "color background paint hex rgb pick", own!(settings.downloads.back),
            Part::Colors(Colors { some: &BACKS, get: |m| m.settings.downloads.back, set: |m, c| { m.settings.downloads.back = c; m.settings.downloads.ground = Ground::Own; }, used: |m| m.settings.downloads.ground == Ground::Own })),
        row(Content, "What is downloading right now", "From every program and in every folder, with its speed", "running progress speed network drive browser live", own!(settings.downloads.running),
            Part::Switch(|m| m.settings.downloads.running, |m, on| m.settings.downloads.running = on)),
        row(Content, "Screenshots", "Every new one that Windows saves in its folder for screenshots", "screenshot snipping snip print screen capture picture", own!(settings.downloads.screenshots),
            Part::Switch(|m| m.settings.downloads.screenshots, |m, on| m.settings.downloads.screenshots = on)),
        row(Content, "Show pictures", "The picture itself, and not only the icon for its kind", "photo image thumbnail preview icon", own!(settings.downloads.photos),
            Part::Switch(|m| m.settings.downloads.photos, |m, on| m.settings.downloads.photos = on)),
        row(Content, "Taking a file off the card", "Hold it until it lifts, then drag it anywhere. A folder gets the file itself, a chat only reads it", "drag drop hold move copy desktop folder pull out", None, Part::Note),
        row(Content, "Goes once you have seen it", "10 seconds after the mouse was on the card. The list stays in the menu of the icon beside the clock", "hover point look automatic by itself disappear hide clear seconds", own!(settings.downloads.seen),
            Part::Switch(|m| m.settings.downloads.seen, |m, on| m.settings.downloads.seen = on)),
        row(Content, "How long it stays behind the others", "If you do not look at it. Drag the card to the left or right to clear it sooner. The files are never touched", "time minutes hide disappear remove keep list swipe drag", own!(settings.downloads.stay),
            Part::Choice(STAY.iter().map(|&n| one!(minutes(n), settings.downloads.stay = n)).collect())),
        advanced(row(Content, "Folder", "Downloads are noticed in every folder of this PC. Only one on another computer has to be picked here", "directory path location drive save network nas", own!(settings.downloads.folder),
            Part::Folder(|m| folder(&m.settings.downloads.folder)))),
        Row { state: Some("download"), edge: Some(Edge {
            colors: Colors { some: &EDGES, get: |m| m.settings.downloads.color, set: |m, c| m.settings.downloads.color = c, used: |_| true },
            seen: |m| m.settings.downloads.when = Show::Edge,
        }), ..row(States, "When a download is finished", "Pointing at the card starts its time over, and starting music ends it", "complete done ready notification front edge", Some(Own {
            changed: |m| { let (n, d) = (&m.settings.downloads, settings::Downloads::default()); (n.when, n.color) != (d.when, d.color) },
            reset: |m| { let (n, d) = (&mut m.settings.downloads, settings::Downloads::default()); (n.when, n.color) = (d.when, d.color); },
        }), Part::Choice(vec![
            one!("For 10 seconds", settings.downloads.when = Show::Front), one!("For 4 seconds", settings.downloads.when = Show::Brief), one!("Only the sign", settings.downloads.when = Show::Edge), one!("Nothing", settings.downloads.when = Show::Behind),
        ])) },
        screens, covered, unplugged,
    ]);
    sorted(all)
}

fn general(release: Release, copied: bool) -> Vec<Row> {
    use Group::{About, First, Help, Updates};
    let row = |group, title, hint, also, part| row(group, title, hint, also, None, part);
    let mut all = vec![
        row(First, "Start with Windows", "The cards are there as soon as you sign in", "autostart boot launch login automatically task scheduler fast early", Part::Switch(|m| m.autostart, |m, on| m.autostart = on)),
        Row { title: format!("Version {}", update::own()).into(), hint: release.says().into(), ..row(Updates, "", "", "update upgrade new newer newest version release check search about", Part::Buttons(vec![("Search for updates", Go::Search)])) },
    ];
    if let Some((v, ours)) = release.newer() {
        let (title, hint, button) = if ours { ("Update to", "It is downloaded and checked. The cards are gone for about a second", ("Update now", Go::Update)) }
            else { ("Get", "This copy was not made by the setup, so it cannot replace itself", ("Open the download page", Go::Get)) };
        all.push(Row { title: format!("{title} {v}").into(), ..row(Updates, "", hint, "update upgrade install", Part::Buttons(vec![button])) });
    }
    all.extend([
        row(Updates, "Update by itself", "Once after every start, without asking", "automatic automatically updates upgrade github", Part::Switch(|m| m.settings.updates.by_itself, |m, on| m.settings.updates.by_itself = on)),
        row(Help, "Problem log", if copied { "Copied. You can paste it into your bug report now" } else { "What happened and what went wrong. It stays on this PC" }, "error errors crash bug report issue broken help support history diagnostics", Part::Buttons(vec![("Show", Go::ShowLog), ("Copy", Go::CopyLog)])),
        row(Help, "Reset", "Every setting goes back to the beginning. Ctrl+Z takes that back", "default defaults restore original factory", Part::Buttons(vec![("Reset everything", Go::ResetAll)])),
        row(About, "Licence", "Free software under the GPL, without any warranty", "legal warranty gpl free open source about version credits", Part::Buttons(vec![("Read the licence", Go::Licence), ("Credits", Go::Credits)])),
        advanced(row(About, "What it does on your PC", crate::welcome::DOES, "safe safety privacy private data internet cheat anticheat security trust ip address", Part::Note)),
    ]);
    all
}

/// The pages that can be found and that have a place in the list on the left.
pub const PAGES: [Page; 8] = [Page::Overview, Page::Cards, Page::Music, Page::Claude, Page::Timer, Page::Downloads, Page::Phone, Page::General];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Found { pub page: Page, pub row: Option<usize> }

/// The best matches for a query, best first.
pub fn find(query: &str, here: &Here) -> Vec<(String, Found)> {
    let mut all = vec![];
    for page in PAGES {
        if let Some(s) = crate::search::score(query, title(page), also(page)) { all.push((s + 5, title(page).to_string(), Found { page, row: None })); }
        for (i, r) in rows(page, here).iter().enumerate() {
            // It only leads to where the settings are.
            if matches!(r.part, Part::Buttons(ref b) if b.iter().all(|b| matches!(b.1, Go::To(_)))) { continue }
            if let Some(s) = crate::search::score(query, &r.title, r.also) { all.push((s, r.title.to_string(), Found { page, row: Some(i) })); }
        }
    }
    // Stable, so equally good matches keep the order of the pages.
    all.sort_by_key(|a| std::cmp::Reverse(a.0));
    // Every card has the same setting for some things. Those must not fill the list.
    let names: Vec<_> = all.iter().map(|a| a.1.clone()).collect();
    for (i, a) in all.iter_mut().enumerate() { a.0 = a.0.saturating_sub(30 * names[..i].iter().filter(|n| **n == a.1).count() as u32); }
    all.sort_by_key(|a| std::cmp::Reverse(a.0));
    all.truncate(8);
    all.into_iter().map(|(_, name, found)| (name, found)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn first(q: &str) -> String { find(q, &Here::default()).first().map(|f| f.0.clone()).unwrap_or_default() }

    /// The words from the complaint reports and from the user's own messages.
    #[test]
    fn people_find_what_they_mean() {
        for (query, wanted) in [
            ("song", "Music"), ("blur", "Background"), ("hex", "Own colour"), ("anthropic", "Claude"), ("permission", "Asks for permission"), ("weekly", "Plan usage"), ("album", "Corners of the cover"), ("minimum", "Smallest width"), ("display", "Monitors"), ("autostart", "Start with Windows"),
            ("fullscreen", "During full screen"), ("youtube", "During full screen"), ("maximum", "Greatest width"), ("speed", "Scrolling speed"),
            ("default", "Reset"), ("gpl", "Licence"), ("privacy", "What it does on your PC"), ("radius", "Round corners"), ("cheat", "What it does on your PC"),
            ("unplug", "When its monitor is unplugged"), ("backgruond", "Background"), ("style", "Style"), ("artist", "Artist"), ("button", "Button size"), ("stopwatch", "Timer"), ("alarm", "Timer"), ("hotkey", "Keyboard shortcut"), ("bell", "When it is over"), ("presets", "Ready times"), ("browser", "Downloads"), ("thumbnail", "Show pictures"), ("directory", "Folder"),
        ] { assert_eq!(first(query), wanted, "{query}"); }
    }

    /// All of them are right, so all of them have to be near the top.
    #[test]
    fn some_words_mean_several_things() {
        for (query, all) in [("screen", &["Screenshots", "During full screen", "Monitors"][..]), ("scroll", &["Long titles", "Scrolling speed"])] {
            let top: Vec<_> = find(query, &Here::default()).into_iter().take(4).map(|f| f.0).collect();
            assert!(all.iter().all(|b| top.iter().any(|t| t == b)), "{query}: {top:?}");
        }
    }

    #[test]
    fn nonsense_finds_nothing() { assert!(find("qwertz", &Here::default()).is_empty()); }

    /// The page can only make room for them there.
    #[test]
    fn rows_that_come_and_go_are_last_under_advanced() {
        for page in PAGES {
            for w in rows(page, &Here::default()).windows(2).filter(|w| w[0].when.is_some()) { assert!(w[0].group != w[1].group || w[1].when.is_some(), "{}", w[0].title); }
            assert!(rows(page, &Here::default()).iter().all(|r| r.when.is_none() || r.advanced), "{page:?}");
        }
    }

    /// The first view stays small, so that the few settings that matter are found at once.
    #[test]
    fn every_group_stays_small() {
        for page in PAGES { for g in [Group::First, Group::Arrange] { assert!(rows(page, &Here::default()).iter().filter(|r| r.group == g && !r.advanced).count() <= 6, "{page:?} {g:?}"); } }
    }

    #[test]
    fn rows_come_in_the_order_of_their_groups() {
        for page in PAGES { assert!(rows(page, &Here::default()).windows(2).all(|w| (w[0].group as u8, w[0].advanced) <= (w[1].group as u8, w[1].advanced)), "{page:?}"); }
    }

    /// What all cards share is in one place, and every card leads there.
    #[test]
    fn no_card_repeats_what_all_of_them_share() {
        let all: Vec<_> = rows(Page::Cards, &Here::default()).into_iter().map(|r| r.title).collect();
        for p in PAGES.into_iter().filter(|p| p.is_card()) {
            let own = rows(p, &Here::default());
            assert!(own.iter().all(|r| !all.contains(&r.title)), "{p:?}");
            assert!(own.iter().any(|r| r.title == shared().title), "{p:?}");
        }
    }

    #[test]
    fn every_state_can_be_shown() {
        let all: Vec<_> = kit::words::samples(&settings::Claude::default(), 1_800_000_000_000).iter().map(|s| s.0).collect();
        for r in rows(Page::Claude, &Here::default()) { if let Some(s) = r.state { assert!(all.contains(&s), "{s}"); } }
    }

    #[test]
    fn resetting_every_row_gives_the_defaults() {
        use settings::{Apart, Claude, Each, Form, Id, Music, Place, When};
        let place = Place { monitors: vec![settings::Monitor { id: Id(1), name: String::new() }], covered: Covered::Hide, unplugged: Unplugged::Main };
        let mut m = Model::default();
        m.settings.form = Form { kind: Kind::Windows, roundness: 1.0, least: 300.0, width: 400.0, stays: true, sign: Sign::Behind, side: Side::Right, apart: vec![Apart { monitor: Id(1), side: Side::Left }] };
        m.settings.music = Music { on: false, arrange: Arrange::Below, background: Background::None, color: Rgb([1; 3]), artist: false, badge: Badge::Never, album: Album::Own, cover: 3.0, buttons: Buttons::Large, scroll: Scroll::Once, pace: 17.0, rest: 1.0, paused: 1, click: Click::App, place: place.clone() };
        m.settings.timer = settings::Timer { on: false, dial: Dial::Ring, color: Rgb([1; 3]), ground: Ground::None, back: Rgb([1; 3]), ready: Ready([1, 2, 3]), ring: Ring::Silent, keys: None, always: true, place: place.clone() };
        m.settings.downloads = settings::Downloads { on: false, parcel: Parcel::Name, color: Rgb([1; 3]), ground: Ground::None, back: Rgb([1; 3]), photos: false, when: Show::Edge, running: false, screenshots: true, seen: false, stay: 0, folder: Some("D:\\Files".into()), place: place.clone() };
        m.settings.phone = settings::Phone { on: false, color: Rgb([1; 3]), ground: Ground::None, back: Rgb([1; 3]), photos: false, seen: false, folder: Some("D:\\Files".into()), place: place.clone() };
        let (b, c) = (Show::Behind, Rgb([1; 3]));
        m.settings.claude = Claude {
            on: false, meter: Meter::Rings, color: Rgb([1; 3]), bars: Rgb([1; 3]), warn: Rgb([1; 3]), critical: Rgb([1; 3]), ground: Ground::None, back: Rgb([1; 3]), limit: Limit::Week, count: Count::Left, reset: Reset::Span, tight: 0, doing: false, idle: false, live: false, unknown: Unknown::Click, place,
            when: When { command: b, question: b, account: b, finished: b, failed: b, tight: b, reached: b, reset: b, working: Show::Edge, idle: Show::Edge },
            edge: Each { command: c, question: c, account: c, finished: c, failed: c, tight: c, reached: c, reset: c, working: c, idle: c },
        };
        for page in PAGES.into_iter().filter(|p| p.is_card() || *p == Page::Cards) {
            for r in rows(page, &Here::default()).into_iter().filter(|r| r.group != Group::First) {
                let Some(own) = r.own else { assert!(r.title == "Corners" || matches!(r.part, Part::Note | Part::Buttons(_)), "{}", r.title); continue };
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
            for r in rows(page, &Here::default()) {
                let all: Vec<&One> = match &r.part { Part::Choice(all) => all.iter().collect(), Part::Tiles(all) => all.iter().map(|t| &t.one).collect(), _ => continue };
                assert_eq!(all.iter().filter(|o| (o.on)(&Model::default())).count(), 1, "{}", r.title);
            }
        }
    }
}
