use std::{fmt, str::FromStr};

use agentwm_layout::{Command, Direction, LayoutKind, WorkspaceTarget};

/// Something a key binding or `agentwm msg action` can do.
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Spawn(Vec<String>),
    CloseWindow,
    Quit,
    ReloadConfig,
    /// Moves keyboard focus to the neighbouring screen.
    FocusOutput(Direction),
    /// Moves the focused window to the neighbouring screen and follows it.
    MoveToOutput(Direction),
    /// Moves the shown workspace of the focused screen to the neighbouring screen and follows it.
    MoveWorkspaceToOutput(Direction),
    /// The stop key: from a key binding it stops every agent or lets them go on again; from
    /// `agentwm msg action` it only stops them.
    StopAgents,
    /// Shows the next agent's screen small in a corner of the focused screen; after the last
    /// agent it hides the preview.
    ToggleAgentPreview,
    /// Takes over the previewed agent's screen: it is shown large and the user's keyboard and
    /// mouse go to it while the agent waits. From a key binding it also gives it back; from
    /// `agentwm msg action` it only takes over.
    TakeOverAgent,
    /// Shows each agent: whether it runs, the windows on its screen, what it did last and
    /// what it may do on the user's desktop.
    ShowAgents,
    /// Takes back everything agents were allowed on the user's desktop, "always" answers too.
    RevokePermissions,
    /// Opens in the browser the replay of the agent in the preview, or of the one that acted
    /// last: its actions this session with a picture of its screen after each.
    OpenAgentReplay,
    /// Opens the recent windows switcher (Alt+Tab) or selects the next window in it; with
    /// `true`, only windows of the selected window's app.
    NextWindow(bool),
    /// Likewise, the previous window.
    PreviousWindow(bool),
    /// Stops every program sharing a screen or a window.
    StopCasts,
    /// Shows the focused window over its whole screen, panels included, or back in the layout.
    ToggleFullscreen,
    /// Turns the screens off until the next key press, click or pointer movement.
    PowerOffMonitors,
    Layout(Command),
}

impl FromStr for Action {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let s = s.trim();
        let (name, arg) = match s.split_once(char::is_whitespace) {
            Some((n, a)) => (n, Some(a.trim())),
            None => (s, None),
        };
        let no_arg = |a: Action| match arg {
            None => Ok(a),
            Some(_) => Err(format!("{name:?} takes no argument")),
        };
        let layout = |c: Command| no_arg(Action::Layout(c));
        use Direction::*;
        match name {
            "spawn" => {
                let argv = arg
                    .and_then(shlex::split)
                    .filter(|v| !v.is_empty())
                    .ok_or("spawn needs a command")?;
                Ok(Action::Spawn(argv))
            }
            "close-window" => no_arg(Action::CloseWindow),
            "toggle-floating" => layout(Command::ToggleFloating),
            "undo" => layout(Command::Undo),
            "redo" => layout(Command::Redo),
            "switch-focus-floating" => layout(Command::SwitchFocusFloating),
            "quit" => no_arg(Action::Quit),
            "reload-config" => no_arg(Action::ReloadConfig),
            "stop-agents" => no_arg(Action::StopAgents),
            "toggle-agent-preview" => no_arg(Action::ToggleAgentPreview),
            "take-over-agent" => no_arg(Action::TakeOverAgent),
            "show-agents" => no_arg(Action::ShowAgents),
            "revoke-permissions" => no_arg(Action::RevokePermissions),
            "open-agent-replay" => no_arg(Action::OpenAgentReplay),
            "stop-casts" => no_arg(Action::StopCasts),
            "next-window" => no_arg(Action::NextWindow(false)),
            "previous-window" => no_arg(Action::PreviousWindow(false)),
            "next-window-same-app" => no_arg(Action::NextWindow(true)),
            "previous-window-same-app" => no_arg(Action::PreviousWindow(true)),
            "toggle-fullscreen" => no_arg(Action::ToggleFullscreen),
            "power-off-monitors" => no_arg(Action::PowerOffMonitors),
            "focus-output-left" => no_arg(Action::FocusOutput(Left)),
            "focus-output-right" => no_arg(Action::FocusOutput(Right)),
            "focus-output-up" => no_arg(Action::FocusOutput(Up)),
            "focus-output-down" => no_arg(Action::FocusOutput(Down)),
            "move-to-output-left" => no_arg(Action::MoveToOutput(Left)),
            "move-to-output-right" => no_arg(Action::MoveToOutput(Right)),
            "move-to-output-up" => no_arg(Action::MoveToOutput(Up)),
            "move-to-output-down" => no_arg(Action::MoveToOutput(Down)),
            "move-workspace-to-output-left" => no_arg(Action::MoveWorkspaceToOutput(Left)),
            "move-workspace-to-output-right" => no_arg(Action::MoveWorkspaceToOutput(Right)),
            "move-workspace-to-output-up" => no_arg(Action::MoveWorkspaceToOutput(Up)),
            "move-workspace-to-output-down" => no_arg(Action::MoveWorkspaceToOutput(Down)),
            "focus-left" => layout(Command::Focus(Left)),
            "focus-right" => layout(Command::Focus(Right)),
            "focus-up" => layout(Command::Focus(Up)),
            "focus-down" => layout(Command::Focus(Down)),
            "move-left" => layout(Command::Move(Left)),
            "move-right" => layout(Command::Move(Right)),
            "move-up" => layout(Command::Move(Up)),
            "move-down" => layout(Command::Move(Down)),
            "consume-or-expel-left" => layout(Command::ConsumeOrExpel(Left)),
            "consume-or-expel-right" => layout(Command::ConsumeOrExpel(Right)),
            "consume-or-expel-up" => layout(Command::ConsumeOrExpel(Up)),
            "consume-or-expel-down" => layout(Command::ConsumeOrExpel(Down)),
            "cycle-width" => layout(Command::CycleWidth),
            "toggle-full-width" => layout(Command::ToggleFullWidth),
            "center-focused" => layout(Command::CenterFocused),
            "focus-first" => layout(Command::FocusFirst),
            "focus-last" => layout(Command::FocusLast),
            "promote" => layout(Command::Promote),
            "toggle-split" => layout(Command::ToggleSplit),
            "next-layout" => layout(Command::CycleLayout(1)),
            "previous-layout" => layout(Command::CycleLayout(-1)),
            "focus-workspace-next" => layout(Command::FocusWorkspace(WorkspaceTarget::Next)),
            "focus-workspace-previous" => {
                layout(Command::FocusWorkspace(WorkspaceTarget::Previous))
            }
            "move-to-workspace-next" => layout(Command::MoveToWorkspace(WorkspaceTarget::Next)),
            "move-to-workspace-previous" => {
                layout(Command::MoveToWorkspace(WorkspaceTarget::Previous))
            }
            "focus-workspace" | "move-to-workspace" => {
                let n: usize = arg
                    .ok_or_else(|| format!("{name} needs a workspace number such as 2"))?
                    .parse()
                    .ok()
                    .filter(|n| *n >= 1)
                    .ok_or_else(|| format!("{name} needs a workspace number from 1 up"))?;
                let t = WorkspaceTarget::Index(n - 1);
                Ok(Action::Layout(if name == "focus-workspace" {
                    Command::FocusWorkspace(t)
                } else {
                    Command::MoveToWorkspace(t)
                }))
            }
            "set-layout" => {
                let kind: LayoutKind = arg.ok_or("set-layout needs a layout name")?.parse()?;
                Ok(Action::Layout(Command::SetLayout(kind)))
            }
            "master-count" => {
                let delta: i32 = arg
                    .ok_or("master-count needs a change such as +1")?
                    .trim_start_matches('+')
                    .parse()
                    .map_err(|_| "master-count needs a whole number such as +1 or -1")?;
                Ok(Action::Layout(Command::AdjustMasterCount(delta)))
            }
            "resize" => {
                let nums: Vec<f64> = arg
                    .unwrap_or_default()
                    .split_whitespace()
                    .map(str::parse)
                    .collect::<Result<_, _>>()
                    .map_err(|_| "resize needs two numbers of pixels such as 40 0")?;
                let [dx, dy] = nums[..] else {
                    return Err("resize needs two numbers of pixels such as 40 0".into());
                };
                Ok(Action::Layout(Command::Resize {
                    dx,
                    dy,
                    from_top: false,
                }))
            }
            "adjust-height" => {
                let delta: f64 = arg
                    .ok_or("adjust-height needs a value such as +0.1")?
                    .parse()
                    .map_err(|_| "adjust-height needs a number such as +0.1 or -0.1")?;
                Ok(Action::Layout(Command::AdjustHeight(delta)))
            }
            "reset-height" => layout(Command::ResetHeight),
            "expand-column" => layout(Command::ExpandColumn),
            "center-visible-columns" => layout(Command::CenterVisible),
            "move-first" => layout(Command::MoveFirst),
            "move-last" => layout(Command::MoveLast),
            "adjust-width" => {
                let delta: f64 = arg
                    .ok_or("adjust-width needs a value such as +0.1")?
                    .parse()
                    .map_err(|_| "adjust-width needs a number such as +0.1 or -0.1")?;
                Ok(Action::Layout(Command::AdjustWidth(delta)))
            }
            _ => Err(format!("unknown action {name:?}")),
        }
    }
}

impl fmt::Display for Action {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use Direction::*;
        let dir = |d: &Direction| match d {
            Left => "left",
            Right => "right",
            Up => "up",
            Down => "down",
        };
        let target = |t: &WorkspaceTarget| match t {
            WorkspaceTarget::Index(i) => format!(" {}", i + 1),
            WorkspaceTarget::Next => "-next".into(),
            WorkspaceTarget::Previous => "-previous".into(),
        };
        match self {
            Action::Spawn(argv) => write!(
                f,
                "spawn {}",
                shlex::try_join(argv.iter().map(String::as_str)).unwrap_or_default()
            ),
            Action::CloseWindow => f.write_str("close-window"),
            Action::Quit => f.write_str("quit"),
            Action::ReloadConfig => f.write_str("reload-config"),
            Action::StopAgents => f.write_str("stop-agents"),
            Action::ToggleAgentPreview => f.write_str("toggle-agent-preview"),
            Action::TakeOverAgent => f.write_str("take-over-agent"),
            Action::ShowAgents => f.write_str("show-agents"),
            Action::RevokePermissions => f.write_str("revoke-permissions"),
            Action::OpenAgentReplay => f.write_str("open-agent-replay"),
            Action::StopCasts => f.write_str("stop-casts"),
            Action::NextWindow(false) => f.write_str("next-window"),
            Action::PreviousWindow(false) => f.write_str("previous-window"),
            Action::NextWindow(true) => f.write_str("next-window-same-app"),
            Action::PreviousWindow(true) => f.write_str("previous-window-same-app"),
            Action::ToggleFullscreen => f.write_str("toggle-fullscreen"),
            Action::PowerOffMonitors => f.write_str("power-off-monitors"),
            Action::FocusOutput(d) => write!(f, "focus-output-{}", dir(d)),
            Action::MoveToOutput(d) => write!(f, "move-to-output-{}", dir(d)),
            Action::MoveWorkspaceToOutput(d) => write!(f, "move-workspace-to-output-{}", dir(d)),
            Action::Layout(c) => match c {
                Command::Focus(d) => write!(f, "focus-{}", dir(d)),
                Command::Move(d) => write!(f, "move-{}", dir(d)),
                Command::ConsumeOrExpel(d) => write!(f, "consume-or-expel-{}", dir(d)),
                Command::CycleWidth => f.write_str("cycle-width"),
                Command::AdjustWidth(v) => write!(f, "adjust-width {v:+}"),
                Command::ToggleFullWidth => f.write_str("toggle-full-width"),
                Command::CenterFocused => f.write_str("center-focused"),
                Command::FocusFirst => f.write_str("focus-first"),
                Command::FocusLast => f.write_str("focus-last"),
                Command::Promote => f.write_str("promote"),
                Command::ToggleSplit => f.write_str("toggle-split"),
                Command::CycleLayout(s) if *s < 0 => f.write_str("previous-layout"),
                Command::CycleLayout(_) => f.write_str("next-layout"),
                Command::SetLayout(k) => write!(f, "set-layout {k}"),
                Command::AdjustMasterCount(d) => write!(f, "master-count {d:+}"),
                Command::Resize { dx, dy, .. } => write!(f, "resize {dx} {dy}"),
                Command::AdjustHeight(v) => write!(f, "adjust-height {v:+}"),
                Command::ResetHeight => f.write_str("reset-height"),
                Command::ExpandColumn => f.write_str("expand-column"),
                Command::CenterVisible => f.write_str("center-visible-columns"),
                Command::MoveFirst => f.write_str("move-first"),
                Command::MoveLast => f.write_str("move-last"),
                Command::ScrollView(dx) => write!(f, "scroll-view {dx}"),
                Command::EndScrollView(v) => write!(f, "end-scroll-view {v}"),
                Command::ToggleFloating => f.write_str("toggle-floating"),
                Command::Undo => f.write_str("undo"),
                Command::Redo => f.write_str("redo"),
                Command::SwitchFocusFloating => f.write_str("switch-focus-floating"),
                Command::FocusWorkspace(t) => write!(f, "focus-workspace{}", target(t)),
                Command::MoveToWorkspace(t) => write!(f, "move-to-workspace{}", target(t)),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        for s in [
            "spawn foot --title 'a b'",
            "close-window",
            "quit",
            "reload-config",
            "stop-agents",
            "toggle-agent-preview",
            "take-over-agent",
            "show-agents",
            "revoke-permissions",
            "open-agent-replay",
            "stop-casts",
            "next-window",
            "previous-window",
            "next-window-same-app",
            "previous-window-same-app",
            "toggle-fullscreen",
            "power-off-monitors",
            "focus-left",
            "move-down",
            "consume-or-expel-right",
            "cycle-width",
            "adjust-width -0.1",
            "toggle-full-width",
            "center-focused",
            "focus-first",
            "focus-last",
            "promote",
            "toggle-split",
            "set-layout dwindle",
            "next-layout",
            "previous-layout",
            "set-layout monocle",
            "master-count +1",
            "master-count -1",
            "focus-workspace 3",
            "toggle-floating",
            "undo",
            "redo",
            "resize 40 -12.5",
            "switch-focus-floating",
            "move-to-workspace 1",
            "focus-workspace-next",
            "move-to-workspace-previous",
            "focus-output-left",
            "move-to-output-down",
            "move-workspace-to-output-right",
            "adjust-height -0.1",
            "reset-height",
            "expand-column",
            "center-visible-columns",
            "move-first",
            "move-last",
        ] {
            let a: Action = s.parse().unwrap();
            let again: Action = a.to_string().parse().unwrap();
            assert_eq!(a, again, "{s}");
        }
    }

    #[test]
    fn rejects_bad_input() {
        assert!("spawn".parse::<Action>().is_err());
        assert!("quit now".parse::<Action>().is_err());
        assert!("adjust-width lots".parse::<Action>().is_err());
        assert!("set-layout".parse::<Action>().is_err());
        assert!("set-layout tabs".parse::<Action>().is_err());
        assert!("master-count 1.5".parse::<Action>().is_err());
        assert!("focus-workspace 0".parse::<Action>().is_err());
        assert!("resize 40".parse::<Action>().is_err());
        assert!("move-to-workspace".parse::<Action>().is_err());
        assert!("focus-workspace-next 2".parse::<Action>().is_err());
    }
}
