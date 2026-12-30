//! Remembers for every monitor which card the user put in front there, also after a game and a restart.
use crate::keep::Keep;
use kit::settings::Id;
use kit::stack::Which;

pub struct Fronts { file: Keep, all: Vec<(Id, Which)> }

impl Fronts {
    pub fn load(file: Keep) -> Self { Self { all: read(&file.read()), file } }

    pub fn get(&self, on: Id) -> Option<Which> { self.all.iter().find(|(id, _)| *id == on).map(|e| e.1) }

    pub fn set(&mut self, on: Id, w: Which) {
        if self.get(on) == Some(w) { return }
        self.all.retain(|(id, _)| *id != on);
        self.all.push((on, w));
        self.file.write(write(&self.all));
    }
}

/// One line per monitor, for example "00c0ffee00c0ffee claude".
fn read(text: &str) -> Vec<(Id, Which)> {
    text.lines().filter_map(|l| {
        let (id, card) = l.split_once(' ')?;
        Some((Id::try_from(id.to_string()).ok()?, Which::ALL.into_iter().find(|w| name(*w) == card)?))
    }).collect()
}

fn write(all: &[(Id, Which)]) -> String { all.iter().map(|(id, w)| format!("{} {}\n", String::from(*id), name(*w))).collect() }

fn name(w: Which) -> &'static str { match w { Which::Music => "music", Which::Claude => "claude", Which::Timer => "timer", Which::Downloads => "downloads", Which::Phone => "phone" } }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_monitor_keeps_its_own_card() {
        let all = vec![(Id(7), Which::Claude), (Id(u64::MAX), Which::Music), (Id(9), Which::Timer)];
        assert_eq!(read(&write(&all)), all);
        assert_eq!(read("nonsense\n0000000000000007 claude\nxyz music\n0000000000000008 radio\n"), all[..1], "a damaged line does no harm");
    }
}
