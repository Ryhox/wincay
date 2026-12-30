//! The log the way people get to see it: how things are now, then the problems, then everything by day. The newest is
//! always on top.
use crate::entry::{Entry, MONTHS, Part};
use crate::file::{entries, is_problem};
use std::fmt::Write;
use windows::Win32::System::SystemInformation::GetLocalTime;

/// `now`: a few facts about this PC and the settings. `most`: the greatest number of characters.
pub fn view(raw: &str, now: &[(&'static str, Vec<Part>)], most: usize) -> String {
    let t = unsafe { GetLocalTime() };
    lay_out(raw, now, &format!("{:04}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay), most)
}

fn lay_out(raw: &str, now: &[(&'static str, Vec<Part>)], today: &str, most: usize) -> String {
    let mut all = entries(raw);
    // Two programs may have written in the wrong order.
    all.sort_by_key(|e| e.get(..19));
    all.reverse();
    let mut out = String::from("WINCAY PROBLEM LOG\n\n");
    for (name, parts) in now {
        let mut e = Entry::empty();
        for p in parts { e.part(p); }
        let _ = writeln!(out, "{:<10}{}", format!("{name}:"), e.text().trim_end());
    }
    out += "\nOnly on this PC. Song titles, file names, commands and window titles are never in here.\n";
    // The same problem is one line, however often it came up.
    let mut problems: Vec<(&str, u32)> = vec![];
    for e in all.iter().filter(|e| is_problem(e)) {
        match problems.iter_mut().find(|p| sentence(p.0) == sentence(e)) { Some(p) => p.1 += stands_for(e), None => problems.push((e, stands_for(e))) }
    }
    let _ = match problems.len() { 0 => write!(out, "\n\nNO PROBLEMS\n"), 1 => write!(out, "\n\n1 PROBLEM\n\n"), n => write!(out, "\n\n{n} PROBLEMS, newest first\n\n") };
    for (p, n) in problems.iter().take(20) {
        let _ = write!(out, "  {:<10}{}  {}", day(&p[..10], today, true), &p[11..16], sentence(p));
        // From the tenth time on the log no longer has every single one.
        let _ = match n { 1 => writeln!(out), 2..10 => writeln!(out, " ({n} times)"), n => writeln!(out, " (at least {n} times)") };
    }
    if problems.len() > 20 { let _ = writeln!(out, "  and {} older ones", problems.len() - 20); }
    out += "\n\nWHAT HAPPENED, newest first\n";
    let mut of = "";
    for e in &all {
        let mut one = String::new();
        if of != &e[..10] { of = &e[..10]; let _ = write!(one, "\n{}\n\n", day(of, today, false)); }
        let mut lines = e.lines();
        let first = lines.next().unwrap_or_default();
        let _ = writeln!(one, "  {}  {}{}", &first[11..19], if is_problem(e) { "PROBLEM  " } else { "" }, sentence(first));
        for l in lines { let _ = writeln!(one, "        {l}"); }
        if is_problem(e) { one += "\n"; }
        if out.chars().count() + one.chars().count() > most { let _ = writeln!(out, "\n  Older entries are left out."); break }
        out += &one;
    }
    out
}

/// The log only has the first time, the tenth, the hundredth: the tenth stands for the nine since the first.
fn stands_for(entry: &str) -> u32 {
    let n = entry.split_once("How often: ").and_then(|(_, n)| n.split(' ').next()?.parse().ok()).unwrap_or(1u32);
    n - n / 10
}

/// What stands behind the date and the kind. The cards are what people mean by Wincay, so only others are named.
fn sentence(entry: &str) -> &str { let s = entry.lines().next().unwrap_or_default().get(22..).unwrap_or_default(); ["Cards: ", "Windows: "].iter().find_map(|p| s.strip_prefix(p)).unwrap_or(s) }

fn day(date: &str, today: &str, short: bool) -> String {
    let month = date[5..7].parse::<usize>().ok().and_then(|m| MONTHS.get(m.wrapping_sub(1))).copied().unwrap_or("?");
    let number = date[8..10].trim_start_matches('0');
    match (date == today, short) {
        (true, true) => "Today".into(),
        (true, false) => format!("Today, {number} {month}"),
        (_, true) => format!("{number} {}", &month[..month.len().min(3)]),
        (_, false) => format!("{number} {month} {}", &date[..4]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RAW: &str = "2026-12-29 10:00:00   Cards: Started, version 0.1.0\n2026-12-29 10:05:00 ! Cards: The timer window could not be opened\n    Windows says: No (0x80070005)\n2026-12-30 09:00:00   Settings: Opened\n";

    #[test]
    fn problems_first_then_every_day_newest_on_top() {
        let v = lay_out(RAW, &[("Version", vec!["0.1.0".into()])], "2026-12-30", 60_000);
        let at = |t: &str| v.find(t).unwrap_or_else(|| panic!("{t} is missing in\n{v}"));
        let order = ["Version:  0.1.0\n", "1 PROBLEM\n", "  29 Dec    10:05  The timer window could not be opened\n", "Today, 30 December\n", "  09:00:00  Settings: Opened\n", "29 December 2026\n", "  10:05:00  PROBLEM  The timer", "            Windows says: No (0x80070005)\n", "  10:00:00  Started, version 0.1.0\n"].map(at);
        assert!(order.is_sorted(), "{v}");
    }

    #[test]
    fn the_same_problem_is_one_line_with_a_count() {
        let one = |s: u32, n: &str| format!("2026-12-30 09:00:{s:02} ! Cards: No window\n{n}");
        let raw = [one(1, ""), one(2, "    How often: 10 times since the start\n"), one(3, "    How often: 100 times since the start\n")].concat();
        let v = lay_out(&raw, &[], "2026-12-30", 60_000);
        assert!(v.contains("1 PROBLEM\n") && v.contains("No window (at least 100 times)\n"), "{v}");
    }

    #[test]
    fn fits_into_a_report_and_survives_nonsense() {
        let long = RAW.repeat(2000);
        let v = lay_out(&long, &[], "2026-12-30", 60_000);
        assert!(v.chars().count() <= 60_100 && v.contains("Older entries are left out"));
        assert!(lay_out("", &[], "2026-12-30", 60_000).contains("NO PROBLEMS"));
        for bad in ["1\n", "2026\n    x\n", "€€€ 1\n9é\n"] { lay_out(bad, &[], "2026-12-30", 60_000); }
    }
}
