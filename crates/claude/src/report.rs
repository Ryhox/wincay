//! What one hook call tells us, cut down to what the card shows. The hook program does the cutting, so that
//! whole files Claude writes never reach the program that is always running.
use crate::risk::{self, Risk};
use crate::usage::Usage;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Longest text we pass on, in characters. Whatever is longer cannot be judged in the taskbar.
const LONGEST: usize = 1000;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Report {
    pub session: String,
    /// The Claude Code process.
    pub pid: u32,
    /// When it happened, in milliseconds since 1970. Hooks run side by side, so reports can overtake each other.
    pub at: u64,
    pub folder: String,
    /// Only if the user named the session.
    pub title: Option<String>,
    /// It comes from a helper of the session and not from the session itself.
    pub helper: bool,
    pub event: Event,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Event {
    Started,
    Working,
    /// Uses a tool, in the words Claude gave it.
    Using(String),
    Wants(Request),
    /// A question or a plan, to be answered in the terminal.
    Question(String),
    /// Something that can only be answered in the terminal and that we know nothing more about.
    Needs,
    Finished { background: usize },
    Interrupted,
    Failed(Failure),
    /// The usage limit is over, but Claude waits for Enter.
    LimitOver,
    /// Claude will not go on by itself after the limit.
    LimitStays,
    /// The plan usage, straight from the last answer.
    Plan(Usage),
    Ended,
}

/// Claude wants to do something and asks first.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Request {
    pub action: Action,
    /// The command, the file or the address.
    pub detail: String,
    /// False if the detail was too long. Then nobody may allow it from the card.
    pub whole: bool,
    pub risk: Risk,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Action { Command, Change, Read, Page, Search, Tool(String) }

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Failure {
    /// The usage limit, or only a short brake. The plan usage tells which.
    Limit,
    Server,
    SignedOut,
    NotAllowed,
    OnHold,
    Payment,
    Other,
}

impl Report {
    /// Reads what Claude Code hands to a hook. None: nothing the card would show.
    pub fn read(json: &str, pid: u32, at: u64) -> Option<Self> {
        let v: Value = serde_json::from_str(json).ok()?;
        let text = |k: &str| v[k].as_str().unwrap_or_default();
        let list = |k: &str| v[k].as_array().map_or(0, Vec::len);
        let folder = text("cwd").to_string();
        let event = match text("hook_event_name") {
            // Not a hook but the status line, which runs after every answer.
            "" => Event::Plan(Usage::live(&v["rate_limits"])?),
            "SessionStart" => Event::Started,
            "SessionEnd" => Event::Ended,
            "UserPromptSubmit" | "PostToolUse" | "PostToolUseFailure" | "PreCompact" | "PostCompact" => Event::Working,
            "PreToolUse" => Event::Using(clean(v["tool_input"]["description"].as_str().unwrap_or_default()).0),
            "PermissionRequest" => match text("tool_name") {
                "AskUserQuestion" => Event::Question(clean(v["tool_input"]["questions"][0]["question"].as_str().unwrap_or_default()).0),
                "ExitPlanMode" => Event::Question(String::new()),
                tool => Event::Wants(Request::of(tool, &v["tool_input"], &folder)),
            },
            "Stop" => Event::Finished { background: list("background_tasks") + list("session_crons") },
            "Interrupt" => Event::Interrupted,
            "StopFailure" => Event::Failed(match text("error") {
                "rate_limit" => Failure::Limit,
                "server_error" => Failure::Server,
                "authentication_failed" | "cloud_credential_error" => Failure::SignedOut,
                "oauth_org_not_allowed" => Failure::NotAllowed,
                "account_on_hold" => Failure::OnHold,
                "billing_error" => Failure::Payment,
                _ => Failure::Other,
            }),
            "Notification" => match text("notification_type") {
                "permission_prompt" | "elicitation_dialog" | "elicitation_url_dialog" => Event::Needs,
                "elicitation_complete" | "elicitation_response" | "quota_auto_resume_fired" => Event::Working,
                "quota_auto_resume_stale" => Event::LimitOver,
                "quota_auto_resume_disabled" => Event::LimitStays,
                // Everything else is reported by another event as well, or by the session it is about.
                _ => return None,
            },
            _ => return None,
        };
        let title = v["session_title"].as_str().map(|t| clean(t).0).filter(|t| !t.is_empty());
        Some(Self { session: Some(text("session_id")).filter(|s| !s.is_empty())?.into(), pid, at, folder, title, helper: v["agent_id"].is_string(), event })
    }
}

impl Request {
    fn of(tool: &str, input: &Value, folder: &str) -> Self {
        let text = |k: &str| input[k].as_str().unwrap_or_default().to_string();
        let (action, raw) = match tool {
            "Bash" | "PowerShell" | "Monitor" => (Action::Command, text("command")),
            "Edit" | "Write" | "MultiEdit" => (Action::Change, text("file_path")),
            "NotebookEdit" => (Action::Change, text("notebook_path")),
            "Read" => (Action::Read, text("file_path")),
            "Glob" | "Grep" => (Action::Read, text("path")),
            "WebFetch" => (Action::Page, text("url")),
            "WebSearch" => (Action::Search, text("query")),
            _ => (Action::Tool(clean(&tool.trim_start_matches("mcp__").replace("__", ": ")).0), input.to_string()),
        };
        let (detail, whole) = clean(&raw);
        let risk = match &action {
            Action::Command => risk::command(&raw),
            Action::Change => risk::change(&raw, folder),
            Action::Read | Action::Page | Action::Search => Risk::Plain,
            Action::Tool(_) => Risk::Unknown,
        };
        // Nothing to show means that we did not understand the request.
        let (whole, risk) = if detail.is_empty() && !matches!(action, Action::Read) { (false, Risk::Unknown) } else { (whole, risk) };
        Self { action, detail, whole, risk }
    }
}

/// One line without anything that could hide or reorder text. False if something is missing or was hidden.
fn clean(s: &str) -> (String, bool) {
    let mut honest = true;
    let mut out = String::new();
    for (i, c) in s.trim().chars().enumerate() {
        if i == LONGEST { return (out, false) }
        match c {
            '\n' => out.push('↵'),
            '\r' => {}
            '\t' => out.push(' '),
            // Zero width, text direction, and fillers: they make a command look like another one.
            '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{206F}' | '\u{FEFF}' | '\u{00AD}' | '\u{115F}' | '\u{1160}' | '\u{3164}' | '\u{FFA0}' | '\u{E0000}'..='\u{E0FFF}' => { honest = false; out.push('\u{FFFD}') }
            c if c.is_control() => { honest = false; out.push('\u{FFFD}') }
            c => out.push(c),
        }
    }
    (out, honest)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(json: &str) -> Option<Event> { Report::read(json, 7, 1).map(|r| r.event) }

    /// Recorded from Claude Code 2.1.358 on 2026-12-27.
    #[test]
    fn a_recorded_request() {
        let r = Report::read(r#"{"session_id":"ea36","transcript_path":"x","cwd":"C:\\work","prompt_id":"4","permission_mode":"default","effort":{"level":"medium"},"model":"claude-haiku-5-5","hook_event_name":"PermissionRequest","tool_name":"Bash","tool_input":{"command":"mkdir probe-dir","description":"Create probe-dir directory"},"permission_suggestions":[]}"#, 7, 1).unwrap();
        assert_eq!((r.session.as_str(), r.folder.as_str(), r.helper), ("ea36", "C:\\work", false));
        assert_eq!(r.event, Event::Wants(Request { action: Action::Command, detail: "mkdir probe-dir".into(), whole: true, risk: Risk::Plain }));
    }

    #[test]
    fn finished_only_without_background_work() {
        assert_eq!(read(r#"{"session_id":"a","hook_event_name":"Stop","background_tasks":[],"session_crons":[]}"#), Some(Event::Finished { background: 0 }));
        assert_eq!(read(r#"{"session_id":"a","hook_event_name":"Stop","background_tasks":[{}],"session_crons":[{}]}"#), Some(Event::Finished { background: 2 }));
    }

    #[test]
    fn questions_and_plans_go_to_the_terminal() {
        assert_eq!(read(r#"{"session_id":"a","hook_event_name":"PermissionRequest","tool_name":"AskUserQuestion","tool_input":{"questions":[{"question":"Which one?"}]}}"#), Some(Event::Question("Which one?".into())));
        assert_eq!(read(r##"{"session_id":"a","hook_event_name":"PermissionRequest","tool_name":"ExitPlanMode","tool_input":{"plan":"# Plan"}}"##), Some(Event::Question(String::new())));
    }

    #[test]
    fn hidden_and_endless_text_is_noticed() {
        let request = |c: &str| match read(&serde_json::json!({"session_id":"a","hook_event_name":"PermissionRequest","tool_name":"Bash","tool_input":{"command":c}}).to_string()) { Some(Event::Wants(r)) => r, e => panic!("{e:?}") };
        assert!(!request("ls \u{202E}fdp.txt").whole);
        assert!(!request(&"a".repeat(LONGEST + 1)).whole);
        assert!(!request("").whole);
        assert_eq!(request("ls\r\npwd").detail, "ls↵pwd");
    }

    #[test]
    fn a_written_file_is_never_passed_on() {
        let r = Report::read(&serde_json::json!({"session_id":"a","cwd":"C:\\w","hook_event_name":"PermissionRequest","tool_name":"Write","tool_input":{"file_path":"C:\\w\\a.txt","content":"secret ".repeat(100_000)}}).to_string(), 7, 1).unwrap();
        let sent = serde_json::to_string(&r).unwrap();
        assert!(sent.len() < 400 && !sent.contains("secret"));
    }

    #[test]
    fn nonsense_is_ignored() {
        for s in ["", "{", "[]", "{}", r#"{"hook_event_name":"Stop"}"#, r#"{"session_id":"a","hook_event_name":"SomethingNew"}"#] { assert_eq!(read(s), None, "{s}"); }
    }
}
