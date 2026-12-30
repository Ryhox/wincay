//! One answer over several connections, because in a Wi-Fi one alone is slower than a few together. Whoever answers writes as
//! always. The pieces go out on whichever connection has room, and each says its number, so that the page can put them in order.
use journal::{Error, Result};
use crate::line::Line;
use std::collections::VecDeque;
use std::io::{self, ErrorKind, Read, Write};
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::Duration;

const PIECE: usize = 256 << 10;
/// So many pieces lie ready for each connection.
const READY: usize = 2;
/// The number of a piece that does not exist: nothing more comes on this connection. Without it nobody could tell an end from a break.
const END: u32 = u32::MAX;

#[derive(Default)]
struct Flow {
    ready: VecDeque<(u32, Vec<u8>)>, next: u32,
    /// Connections that are at work.
    lanes: usize,
    over: bool, broken: bool,
}

/// `long`: whoever takes nothing for so long is not there any more.
pub struct Braid { flow: Mutex<Flow>, moved: Condvar, long: Duration }

impl Braid {
    /// With its first connection, which has to carry as well.
    pub fn new(long: Duration) -> Self { Self { flow: Mutex::new(Flow { lanes: 1, ..Default::default() }), moved: Condvar::new(), long } }
    fn lock(&self) -> MutexGuard<'_, Flow> { self.flow.lock().unwrap_or_else(|e| e.into_inner()) }
    fn wait<'a>(&self, f: MutexGuard<'a, Flow>, until: impl Fn(&Flow) -> bool) -> io::Result<MutexGuard<'a, Flow>> {
        let (f, late) = self.moved.wait_timeout_while(f, self.long, |f| !f.broken && !until(f)).unwrap_or_else(|e| e.into_inner());
        if f.broken { Err(ErrorKind::BrokenPipe.into()) } else if late.timed_out() { Err(ErrorKind::TimedOut.into()) } else { Ok(f) }
    }
    fn change(&self, f: impl FnOnce(&mut Flow)) { f(&mut self.lock()); self.moved.notify_all(); }

    /// Another connection. It has to carry as well.
    pub fn join(&self) { self.change(|f| f.lanes += 1); }

    /// Carries pieces until there are no more, and waits until the page has closed the line, because only then it has them.
    pub fn carry(&self, line: &mut dyn Line) -> Result<()> {
        let out = self.pieces(line);
        self.change(|f| { f.lanes -= 1; f.broken |= out.is_err(); });
        out
    }

    fn pieces(&self, line: &mut dyn Line) -> Result<()> {
        loop {
            let piece = { let mut f = self.wait(self.lock(), |f| !f.ready.is_empty() || f.over)?; f.ready.pop_front() };
            self.moved.notify_all();
            let (n, data) = piece.unwrap_or((END, vec![]));
            line.write_all(&n.to_le_bytes())?;
            line.write_all(&(data.len() as u32).to_le_bytes())?;
            line.write_all(&data)?;
            if n == END { break }
        }
        line.end()?;
        line.patience(Some(self.long))?;
        if line.read(&mut [0; 16])? == 0 { Ok(()) } else { Err(Error::new("The page said something while it was only to listen")) }
    }
}

/// The end of a braid that is written to, like any other line.
pub struct Pen<'a> { braid: &'a Braid, piece: Vec<u8> }
impl<'a> Pen<'a> {
    pub fn new(braid: &'a Braid) -> Self { Self { braid, piece: Vec::with_capacity(PIECE) } }
    fn pass(&mut self) -> io::Result<()> {
        if self.piece.is_empty() { return Ok(()) }
        let mut f = self.braid.wait(self.braid.lock(), |f| f.ready.len() < READY * f.lanes)?;
        let n = f.next;
        f.next += 1;
        f.ready.push_back((n, std::mem::replace(&mut self.piece, Vec::with_capacity(PIECE))));
        drop(f);
        self.braid.moved.notify_all();
        Ok(())
    }
}
impl Write for Pen<'_> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        let n = data.len().min(PIECE - self.piece.len());
        self.piece.extend_from_slice(&data[..n]);
        if self.piece.len() == PIECE { self.pass()?; }
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> { Ok(()) }
}
/// The page says nothing here. It is over when every connection has done its part.
impl Read for Pen<'_> { fn read(&mut self, _: &mut [u8]) -> io::Result<usize> { self.braid.wait(self.braid.lock(), |f| f.lanes == 0).map(|_| 0) } }
impl Line for Pen<'_> {
    fn patience(&mut self, _: Option<Duration>) -> io::Result<()> { Ok(()) }
    fn end(&mut self) -> io::Result<()> { let out = self.pass(); self.braid.change(|f| f.over = true); out }
    fn cut(&mut self) { self.braid.change(|f| f.broken = true); }
    fn ear(&self) -> io::Result<Box<dyn Read + Send>> { Err(ErrorKind::Unsupported.into()) }
    fn way(&self) -> &'static str { "several connections at once" }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::net::{Ipv4Addr, TcpListener, TcpStream};

    /// Two ends of an ordinary connection.
    fn pair() -> (TcpStream, TcpStream) {
        let l = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let a = TcpStream::connect(l.local_addr().unwrap()).unwrap();
        (a, l.accept().unwrap().0)
    }

    /// What the page does: reads pieces until the end, or until the connection breaks.
    fn hear(mut from: TcpStream) -> Option<BTreeMap<u32, Vec<u8>>> {
        let mut all = BTreeMap::new();
        loop {
            let mut head = [0; 8];
            from.read_exact(&mut head).ok()?;
            let [n, size] = [0, 4].map(|i| u32::from_le_bytes(head[i..i + 4].try_into().unwrap()));
            if n == END { return Some(all) }
            let mut data = vec![0; size as usize];
            from.read_exact(&mut data).ok()?;
            all.insert(n, data);
        }
    }

    #[test]
    fn several_connections_carry_one_answer() {
        for size in [0, 1, PIECE, 5 * PIECE + 77] {
            let (text, braid): (Vec<u8>, _) = ((0..size).map(|i| (i * 7 / 3) as u8).collect(), Braid::new(Duration::from_secs(5)));
            let lines: Vec<_> = (0..3).map(|_| pair()).collect();
            for _ in 1..3 { braid.join(); }
            let all = std::thread::scope(|s| {
                let heard: Vec<_> = lines.into_iter().map(|(page, mut ours)| { let braid = &braid; s.spawn(move || braid.carry(&mut ours).unwrap()); s.spawn(move || hear(page).unwrap()) }).collect();
                let mut pen = Pen::new(&braid);
                pen.write_all(&text).unwrap();
                pen.end().unwrap();
                assert_eq!(pen.read(&mut [0; 16]).unwrap(), 0, "everybody has everything");
                heard.into_iter().flat_map(|h| h.join().unwrap()).collect::<BTreeMap<_, _>>()
            });
            assert!(all.into_values().flatten().eq(text));
        }
    }

    #[test]
    fn if_one_breaks_nobody_waits_for_it() {
        let braid = Braid::new(Duration::from_secs(5));
        let ((page, mut ours), (gone, mut other)) = (pair(), pair());
        braid.join();
        drop(gone);
        std::thread::scope(|s| {
            s.spawn(|| hear(page));
            s.spawn(|| { let _ = braid.carry(&mut ours); ours.cut(); });
            s.spawn(|| { let _ = braid.carry(&mut other); });
            let (mut pen, some) = (Pen::new(&braid), vec![0; PIECE]);
            assert!((0..200).any(|_| pen.write_all(&some).is_err()) , "the writer hears of it");
            assert!(pen.read(&mut [0; 16]).is_err());
        });
    }
}
