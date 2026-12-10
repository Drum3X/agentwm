use std::{
    collections::VecDeque,
    fs,
    io::{self, BufRead, Write},
    os::unix::fs::OpenOptionsExt,
    path::PathBuf,
};

use agentwm_ipc::LogEntry;

/// What an agent did: the latest entries in memory, and every entry as a JSON line in a file,
/// which moves to `<file>.1` once it grows past a limit.
pub struct ActionLog {
    file: Option<PathBuf>,
    recent: VecDeque<LogEntry>,
    keep: usize,
    max_file_bytes: u64,
}

impl ActionLog {
    pub const KEEP: usize = 1000;
    pub const MAX_FILE_BYTES: u64 = 8 << 20;

    /// A log written to `file` when given, starting with the last entries already in it.
    pub fn open(file: Option<PathBuf>) -> ActionLog {
        ActionLog::with_limits(file, Self::KEEP, Self::MAX_FILE_BYTES)
    }

    pub fn with_limits(file: Option<PathBuf>, keep: usize, max_file_bytes: u64) -> ActionLog {
        let mut log = ActionLog {
            file,
            recent: VecDeque::new(),
            keep: keep.max(1),
            max_file_bytes,
        };
        if let Some(f) = log.file.as_ref().and_then(|p| fs::File::open(p).ok()) {
            for line in io::BufReader::new(f).lines().map_while(Result::ok) {
                if let Ok(entry) = serde_json::from_str(&line) {
                    log.remember(entry);
                }
            }
        }
        log
    }

    fn remember(&mut self, entry: LogEntry) {
        self.recent.push_back(entry);
        while self.recent.len() > self.keep {
            self.recent.pop_front();
        }
    }

    /// Adds an entry. It stays in memory even when the file cannot be written.
    pub fn push(&mut self, entry: LogEntry) -> io::Result<()> {
        self.remember(entry.clone());
        let Some(path) = &self.file else {
            return Ok(());
        };
        if fs::metadata(path).is_ok_and(|m| m.len() >= self.max_file_bytes) {
            let mut old = path.clone().into_os_string();
            old.push(".1");
            fs::rename(path, old)?;
        }
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let mut line = serde_json::to_vec(&entry)?;
        line.push(b'\n');
        fs::OpenOptions::new()
            .create(true)
            .append(true)
            .mode(0o600)
            .open(path)?
            .write_all(&line)
    }

    /// The last `limit` entries, oldest first.
    pub fn recent(&self, limit: usize) -> Vec<LogEntry> {
        let skip = self.recent.len().saturating_sub(limit);
        self.recent.iter().skip(skip).cloned().collect()
    }
}

/// `text` cut to at most `max` characters, with … where it was cut.
pub fn shorten(text: &str, max: usize) -> String {
    match text.char_indices().nth(max.saturating_sub(1)) {
        Some((end, _)) if text[end..].chars().nth(1).is_some() => format!("{}…", &text[..end]),
        _ => text.to_string(),
    }
}

/// The entry for one tool call: the window it named, its other arguments as short JSON and
/// the start of its reply. The time is left for the compositor.
pub fn entry_for(
    tool: &str,
    args: Option<&serde_json::Map<String, serde_json::Value>>,
    ok: bool,
    result: &str,
) -> LogEntry {
    let mut args = args.cloned().unwrap_or_default();
    let window = args.remove("window").and_then(|w| w.as_u64());
    let detail = if args.is_empty() {
        String::new()
    } else {
        serde_json::Value::Object(args).to_string()
    };
    LogEntry {
        time_ms: 0,
        tool: tool.to_string(),
        window,
        detail: shorten(&detail, 300),
        ok,
        result: shorten(result, 300),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(tool: &str) -> LogEntry {
        entry_for(tool, None, true, "fine")
    }

    fn dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("agentwm-log-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn keeps_the_latest_entries_in_order() {
        let mut log = ActionLog::with_limits(None, 3, 1 << 20);
        for tool in ["a", "b", "c", "d"] {
            log.push(entry(tool)).unwrap();
        }
        let tools = |v: Vec<LogEntry>| v.into_iter().map(|e| e.tool).collect::<Vec<_>>();
        assert_eq!(tools(log.recent(10)), ["b", "c", "d"]);
        assert_eq!(tools(log.recent(2)), ["c", "d"]);
        assert!(log.recent(0).is_empty());
    }

    #[test]
    fn the_file_outlives_the_log_and_moves_aside_when_full() {
        let dir = dir("file");
        let path = dir.join("agents/claude.jsonl");
        let mut log = ActionLog::with_limits(Some(path.clone()), 100, 100);
        for tool in ["one", "two", "three"] {
            log.push(entry(tool)).unwrap();
        }
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        let rotated = dir.join("agents/claude.jsonl.1");
        assert!(rotated.exists(), "two entries pass 100 bytes");
        fs::write(&rotated, "not json\n").unwrap();
        let mut lines = fs::read_to_string(&path).unwrap();
        lines.push_str("broken line\n");
        fs::write(&path, lines).unwrap();
        let again = ActionLog::with_limits(Some(path), 100, 100);
        let tools: Vec<_> = again.recent(10).into_iter().map(|e| e.tool).collect();
        assert_eq!(tools, ["three"]);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_file_that_cannot_be_written_keeps_entries_in_memory() {
        let dir = dir("unwritable");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("file"), "").unwrap();
        let mut log = ActionLog::open(Some(dir.join("file/claude.jsonl")));
        assert!(log.push(entry("a")).is_err());
        assert_eq!(log.recent(5).len(), 1);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn entries_name_the_window_and_shorten_the_rest() {
        let args = serde_json::json!({ "window": 7, "x": 3, "text": "ğ".repeat(400) });
        let e = entry_for("type_text", args.as_object(), false, &"x".repeat(500));
        assert_eq!(e.window, Some(7));
        assert!(!e.detail.contains("window"));
        assert!(e.detail.starts_with("{\"text\":\"ğğ"));
        assert_eq!(e.detail.chars().count(), 300);
        assert!(e.detail.ends_with('…'));
        assert_eq!(e.result.chars().count(), 300);
        assert!(!e.ok);
        let e = entry_for("list_windows", Some(&serde_json::Map::new()), true, "[]");
        assert_eq!(
            (e.window, e.detail.as_str(), e.result.as_str()),
            (None, "", "[]")
        );
    }

    #[test]
    fn shorten_cuts_by_characters() {
        assert_eq!(shorten("abc", 3), "abc");
        assert_eq!(shorten("abcd", 3), "ab…");
        assert_eq!(shorten("ığüş", 3), "ığ…");
        assert_eq!(shorten("", 3), "");
    }
}
