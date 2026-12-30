//! Versions like 1.4.2.
use std::fmt;
use std::str::FromStr;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version([u16; 3]);

impl From<Version> for journal::Part { fn from(v: Version) -> Self { Self::Version(v.0) } }

impl FromStr for Version {
    type Err = ();
    fn from_str(s: &str) -> Result<Self, ()> {
        let mut parts = s.split('.').map(|p| if p.is_empty() || p.len() > 5 || !p.bytes().all(|b| b.is_ascii_digit()) { Err(()) } else { p.parse().map_err(|_| ()) });
        let mut next = || parts.next().unwrap_or(Err(()));
        let v = Self([next()?, next()?, next()?]);
        if parts.next().is_some() { Err(()) } else { Ok(v) }
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result { let [a, b, c] = self.0; write!(f, "{a}.{b}.{c}") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn they_count_by_number_and_not_by_letter() {
        let v = |s: &str| s.parse::<Version>();
        assert!(v("0.10.0") > v("0.9.9") && v("1.0.0") > v("0.99.99") && v("0.1.1") > v("0.1.0"));
        assert_eq!(v("1.20.3").unwrap().to_string(), "1.20.3");
        for bad in ["", "1", "1.2", "1.2.3.4", "1.2.x", "1.2.-3", "+1.2.3", "1..2", "1.2.99999", "v1.2.3"] { assert!(v(bad).is_err(), "{bad}"); }
    }
}
