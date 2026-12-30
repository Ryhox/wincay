//! What the update program tells the settings while it works, one line each, and how it ends.
use crate::version::Version;
use std::fmt;
use std::str::FromStr;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Told {
    /// There is nothing newer.
    Newest,
    /// This version is out. So much of it is here, in percent.
    Loading(Version, u8),
    /// It is here and runs on this PC.
    Ready(Version),
    /// It is out, but this copy was not made by the setup, so the user has to get it.
    Apart(Version),
    /// Windows or a virus scanner does not let it run, or it did not start. The old one stays.
    Refused(Version),
    Failed(Why),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Why {
    /// GitHub does not answer.
    Offline,
    /// It is not from us, or was damaged on the way.
    Foreign,
    /// The files cannot be written here.
    Disk,
    /// Another one is at it.
    Busy,
}

const WHY: [(Why, &str); 4] = [(Why::Offline, "offline"), (Why::Foreign, "foreign"), (Why::Disk, "disk"), (Why::Busy, "busy")];

impl Told {
    /// What the program ends with. The cards only look at this.
    pub fn code(self) -> i32 { match self { Self::Newest => 0, Self::Ready(_) => 10, Self::Failed(Why::Offline) => 2, _ => 3 } }
}

impl fmt::Display for Told {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Newest => write!(f, "newest"),
            Self::Loading(v, n) => write!(f, "loading {v} {n}"),
            Self::Ready(v) => write!(f, "ready {v}"),
            Self::Apart(v) => write!(f, "apart {v}"),
            Self::Refused(v) => write!(f, "refused {v}"),
            Self::Failed(w) => write!(f, "failed {}", WHY.iter().find(|x| x.0 == *w).map_or("", |x| x.1)),
        }
    }
}

impl FromStr for Told {
    type Err = ();
    fn from_str(s: &str) -> Result<Self, ()> {
        let words: Vec<&str> = s.split_whitespace().collect();
        let v = || words.get(1).ok_or(())?.parse::<Version>();
        Ok(match *words.first().ok_or(())? {
            "newest" => Self::Newest,
            "loading" => Self::Loading(v()?, words.get(2).ok_or(())?.parse().map_err(|_| ())?),
            "ready" => Self::Ready(v()?),
            "apart" => Self::Apart(v()?),
            "refused" => Self::Refused(v()?),
            "failed" => Self::Failed(WHY.iter().find(|x| Some(&x.1) == words.get(1)).ok_or(())?.0),
            _ => return Err(()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_line_can_be_read_again() {
        let v = "0.2.0".parse().unwrap();
        for t in [Told::Newest, Told::Loading(v, 43), Told::Ready(v), Told::Apart(v), Told::Refused(v)].into_iter().chain(WHY.map(|w| Told::Failed(w.0))) { assert_eq!(t.to_string().parse(), Ok(t)); }
        for bad in ["", "ready", "ready x", "loading 0.2.0", "failed", "failed maybe"] { assert_eq!(bad.parse::<Told>(), Err(())); }
    }
}
