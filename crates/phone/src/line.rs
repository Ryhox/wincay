//! What the page and this PC say to each other goes over a line. It can be an ordinary connection, or a channel of the
//! direct way that web pages have to a PC (see direct.rs). Whoever answers does not notice the difference.
use std::collections::VecDeque;
use std::io::{Error, ErrorKind, Read, Result, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

pub trait Line: Read + Write {
    /// Reading waits at most so long. None: as long as it takes.
    fn patience(&mut self, long: Option<Duration>) -> Result<()>;
    /// For the problem log.
    fn way(&self) -> &'static str;
    /// Nothing more comes from us.
    fn end(&mut self) -> Result<()>;
    /// Nothing goes on in either direction.
    fn cut(&mut self);
    /// Hears the same line on another thread.
    fn ear(&self) -> Result<Box<dyn Read + Send>>;
}

impl Line for TcpStream {
    fn patience(&mut self, long: Option<Duration>) -> Result<()> { self.set_read_timeout(long) }
    fn way(&self) -> &'static str { "the plain way" }
    fn end(&mut self) -> Result<()> { self.shutdown(Shutdown::Write) }
    fn cut(&mut self) { let _ = self.shutdown(Shutdown::Both); }
    fn ear(&self) -> Result<Box<dyn Read + Send>> { Ok(Box::new(self.try_clone()?)) }
}

/// One message of a channel. Every browser takes that much at once.
pub const PIECE: usize = 16 << 10;
/// Channels know no "wait a moment". So whoever reads says "one step further" after so many bytes, and nobody is ever further
/// ahead than that. The page has the same two numbers.
pub const STEP: usize = 256 << 10;
const AHEAD: usize = 2 << 20;
/// So much lies ready for the thread that sends it.
const READY: usize = 512 << 10;
/// A phone that takes nothing for so long is not there any more.
const MOVES: Duration = Duration::from_secs(120);

/// `Further`: we have taken another step. `Last`: nothing more comes from us, but the page may still say something.
pub enum Piece { Data(Vec<u8>), Further, Last }

struct Flow {
    came: VecDeque<Vec<u8>>, at: usize, read: usize,
    goes: VecDeque<Piece>, ready: usize, room: usize,
    /// The other side is gone, and this side has nothing more to say.
    gone: bool, over: bool,
}

/// A channel, between the thread that has the connection and the one that answers.
pub struct Pipe { flow: Mutex<Flow>, moved: Condvar, wake: Box<dyn Fn() + Send + Sync> }

impl Pipe {
    /// `wake` is called when there is something to send.
    pub fn new(wake: impl Fn() + Send + Sync + 'static) -> Arc<Self> {
        let flow = Flow { came: VecDeque::new(), at: 0, read: 0, goes: VecDeque::new(), ready: 0, room: AHEAD, gone: false, over: false };
        Arc::new(Self { flow: Mutex::new(flow), moved: Condvar::new(), wake: Box::new(wake) })
    }
    fn lock(&self) -> MutexGuard<'_, Flow> { self.flow.lock().unwrap_or_else(|e| e.into_inner()) }

    // For the thread that has the connection. None of these ever waits.

    /// Something has arrived. False: far more than was agreed, so this is no page of ours.
    pub fn came(&self, data: Vec<u8>) -> bool {
        let mut f = self.lock();
        if f.came.iter().map(Vec::len).sum::<usize>() > 2 * AHEAD { return false }
        f.came.push_back(data);
        self.moved.notify_all();
        true
    }
    pub fn further(&self) { let mut f = self.lock(); f.room = (f.room + STEP).min(AHEAD); self.moved.notify_all(); }
    pub fn gone(&self) { self.lock().gone = true; self.moved.notify_all(); }
    /// Gives everything that can go now to `send`, until that has no room. True: there is nothing left, and nothing will come.
    pub fn send(&self, mut send: impl FnMut(&Piece) -> bool) -> bool {
        let mut f = self.lock();
        while let Some(p) = f.goes.pop_front() {
            if !send(&p) { f.goes.push_front(p); return false }
            if let Piece::Data(d) = p { f.ready -= d.len(); self.moved.notify_all(); }
        }
        f.over
    }

    // For the one that answers.

    fn read(&self, to: &mut [u8], long: Option<Duration>) -> Result<usize> {
        let mut f = self.lock();
        loop {
            if let Some(first) = f.came.front() {
                let (at, all) = (f.at, first.len());
                let n = to.len().min(all - at);
                to[..n].copy_from_slice(&first[at..at + n]);
                if at + n == all { f.came.pop_front(); f.at = 0; } else { f.at += n; }
                f.read += n;
                let further = f.read >= STEP;
                if further { f.read -= STEP; f.goes.push_back(Piece::Further); }
                drop(f);
                if further { (self.wake)(); }
                return Ok(n)
            }
            if f.gone || f.over { return Ok(0) }
            f = match long {
                None => self.moved.wait(f).unwrap_or_else(|e| e.into_inner()),
                Some(t) => { let (f, late) = self.moved.wait_timeout(f, t).unwrap_or_else(|e| e.into_inner()); if late.timed_out() && f.came.is_empty() && !f.gone { return Err(ErrorKind::TimedOut.into()) } f }
            }
        }
    }

    fn write(&self, data: &[u8]) -> Result<usize> {
        let n = data.len().min(PIECE);
        let (mut f, late) = self.moved.wait_timeout_while(self.lock(), MOVES, |f| !f.gone && !f.over && (f.ready >= READY || f.room < n)).unwrap_or_else(|e| e.into_inner());
        if f.gone || f.over { return Err(ErrorKind::BrokenPipe.into()) }
        if late.timed_out() { return Err(Error::new(ErrorKind::TimedOut, "The phone takes nothing any more")) }
        f.room -= n;
        f.ready += n;
        f.goes.push_back(Piece::Data(data[..n].to_vec()));
        drop(f);
        (self.wake)();
        Ok(n)
    }

    fn over(&self) { self.lock().over = true; self.moved.notify_all(); (self.wake)(); }
}

/// The side of a channel that answers. When it is dropped the channel closes, after everything has been sent.
pub struct Wire { pipe: Arc<Pipe>, long: Option<Duration> }
impl Wire { pub fn new(pipe: Arc<Pipe>) -> Self { Self { pipe, long: None } } }
impl Drop for Wire { fn drop(&mut self) { self.pipe.over(); } }
impl Read for Wire { fn read(&mut self, to: &mut [u8]) -> Result<usize> { self.pipe.read(to, self.long) } }
impl Write for Wire {
    fn write(&mut self, data: &[u8]) -> Result<usize> { self.pipe.write(data) }
    fn flush(&mut self) -> Result<()> { Ok(()) }
}

struct Ear(Arc<Pipe>);
impl Read for Ear { fn read(&mut self, to: &mut [u8]) -> Result<usize> { self.0.read(to, None) } }

impl Line for Wire {
    fn patience(&mut self, long: Option<Duration>) -> Result<()> { self.long = long; Ok(()) }
    fn way(&self) -> &'static str { "the direct way" }
    /// The page closes the channel when it has everything.
    fn end(&mut self) -> Result<()> { self.pipe.lock().goes.push_back(Piece::Last); (self.pipe.wake)(); Ok(()) }
    fn cut(&mut self) { self.pipe.over(); }
    fn ear(&self) -> Result<Box<dyn Read + Send>> { Ok(Box::new(Ear(self.pipe.clone()))) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nobody_gets_too_far_ahead() {
        let pipe = Pipe::new(|| {});
        let mut w = Wire::new(pipe.clone());
        let sent = std::thread::spawn(move || { let r = w.write_all(&vec![1; AHEAD + STEP]); (r.is_ok(), w) });
        let (mut all, mut further) = (0, false);
        let t = std::time::Instant::now();
        while all < AHEAD + STEP {
            assert!(t.elapsed().as_secs() < 5, "stuck after {all}");
            pipe.send(|p| { if let Piece::Data(d) = p { all += d.len(); } true });
            assert!(further || all <= AHEAD);
            if all == AHEAD && !further { std::thread::sleep(Duration::from_millis(50)); assert!(!sent.is_finished(), "it has to wait for the page"); further = true; pipe.further(); }
        }
        let (whole, w) = sent.join().unwrap();
        assert!(whole && !pipe.send(|_| true));
        drop(w);
        assert!(pipe.send(|_| true), "and then the channel may close");
    }

    #[test]
    fn whoever_reads_says_how_far_they_are() {
        let pipe = Pipe::new(|| {});
        let mut w = Wire::new(pipe.clone());
        for _ in 0..STEP / PIECE { assert!(pipe.came(vec![2; PIECE])); }
        pipe.gone();
        let mut all = vec![];
        w.read_to_end(&mut all).unwrap();
        let mut steps = 0;
        pipe.send(|p| { steps += matches!(p, Piece::Further) as usize; true });
        assert_eq!((all.len(), steps), (STEP, 1));
        assert!(w.write(b"x").is_err(), "nobody is there any more");
        let quiet = Pipe::new(|| {});
        let mut w = Wire::new(quiet);
        w.patience(Some(Duration::from_millis(20))).unwrap();
        assert_eq!(w.read(&mut [0; 4]).unwrap_err().kind(), ErrorKind::TimedOut);
    }
}
