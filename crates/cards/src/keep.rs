//! Writes small files on another thread, because the window thread must never wait for a disk (see guard.rs).
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// One file. Of several texts that are written at almost the same time, the newest one stays.
pub struct Keep { file: PathBuf, newest: Arc<AtomicU64>, one: Arc<Mutex<()>> }

impl Keep {
    pub fn new(file: PathBuf) -> Self { Self { file, newest: Arc::default(), one: Arc::default() } }

    pub fn read(&self) -> String { std::fs::read_to_string(&self.file).unwrap_or_default() }

    pub fn write(&self, text: String) -> std::thread::JoinHandle<()> {
        let (file, newest, one) = (self.file.clone(), self.newest.clone(), self.one.clone());
        let mine = newest.fetch_add(1, Ordering::SeqCst) + 1;
        std::thread::spawn(move || {
            let _only = one.lock();
            if newest.load(Ordering::SeqCst) == mine { let _ = std::fs::write(file, text); }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_text_stays() {
        let k = Keep::new(std::env::temp_dir().join(format!("wincay-keep-{}", std::process::id())));
        assert_eq!(k.read(), "", "no file yet");
        let all: Vec<_> = (0..50).map(|n| k.write(n.to_string())).collect();
        for t in all { t.join().unwrap(); }
        assert_eq!(k.read(), "49");
        std::fs::remove_file(&k.file).unwrap();
    }
}
