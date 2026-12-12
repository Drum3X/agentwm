//! What changed between two looks at the desktop, as events for `events` subscribers.

use std::collections::HashMap;

use agentwm_ipc::{Event, WindowInfo};

/// The desktop as events are told from it: the windows and the workspace shown on each screen.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Snapshot {
    pub windows: Vec<WindowInfo>,
    /// Screen name and the one-based number of the workspace it shows.
    pub shown: Vec<(String, usize)>,
}

/// The events that lead from `old` to `new`, in the order: workspaces shown, windows closed,
/// opened, moved, retitled, then focus.
pub fn changes(old: &Snapshot, new: &Snapshot) -> Vec<Event> {
    let mut out = Vec::new();
    let was_shown: HashMap<&str, usize> = old.shown.iter().map(|(o, n)| (o.as_str(), *n)).collect();
    for (output, number) in &new.shown {
        if was_shown.get(output.as_str()) != Some(number) {
            out.push(Event::WorkspaceShown {
                output: output.clone(),
                number: *number,
            });
        }
    }
    let before: HashMap<u64, &WindowInfo> = old.windows.iter().map(|w| (w.id, w)).collect();
    let after: HashMap<u64, &WindowInfo> = new.windows.iter().map(|w| (w.id, w)).collect();
    for w in &old.windows {
        if !after.contains_key(&w.id) {
            out.push(Event::WindowClosed {
                id: w.id,
                app_id: w.app_id.clone(),
                output: w.output.clone(),
            });
        }
    }
    for w in &new.windows {
        match before.get(&w.id) {
            None => out.push(Event::WindowOpened { window: w.clone() }),
            Some(was) => {
                if (&was.output, was.workspace) != (&w.output, w.workspace) {
                    out.push(Event::WindowMoved {
                        id: w.id,
                        output: w.output.clone(),
                        workspace: w.workspace,
                    });
                }
                if was.title != w.title {
                    out.push(Event::TitleChanged {
                        id: w.id,
                        title: w.title.clone(),
                        output: w.output.clone(),
                    });
                }
            }
        }
    }
    let focus = |s: &Snapshot| -> HashMap<String, u64> {
        s.windows
            .iter()
            .filter(|w| w.focused)
            .map(|w| (w.output.clone(), w.id))
            .collect()
    };
    let (was_focused, focused) = (focus(old), focus(new));
    let mut outputs: Vec<&String> = was_focused.keys().chain(focused.keys()).collect();
    outputs.sort();
    outputs.dedup();
    for output in outputs {
        let now = focused.get(output).copied();
        if was_focused.get(output).copied() != now {
            out.push(Event::FocusChanged {
                output: output.clone(),
                window: now,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(id: u64, output: &str, workspace: usize, title: &str, focused: bool) -> WindowInfo {
        WindowInfo {
            id,
            app_id: Some(format!("app{id}")),
            title: Some(title.into()),
            x: 0,
            y: 0,
            width: 100,
            height: 100,
            focused,
            visible: true,
            workspace,
            output: output.into(),
            pid: None,
            floating: false,
            agent: None,
            idle_ms: 0,
        }
    }

    #[test]
    fn nothing_changed_tells_nothing() {
        let s = Snapshot {
            windows: vec![window(1, "A", 1, "x", true)],
            shown: vec![("A".into(), 1)],
        };
        assert!(changes(&s, &s).is_empty());
        let mut busy = s.clone();
        busy.windows[0].idle_ms = 500;
        busy.windows[0].x = 40;
        assert!(
            changes(&s, &busy).is_empty(),
            "drawing and moving within a workspace are not told"
        );
    }

    #[test]
    fn every_kind_of_change_is_told_in_order() {
        let old = Snapshot {
            windows: vec![
                window(1, "A", 1, "editor", true),
                window(2, "A", 1, "files", false),
                window(3, "B", 1, "term", true),
            ],
            shown: vec![("A".into(), 1), ("B".into(), 1)],
        };
        let new = Snapshot {
            windows: vec![
                window(1, "A", 2, "editor - saved", false),
                window(3, "B", 1, "term", false),
                window(4, "A", 2, "dialog", true),
            ],
            shown: vec![("A".into(), 2), ("B".into(), 1)],
        };
        assert_eq!(
            changes(&old, &new),
            [
                Event::WorkspaceShown {
                    output: "A".into(),
                    number: 2
                },
                Event::WindowClosed {
                    id: 2,
                    app_id: Some("app2".into()),
                    output: "A".into()
                },
                Event::WindowMoved {
                    id: 1,
                    output: "A".into(),
                    workspace: 2
                },
                Event::TitleChanged {
                    id: 1,
                    title: Some("editor - saved".into()),
                    output: "A".into()
                },
                Event::WindowOpened {
                    window: new.windows[2].clone()
                },
                Event::FocusChanged {
                    output: "A".into(),
                    window: Some(4)
                },
                Event::FocusChanged {
                    output: "B".into(),
                    window: None
                },
            ]
        );
    }
}
