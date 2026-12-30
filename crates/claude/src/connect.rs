//! Connects Claude Code with the cards: a few entries in Claude Code's own settings, and only those out again.
//! Everything else in that file belongs to the user and stays exactly where it is.
use serde_json::{Map, Value, json};
use std::io::{Error, ErrorKind, Result};
use std::path::{Path, PathBuf};

/// How our entries are recognised, wherever the program was installed when they were made.
const PROGRAM: &str = "claude-hook.exe";
/// Claude Code tells about these and goes on without waiting.
const TELLS: [&str; 9] = ["SessionStart", "UserPromptSubmit", "PreToolUse", "PostToolUse", "PostToolUseFailure", "Notification", "Stop", "StopFailure", "Interrupt"];
/// Seconds Claude Code waits for Allow or Deny. The question in the terminal is there the whole time.
const PATIENCE: u32 = 600;

/// The folder of Claude Code. None: it is not on this PC, or was never started.
pub(crate) fn folder() -> Option<PathBuf> {
    let own = std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from);
    own.or_else(|| Some(PathBuf::from(std::env::var_os("USERPROFILE")?).join(".claude"))).filter(|f| f.is_dir())
}

/// How much Claude Code tells us.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Want {
    /// What every session does.
    States,
    /// The plan usage after every answer as well. That takes a status line, so the terminal shows it too.
    Live,
}

pub fn installed() -> bool { folder().is_some() }

/// Somebody has signed in to Claude Code here. Without that nothing on this PC knows the plan usage. Only looks
/// whether the file is there, never into it.
pub fn signed_in() -> bool { folder().is_some_and(|f| f.join(".credentials.json").is_file()) }

pub fn is_on() -> bool { folder().and_then(|f| std::fs::read_to_string(f.join("settings.json")).ok()).is_some_and(|t| has_ours(&t)) }

/// Whether Claude Code starts exactly this program, and not another copy of it.
pub fn is_with(program: &Path) -> bool {
    let name = program.to_string_lossy().replace('\\', "/").to_lowercase();
    folder().and_then(|f| std::fs::read_to_string(f.join("settings.json")).ok()).is_some_and(|t| names(&t).any(|n| n == name))
}

/// None: takes our entries out. `program`: where claude-hook.exe is. `backup`: keeps the file as it was before the first change.
pub fn set(on: Option<Want>, program: &Path, backup: &Path) -> Result<()> {
    let file = folder().ok_or(Error::new(ErrorKind::NotFound, "no Claude Code"))?.join("settings.json");
    // Some people keep the real file elsewhere and only link to it.
    let file = file.canonicalize().unwrap_or(file);
    let old = match std::fs::read_to_string(&file) { Err(e) if e.kind() == ErrorKind::NotFound => String::new(), other => other? };
    let new = change(&old, on.map(|w| (program.to_string_lossy().replace('\\', "/"), w))).ok_or(Error::new(ErrorKind::InvalidData, "Claude Code's settings cannot be read"))?;
    if new == old { return Ok(()) }
    if !old.is_empty() && !has_ours(&old) { if let Some(d) = backup.parent() { std::fs::create_dir_all(d)?; } std::fs::write(backup, &old)?; }
    // Never half a file, even if the power fails.
    let part = file.with_extension("json.new");
    std::fs::write(&part, new)?;
    std::fs::rename(&part, &file).inspect_err(|_| { let _ = std::fs::remove_file(&part); })
}

fn ours(entry: &Value) -> bool { entry["command"].as_str().is_some_and(|c| c.replace('\\', "/").trim_matches('"').ends_with(&format!("/{PROGRAM}"))) }

/// The programs of our entries, in small letters.
fn names(text: &str) -> impl Iterator<Item = String> {
    let all: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).unwrap_or_default();
    let hooks: Vec<_> = all["hooks"].as_object().into_iter().flat_map(|h| h.values()).filter_map(Value::as_array).flatten().filter_map(|g| g["hooks"].as_array()).flatten().filter(|e| ours(e)).cloned().collect();
    hooks.into_iter().filter_map(|e| Some(e["command"].as_str()?.replace('\\', "/").trim_matches('"').to_lowercase()))
}

fn has_ours(text: &str) -> bool {
    let all: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).unwrap_or_default();
    all["hooks"].as_object().is_some_and(|h| h.values().filter_map(Value::as_array).flatten().filter_map(|g| g["hooks"].as_array()).flatten().any(ours))
}

/// The file with our entries for this program, or without any. None: it is not what we expect, so hands off.
fn change(text: &str, want: Option<(String, Want)>) -> Option<String> {
    let plain = text.trim_start_matches('\u{feff}');
    let mut all: Map<String, Value> = if plain.trim().is_empty() { Map::new() } else { serde_json::from_str(plain).ok()? };
    let before = all.clone();
    if let Some(hooks) = all.get_mut("hooks") {
        let hooks = hooks.as_object_mut()?;
        hooks.retain(|_, groups| {
            let Some(groups) = groups.as_array_mut() else { return true };
            let was = groups.len();
            groups.retain_mut(|g| {
                let Some(list) = g["hooks"].as_array_mut() else { return true };
                let was = list.len();
                list.retain(|h| !ours(h));
                !list.is_empty() || was == 0
            });
            !groups.is_empty() || was == 0
        });
        if hooks.is_empty() && before["hooks"].as_object().is_some_and(|h| !h.is_empty()) { all.shift_remove("hooks"); }
    }
    if all.get("statusLine").is_some_and(ours) { all.shift_remove("statusLine"); }
    if let Some((program, want)) = want {
        // Without arguments in a list Claude Code starts a shell for every event.
        let entry = |more: Value| { let mut e = json!({ "type": "command", "command": program, "args": [] }); e.as_object_mut()?.extend(more.as_object()?.clone()); Some(json!({ "hooks": [e] })) };
        let hooks = all.entry("hooks").or_insert_with(|| json!({})).as_object_mut()?;
        let mut put = |event: &str, more: Value| { hooks.entry(event).or_insert_with(|| json!([])).as_array_mut()?.push(entry(more)?); Some(()) };
        for event in TELLS { put(event, json!({ "async": true }))?; }
        put("PermissionRequest", json!({ "timeout": PATIENCE }))?;
        // Has to be told before Claude Code is gone.
        put("SessionEnd", json!({}))?;
        // The plan usage after every answer. Somebody else's status line stays.
        if want == Want::Live && !all.contains_key("statusLine") { all.insert("statusLine".into(), json!({ "type": "command", "command": program })); }
    }
    if all == before { return Some(text.into()) }
    let mut new = serde_json::to_string_pretty(&all).ok()?;
    if text.is_empty() || text.ends_with('\n') { new.push('\n'); }
    Some(new)
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXE: &str = "C:/Program Files/Cards/claude-hook.exe";
    fn at(program: &str) -> Option<(String, Want)> { Some((program.into(), Want::Live)) }
    /// With the user's own hook on the same event, an order that is not alphabetical, and a status line.
    const THEIRS: &str = r#"{
  "theme": "dark",
  "model": "opus",
  "hooks": {
    "Stop": [
      {
        "hooks": [
          {
            "type": "command",
            "command": "beep"
          }
        ]
      }
    ]
  },
  "statusLine": {
    "type": "command",
    "command": "mine.sh"
  }
}
"#;

    #[test]
    fn leaves_everything_else_exactly_as_it_was() {
        for text in [THEIRS, "{}", "{\n  \"model\": \"opus\"\n}"] {
            let on = change(text, at(EXE)).unwrap();
            assert!(has_ours(&on) && !has_ours(text));
            assert_eq!(change(&on, None).unwrap(), text);
        }
    }

    #[test]
    fn it_is_known_which_copy_is_connected() {
        let on = change(THEIRS, at("C:/Program Files/Cards/claude-hook.exe")).unwrap();
        assert!(names(&on).next().is_some() && names(&on).all(|n| n == "c:/program files/cards/claude-hook.exe"));
        assert_eq!((names(THEIRS).count(), names("").count()), (0, 0));
    }

    #[test]
    fn a_foreign_status_line_stays() {
        let v: Value = serde_json::from_str(&change(THEIRS, at(EXE)).unwrap()).unwrap();
        assert_eq!((v["statusLine"]["command"].as_str(), v["hooks"]["Stop"].as_array().unwrap().len()), (Some("mine.sh"), 2));
        let v: Value = serde_json::from_str(&change("", at(EXE)).unwrap()).unwrap();
        assert_eq!(v["statusLine"]["command"], EXE);
        let v: Value = serde_json::from_str(&change("", Some((EXE.into(), Want::States))).unwrap()).unwrap();
        assert!(v["statusLine"].is_null() && !v["hooks"].is_null(), "only if the user wants it");
    }

    #[test]
    fn twice_is_once_and_a_new_place_replaces_the_old_one() {
        let on = change(THEIRS, at(EXE)).unwrap();
        assert_eq!(change(&on, at(EXE)).unwrap(), on);
        let moved = change(&on, at("D:/x/claude-hook.exe")).unwrap();
        assert!(!moved.contains(EXE));
        assert_eq!(change(&moved, None).unwrap(), THEIRS);
    }

    #[test]
    fn hands_off_what_we_do_not_understand() {
        for bad in ["[]", "{ // a comment\n}", "{\"hooks\": 3}", "{\"hooks\": {\"Stop\": 1}}", "{\"a\": "] { assert_eq!(change(bad, at(EXE)), None, "{bad}"); }
    }

    /// Whoever waits must not be told in the background, and the end must be told in time.
    #[test]
    fn only_what_may_wait_waits() {
        let v: Value = serde_json::from_str(&change("", at(EXE)).unwrap()).unwrap();
        for (event, groups) in v["hooks"].as_object().unwrap() {
            let waits = matches!(event.as_str(), "PermissionRequest" | "SessionEnd");
            assert_eq!(groups[0]["hooks"][0]["async"].as_bool().unwrap_or(false), !waits, "{event}");
            assert!(groups[0]["matcher"].is_null(), "{event}");
        }
    }
}
