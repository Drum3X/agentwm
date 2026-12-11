//! The AT-SPI bridge: reads the accessibility trees of the programs on the agent's screen and
//! presses their buttons. It runs here, not in the compositor, so a program that hangs while
//! answering keeps only this call waiting.
//!
//! Every program the agent starts shares the agent's D-Bus session; its accessibility bus is
//! found through `org.a11y.Bus` there. Element positions are asked for in window coordinates,
//! the only kind that means anything on Wayland, and come out relative to the window's top-left
//! corner, as the agent's other tools take them.

use std::time::Duration;

use zbus::zvariant::{DynamicDeserialize, DynamicType, OwnedObjectPath, Value};

const ACCESSIBLE: &str = "org.a11y.atspi.Accessible";
const COMPONENT: &str = "org.a11y.atspi.Component";
const ACTION: &str = "org.a11y.atspi.Action";
const TEXT: &str = "org.a11y.atspi.Text";
const VALUE: &str = "org.a11y.atspi.Value";
const COORDS_WINDOW: u32 = 1;
const TIMEOUT: Duration = Duration::from_secs(3);

/// One accessible object: the bus name of its program and its object path.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Ref {
    pub bus: String,
    pub path: String,
}

/// States from AT-SPI's `AtspiStateType`, by bit number.
pub mod state {
    pub const ACTIVE: u32 = 1;
    pub const CHECKED: u32 = 4;
    pub const EDITABLE: u32 = 7;
    pub const EXPANDABLE: u32 = 9;
    pub const EXPANDED: u32 = 10;
    pub const FOCUSED: u32 = 12;
    pub const SELECTED: u32 = 23;
    pub const SENSITIVE: u32 = 24;
    pub const SHOWING: u32 = 25;
    pub const VISIBLE: u32 = 30;
    pub const CHECKABLE: u32 = 41;
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct States(pub u64);

impl States {
    pub fn from_words(words: &[u32]) -> States {
        let low = words.first().copied().unwrap_or(0) as u64;
        let high = words.get(1).copied().unwrap_or(0) as u64;
        States(low | high << 32)
    }

    pub fn has(self, bit: u32) -> bool {
        self.0 & (1 << bit) != 0
    }
}

/// What the agent needs to know about one element.
#[derive(Debug, Clone, Default)]
pub struct Node {
    pub r: Option<Ref>,
    pub role: String,
    pub name: String,
    pub description: String,
    pub states: States,
    /// x, y, width, height relative to the window; `None` when unknown or in a popup whose
    /// place on the screen the program does not report.
    pub rect: Option<(i32, i32, i32, i32)>,
    /// Read from a popup the program reports no place for.
    pub popup: bool,
    pub actions: Vec<String>,
    pub text: Option<String>,
    pub children: Vec<Node>,
}

pub struct Bus {
    conn: zbus::Connection,
}

async fn connect(address: &str) -> Result<zbus::Connection, String> {
    zbus::connection::Builder::address(address)
        .map_err(|e| format!("bad D-Bus address {address}: {e}"))?
        .method_timeout(TIMEOUT)
        .build()
        .await
        .map_err(|e| format!("cannot reach D-Bus at {address}: {e}"))
}

async fn call<B, R>(
    conn: &zbus::Connection,
    dest: &str,
    path: &str,
    iface: &str,
    method: &str,
    body: &B,
) -> Result<R, String>
where
    B: serde::Serialize + DynamicType,
    R: for<'d> DynamicDeserialize<'d>,
{
    let reply = tokio::time::timeout(
        TIMEOUT,
        conn.call_method(Some(dest), path, Some(iface), method, body),
    )
    .await
    .map_err(|_| format!("{method}: the program did not answer in time"))?
    .map_err(|e| format!("{method}: {e}"))?;
    reply
        .body()
        .deserialize::<R>()
        .map_err(|e| format!("{method}: {e}"))
}

/// Switches accessibility on in the agent's session (as a screen reader would), so that
/// programs started from now on build their trees, and Chromium ones too.
pub async fn enable(session: &str) -> Result<(), String> {
    let conn = connect(session).await?;
    call::<_, ()>(
        &conn,
        "org.a11y.Bus",
        "/org/a11y/bus",
        "org.freedesktop.DBus.Properties",
        "Set",
        &("org.a11y.Status", "IsEnabled", Value::from(true)),
    )
    .await
}

impl Bus {
    /// The accessibility bus of the agent's session.
    pub async fn open(session: &str) -> Result<Bus, String> {
        let conn = connect(session).await?;
        let address: String = call(
            &conn,
            "org.a11y.Bus",
            "/org/a11y/bus",
            "org.a11y.Bus",
            "GetAddress",
            &(),
        )
        .await
        .map_err(|e| format!("no accessibility bus in your session: {e}"))?;
        Ok(Bus {
            conn: connect(&address).await?,
        })
    }

    async fn call<B, R>(&self, r: &Ref, iface: &str, method: &str, body: &B) -> Result<R, String>
    where
        B: serde::Serialize + DynamicType,
        R: for<'d> DynamicDeserialize<'d>,
    {
        call(&self.conn, &r.bus, &r.path, iface, method, body).await
    }

    async fn property<R>(&self, r: &Ref, iface: &str, name: &str) -> Result<R, String>
    where
        R: TryFrom<zbus::zvariant::OwnedValue>,
    {
        let value: zbus::zvariant::OwnedValue = self
            .call(r, "org.freedesktop.DBus.Properties", "Get", &(iface, name))
            .await?;
        R::try_from(value).map_err(|_| format!("{name}: unexpected type"))
    }

    /// Every program with an accessibility tree, with its process id.
    pub async fn programs(&self) -> Result<Vec<(Ref, Option<u32>)>, String> {
        let root = Ref {
            bus: "org.a11y.atspi.Registry".into(),
            path: "/org/a11y/atspi/accessible/root".into(),
        };
        let apps = self.children(&root).await?;
        let mut out = Vec::new();
        for app in apps {
            let pid: Option<u32> = call(
                &self.conn,
                "org.freedesktop.DBus",
                "/org/freedesktop/DBus",
                "org.freedesktop.DBus",
                "GetConnectionUnixProcessID",
                &(app.bus.as_str(),),
            )
            .await
            .ok();
            out.push((app, pid));
        }
        Ok(out)
    }

    pub async fn children(&self, r: &Ref) -> Result<Vec<Ref>, String> {
        let list: Vec<(String, OwnedObjectPath)> =
            self.call(r, ACCESSIBLE, "GetChildren", &()).await?;
        Ok(list
            .into_iter()
            .filter(|(bus, path)| !bus.is_empty() && path.as_str() != "/org/a11y/atspi/null")
            .map(|(bus, path)| Ref {
                bus,
                path: path.to_string(),
            })
            .collect())
    }

    pub async fn name(&self, r: &Ref) -> String {
        self.property::<String>(r, ACCESSIBLE, "Name")
            .await
            .unwrap_or_default()
    }

    /// The name of the element that labels this one (GTK 4 names menu items and many buttons
    /// only this way).
    async fn labelled_by(&self, r: &Ref) -> Option<String> {
        const LABELLED_BY: u32 = 2;
        let relations: Vec<(u32, Vec<(String, OwnedObjectPath)>)> =
            self.call(r, ACCESSIBLE, "GetRelationSet", &()).await.ok()?;
        for (kind, targets) in relations {
            if kind != LABELLED_BY {
                continue;
            }
            for (bus, path) in targets {
                let target = Ref {
                    bus,
                    path: path.to_string(),
                };
                if let Some(text) = self.words(&target, 2).await {
                    return Some(text);
                }
            }
        }
        None
    }

    /// What an element says: its name, else its text, else what its children say.
    async fn words(&self, r: &Ref, depth: usize) -> Option<String> {
        let name = self.name(r).await;
        if !name.trim().is_empty() {
            return Some(name);
        }
        if let Ok(text) = self
            .call::<_, String>(r, TEXT, "GetText", &(0i32, -1i32))
            .await
            && !text.trim().is_empty()
        {
            return Some(text);
        }
        if depth == 0 {
            return None;
        }
        for child in self.children(r).await.ok()?.iter().take(4) {
            if let Some(text) = Box::pin(self.words(child, depth - 1)).await {
                return Some(text);
            }
        }
        None
    }

    pub async fn states(&self, r: &Ref) -> States {
        self.call::<_, Vec<u32>>(r, ACCESSIBLE, "GetState", &())
            .await
            .map(|w| States::from_words(&w))
            .unwrap_or_default()
    }

    /// Reads one element (not its children). Unanswered parts stay empty.
    pub async fn node(&self, r: &Ref, with_rect: bool) -> Node {
        let (role, name, description, states, interfaces) = tokio::join!(
            self.call::<_, String>(r, ACCESSIBLE, "GetRoleName", &()),
            self.name(r),
            self.property::<String>(r, ACCESSIBLE, "Description"),
            self.states(r),
            self.call::<_, Vec<String>>(r, ACCESSIBLE, "GetInterfaces", &()),
        );
        let interfaces = interfaces.unwrap_or_default();
        let has = |i: &str| interfaces.iter().any(|x| x == i);
        let role = role.unwrap_or_default();
        let rect = async {
            if with_rect && has(COMPONENT) {
                self.call::<_, (i32, i32, i32, i32)>(r, COMPONENT, "GetExtents", &(COORDS_WINDOW,))
                    .await
                    .ok()
            } else {
                None
            }
        };
        let actions = async {
            if has(ACTION) {
                self.call::<_, Vec<(String, String, String)>>(r, ACTION, "GetActions", &())
                    .await
                    .map(|a| a.into_iter().map(|(name, _, _)| name).collect())
                    .unwrap_or_default()
            } else {
                Vec::new()
            }
        };
        let text = async {
            if has(TEXT) && shows_text(&role, states) {
                self.call::<_, String>(r, TEXT, "GetText", &(0i32, -1i32))
                    .await
                    .ok()
            } else if has(VALUE) {
                self.property::<f64>(r, VALUE, "CurrentValue")
                    .await
                    .ok()
                    .map(|v| format!("{v}"))
            } else {
                None
            }
        };
        let label = async {
            match name.trim().is_empty() && description.as_deref().map_or(true, str::is_empty) {
                true => self.labelled_by(r).await,
                false => None,
            }
        };
        let (rect, actions, text, label) = tokio::join!(rect, actions, text, label);
        Node {
            r: Some(r.clone()),
            role,
            name: label.unwrap_or(name),
            description: description.unwrap_or_default(),
            states,
            rect,
            popup: !with_rect,
            actions,
            text,
            children: Vec::new(),
        }
    }

    /// Reads the shown part of the tree under `r`: hidden subtrees are left out, so a menu
    /// that is closed or a panel that is folded away costs nothing. Stops after `budget` nodes.
    pub async fn tree(&self, r: &Ref, with_rect: bool, budget: &mut usize) -> Node {
        let node = self.node(r, with_rect).await;
        self.expand(node, with_rect, budget).await
    }

    async fn expand(&self, mut node: Node, with_rect: bool, budget: &mut usize) -> Node {
        if *budget == 0 {
            return node;
        }
        *budget -= 1;
        if !node.states.has(state::SHOWING) && !node.states.has(state::VISIBLE) {
            return node;
        }
        let Some(r) = node.r.clone() else {
            return node;
        };
        let children = self.children(&r).await.unwrap_or_default();
        let read: Vec<Node> = futures_util::future::join_all(
            children
                .iter()
                .take(*budget)
                .map(|c| self.node(c, with_rect)),
        )
        .await;
        for child in read {
            if *budget == 0 {
                break;
            }
            if !child.states.has(state::SHOWING) {
                continue;
            }
            let child = Box::pin(self.expand(child, with_rect, budget)).await;
            // Hidden parts often stay "showing" at size 0; a holder of size 0 (GTK's menus)
            // still counts when something inside it is shown.
            if !is_empty_rect(child.rect) || !child.children.is_empty() {
                node.children.push(child);
            }
        }
        node
    }

    /// Runs the action named `action` (case ignored), or the element's main one. "focus" gives
    /// the element keyboard focus instead. `Act::Click` means the program offers no way to do
    /// it, so a click in the element's middle has to.
    pub async fn act(&self, r: &Ref, action: Option<&str>) -> Act {
        if action.is_some_and(|a| a.eq_ignore_ascii_case("focus")) {
            return match self.call::<_, bool>(r, COMPONENT, "GrabFocus", &()).await {
                Ok(true) => Act::Done("focused".into()),
                _ => Act::Click,
            };
        }
        let names: Vec<String> = match self
            .call::<_, Vec<(String, String, String)>>(r, ACTION, "GetActions", &())
            .await
        {
            Ok(actions) => actions.into_iter().map(|(n, _, _)| n).collect(),
            Err(_) => Vec::new(),
        };
        let Some(index) = choose_action(&names, action) else {
            return match action {
                Some(a) => Act::Failed(format!(
                    "no action {a:?}; it has: {}",
                    if names.is_empty() {
                        "none".into()
                    } else {
                        names.join(", ")
                    }
                )),
                None => Act::Click,
            };
        };
        match self
            .call::<_, bool>(r, ACTION, "DoAction", &(index as i32,))
            .await
        {
            Ok(true) if names[index].is_empty() => Act::Done("pressed".into()),
            Ok(true) => Act::Done(names[index].clone()),
            Ok(false) => Act::Failed(format!("the program refused {:?}", names[index])),
            Err(e) => Act::Failed(e),
        }
    }
}

pub enum Act {
    Done(String),
    Click,
    Failed(String),
}

fn shows_text(role: &str, states: States) -> bool {
    states.has(state::EDITABLE)
        || matches!(
            role,
            "text"
                | "entry"
                | "password text"
                | "terminal"
                | "label"
                | "static"
                | "paragraph"
                | "heading"
                | "spin button"
                | "combo box"
                | "status bar"
                | "document text"
        )
}

fn is_empty_rect(rect: Option<(i32, i32, i32, i32)>) -> bool {
    rect.is_some_and(|(_, _, w, h)| w <= 0 || h <= 0)
}

/// Which action to run: the one asked for, else the first one that does what a click would.
pub fn choose_action(names: &[String], wanted: Option<&str>) -> Option<usize> {
    if let Some(wanted) = wanted {
        return names.iter().position(|n| n.eq_ignore_ascii_case(wanted));
    }
    const MAIN: &[&str] = &[
        "press",
        "click",
        "activate",
        "toggle",
        "open",
        "jump",
        "expand or contract",
        "showmenu",
    ];
    MAIN.iter()
        .find_map(|m| names.iter().position(|n| n.eq_ignore_ascii_case(m)))
        .or(if names.is_empty() { None } else { Some(0) })
}

/// Among a program's top-level elements, the one that is the window titled `title`.
pub fn pick_frame(frames: &[(String, States)], title: &str) -> Option<usize> {
    let title = title.trim();
    let same = |n: &str| n.trim() == title;
    let near =
        |n: &str| !n.trim().is_empty() && (title.contains(n.trim()) || n.trim().contains(title));
    frames
        .iter()
        .position(|(n, _)| same(n))
        .or_else(|| frames.iter().position(|(n, _)| near(n)))
        .or_else(|| frames.iter().position(|(_, s)| s.has(state::ACTIVE)))
        .or_else(|| {
            let shown: Vec<usize> = (0..frames.len())
                .filter(|&i| frames[i].1.has(state::SHOWING))
                .collect();
            (shown.len() == 1).then(|| shown[0])
        })
}

/// Roles that only hold other elements and say nothing by themselves.
fn is_container(role: &str) -> bool {
    matches!(
        role,
        "filler"
            | "panel"
            | "unknown"
            | "section"
            | "grouping"
            | "layered pane"
            | "scroll pane"
            | "viewport"
            | "split pane"
            | "redundant object"
            | "internal frame"
            | "invalid"
            | "form"
            | "block quote"
            | "article"
            | "landmark"
            | "root pane"
            | "glass pane"
            | "option pane"
            | "desktop frame"
    )
}

/// Worth a line of its own: it has a name, text, actions, or takes input.
pub fn is_interesting(n: &Node) -> bool {
    !label(n).is_empty()
        || n.text.as_ref().is_some_and(|t| !t.trim().is_empty())
        || n.states.has(state::EDITABLE)
        || (n.actions.iter().any(|a| !is_widget_action(a)) && !is_container(&n.role))
        || (!is_container(&n.role) && n.children.is_empty() && n.states.has(state::FOCUSED))
}

/// The element's name, or its description (often the tooltip of an icon button) without one.
fn label(n: &Node) -> &str {
    match n.name.trim() {
        "" => n.description.trim(),
        name => name,
    }
}

/// Actions GTK gives every label and text field (copy, paste, select all...): they say
/// nothing about the element and crowd the line.
fn is_widget_action(a: &str) -> bool {
    a.split_once('.').is_some_and(|(group, _)| {
        matches!(
            group,
            "clipboard" | "selection" | "text" | "misc" | "menu" | "link" | "context"
        )
    })
}

/// One element as a line: `[id] role "name" x,y wxh flags (actions) = "text"`.
pub fn line(id: u64, n: &Node) -> String {
    let mut s = format!("[{id}] {}", n.role);
    let name = label(n);
    if !name.is_empty() {
        s += &format!(" {:?}", shorten(name, 80));
    }
    match n.rect {
        Some((x, y, w, h)) => s += &format!(" {x},{y} {w}x{h}"),
        None if n.popup => s += " (in a popup: use element_action)",
        None => {}
    }
    let mut flags = Vec::new();
    let st = n.states;
    if st.has(state::FOCUSED) {
        flags.push("focused");
    }
    if st.has(state::CHECKABLE) || st.has(state::CHECKED) {
        flags.push(if st.has(state::CHECKED) {
            "checked"
        } else {
            "unchecked"
        });
    }
    if st.has(state::SELECTED) {
        flags.push("selected");
    }
    if st.has(state::EXPANDABLE) {
        flags.push(if st.has(state::EXPANDED) {
            "expanded"
        } else {
            "collapsed"
        });
    }
    if st.has(state::EDITABLE) {
        flags.push("editable");
    }
    if !st.has(state::SENSITIVE) {
        flags.push("disabled");
    }
    if !flags.is_empty() {
        s += &format!(" {}", flags.join(" "));
    }
    let actions: Vec<&str> = n
        .actions
        .iter()
        .map(String::as_str)
        .filter(|a| !a.is_empty() && !is_widget_action(a))
        .collect();
    if !actions.is_empty() {
        s += &format!(" ({})", actions.join(", "));
    }
    if let Some(text) = n.text.as_deref().filter(|t| !t.trim().is_empty()) {
        if text.trim() != n.name.trim() {
            s += &format!(" = {:?}", shorten(text, 120));
        }
    }
    s
}

fn shorten(s: &str, max: usize) -> String {
    match s.char_indices().nth(max) {
        Some((i, _)) => format!("{}…", &s[..i]),
        None => s.to_string(),
    }
}

/// Lowercase text for matching what the agent asked for.
fn folded(s: &str) -> String {
    s.to_lowercase()
}

/// What `find_element` looks for. Every given part must match.
#[derive(Debug, Default, Clone)]
pub struct Query {
    pub name: Option<String>,
    pub role: Option<String>,
    pub text: Option<String>,
}

impl Query {
    pub fn is_empty(&self) -> bool {
        self.name.is_none() && self.role.is_none() && self.text.is_none()
    }

    pub fn matches(&self, n: &Node) -> bool {
        let contains = |hay: &str, needle: &str| folded(hay).contains(&folded(needle));
        self.name.as_deref().is_none_or(|q| {
            contains(&n.name, q) || (!n.description.is_empty() && contains(&n.description, q))
        }) && self
            .role
            .as_deref()
            .is_none_or(|q| folded(&n.role) == folded(q) || contains(&n.role, q))
            && self
                .text
                .as_deref()
                .is_none_or(|q| n.text.as_deref().is_some_and(|t| contains(t, q)))
    }
}

/// Lays a tree out as indented lines, leaving out elements that only hold others (their
/// children move up a level). `id` names each element; at most `max` lines.
pub fn outline(root: &Node, max: usize, id: &mut dyn FnMut(&Node) -> u64) -> (Vec<String>, bool) {
    fn walk(
        n: &Node,
        parent: &str,
        depth: usize,
        out: &mut Vec<String>,
        max: usize,
        id: &mut dyn FnMut(&Node) -> u64,
    ) -> bool {
        let repeats_parent = n.role == "label" && n.children.is_empty() && label(n) == parent;
        let shown = (is_interesting(n) && !repeats_parent) || depth == 0;
        let next = if shown {
            if out.len() >= max {
                return false;
            }
            out.push(format!("{}{}", "  ".repeat(depth), line(id(n), n)));
            depth + 1
        } else {
            depth
        };
        let name = if shown { label(n) } else { parent };
        n.children.iter().all(|c| walk(c, name, next, out, max, id))
    }
    let mut out = Vec::new();
    let complete = walk(root, "", 0, &mut out, max, id);
    (out, complete)
}

/// What changed between two outlines of one window, element by element: new elements as `+`
/// lines, changed ones as `~` lines (as they are now), gone ones as `-` lines; new and changed in
/// the order of `new`, gone ones after them. Elements are told apart by their `[id]`, lines
/// without one by their text.
pub fn outline_changes(old: &[String], new: &[String]) -> Vec<String> {
    fn key(line: &str) -> &str {
        let t = line.trim_start();
        t.strip_prefix('[')
            .and_then(|r| r.split_once(']'))
            .map_or(t, |(id, _)| id)
    }
    let before: std::collections::HashMap<&str, &str> =
        old.iter().map(|l| (key(l), l.as_str())).collect();
    let now: std::collections::HashSet<&str> = new.iter().map(|l| key(l)).collect();
    let mut out: Vec<String> = new
        .iter()
        .filter_map(|l| match before.get(key(l)) {
            None => Some(format!("+ {l}")),
            Some(was) if was.trim_start() != l.trim_start() => Some(format!("~ {l}")),
            Some(_) => None,
        })
        .collect();
    out.extend(
        old.iter()
            .filter(|l| !now.contains(key(l)))
            .map(|l| format!("- {l}")),
    );
    out
}

/// Every element under `root` (itself included) that the query matches, in tree order.
pub fn find<'a>(root: &'a Node, query: &Query, out: &mut Vec<&'a Node>) {
    if query.matches(root) {
        out.push(root);
    }
    for c in &root.children {
        find(c, query, out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(role: &str, name: &str, states: &[u32], children: Vec<Node>) -> Node {
        Node {
            role: role.into(),
            name: name.into(),
            states: States(states.iter().fold(0, |a, b| a | 1 << b)),
            rect: Some((1, 2, 30, 40)),
            children,
            ..Node::default()
        }
    }

    const SHOWN: &[u32] = &[state::SHOWING, state::VISIBLE, state::SENSITIVE];

    #[test]
    fn states_come_from_two_words() {
        let s = States::from_words(&[1 << state::SHOWING, 1 << (state::CHECKABLE - 32)]);
        assert!(s.has(state::SHOWING) && s.has(state::CHECKABLE));
        assert!(!s.has(state::FOCUSED));
        assert_eq!(States::from_words(&[]), States(0));
    }

    #[test]
    fn the_frame_is_found_by_title_then_by_activity() {
        let st = |b: &[u32]| States(b.iter().fold(0, |a, x| a | 1 << x));
        let frames = vec![
            ("Find".to_string(), st(&[state::SHOWING])),
            ("notes.txt — Kate".to_string(), st(&[state::SHOWING])),
        ];
        assert_eq!(pick_frame(&frames, "notes.txt — Kate"), Some(1));
        assert_eq!(pick_frame(&frames, "  notes.txt — Kate "), Some(1));
        let renamed = vec![
            ("".to_string(), st(&[])),
            ("other".to_string(), st(&[state::SHOWING, state::ACTIVE])),
        ];
        assert_eq!(pick_frame(&renamed, "something else"), Some(1));
        let one = vec![
            ("a".to_string(), st(&[])),
            ("b".to_string(), st(&[state::SHOWING])),
        ];
        assert_eq!(pick_frame(&one, "zzz"), Some(1));
        assert_eq!(pick_frame(&[], "x"), None);
    }

    #[test]
    fn the_main_action_is_what_a_click_would_do() {
        let names = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(choose_action(&names(&["SetFocus", "Press"]), None), Some(1));
        assert_eq!(choose_action(&names(&["showMenu", "click"]), None), Some(1));
        assert_eq!(choose_action(&names(&["custom"]), None), Some(0));
        assert_eq!(choose_action(&names(&[]), None), None);
        assert_eq!(
            choose_action(&names(&["Press", "Toggle"]), Some("toggle")),
            Some(1)
        );
        assert_eq!(choose_action(&names(&["Press"]), Some("open")), None);
    }

    #[test]
    fn containers_fold_away_and_named_elements_stay() {
        let mut save = n("push button", "Save", SHOWN, vec![]);
        save.actions = vec!["Press".into()];
        let mut edit = n("text", "", SHOWN, vec![]);
        edit.states = States(edit.states.0 | 1 << state::EDITABLE | 1 << state::FOCUSED);
        edit.text = Some("Merhaba".into());
        let tree = n(
            "frame",
            "notes — Kate",
            SHOWN,
            vec![n(
                "filler",
                "",
                SHOWN,
                vec![n("panel", "", SHOWN, vec![save, edit])],
            )],
        );
        let mut next = 0;
        let (lines, complete) = outline(&tree, 100, &mut |_| {
            next += 1;
            next
        });
        assert!(complete);
        assert_eq!(
            lines,
            [
                "[1] frame \"notes — Kate\" 1,2 30x40",
                "  [2] push button \"Save\" 1,2 30x40 (Press)",
                "  [3] text 1,2 30x40 focused editable = \"Merhaba\"",
            ]
        );
        let (cut, complete) = outline(&tree, 2, &mut |_| 0);
        assert_eq!(cut.len(), 2);
        assert!(!complete);
    }

    #[test]
    fn lines_say_state_and_popups_have_no_place() {
        let mut b = n(
            "check box",
            "Wrap",
            &[state::SHOWING, state::CHECKABLE, state::CHECKED],
            vec![],
        );
        b.rect = None;
        b.popup = true;
        assert_eq!(
            line(7, &b),
            "[7] check box \"Wrap\" (in a popup: use element_action) checked disabled"
        );
        let long = "ş".repeat(200);
        assert!(line(1, &n("label", &long, SHOWN, vec![])).contains("…"));
    }

    #[test]
    fn gtk_widget_actions_and_repeated_labels_are_left_out() {
        let mut label = n("label", "File", SHOWN, vec![]);
        label.actions = vec!["clipboard.copy".into(), "menu.popup".into()];
        let mut item = n("menu item", "File", SHOWN, vec![label]);
        item.actions = vec!["win.open".into()];
        let mut icon = n("button", "", SHOWN, vec![]);
        icon.description = "Open a file".into();
        icon.actions = vec!["Click".into()];
        let tree = n("window", "w", SHOWN, vec![item, icon]);
        let (lines, _) = outline(&tree, 10, &mut |_| 1);
        assert_eq!(
            lines,
            [
                "[1] window \"w\" 1,2 30x40",
                "  [1] menu item \"File\" 1,2 30x40 (win.open)",
                "  [1] button \"Open a file\" 1,2 30x40 (Click)",
            ]
        );
    }

    #[test]
    fn queries_match_parts_case_insensitively() {
        let mut b = n("push button", "Kaydet", SHOWN, vec![]);
        b.text = Some("x".into());
        let q = |name: Option<&str>, role: Option<&str>, text: Option<&str>| Query {
            name: name.map(Into::into),
            role: role.map(Into::into),
            text: text.map(Into::into),
        };
        assert!(q(Some("kayd"), None, None).matches(&b));
        assert!(q(Some("KAYDET"), Some("button"), None).matches(&b));
        assert!(q(None, Some("push button"), Some("X")).matches(&b));
        assert!(!q(Some("aç"), None, None).matches(&b));
        assert!(!q(None, Some("check box"), None).matches(&b));
        let tree = n(
            "frame",
            "w",
            SHOWN,
            vec![b.clone(), n("label", "Kaydet?", SHOWN, vec![])],
        );
        let mut hits = Vec::new();
        find(&tree, &q(Some("kaydet"), None, None), &mut hits);
        assert_eq!(hits.len(), 2);
    }

    #[test]
    fn outline_changes_name_new_changed_and_gone_elements() {
        let lines = |s: &[&str]| s.iter().map(|l| l.to_string()).collect::<Vec<_>>();
        let old = lines(&[
            "[1] frame \"Editor\"",
            "  [2] push button \"Save\" 10,10 80x30",
            "  [3] text = \"hello\"",
            "  [4] check box \"Wrap\" 10,50 20x20",
        ]);
        assert!(outline_changes(&old, &old).is_empty());
        let new = lines(&[
            "[1] frame \"Editor\"",
            "  [2] push button \"Save\" 10,10 80x30",
            "  [3] text = \"hello world\"",
            "  [5] dialog \"Saved\"",
            "    [6] push button \"OK\" 40,40 60x30",
        ]);
        assert_eq!(
            outline_changes(&old, &new),
            [
                "~   [3] text = \"hello world\"",
                "+   [5] dialog \"Saved\"",
                "+     [6] push button \"OK\" 40,40 60x30",
                "-   [4] check box \"Wrap\" 10,50 20x20",
            ]
        );
        let moved = lines(&[
            "[1] frame \"Editor\"",
            "[2] push button \"Save\" 10,10 80x30",
        ]);
        assert_eq!(
            outline_changes(&old[..2], &moved),
            Vec::<String>::new(),
            "only the depth changed"
        );
    }
}
