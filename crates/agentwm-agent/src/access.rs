//! What a program started by an agent needs so that its accessibility tree (AT-SPI) is there
//! for the agent to read: environment variables for every program, and a command line flag
//! for Chromium-based ones, which build no tree for web pages without it.

use std::path::Path;

/// Environment for every program an agent starts. Qt builds its tree only when a screen
/// reader is known to run, unless told to always do so.
pub const ENV: &[(&str, &str)] = &[
    ("QT_LINUX_ACCESSIBILITY_ALWAYS_ON", "1"),
    ("ACCESSIBILITY_ENABLED", "1"),
];

/// Variables that would turn the tree off, removed from what the program inherits.
pub const ENV_REMOVED: &[&str] = &["NO_AT_BRIDGE", "GTK_A11Y", "QT_ACCESSIBILITY"];

pub const CHROMIUM_FLAG: &str = "--force-renderer-accessibility";

/// Programs built on Chromium or Electron, by file name.
const CHROMIUM: &[&str] = &[
    "chromium",
    "chromium-browser",
    "chrome",
    "google-chrome",
    "google-chrome-stable",
    "google-chrome-beta",
    "google-chrome-unstable",
    "brave",
    "brave-browser",
    "microsoft-edge",
    "microsoft-edge-stable",
    "vivaldi",
    "vivaldi-stable",
    "opera",
    "electron",
    "code",
    "codium",
    "code-oss",
    "cursor",
    "discord",
    "slack",
    "obsidian",
    "signal-desktop",
    "element-desktop",
    "teams-for-linux",
    "spotify",
];

/// `argv` with the Chromium flag added after the program when it is a Chromium-based one and
/// does not have the flag yet.
pub fn command(argv: &[String]) -> Vec<String> {
    let mut out = argv.to_vec();
    let Some(program) = argv.first() else {
        return out;
    };
    let name = Path::new(program)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(program);
    let name = name.strip_prefix('.').unwrap_or(name);
    let name = name.strip_suffix("-wrapped").unwrap_or(name);
    if CHROMIUM.contains(&name) && !argv.iter().any(|a| a == CHROMIUM_FLAG) {
        out.insert(1, CHROMIUM_FLAG.into());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn argv(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn chromium_programs_get_the_flag_right_after_the_program() {
        assert_eq!(
            command(&argv(&["google-chrome-stable", "https://example.org"])),
            argv(&["google-chrome-stable", CHROMIUM_FLAG, "https://example.org"])
        );
        assert_eq!(
            command(&argv(&["/nix/store/x-vscode/bin/code", "."])),
            argv(&["/nix/store/x-vscode/bin/code", CHROMIUM_FLAG, "."])
        );
        assert_eq!(
            command(&argv(&["/opt/x/.chromium-wrapped"])),
            argv(&["/opt/x/.chromium-wrapped", CHROMIUM_FLAG])
        );
    }

    #[test]
    fn other_programs_and_repeated_flags_are_left_alone() {
        for a in [
            argv(&["kate", "a.txt"]),
            argv(&["firefox"]),
            argv(&["codex"]),
            argv(&["chromium", CHROMIUM_FLAG]),
            argv(&[]),
        ] {
            assert_eq!(command(&a), a);
        }
    }
}
