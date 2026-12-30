//! Reads what is playing from Windows' media sessions, on its own thread, so that a slow
//! player can never hold up the interface. Events only mean "read again".
use journal::{Error, Noted, Result};
use crate::clock;
use crate::icon;
use crate::picture::{self, COVER};
use crate::song::*;
use crate::sources::{self, Choice, Id, Scene, Source};
use std::sync::mpsc::*;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Foundation::{AsyncOperationCompletedHandler, IAsyncOperation, TypedEventHandler};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session, GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionMediaProperties as Properties,
    GlobalSystemMediaTransportControlsSessionPlaybackInfo as Info, GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Media::MediaPlaybackAutoRepeatMode as Mode;
use windows::Win32::Foundation::{E_FAIL, HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::*;
use windows::Win32::System::WinRT::{CreateStreamOverRandomAccessStream, RO_INIT_MULTITHREADED, RoInitialize};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;
use windows::core::*;

/// Milliseconds between 1601, where Windows begins to count, and 1970.
const EPOCH: i64 = 11_644_473_600_000;
/// Bundle bursts of events.
const SPACING: Duration = Duration::from_millis(100);
/// How long an app may take to answer, and one that is not on the card.
const PATIENCE: Duration = Duration::from_secs(3);
const ASIDE: Duration = Duration::from_millis(300);

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Cmd { Read, Toggle, Next, Previous, Shuffle, Repeat,
    /// To this place in the song, in milliseconds.
    Jump(u64),
    /// The card shows this source from now on.
    Pick(Id),
    /// Whether somebody looks at the time and at the icon of the app.
    Watch(bool),
    /// Whether the icon of the app is also wanted when nobody looks and nothing else plays.
    Icon(bool),
    /// Ends the thread.
    Stop }

pub struct Media {
    tx: Sender<Cmd>,
    song: Arc<Mutex<Option<Song>>>,
}

impl Media {
    /// Posts `message` to `window` whenever the visible state changes.
    pub fn start(window: HWND, message: u32) -> Self {
        let (tx, rx) = channel();
        let song = Arc::new(Mutex::new(None));
        let (events, out, window) = (tx.clone(), song.clone(), window.0 as usize);
        std::thread::Builder::new().name("media".into()).stack_size(256 * 1024).spawn(move || {
            unsafe { let _ = RoInitialize(RO_INIT_MULTITHREADED); }
            Worker { rx, events, began: Instant::now(), heard: vec![], shown: None, choice: Choice::default(), covers: CoverGate::default(), play: PlayGate::default(), time: TimeGate::default(), decoded: None, watched: false, named: false, icons: vec![] }
                .run(|s| {
                    *out.lock().unwrap() = s;
                    unsafe { let _ = PostMessageW(Some(HWND(window as _)), message, WPARAM(0), LPARAM(0)); }
                });
        }).expect("media thread");
        Self { tx, song }
    }

    pub fn send(&self, c: Cmd) { let _ = self.tx.send(c); }
    pub fn song(&self) -> Option<Song> { self.song.lock().unwrap().clone() }
}

impl Drop for Media { fn drop(&mut self) { self.send(Cmd::Stop); } }

/// A source we listen to.
struct Listening { session: Session, id: Id, app: String, tokens: (i64, i64),
    /// Only while somebody looks at it, because it comes every few seconds.
    time: Option<i64> }

struct Worker {
    rx: Receiver<Cmd>,
    events: Sender<Cmd>,
    began: Instant,
    /// Every source there is, in the order Windows gives them.
    heard: Vec<Listening>,
    /// The one on the card.
    shown: Option<Id>,
    choice: Choice,
    covers: CoverGate,
    play: PlayGate,
    time: TimeGate,
    decoded: Option<Arc<Picture>>,
    watched: bool,
    named: bool,
    /// Of the apps with these names.
    icons: Vec<(String, Option<Arc<Picture>>)>,
}

impl Worker {
    fn run(mut self, publish: impl Fn(Option<Song>)) {
        let mut shown: Option<Song> = None;
        let mut retry = Duration::from_secs(1);
        loop {
            // One manager for the whole run: every request leaks a little inside Windows.
            // Only a failure, for example after the media service restarted, asks for a new one (MF-028).
            let end = self.serve(&mut shown, &mut retry, &publish);
            self.forget();
            if end.noted("The music could not be read, trying again").is_some() { return }
            std::thread::sleep(retry);
            retry = (retry * 2).min(Duration::from_secs(30));
        }
    }

    /// Returns without an error only after `Cmd::Stop`.
    fn serve(&mut self, shown: &mut Option<Song>, retry: &mut Duration, publish: &impl Fn(Option<Song>)) -> Result<()> {
        let manager = wait(Manager::RequestAsync()?)?;
        let (a, b) = (self.events.clone(), self.events.clone());
        manager.CurrentSessionChanged(&TypedEventHandler::new(move |_, _| { let _ = a.send(Cmd::Read); Ok(()) }))?;
        manager.SessionsChanged(&TypedEventHandler::new(move |_, _| { let _ = b.send(Cmd::Read); Ok(()) }))?;
        let mut deadline = Some(self.began.elapsed());
        loop {
            let now = self.began.elapsed();
            let first = match deadline {
                Some(at) => self.rx.recv_timeout(at.saturating_sub(now)).ok(),
                None => self.rx.recv().ok(),
            };
            for c in first.into_iter().chain(std::iter::from_fn(|| self.rx.try_recv().ok())).collect::<Vec<_>>() {
                match c {
                    Cmd::Read => {}
                    Cmd::Stop => return Ok(()),
                    Cmd::Watch(on) => self.watched = on,
                    Cmd::Icon(on) => self.named = on,
                    Cmd::Pick(id) => self.pick(&manager, id)?,
                    c => { self.press(c).noted("The player did not do what was asked"); }
                }
            }
            let song = self.read(&manager)?;
            *retry = Duration::from_secs(1);
            if song != *shown {
                *shown = song.clone();
                publish(song);
            }
            let now = self.began.elapsed();
            deadline = [shown.as_ref().and(self.covers.next_read(now)), self.play.next_read()].into_iter().flatten().min();
            std::thread::sleep(SPACING);
        }
    }

    fn press(&self, c: Cmd) -> Result<bool> {
        let Some(l) = self.heard.iter().find(|l| Some(l.id) == self.shown) else { return Ok(false) };
        let s = &l.session;
        wait(match c {
            Cmd::Next => s.TrySkipNextAsync()?,
            Cmd::Previous => s.TrySkipPreviousAsync()?,
            Cmd::Shuffle => s.TryChangeShuffleActiveAsync(!shuffled(&s.GetPlaybackInfo()?))?,
            Cmd::Repeat => s.TryChangeAutoRepeatModeAsync(match repeated(&s.GetPlaybackInfo()?).next() { Repeat::Off => Mode::None, Repeat::All => Mode::List, Repeat::One => Mode::Track })?,
            Cmd::Jump(to) => s.TryChangePlaybackPositionAsync(s.GetTimelineProperties()?.StartTime()?.duration + to as i64 * 10_000)?,
            _ => s.TryTogglePlayPauseAsync()?,
        })
    }

    fn look(&self, manager: &Manager) -> Result<Scene> {
        let all = self.heard.iter().map(|l| (l.id, status(&l.session) == Status::Playing)).collect();
        // Windows returns "no object" when nothing plays, which arrives here as an empty error.
        let current = match manager.GetCurrentSession() {
            Ok(s) => s,
            Err(e) if e.code().is_ok() => return Ok(Scene { all, current: None }),
            Err(e) => return Err(e.into()),
        };
        // It is another object than the one in the list. If its app has several, the title and what it does have to do.
        let (app, says) = (app(&current), status(&current));
        let same: Vec<_> = self.heard.iter().filter(|l| l.app == app).collect();
        let title = |s: &Session| wait_for(s.TryGetMediaPropertiesAsync().ok()?, ASIDE).ok()?.Title().ok();
        let found = if same.len() < 2 { same.first() } else {
            let title_of = title(&current);
            same.iter().find(|l| status(&l.session) == says && title(&l.session) == title_of).or(same.first())
        };
        Ok(Scene { current: found.map(|l| l.id), all })
    }

    fn pick(&mut self, manager: &Manager, id: Id) -> Result<()> {
        self.choice.pick(id, &self.look(manager)?, self.began.elapsed());
        Ok(())
    }

    fn read(&mut self, manager: &Manager) -> Result<Option<Song>> {
        self.listen(manager)?;
        let (scene, now) = (self.look(manager)?, self.began.elapsed());
        let shown = self.choice.shown(&scene, now);
        // Nothing of the last source says anything about this one.
        if shown != self.shown { (self.shown, self.play, self.time) = (shown, PlayGate::default(), TimeGate::default()); }
        self.watch_time()?;
        let Some(l) = self.heard.iter().find(|l| Some(l.id) == shown) else { return Ok(None) };
        let session = l.session.clone();
        let info = session.GetPlaybackInfo()?;
        let status = info.PlaybackStatus()?;
        if status == Status::Closed { return Ok(None) }
        let can = info.Controls()?;
        let p = wait(session.TryGetMediaPropertiesAsync()?)?;
        let key = Key { app: l.app.clone(), title: text(p.Title()), artist: text(p.Artist()), album: text(p.AlbumTitle()) };
        if key.title.is_empty() { return Ok(None) }
        let picture = p.Thumbnail().ok().and_then(|t| self.picture(&t).ok());
        let playing = self.play.judge(now, status == Status::Playing);
        let others = self.others();
        let icon = if self.watched || self.named || !others.is_empty() { self.icon(&key.app) } else { Cover::Missing };
        Ok(Some(Song {
            cover: self.covers.judge(now, &key, picture),
            icon,
            playing,
            can_previous: can.IsPreviousEnabled()?,
            can_toggle: can.IsPlayPauseToggleEnabled()? || can.IsPauseEnabled()? || can.IsPlayEnabled()?,
            can_next: can.IsNextEnabled()?,
            shuffle: can.IsShuffleEnabled()?.then(|| shuffled(&info)),
            repeat: can.IsRepeatEnabled()?.then(|| repeated(&info)),
            time: self.time.judge(&key, time(&session, &info, can.IsPlaybackPositionEnabled()?).ok().flatten(), playing, clock::now()),
            key,
            others,
        }))
    }

    /// Everything that has a title but is not on the card.
    fn others(&mut self) -> Vec<Source> {
        let all: Vec<_> = self.heard.iter().filter(|l| Some(l.id) != self.shown).filter_map(|l| {
            let does = status(&l.session);
            if does == Status::Closed { return None }
            let p: Properties = wait_for(l.session.TryGetMediaPropertiesAsync().ok()?, ASIDE).ok()?;
            let title = text(p.Title());
            (!title.is_empty()).then(|| (l.app.clone(), Source { id: l.id, title, playing: does == Status::Playing, icon: Cover::Missing }))
        }).collect();
        all.into_iter().map(|(app, s)| Source { icon: self.icon(&app), ..s }).collect()
    }

    /// Looked up once for every app, as long as it is there.
    fn icon(&mut self, app: &str) -> Cover {
        let known = self.icons.iter().find(|i| i.0 == app).map(|i| i.1.clone());
        let icon = known.unwrap_or_else(|| { let new = icon::app(app).map(Arc::new); self.icons.push((app.into(), new.clone())); new });
        icon.map_or(Cover::Missing, Cover::Ready)
    }

    /// Listens to every source there is.
    fn listen(&mut self, manager: &Manager) -> Result<()> {
        let all: Vec<_> = manager.GetSessions()?.into_iter().collect();
        if all.iter().eq(self.heard.iter().map(|l| &l.session)) { return Ok(()) }
        self.forget();
        let apps: Vec<_> = all.iter().map(app).collect();
        let ids = sources::ids(&apps.iter().map(String::as_str).collect::<Vec<_>>());
        self.icons.retain(|i| apps.contains(&i.0));
        for ((session, app), id) in all.into_iter().zip(apps).zip(ids) {
            let (a, b) = (self.events.clone(), self.events.clone());
            let tokens = (
                session.MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| { let _ = a.send(Cmd::Read); Ok(()) }))?,
                session.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| { let _ = b.send(Cmd::Read); Ok(()) }))?,
            );
            self.heard.push(Listening { session, id, app, tokens, time: None });
        }
        Ok(())
    }

    /// Only the time of the one on the card matters.
    fn watch_time(&mut self) -> Result<()> {
        for l in &mut self.heard {
            match (self.watched && Some(l.id) == self.shown, l.time) {
                (true, None) => { let tx = self.events.clone(); l.time = Some(l.session.TimelinePropertiesChanged(&TypedEventHandler::new(move |_, _| { let _ = tx.send(Cmd::Read); Ok(()) }))?); }
                (false, Some(t)) => { let _ = l.session.RemoveTimelinePropertiesChanged(t); l.time = None; }
                _ => {}
            }
        }
        Ok(())
    }

    fn forget(&mut self) {
        for l in self.heard.drain(..) {
            let _ = l.session.RemoveMediaPropertiesChanged(l.tokens.0);
            let _ = l.session.RemovePlaybackInfoChanged(l.tokens.1);
            if let Some(t) = l.time { let _ = l.session.RemoveTimelinePropertiesChanged(t); }
        }
    }

    /// Reads the whole cover file and shrinks it. The same file is decoded only once.
    fn picture(&mut self, source: &windows::Storage::Streams::IRandomAccessStreamReference) -> Result<Arc<Picture>> {
        let stream = wait(source.OpenReadAsync()?)?;
        let mut file = Vec::new();
        unsafe {
            let s: IStream = CreateStreamOverRandomAccessStream(&stream)?;
            // Some players return partial reads, so go on until nothing more comes.
            let mut chunk = [0u8; 16 * 1024];
            loop {
                let mut n = 0;
                s.Read(chunk.as_mut_ptr().cast(), chunk.len() as u32, Some(&mut n)).ok()?;
                if n == 0 { break }
                file.extend_from_slice(&chunk[..n as usize]);
                if file.len() > 32 << 20 { return Err(E_FAIL.into()) }
            }
        }
        let hash = hash(&file);
        if let Some(p) = &self.decoded && p.hash == hash { return Ok(p.clone()) }
        let p = Arc::new(Picture { hash, side: COVER, pixels: picture::decode(&file, COVER)? });
        self.decoded = Some(p.clone());
        Ok(p)
    }
}

fn text(s: windows::core::Result<HSTRING>) -> String { s.map(|s| s.to_string_lossy().trim().to_string()).unwrap_or_default() }
fn app(s: &Session) -> String { text(s.SourceAppUserModelId()) }
fn status(s: &Session) -> Status { s.GetPlaybackInfo().and_then(|i| i.PlaybackStatus()).unwrap_or(Status::Closed) }
fn shuffled(i: &Info) -> bool { i.IsShuffleActive().and_then(|v| v.Value()).unwrap_or(false) }
fn repeated(i: &Info) -> Repeat { match i.AutoRepeatMode().and_then(|v| v.Value()) { Ok(Mode::Track) => Repeat::One, Ok(Mode::List) => Repeat::All, _ => Repeat::Off } }

/// Where the song is. None: the app does not say how long it is, for example with a live stream.
fn time(s: &Session, i: &Info, can_jump: bool) -> Result<Option<Time>> {
    let t = s.GetTimelineProperties()?;
    let ms = |ticks: i64| (ticks / 10_000).max(0) as u64;
    let (start, end, at, since) = (t.StartTime()?.duration, t.EndTime()?.duration, t.Position()?.duration, t.LastUpdatedTime()?.universal_time / 10_000 - EPOCH);
    if end <= start || since <= 0 { return Ok(None) }
    // Many apps leave out the speed.
    let rate = i.PlaybackRate().and_then(|r| r.Value()).ok().filter(|r| (0.1..=8.0).contains(r)).unwrap_or(1.0) as f32;
    Ok(Some(Time { at: ms(at - start).min(ms(end - start)), all: ms(end - start), since: since as u64, rate, can_jump }))
}

fn wait<T: RuntimeType + 'static>(op: IAsyncOperation<T>) -> Result<T> { wait_for(op, PATIENCE) }

/// Waits for a player's answer, but not forever.
fn wait_for<T: RuntimeType + 'static>(op: IAsyncOperation<T>, most: Duration) -> Result<T> {
    let (tx, rx) = channel();
    op.SetCompleted(&AsyncOperationCompletedHandler::new(move |_, _| { let _ = tx.send(()); Ok(()) }))?;
    if rx.recv_timeout(most).is_err() {
        let _ = op.Cancel();
        return Err(Error::new("the player did not answer in time"));
    }
    Ok(op.GetResults()?)
}
