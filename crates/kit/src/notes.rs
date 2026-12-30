//! What the cards behind the front one have to tell, and which of it the sign beside or below the card shows. Plain
//! logic, no Windows calls.
use crate::settings::Rgb;
use crate::song::Picture;
use crate::turn::Which;
use std::sync::Arc;

/// The higher, the more it matters.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Tells {
    /// It goes on by itself.
    Runs,
    /// Something has happened that the user has not seen yet.
    News,
    /// It cannot go on without the user.
    Calls,
}

/// What stands for a card in the sign.
#[derive(Clone)]
pub enum Ink { Logo, Glyph(&'static str), Picture(Arc<Picture>) }

impl PartialEq for Ink {
    fn eq(&self, o: &Self) -> bool { match (self, o) { (Self::Logo, Self::Logo) => true, (Self::Glyph(a), Self::Glyph(b)) => a == b, (Self::Picture(a), Self::Picture(b)) => Arc::ptr_eq(a, b), _ => false } }
}

#[derive(Clone, PartialEq)]
pub struct Note {
    pub who: Which,
    pub tells: Tells,
    /// How much of it is done, or used up. None: nobody knows, or there is nothing to count.
    pub share: Option<f32>,
    /// It has ended well, so it gets a check mark.
    pub good: bool,
    /// Of the ring or the line.
    pub color: Rgb,
    pub ink: Ink,
    pub tint: Rgb,
}

impl Note {
    /// How far the ring is closed. What has happened closes it, unless there is something to count.
    pub fn closed(&self) -> f32 { self.share.unwrap_or(if self.tells == Tells::Runs { 0.0 } else { 1.0 }) }
    /// The same thing as before, only a little further.
    pub fn goes_on(&self, before: &Self) -> bool { (self.who, self.tells) == (before.who, before.tells) }
}

/// Puts what matters most first. Otherwise the order stays.
pub fn sorted(mut all: Vec<Note>) -> Vec<Note> {
    all.sort_by_key(|n| std::cmp::Reverse(n.tells));
    all
}

/// Two that are both over are shown together. As long as one of them still runs, only the first one is.
pub fn pair(all: &[Note]) -> Option<&Note> { all.get(1).filter(|_| all.iter().all(|n| n.tells != Tells::Runs)) }

#[cfg(test)]
mod tests {
    use super::*;

    fn note(who: Which, tells: Tells) -> Note { Note { who, tells, share: None, good: false, color: Rgb([0; 3]), ink: Ink::Logo, tint: Rgb([0; 3]) } }

    #[test]
    fn what_needs_the_user_comes_first() {
        let all = sorted(vec![note(Which::Timer, Tells::Runs), note(Which::Downloads, Tells::News), note(Which::Claude, Tells::Calls)]);
        assert_eq!(all.iter().map(|n| n.who).collect::<Vec<_>>(), [Which::Claude, Which::Downloads, Which::Timer]);
    }

    #[test]
    fn two_are_shown_together_only_when_nothing_runs_any_more() {
        let two = |a, b| sorted(vec![note(Which::Claude, a), note(Which::Downloads, b)]);
        assert_eq!(pair(&two(Tells::News, Tells::News)).map(|n| n.who), Some(Which::Downloads));
        assert!(pair(&two(Tells::Runs, Tells::News)).is_none());
        assert!(pair(&two(Tells::Runs, Tells::Runs)).is_none());
        assert!(pair(&two(Tells::News, Tells::News)[..1]).is_none());
    }

    #[test]
    fn news_closes_the_ring() {
        assert_eq!(note(Which::Claude, Tells::News).closed(), 1.0);
        assert_eq!(note(Which::Claude, Tells::Runs).closed(), 0.0);
        assert_eq!(Note { share: Some(0.85), ..note(Which::Claude, Tells::News) }.closed(), 0.85, "almost at the limit shows how much is used");
    }
}
