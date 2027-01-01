//! Results of the chats (out\*.txt) to the clipboard or into Obsidian, with a tooltip by the mouse.
//!
//! out\clip-<id>.txt is a chat's answer; out\<id>-raw.txt the mod's fallback, the transcription as dictated. A
//! file still open by its writer waits for the next round.

use std::io::Read;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::{config, obsidian, umodo, util, win};

/// The file's text, or None while another process still has it open.
fn read_closed(path: &Path) -> Option<String> {
    let mut f = std::fs::OpenOptions::new().read(true).share_mode(0).open(path).ok()?;
    let mut bytes = Vec::new();
    f.read_to_end(&mut bytes).ok()?;
    let text = String::from_utf8_lossy(&bytes).into_owned();
    Some(text.trim_start_matches('\u{feff}').to_string())
}

pub fn pending() -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(config::out()) else { return Vec::new() };
    let mut v: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.is_file() && p.extension().is_some_and(|x| x == "txt")).collect();
    v.sort();
    v
}

/// What this chat writes is for a field of Umodo.
pub fn for_umodo(chat: &str) {
    let _ = std::fs::write(config::state().join(format!("{chat}.umodo")), "");
}

/// What was delivered: the tooltip text (none if Umodo's app has it), and the chat id it came from.
pub fn deliver(path: &Path) -> Option<(String, String)> {
    let name = win::file_name(path);
    let text = read_closed(path)?;
    let text = text.trim_matches(|c| c == ' ' || c == '\t' || c == '\r' || c == '\n').to_string();
    if text.is_empty() {
        let young = std::fs::metadata(path)
            .and_then(|m| m.modified())
            .map(|t| SystemTime::now().duration_since(t).unwrap_or_default() < Duration::from_secs(5))
            .unwrap_or(false);
        if !young {
            let _ = std::fs::remove_file(path);
        }
        return None;
    }
    std::fs::remove_file(path).ok()?;
    let raw = name.contains("-raw");
    let cid = name.trim_start_matches("clip-").trim_end_matches(".txt").trim_end_matches("-raw").to_string();
    let wanted = config::state().join(format!("{cid}.umodo"));
    if wanted.exists() {
        let _ = std::fs::remove_file(&wanted);
        // Without Umodo by now, it goes to the clipboard as ever.
        if umodo::there() {
            umodo::tell(serde_json::json!({"kind": "dictated", "text": text, "raw": raw}));
            return Some((String::new(), cid));
        }
    }
    let mut tip = util::wrap(&util::preview(&text, 200), 90);
    if raw {
        tip = format!("Mindoo couldn't work on it; as dictated:\n{tip}");
    }
    if config::state().join(format!("{cid}.target")).exists() {
        let where_ = obsidian::replace(&cid, &text);
        if where_ == "closed" {
            win::set_clipboard(&text);
            tip = format!("Obsidian isn't running: on the clipboard (the note gets it when Obsidian opens)\n{tip}");
        } else if !where_.is_empty() {
            tip = format!("{where_}\n{tip}");
        } else {
            win::set_clipboard(&text);
        }
    } else {
        win::set_clipboard(&text);
    }
    util::log(&format!("delivered {} characters from {name}", text.chars().count()));
    Some((tip, cid))
}
