//! Reads what is playing from Windows' media sessions, on its own thread, so that a slow
//! player can never hold up the interface. Events only mean "read again".
use crate::song::*;
use std::sync::mpsc::*;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Foundation::{AsyncOperationCompletedHandler, IAsyncOperation, TypedEventHandler};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session, GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Win32::Foundation::{E_FAIL, HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::WinRT::{CreateStreamOverRandomAccessStream, RO_INIT_MULTITHREADED, RoInitialize};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;
use windows::core::*;

/// Covers are kept at one small size: 32 DIP at up to 300% scale. Never the original (MF-022).
const SIDE: u32 = 96;
/// Bundle bursts of events.
const SPACING: Duration = Duration::from_millis(100);

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Cmd { Read, Toggle, Next, Previous,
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
            Worker { rx, events, began: Instant::now(), session: None, covers: CoverGate::default(), play: PlayGate::default(), decoded: None }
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

struct Listening { session: Session, tokens: (i64, i64) }

struct Worker {
    rx: Receiver<Cmd>,
    events: Sender<Cmd>,
    began: Instant,
    session: Option<Listening>,
    covers: CoverGate,
    play: PlayGate,
    decoded: Option<Arc<Picture>>,
}

impl Worker {
    fn run(mut self, publish: impl Fn(Option<Song>)) {
        let mut shown: Option<Song> = None;
        let mut retry = Duration::from_secs(1);
        loop {
            // One manager for the whole run: every request leaks a little inside Windows.
            // Only a failure, for example after the media service restarted, asks for a new one (MF-028).
            let end = self.serve(&mut shown, &mut retry, &publish);
            self.forget_session();
            match end {
                Ok(()) => return,
                #[cfg(feature = "probe")]
                Err(e) => eprintln!("media: {e}"),
                #[cfg(not(feature = "probe"))]
                Err(_) => {}
            }
            std::thread::sleep(retry);
            retry = (retry * 2).min(Duration::from_secs(30));
        }
    }

    /// Returns without an error only after `Cmd::Stop`.
    fn serve(&mut self, shown: &mut Option<Song>, retry: &mut Duration, publish: &impl Fn(Option<Song>)) -> Result<()> {
        let manager = wait(Manager::RequestAsync()?)?;
        let tx = self.events.clone();
        manager.CurrentSessionChanged(&TypedEventHandler::new(move |_, _| { let _ = tx.send(Cmd::Read); Ok(()) }))?;
        let mut deadline = Some(self.began.elapsed());
        loop {
            let now = self.began.elapsed();
            let first = match deadline {
                Some(at) => self.rx.recv_timeout(at.saturating_sub(now)).ok(),
                None => self.rx.recv().ok(),
            };
            for c in first.into_iter().chain(std::iter::from_fn(|| self.rx.try_recv().ok())).collect::<Vec<_>>() {
                match c { Cmd::Read => {} Cmd::Stop => return Ok(()), c => { let _ = self.press(c); } }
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
        let Some(l) = &self.session else { return Ok(false) };
        wait(match c {
            Cmd::Next => l.session.TrySkipNextAsync()?,
            Cmd::Previous => l.session.TrySkipPreviousAsync()?,
            _ => l.session.TryTogglePlayPauseAsync()?,
        })
    }

    fn read(&mut self, manager: &Manager) -> Result<Option<Song>> {
        // Windows returns "no object" when nothing plays, which arrives here as an empty error.
        let session = match manager.GetCurrentSession() {
            Ok(s) => s,
            Err(e) if e.code().is_ok() => { self.forget_session(); return Ok(None) }
            Err(e) => return Err(e),
        };
        self.listen_to(&session)?;
        let info = session.GetPlaybackInfo()?;
        let status = info.PlaybackStatus()?;
        if status == Status::Closed { return Ok(None) }
        let can = info.Controls()?;
        let p = wait(session.TryGetMediaPropertiesAsync()?)?;
        let text = |s: Result<HSTRING>| s.map(|s| s.to_string_lossy().trim().to_string()).unwrap_or_default();
        let key = Key {
            app: text(session.SourceAppUserModelId()),
            title: text(p.Title()),
            artist: text(p.Artist()),
            album: text(p.AlbumTitle()),
        };
        if key.title.is_empty() { return Ok(None) }
        let picture = p.Thumbnail().ok().and_then(|t| self.picture(&t).ok());
        let now = self.began.elapsed();
        Ok(Some(Song {
            cover: self.covers.judge(now, &key, picture),
            playing: self.play.judge(now, status == Status::Playing),
            can_previous: can.IsPreviousEnabled()?,
            can_toggle: can.IsPlayPauseToggleEnabled()? || can.IsPauseEnabled()? || can.IsPlayEnabled()?,
            can_next: can.IsNextEnabled()?,
            key,
        }))
    }

    fn listen_to(&mut self, s: &Session) -> Result<()> {
        if self.session.as_ref().is_some_and(|l| l.session == *s) { return Ok(()) }
        self.forget_session();
        let (a, b) = (self.events.clone(), self.events.clone());
        let tokens = (
            s.MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| { let _ = a.send(Cmd::Read); Ok(()) }))?,
            s.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| { let _ = b.send(Cmd::Read); Ok(()) }))?,
        );
        self.session = Some(Listening { session: s.clone(), tokens });
        Ok(())
    }

    fn forget_session(&mut self) {
        if let Some(l) = self.session.take() {
            let _ = l.session.RemoveMediaPropertiesChanged(l.tokens.0);
            let _ = l.session.RemovePlaybackInfoChanged(l.tokens.1);
        }
    }

    /// Reads the whole cover file and shrinks it. The same file is decoded only once.
    fn picture(&mut self, source: &windows::Storage::Streams::IRandomAccessStreamReference) -> Result<Arc<Picture>> {
        let stream = wait(source.OpenReadAsync()?)?;
        let mut file = Vec::new();
        unsafe {
            let s: IStream = CreateStreamOverRandomAccessStream(&stream)?;
            // Spotify returns partial reads, so go on until nothing more comes.
            let mut chunk = [0u8; 16 * 1024];
            loop {
                let mut n = 0;
                s.Read(chunk.as_mut_ptr().cast(), chunk.len() as u32, Some(&mut n)).ok()?;
                if n == 0 { break }
                file.extend_from_slice(&chunk[..n as usize]);
                if file.len() > 32 << 20 { return Err(E_FAIL.into()) }
            }
        }
        let hash = file.iter().fold(0xcbf29ce484222325u64, |h, &b| (h ^ b as u64).wrapping_mul(0x100000001b3));
        if let Some(p) = &self.decoded && p.hash == hash { return Ok(p.clone()) }
        let p = Arc::new(Picture { hash, side: SIDE, pixels: decode(&file)? });
        self.decoded = Some(p.clone());
        Ok(p)
    }
}

/// Centre square of an image file, scaled to SIDE x SIDE.
pub fn decode(file: &[u8]) -> Result<Vec<u8>> {
    unsafe {
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let stream = wic.CreateStream()?;
        stream.InitializeFromMemory(file)?;
        let frame = wic.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?.GetFrame(0)?;
        let (mut w, mut h) = (0, 0);
        frame.GetSize(&mut w, &mut h)?;
        let s = w.min(h);
        let square = wic.CreateBitmapClipper()?;
        square.Initialize(&frame, &WICRect { X: ((w - s) / 2) as i32, Y: ((h - s) / 2) as i32, Width: s as i32, Height: s as i32 })?;
        let small = wic.CreateBitmapScaler()?;
        small.Initialize(&square, SIDE, SIDE, WICBitmapInterpolationModeFant)?;
        let out = wic.CreateFormatConverter()?;
        out.Initialize(&small, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        let mut pixels = vec![0; (SIDE * SIDE * 4) as usize];
        out.CopyPixels(std::ptr::null(), SIDE * 4, &mut pixels)?;
        Ok(pixels)
    }
}

/// Waits for a player's answer, but not forever.
fn wait<T: RuntimeType + 'static>(op: IAsyncOperation<T>) -> Result<T> {
    let (tx, rx) = channel();
    op.SetCompleted(&AsyncOperationCompletedHandler::new(move |_, _| { let _ = tx.send(()); Ok(()) }))?;
    if rx.recv_timeout(Duration::from_secs(3)).is_err() {
        let _ = op.Cancel();
        return Err(Error::new(E_FAIL, "the player did not answer within 3 s"));
    }
    op.GetResults()
}
