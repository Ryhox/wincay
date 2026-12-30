//! Claude Code starts this on every event and hands it the details. It passes them on to the cards and ends.
//! Only a request waits, until the user has answered it on the card. Whatever goes wrong here, Claude Code must
//! go on as if we did not exist: no error, and it asks in the terminal as usual.
// Not a console program, so no window can ever flash up. The input and output Claude Code connects still work.
#![windows_subsystem = "windows"]
use claude::line::{self, Answer};
use claude::report::{Event, Report};
use std::io::Read;
use std::time::{SystemTime, UNIX_EPOCH};

fn main() {
    update::answer_if_asked();
    journal::open("Line to Claude Code");
    let _ = pass_on();
}

fn pass_on() -> Option<()> {
    let at = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_millis() as u64;
    let mut json = String::new();
    std::io::stdin().lock().read_to_string(&mut json).ok()?;
    // Claude Code tells us its process, but does not document it. It also starts us itself, without a shell between.
    let pid = std::env::var("CLAUDE_PID").ok().and_then(|p| p.parse().ok()).or_else(line::parent)?;
    let report = Report::read(&json, pid, at)?;
    // This time we are the status line, which shows whatever we print. It has no use for the cards.
    if let Event::Plan(usage) = &report.event { println!("{}", usage.line(at / 1000)); }
    let cards = std::env::current_exe().ok()?.with_file_name("wincay.exe");
    let decision = match line::call(&line::name(), &cards, &report, matches!(report.event, Event::Wants(_)))? {
        Answer::Allow => serde_json::json!({ "behavior": "allow" }),
        Answer::Deny => serde_json::json!({ "behavior": "deny", "message": "The user said no." }),
        Answer::Terminal => return None,
    };
    println!("{}", serde_json::json!({ "hookSpecificOutput": { "hookEventName": "PermissionRequest", "decision": decision } }));
    Some(())
}
