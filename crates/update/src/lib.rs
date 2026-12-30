//! Everything about updates. A release has a signed list of its files (`update.txt`) and the files themselves in one
//! piece (`update.bin`). Nothing is used whose signature is not ours, and a new version has to prove that it runs on
//! this PC before anything is swapped.
pub mod key;
pub mod list;
pub mod stage;
pub mod swap;
pub mod told;
pub mod version;
pub mod web;

use std::path::{Path, PathBuf};
use version::Version;

/// Where releases are.
pub const RELEASES: &str = "https://github.com/Ryhox/wincay/releases";
/// The program that does it. It lies beside the others.
pub const PROGRAM: &str = "wincay-update.exe";
/// The cards, and the settings.
pub const CARDS: &str = "wincay.exe";
pub const SETTINGS: &str = "wincay-settings.exe";

/// Where the setup puts us into Windows' list of apps. The number is the one in `setup/wincay.iss`.
const LISTED: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\{9C5A7B0E-5D1C-4E0B-9A53-6D0B2C6E41F7}_is1";

/// What a program ends with when it is only asked whether it runs at all.
pub const ALIVE: i32 = 87;

/// The first thing every one of our programs does: after an update each of them is tried out like this.
pub fn answer_if_asked() { if std::env::args().nth(1).as_deref() == Some("alive") { std::process::exit(ALIVE) } }

/// The version of this program.
pub fn own() -> Version {
    #[cfg(feature = "probe")]
    if let Some(v) = std::env::var("WINCAY_TEST_VERSION").ok().and_then(|v| v.parse().ok()) { return v }
    env!("CARGO_PKG_VERSION").parse().unwrap_or_default()
}

/// The folder our programs lie in.
pub fn home() -> Option<PathBuf> { std::env::current_exe().ok()?.parent().map(Path::to_path_buf) }

/// Only a copy that the setup has put there is swapped. Its uninstaller lies beside it.
pub fn is_installed(home: &Path) -> bool { home.join("unins000.exe").is_file() }
