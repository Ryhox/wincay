//! Finds settings by the words people use for them. Plain logic, no Windows calls.

/// How well a query fits a setting. None: not at all. Every word of the query has to be found.
pub fn score(query: &str, title: &str, also: &str) -> Option<u32> {
    let (title, also) = (title.to_lowercase(), also.to_lowercase());
    let words = |s: &str| s.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_string).collect::<Vec<_>>();
    let (names, others) = (words(&title), words(&also));
    let wanted = words(&query.to_lowercase());
    if wanted.is_empty() { return None }
    wanted.iter().map(|q| {
        let best = |list: &[String], full: u32| list.iter().filter_map(|w| fit(q, w, full)).max();
        best(&names, 100).max(best(&others, 60))
    }).sum::<Option<u32>>()
}

fn fit(q: &str, word: &str, full: u32) -> Option<u32> {
    if word == q { return Some(full) }
    if word.starts_with(q) { return Some(full - 10) }
    let long = q.chars().count();
    // In the middle of a word it is often chance, like "ring" in "during".
    if long >= 3 && word.contains(q) { return Some(full - 45) }
    // One typing mistake in longer words, also while the word is not finished yet.
    let start: String = word.chars().take(long).collect();
    (long >= 4 && (one_off(q, word) || one_off(q, &start))).then_some(full - 40)
}

/// Same word except for one wrong, missing, extra or swapped letter.
fn one_off(a: &str, b: &str) -> bool {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let front = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let (a, b) = (&a[front..], &b[front..]);
    match (a.len() as i32) - (b.len() as i32) {
        0 => a.len() <= 1 || a[1..] == b[1..] || (a[0] == b[1] && a[1] == b[0] && a[2..] == b[2..]),
        1 => a[1..] == *b,
        -1 => *a == b[1..],
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_names_other_words_and_beginnings() {
        assert!(score("back", "Background", "colour cover").is_some());
        assert!(score("player", "Music", "song player media").is_some());
        assert!(score("screen", "Monitors", "screen display").is_some());
        assert!(score("volume", "Monitors", "screen display").is_none());
        assert!(score("  ", "Monitors", "").is_none());
    }

    #[test]
    fn the_name_wins_over_other_words() {
        assert!(score("cover", "Cover", "") > score("cover", "Background", "cover"));
        assert!(score("ring", "During", "") < score("ring", "When it is over", "ring"));
    }

    #[test]
    fn every_word_has_to_fit() {
        assert!(score("own colour", "Own colour", "").is_some());
        assert!(score("own monitor", "Own colour", "").is_none());
    }

    #[test]
    fn forgives_one_mistake() {
        for typo in ["backgruond", "bckground", "backgroundd", "backgronnd", "moniotr"] { assert!(score(typo, "Background", "monitor").is_some(), "{typo}"); }
        assert!(score("roundness", "Background", "").is_none());
    }
}
