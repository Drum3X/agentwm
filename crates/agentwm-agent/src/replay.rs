//! Replays: each session of an agent kept as its actions with a picture of the agent's screen
//! after each, as numbered PNG files and a page that plays them back in a browser.
//!
//! A session is one run of agentwm. Its folder is made on the first action, so runs in which an
//! agent did nothing leave nothing behind; only the newest sessions of each agent are kept.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use agentwm_ipc::LogEntry;
use serde::Serialize;

/// Pictures kept per session; later actions are still listed, without one.
pub const MAX_FRAMES: usize = 3000;

pub struct Replay {
    /// The agent's folder, holding one folder per session.
    root: PathBuf,
    /// Name of this session's folder.
    session: String,
    /// Sessions of this agent kept, this one included.
    keep: usize,
    started: bool,
    steps: Vec<Step>,
    frames: usize,
    /// The content and file of the last picture, which unchanged screens point back to.
    last: Option<(u64, String)>,
}

#[derive(Serialize)]
struct Step {
    #[serde(flatten)]
    entry: LogEntry,
    frame: Option<String>,
}

/// A picture of the agent's screen: a fingerprint of its pixels and the PNG.
pub struct Frame {
    pub hash: u64,
    pub png: Vec<u8>,
}

impl Replay {
    /// A replay kept in `root` (the agent's folder) under `session`, keeping `keep` sessions.
    pub fn new(root: PathBuf, session: String, keep: usize) -> Replay {
        Replay {
            root,
            session,
            keep: keep.max(1),
            started: false,
            steps: Vec::new(),
            frames: 0,
            last: None,
        }
    }

    pub fn dir(&self) -> PathBuf {
        self.root.join(&self.session)
    }

    /// The page to watch this session in, once there is one.
    pub fn page(&self) -> Option<PathBuf> {
        self.started.then(|| self.dir().join("index.html"))
    }

    /// Whether the next action gets a picture.
    pub fn wants_frame(&self) -> bool {
        self.frames < MAX_FRAMES
    }

    /// Adds an action with the screen after it, and writes the page again.
    pub fn record(&mut self, entry: LogEntry, frame: Option<Frame>) -> io::Result<()> {
        if !self.started {
            fs::create_dir_all(self.dir())?;
            self.started = true;
            prune(&self.root, &self.session, self.keep)?;
        }
        let frame = match frame {
            Some(f) if self.last.as_ref().is_some_and(|(h, _)| *h == f.hash) => {
                self.last.as_ref().map(|(_, name)| name.clone())
            }
            Some(f) if self.wants_frame() => {
                let name = format!("{:05}.png", self.frames);
                fs::write(self.dir().join(&name), &f.png)?;
                self.frames += 1;
                self.last = Some((f.hash, name.clone()));
                Some(name)
            }
            _ => None,
        };
        self.steps.push(Step { entry, frame });
        let page = self.dir().join("index.html");
        let tmp = self.dir().join(".index.html.tmp");
        fs::write(&tmp, page_html(&self.steps))?;
        fs::rename(tmp, page)
    }
}

/// Removes the oldest session folders in `root` so that `keep` remain, never `current`.
fn prune(root: &Path, current: &str, keep: usize) -> io::Result<()> {
    let mut sessions: Vec<String> = fs::read_dir(root)?
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|name| name != current)
        .collect();
    sessions.sort();
    let extra = (sessions.len() + 1).saturating_sub(keep);
    for old in &sessions[..extra] {
        fs::remove_dir_all(root.join(old))?;
    }
    Ok(())
}

fn page_html(steps: &[Step]) -> String {
    let data = serde_json::to_string(steps)
        .expect("steps serialize")
        .replace("</", "<\\/");
    PAGE.replace("/*STEPS*/[]", &data)
}

const PAGE: &str = r#"<!DOCTYPE html>
<html lang="tr">
<head>
<meta charset="utf-8">
<title>agentwm: ajan oturumu</title>
<style>
  body { margin: 0; font: 14px system-ui, sans-serif; background: #1e1e2e; color: #cdd6f4;
         display: grid; grid-template-columns: 1fr 360px; height: 100vh; }
  main { display: flex; flex-direction: column; padding: 12px; gap: 8px; min-width: 0; }
  #screen { flex: 1; min-height: 0; display: flex; align-items: center; justify-content: center;
            background: #11111b; border-radius: 8px; }
  #screen img { max-width: 100%; max-height: 100%; }
  #now { font-family: monospace; white-space: pre-wrap; word-break: break-word; }
  .bar { display: flex; gap: 8px; align-items: center; }
  input[type=range] { flex: 1; }
  button { background: #313244; color: inherit; border: 0; border-radius: 6px; padding: 6px 12px; }
  ol { margin: 0; padding: 8px 8px 8px 40px; overflow-y: auto; background: #181825; }
  li { padding: 3px 4px; cursor: pointer; font-family: monospace; font-size: 12px; }
  li.on { background: #45475a; border-radius: 4px; }
  .fail { color: #f38ba8; }
</style>
</head>
<body>
<main>
  <div id="screen"><img id="frame" alt=""></div>
  <div class="bar">
    <button id="play">Oynat</button>
    <input id="seek" type="range" min="0" value="0">
    <span id="count"></span>
  </div>
  <div id="now"></div>
</main>
<ol id="list"></ol>
<script id="steps" type="application/json">/*STEPS*/[]</script>
<script>
const steps = JSON.parse(document.getElementById("steps").textContent);
const frame = document.getElementById("frame"), seek = document.getElementById("seek");
const list = document.getElementById("list"), now = document.getElementById("now");
const count = document.getElementById("count"), play = document.getElementById("play");
seek.max = Math.max(steps.length - 1, 0);
const time = ms => new Date(ms).toLocaleTimeString();
steps.forEach((s, i) => {
  const li = document.createElement("li");
  li.textContent = `${time(s.time_ms)} ${s.tool}${s.window ? " #" + s.window : ""}`;
  if (!s.ok) li.className = "fail";
  li.onclick = () => show(i);
  list.appendChild(li);
});
let at = 0, timer = null;
function show(i) {
  if (!steps.length) { now.textContent = "Bu oturumda kayıtlı işlem yok."; return; }
  at = Math.min(Math.max(i, 0), steps.length - 1);
  const s = steps[at];
  let picture = null;
  for (let j = at; j >= 0 && !picture; j--) picture = steps[j].frame;
  if (picture) frame.src = picture;
  seek.value = at;
  count.textContent = `${at + 1} / ${steps.length}`;
  now.textContent = `${time(s.time_ms)}  ${s.ok ? "" : "HATA  "}${s.tool}` +
    `${s.window ? "  pencere " + s.window : ""}\n${s.detail || ""}\n→ ${s.result || ""}`;
  list.querySelectorAll("li").forEach((li, k) => li.classList.toggle("on", k === at));
  list.children[at].scrollIntoView({ block: "nearest" });
}
seek.oninput = () => show(+seek.value);
play.onclick = () => {
  if (timer) { clearInterval(timer); timer = null; play.textContent = "Oynat"; return; }
  if (at >= steps.length - 1) show(0);
  play.textContent = "Durdur";
  timer = setInterval(() => {
    if (at >= steps.length - 1) { play.click(); return; }
    show(at + 1);
  }, 700);
};
document.onkeydown = e => {
  if (e.key === "ArrowRight") show(at + 1);
  if (e.key === "ArrowLeft") show(at - 1);
  if (e.key === " ") { e.preventDefault(); play.click(); }
};
show(0);
</script>
</body>
</html>
"#;

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(tool: &str) -> LogEntry {
        LogEntry {
            time_ms: 1,
            tool: tool.into(),
            window: None,
            detail: "</script><b>".into(),
            ok: true,
            result: String::new(),
        }
    }

    fn frame(hash: u64) -> Option<Frame> {
        Some(Frame {
            hash,
            png: vec![hash as u8],
        })
    }

    fn root(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("agentwm-replay-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn a_session_keeps_each_new_picture_once_and_a_page_to_play_them() {
        let root = root("frames");
        let mut r = Replay::new(root.clone(), "100".into(), 3);
        assert!(r.page().is_none());
        assert!(!root.exists(), "nothing is written before the first action");
        r.record(entry("click"), frame(7)).unwrap();
        r.record(entry("screenshot"), frame(7)).unwrap();
        r.record(entry("type_text"), frame(9)).unwrap();
        r.record(entry("notify_user"), None).unwrap();
        let mut files: Vec<_> = fs::read_dir(r.dir())
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        files.sort();
        assert_eq!(files, ["00000.png", "00001.png", "index.html"]);
        let page = fs::read_to_string(r.page().unwrap()).unwrap();
        assert!(page.contains(r#""frame":"00000.png""#), "{page}");
        assert_eq!(page.matches(r#""frame":"00000.png""#).count(), 2);
        assert!(page.contains(r#""frame":null"#));
        assert!(
            !page.contains("</script><b>"),
            "action text cannot end the script"
        );
        assert!(page.contains(r#"<\/script><b>"#));
    }

    #[test]
    fn only_the_newest_sessions_stay() {
        let root = root("prune");
        for session in ["100", "200", "300"] {
            Replay::new(root.clone(), session.into(), 2)
                .record(entry("click"), None)
                .unwrap();
        }
        let mut left: Vec<_> = fs::read_dir(&root)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        left.sort();
        assert_eq!(left, ["200", "300"]);
    }

    #[test]
    fn pictures_stop_at_the_limit_but_actions_go_on() {
        let root = root("limit");
        let mut r = Replay::new(root, "1".into(), 1);
        r.frames = MAX_FRAMES - 1;
        r.record(entry("a"), frame(1)).unwrap();
        assert!(!r.wants_frame());
        r.record(entry("b"), frame(2)).unwrap();
        let page = fs::read_to_string(r.page().unwrap()).unwrap();
        assert!(page.contains(r#""tool":"b""#));
        assert_eq!(r.steps.last().unwrap().frame, None);
    }
}
