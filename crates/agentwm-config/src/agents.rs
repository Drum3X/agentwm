use serde::Deserialize;

use crate::Error;

/// Agents that can use agentwm; read only when agentwm starts.
#[derive(Debug, Clone, PartialEq)]
pub struct Agents {
    pub names: Vec<String>,
    /// Size of each agent's screen in logical pixels.
    pub screen: (i32, i32),
    /// Starting layout of the workspaces on agents' screens.
    pub layout: agentwm_layout::LayoutKind,
    /// Whether agentwm starts an accessibility bus in the user's session if it has none.
    pub user_accessibility: bool,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(crate) struct RawAgents {
    names: Option<Vec<String>>,
    screen: Option<String>,
    layout: Option<String>,
    user_accessibility: Option<bool>,
}

pub(crate) fn merge(base: RawAgents, user: RawAgents) -> Result<Agents, Error> {
    let names = user.names.or(base.names).unwrap_or_default();
    for (i, name) in names.iter().enumerate() {
        let valid = (1..=32).contains(&name.len())
            && name.starts_with(|c: char| c.is_ascii_lowercase())
            && name
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_');
        if !valid {
            return Err(Error(format!(
                "agents.names: {name:?} must be 1-32 lowercase letters, digits, - or _, \
                 starting with a letter"
            )));
        }
        if names[..i].contains(name) {
            return Err(Error(format!("agents.names: {name:?} is listed twice")));
        }
    }
    let screen = user.screen.or(base.screen).unwrap_or_default();
    let size = screen
        .split_once('x')
        .and_then(|(w, h)| Some((w.parse::<i32>().ok()?, h.parse::<i32>().ok()?)))
        .filter(|(w, h)| (320..=7680).contains(w) && (240..=4320).contains(h))
        .ok_or_else(|| {
            Error(format!(
                "agents.screen: {screen:?} should be WIDTHxHEIGHT, e.g. \"1280x800\""
            ))
        })?;
    let layout = user
        .layout
        .or(base.layout)
        .unwrap_or_default()
        .parse()
        .map_err(|e| Error(format!("agents.layout: {e}")))?;
    Ok(Agents {
        names,
        screen: size,
        layout,
        user_accessibility: user
            .user_accessibility
            .or(base.user_accessibility)
            .unwrap_or(true),
    })
}
