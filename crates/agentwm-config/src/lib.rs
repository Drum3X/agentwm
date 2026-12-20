//! Config file, schema and defaults.
//!
//! Taken from kwm-config (github.com/Drum3X/kwm, 645c13d).

mod action;
mod agents;
mod anim;
mod background;
mod decoration;
mod include;
mod output;
mod rule;
mod theme;

use std::{collections::BTreeMap, fmt, path::Path};

pub use action::Action;
pub use agents::Agents;
pub use anim::{Anim, Animations, EFFECTS, EffectShader, Style};
pub use background::{Background, Fit};
pub use decoration::{Border, Color, Decoration, Paint, Shadow};
pub use include::files as config_files;
pub use output::{Mode as OutputMode, Output, Transform as OutputTransform};
pub use rule::{Rule, WindowSettings, settings_for};
use serde::Deserialize;
pub use theme::{
    ACCENTS, Appearance, BACKGROUND_TINT, ColorScheme, Cursor, GLASS_TINT_AMOUNT, GlassTint,
    PRESETS, Theme,
};

const DEFAULT: &str = include_str!("default.toml");

#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    pub startup: Vec<Vec<String>>,
    /// Started too when agentwm is the login session.
    pub session_startup: Vec<Vec<String>>,
    pub mod_key: ModKey,
    pub keyboard: Keyboard,
    pub touchpad: Pointer,
    pub mouse: Pointer,
    pub layout: agentwm_layout::Settings,
    /// Layout a new workspace starts with.
    pub default_layout: agentwm_layout::LayoutKind,
    /// Layouts the user's screens may use, in the order next-layout goes through them.
    pub enabled_layouts: Vec<agentwm_layout::LayoutKind>,
    pub workspaces: Workspaces,
    pub rules: Vec<Rule>,
    pub animations: Animations,
    pub decoration: Decoration,
    pub theme: Theme,
    pub background: Background,
    pub cursor: Cursor,
    pub outputs: Vec<Output>,
    pub xwayland: Xwayland,
    pub glass: Glass,
    pub agents: Agents,
    pub binds: Vec<Bind>,
}

/// Liquid glass under shell surfaces. Off, the compositor turns glass down and shells draw
/// plain surfaces instead.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Glass {
    pub enabled: bool,
}

impl Default for Glass {
    fn default() -> Self {
        Glass { enabled: true }
    }
}

/// X11 programs through xwayland-satellite; read only when agentwm starts.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Xwayland {
    pub off: bool,
    /// The xwayland-satellite to run; by default the one agentwm was built with, else from PATH.
    pub path: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Workspaces {
    /// Starting layout of a workspace made at each position on a screen; later ones use
    /// `layout.default`.
    pub layouts: Vec<agentwm_layout::LayoutKind>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModKey {
    Auto,
    Super,
    Alt,
    Ctrl,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Keyboard {
    pub layout: String,
    pub variant: String,
    pub options: String,
    pub repeat_delay: i32,
    pub repeat_rate: i32,
}

/// Settings for a touchpad or a mouse; tap and disable_while_typing only apply to touchpads.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pointer {
    pub tap: bool,
    pub natural_scroll: bool,
    pub disable_while_typing: bool,
    /// From -1 (slowest) to 1 (fastest).
    pub accel_speed: f64,
    /// Flat: the pointer moves the same for slow and fast hand movements.
    pub accel_flat: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Mods {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub super_: bool,
    /// The configurable "Mod" key, resolved by the compositor.
    pub mod_: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Bind {
    pub mods: Mods,
    /// XKB keysym name, matched case-insensitively.
    pub key: String,
    pub action: Action,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error(String);

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawConfig {
    startup: Option<Vec<String>>,
    session_startup: Option<Vec<String>>,
    mod_key: Option<String>,
    input: Option<RawInput>,
    layout: Option<RawLayout>,
    workspaces: Option<RawWorkspaces>,
    rules: Option<Vec<rule::RawRule>>,
    animations: Option<anim::RawAnimations>,
    decoration: Option<decoration::RawDecoration>,
    theme: Option<theme::RawTheme>,
    background: Option<background::RawBackground>,
    cursor: Option<theme::RawCursor>,
    outputs: Option<BTreeMap<String, output::RawOutput>>,
    xwayland: Option<RawXwayland>,
    glass: Option<RawGlass>,
    agents: Option<agents::RawAgents>,
    binds: Option<BTreeMap<String, String>>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawInput {
    keyboard: Option<RawKeyboard>,
    touchpad: Option<RawPointer>,
    mouse: Option<RawPointer>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawKeyboard {
    layout: Option<String>,
    variant: Option<String>,
    options: Option<String>,
    repeat_delay: Option<i32>,
    repeat_rate: Option<i32>,
}

#[derive(Deserialize, Default, Clone)]
#[serde(deny_unknown_fields)]
struct RawPointer {
    tap: Option<bool>,
    natural_scroll: Option<bool>,
    disable_while_typing: Option<bool>,
    accel_speed: Option<f64>,
    accel_profile: Option<String>,
}

fn pointer(
    name: &str,
    base: Option<RawPointer>,
    user: Option<RawPointer>,
) -> Result<Pointer, Error> {
    let (b, u) = (base.unwrap_or_default(), user.unwrap_or_default());
    let accel_speed = u.accel_speed.or(b.accel_speed).unwrap_or(0.0);
    if !(-1.0..=1.0).contains(&accel_speed) {
        return Err(Error(format!(
            "input.{name}.accel_speed must be between -1 and 1"
        )));
    }
    let accel_flat = match u.accel_profile.or(b.accel_profile).as_deref() {
        None | Some("adaptive") => false,
        Some("flat") => true,
        Some(other) => {
            return Err(Error(format!(
                "input.{name}.accel_profile: unknown value {other:?} (adaptive or flat)"
            )));
        }
    };
    Ok(Pointer {
        tap: u.tap.or(b.tap).unwrap_or(true),
        natural_scroll: u.natural_scroll.or(b.natural_scroll).unwrap_or(false),
        disable_while_typing: u
            .disable_while_typing
            .or(b.disable_while_typing)
            .unwrap_or(true),
        accel_speed,
        accel_flat,
    })
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawGlass {
    enabled: Option<bool>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawXwayland {
    off: Option<bool>,
    path: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawWorkspaces {
    layouts: Option<Vec<String>>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawLayout {
    gap: Option<f64>,
    outer_gap: Option<f64>,
    preset_widths: Option<Vec<f64>>,
    default_width: Option<f64>,
    default: Option<String>,
    enabled: Option<Vec<String>>,
    master_ratio: Option<f64>,
    master_count: Option<usize>,
    center_focused_column: Option<String>,
    always_center_single_column: Option<bool>,
    avoid_panels: Option<bool>,
}

impl Default for Config {
    fn default() -> Self {
        Self::parse("").expect("built-in default config is valid")
    }
}

impl Config {
    /// Settings for the screen named `name`, if the config has any.
    pub fn output(&self, name: &str) -> Option<&Output> {
        self.outputs.iter().find(|o| o.name == name)
    }

    /// Parses a user config and merges it over the built-in defaults.
    pub fn parse(user: &str) -> Result<Self, Error> {
        let base: RawConfig =
            toml::from_str(DEFAULT).map_err(|e| Error(format!("built-in config: {e}")))?;
        let user: RawConfig = toml::from_str(user).map_err(|e| Error(e.to_string()))?;
        merge(base, user)
    }

    /// Reads `path` and the files it includes; a missing file gives the defaults.
    pub fn load(path: &Path) -> Result<Self, Error> {
        if let Some((text, files)) = include::read(path)? {
            for file in &files[1..] {
                let own = std::fs::read_to_string(file).unwrap_or_default();
                let own = own.parse::<toml::Table>().map(|mut t| {
                    t.remove("include");
                    t.to_string()
                });
                if let Ok(own) = own {
                    Self::parse(&own).map_err(|e| Error(format!("{}: {e}", file.display())))?;
                }
            }
            return Self::parse(&text).map_err(|e| Error(format!("{}: {e}", path.display())));
        }
        match std::fs::read_to_string(path) {
            Ok(text) => Self::parse(&text).map_err(|e| Error(format!("{}: {e}", path.display()))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(Error(format!("{}: {e}", path.display()))),
        }
    }

    /// `$XDG_CONFIG_HOME/agentwm/config.toml`, falling back to `~/.config`.
    pub fn default_path() -> Option<std::path::PathBuf> {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .filter(|v| !v.is_empty())
            .map(std::path::PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| Path::new(&h).join(".config")))?;
        Some(base.join("agentwm").join("config.toml"))
    }
}

fn merge(base: RawConfig, user: RawConfig) -> Result<Config, Error> {
    let startup = user.startup.or(base.startup).unwrap_or_default();
    let startup = startup
        .iter()
        .map(|s| shlex::split(s).ok_or_else(|| Error(format!("startup: cannot parse {s:?}"))))
        .collect::<Result<Vec<_>, _>>()?;
    let session_startup = user
        .session_startup
        .or(base.session_startup)
        .unwrap_or_default()
        .iter()
        .map(|s| {
            shlex::split(s).ok_or_else(|| Error(format!("session_startup: cannot parse {s:?}")))
        })
        .collect::<Result<Vec<_>, _>>()?;

    let mod_key = match user.mod_key.or(base.mod_key).as_deref() {
        None | Some("auto") => ModKey::Auto,
        Some("super") => ModKey::Super,
        Some("alt") => ModKey::Alt,
        Some("ctrl") => ModKey::Ctrl,
        Some(other) => return Err(Error(format!("mod_key: unknown value {other:?}"))),
    };

    let (bi, ui) = (
        base.input.unwrap_or_default(),
        user.input.unwrap_or_default(),
    );
    let touchpad = pointer("touchpad", bi.touchpad, ui.touchpad)?;
    let mouse = pointer("mouse", bi.mouse, ui.mouse)?;
    let bk = bi.keyboard.unwrap_or_default();
    let uk = ui.keyboard.unwrap_or_default();
    let keyboard = Keyboard {
        layout: uk.layout.or(bk.layout).unwrap_or_default(),
        variant: uk.variant.or(bk.variant).unwrap_or_default(),
        options: uk.options.or(bk.options).unwrap_or_default(),
        repeat_delay: uk.repeat_delay.or(bk.repeat_delay).unwrap_or(600),
        repeat_rate: uk.repeat_rate.or(bk.repeat_rate).unwrap_or(25),
    };

    let bl = base.layout.unwrap_or_default();
    let ul = user.layout.unwrap_or_default();
    let defaults = agentwm_layout::Settings::default();
    let layout = agentwm_layout::Settings {
        gap: ul.gap.or(bl.gap).unwrap_or(defaults.gap),
        outer_gap: ul.outer_gap.or(bl.outer_gap).unwrap_or(defaults.outer_gap),
        preset_widths: ul
            .preset_widths
            .or(bl.preset_widths)
            .unwrap_or(defaults.preset_widths),
        default_width: ul
            .default_width
            .or(bl.default_width)
            .unwrap_or(defaults.default_width),
        master_ratio: ul
            .master_ratio
            .or(bl.master_ratio)
            .unwrap_or(defaults.master_ratio),
        master_count: ul
            .master_count
            .or(bl.master_count)
            .unwrap_or(defaults.master_count),
        center_focused_column: match ul
            .center_focused_column
            .or(bl.center_focused_column)
            .as_deref()
        {
            None | Some("never") => agentwm_layout::CenterColumn::Never,
            Some("always") => agentwm_layout::CenterColumn::Always,
            Some("on-overflow") => agentwm_layout::CenterColumn::OnOverflow,
            Some(other) => {
                return Err(Error(format!(
                    "layout.center_focused_column: unknown value {other:?}; known: never, always, on-overflow"
                )));
            }
        },
        always_center_single_column: ul
            .always_center_single_column
            .or(bl.always_center_single_column)
            .unwrap_or(defaults.always_center_single_column),
        avoid_panels: ul
            .avoid_panels
            .or(bl.avoid_panels)
            .unwrap_or(defaults.avoid_panels),
    };
    let enabled_layouts = match ul.enabled.or(bl.enabled) {
        None => agentwm_layout::LayoutKind::ALL.to_vec(),
        Some(names) => {
            let mut list: Vec<agentwm_layout::LayoutKind> = Vec::new();
            for name in names {
                let kind = name
                    .parse()
                    .map_err(|e| Error(format!("layout.enabled: {e}")))?;
                if list.contains(&kind) {
                    return Err(Error(format!("layout.enabled: {name} is listed twice")));
                }
                list.push(kind);
            }
            if list.is_empty() {
                return Err(Error("layout.enabled: list at least one layout".into()));
            }
            list
        }
    };
    let parse_default = |name: String| -> Result<agentwm_layout::LayoutKind, Error> {
        name.parse()
            .map_err(|e| Error(format!("layout.default: {e}")))
    };
    let default_layout = match ul.default {
        Some(name) => {
            let kind = parse_default(name)?;
            if !enabled_layouts.contains(&kind) {
                return Err(Error(format!(
                    "layout.default: {kind} is not in layout.enabled"
                )));
            }
            kind
        }
        None => match bl.default.map(parse_default).transpose()? {
            Some(kind) if enabled_layouts.contains(&kind) => kind,
            _ => enabled_layouts[0],
        },
    };
    if !(0.1..=0.9).contains(&layout.master_ratio) {
        return Err(Error(
            "layout: master_ratio must be between 0.1 and 0.9".into(),
        ));
    }
    if layout.gap < 0.0 || layout.outer_gap < 0.0 {
        return Err(Error("layout: gaps cannot be negative".into()));
    }
    let share = |v: f64| v > 0.0 && v <= 1.0;
    if !share(layout.default_width) || !layout.preset_widths.iter().all(|w| share(*w)) {
        return Err(Error(
            "layout: widths are shares of the screen, between 0 and 1".into(),
        ));
    }

    let bw = base.workspaces.unwrap_or_default();
    let uw = user.workspaces.unwrap_or_default();
    let layouts = uw
        .layouts
        .or(bw.layouts)
        .unwrap_or_default()
        .iter()
        .map(|n| {
            n.parse()
                .map_err(|e| Error(format!("workspaces.layouts: {e}")))
        })
        .collect::<Result<Vec<_>, _>>()?;
    if let Some(kind) = layouts.iter().find(|k| !enabled_layouts.contains(k)) {
        return Err(Error(format!(
            "workspaces.layouts: {kind} is not in layout.enabled"
        )));
    }
    let workspaces = Workspaces { layouts };

    let theme = theme::merge(
        base.theme.unwrap_or_default(),
        user.theme.unwrap_or_default(),
    )?;
    let background = background::merge(
        base.background.unwrap_or_default(),
        user.background.unwrap_or_default(),
    )?;
    let cursor = theme::merge_cursor(
        base.cursor.unwrap_or_default(),
        user.cursor.unwrap_or_default(),
    )?;
    let decoration = decoration::merge(
        base.decoration.unwrap_or_default(),
        user.decoration.unwrap_or_default(),
        &theme,
    )?;
    let animations = anim::merge(
        base.animations.unwrap_or_default(),
        user.animations.unwrap_or_default(),
    )?;

    let mut raw_outputs = base.outputs.unwrap_or_default();
    raw_outputs.extend(user.outputs.unwrap_or_default());
    let outputs = output::parse(raw_outputs)?;
    let (bx, ux) = (
        base.xwayland.unwrap_or_default(),
        user.xwayland.unwrap_or_default(),
    );
    let xwayland = Xwayland {
        off: ux.off.or(bx.off).unwrap_or(false),
        path: ux.path.or(bx.path).filter(|p| !p.is_empty()),
    };
    let glass = Glass {
        enabled: user
            .glass
            .and_then(|g| g.enabled)
            .or(base.glass.and_then(|g| g.enabled))
            .unwrap_or(true),
    };
    let agents = agents::merge(
        base.agents.unwrap_or_default(),
        user.agents.unwrap_or_default(),
    )?;

    let rules = base
        .rules
        .unwrap_or_default()
        .into_iter()
        .chain(user.rules.unwrap_or_default())
        .enumerate()
        .map(|(i, r)| r.build(i + 1))
        .collect::<Result<Vec<_>, _>>()?;

    let mut binds: BTreeMap<(Mods, String), Action> = BTreeMap::new();
    for (key, action) in base
        .binds
        .unwrap_or_default()
        .into_iter()
        .chain(user.binds.unwrap_or_default())
    {
        let (mods, keysym) = parse_key(&key)?;
        let id = (mods, keysym.to_lowercase());
        if action.trim() == "none" {
            binds.remove(&id);
            continue;
        }
        let action = action
            .parse::<Action>()
            .map_err(|e| Error(format!("binds.{key:?}: {e}")))?;
        binds.insert(id, action);
    }
    let binds = binds
        .into_iter()
        .map(|((mods, key), action)| Bind { mods, key, action })
        .collect();

    Ok(Config {
        startup,
        session_startup,
        mod_key,
        keyboard,
        touchpad,
        mouse,
        layout,
        default_layout,
        enabled_layouts,
        workspaces,
        rules,
        animations,
        decoration,
        theme,
        background,
        cursor,
        outputs,
        xwayland,
        glass,
        agents,
        binds,
    })
}

impl PartialOrd for Mods {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Mods {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        let key = |m: &Mods| (m.ctrl, m.alt, m.shift, m.super_, m.mod_);
        key(self).cmp(&key(other))
    }
}

fn parse_key(spec: &str) -> Result<(Mods, String), Error> {
    let mut mods = Mods::default();
    let mut parts: Vec<&str> = spec.split('+').map(str::trim).collect();
    let key = parts.pop().filter(|k| !k.is_empty());
    let Some(key) = key else {
        return Err(Error(format!("binds: {spec:?} has no key")));
    };
    for m in parts {
        match m.to_ascii_lowercase().as_str() {
            "mod" => mods.mod_ = true,
            "super" | "meta" | "win" => mods.super_ = true,
            "alt" => mods.alt = true,
            "ctrl" | "control" => mods.ctrl = true,
            "shift" => mods.shift = true,
            _ => return Err(Error(format!("binds: unknown modifier {m:?} in {spec:?}"))),
        }
    }
    Ok((mods, key.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use agentwm_layout::{Command, Direction};

    #[test]
    fn glass_is_on_unless_turned_off() {
        assert!(Config::parse("").unwrap().glass.enabled);
        assert!(
            !Config::parse("[glass]\nenabled = false")
                .unwrap()
                .glass
                .enabled
        );
        assert!(Config::parse("[glass]\nblur = 3").is_err());
    }

    fn bind<'a>(c: &'a Config, mods: Mods, key: &str) -> Option<&'a Action> {
        c.binds
            .iter()
            .find(|b| b.mods == mods && b.key == key)
            .map(|b| &b.action)
    }

    const MOD: Mods = Mods {
        ctrl: false,
        alt: false,
        shift: false,
        super_: false,
        mod_: true,
    };

    #[test]
    fn defaults_parse() {
        let c = Config::default();
        assert_eq!(c.mod_key, ModKey::Auto);
        assert_eq!(c.layout.gap, 8.0);
        assert_eq!(
            bind(&c, MOD, "h"),
            Some(&Action::Layout(Command::Focus(Direction::Left)))
        );
        assert_eq!(
            bind(&c, MOD, "return"),
            Some(&Action::Spawn(vec!["ptyxis".into(), "--new-window".into()]))
        );
    }

    #[test]
    fn user_values_override_and_none_removes() {
        let c = Config::parse(
            r#"
            mod_key = "super"
            startup = ["foot --server", "sh -c 'echo hi'"]
            [layout]
            gap = 0
            [input.keyboard]
            layout = "tr"
            [binds]
            "Mod+Return" = "spawn foot"
            "Mod+Q" = "none"
            "Super+Ctrl+X" = "quit"
            "#,
        )
        .unwrap();
        assert_eq!(c.mod_key, ModKey::Super);
        assert_eq!(c.layout.gap, 0.0);
        assert_eq!(c.layout.outer_gap, 8.0);
        assert_eq!(c.keyboard.layout, "tr");
        assert_eq!(c.startup[1], vec!["sh", "-c", "echo hi"]);
        assert_eq!(
            bind(&c, MOD, "return"),
            Some(&Action::Spawn(vec!["foot".into()]))
        );
        assert_eq!(bind(&c, MOD, "q"), None);
        let sx = Mods {
            super_: true,
            ctrl: true,
            ..Mods::default()
        };
        assert_eq!(bind(&c, sx, "x"), Some(&Action::Quit));
    }

    #[test]
    fn screens() {
        let c = Config::parse(
            "[outputs.\"eDP-1\"]\nscale = 1.3\nmode = \"1920x1080@144\"\n[outputs.\"HDMI-A-1\"]\nposition = { x = -1920, y = 0 }\ntransform = \"90\"\noff = true",
        )
        .unwrap();
        let e = c.output("eDP-1").unwrap();
        assert_eq!(e.scale, Some(1.3));
        assert_eq!(e.mode.unwrap().refresh, Some(144.0));
        assert_eq!(
            (e.mode.unwrap().width, e.mode.unwrap().height),
            (1920, 1080)
        );
        let h = c.output("HDMI-A-1").unwrap();
        assert!(h.off && h.position == Some((-1920, 0)));
        assert_eq!(h.transform, OutputTransform::Rotate90);
        assert!(c.output("DP-1").is_none());
        for bad in [
            "scale = 9.0",
            "mode = \"wide\"",
            "transform = \"sideways\"",
            "zoom = 2",
        ] {
            assert!(
                Config::parse(&format!("[outputs.x]\n{bad}")).is_err(),
                "{bad}"
            );
        }
        assert_eq!(
            Config::parse("[outputs.x]\nscale = 1.33333")
                .unwrap()
                .outputs[0]
                .scale,
            Some(160.0 / 120.0)
        );
    }

    #[test]
    fn touchpad_and_mouse_settings() {
        let d = Config::default();
        assert!(d.touchpad.tap && !d.touchpad.natural_scroll && d.touchpad.disable_while_typing);
        let c = Config::parse(
            "[input.touchpad]\nnatural_scroll = true\n[input.mouse]\naccel_speed = -0.5",
        )
        .unwrap();
        assert!(c.touchpad.natural_scroll && c.touchpad.tap);
        assert_eq!(c.mouse.accel_speed, -0.5);
        assert!(Config::parse("[input.mouse]\naccel_speed = 2.0").is_err());
        assert!(!c.mouse.accel_flat);
        let flat = Config::parse("[input.mouse]\naccel_profile = \"flat\"").unwrap();
        assert!(flat.mouse.accel_flat);
        assert!(Config::parse("[input.mouse]\naccel_profile = \"fast\"").is_err());
        assert!(Config::parse("[input.touchpad]\nspeed = 1.0").is_err());
    }

    #[test]
    fn rules_parse_and_merge() {
        let c = Config::parse(
            r#"
            [[rules]]
            app_id = "^org\\.kde\\."
            floating = true
            width = 400

            [[rules]]
            app_id = "kcalc"
            title = "Calculator"
            workspace = 3
            floating = false
            "#,
        )
        .unwrap();
        assert_eq!(c.rules.len(), 2);
        let s = settings_for(&c.rules, "org.kde.kcalc", "KCalc");
        assert_eq!(s.floating, Some(true));
        assert_eq!(s.width, Some(400));
        let s = settings_for(&c.rules, "org.kde.kcalc", "Calculator");
        assert_eq!((s.floating, s.workspace), (Some(false), Some(3)));
        assert_eq!(
            settings_for(&c.rules, "foot", "x"),
            WindowSettings::default()
        );
        assert!(Config::parse("[[rules]]\nfloating = true").is_err());
        assert!(Config::parse("[[rules]]\napp_id = \"(\"").is_err());
        assert!(Config::parse("[[rules]]\napp_id = \"a\"\nworkspace = 0").is_err());
        assert!(Config::parse("[[rules]]\napp_id = \"a\"\nopacity = 1.5").is_err());
    }

    #[test]
    fn nested_test_config_parses() {
        let c = Config::parse(include_str!("../../../docs/ic-ice.toml")).unwrap();
        let mods = Mods { ctrl: true, ..MOD };
        assert_eq!(
            bind(&c, mods, "2").map(ToString::to_string).as_deref(),
            Some("move-to-workspace 2")
        );
        assert_eq!(bind(&c, Mods { shift: true, ..MOD }, "2"), None);
    }

    #[test]
    fn animations_per_kind() {
        use agentwm_anim::{Curve, Motion};
        let d = Config::default().animations;
        assert_eq!(d.window_open.style, Style::Popin);
        assert_eq!(d.workspace_switch.style, Style::Slide);
        assert!(matches!(d.window_movement.motion, Motion::Spring(_)));
        let c = Config::parse(
            r#"
            [animations]
            enabled = false
            [animations.window_open]
            style = "slide"
            duration_ms = 300
            curve = "cubic-bezier 0.05 0.9 0.1 1.05"
            [animations.window_movement]
            spring = { stiffness = 300 }
            [animations.workspace_switch]
            style = "fade"
            off = true
            "#,
        )
        .unwrap();
        let a = c.animations;
        assert!(!a.enabled);
        assert_eq!(a.window_open.style, Style::Slide);
        assert_eq!(
            a.window_open.motion,
            Motion::Easing {
                duration: std::time::Duration::from_millis(300),
                curve: Curve::CubicBezier(0.05, 0.9, 0.1, 1.05)
            }
        );
        let Motion::Spring(s) = a.window_movement.motion else {
            panic!("movement should be a spring");
        };
        assert_eq!((s.stiffness, s.damping_ratio), (300.0, 1.0));
        assert!(a.workspace_switch.off);
        assert_eq!(a.window_close, d.window_close);

        // Only the duration given: the built-in curve stays.
        let c = Config::parse("[animations.window_close]\nduration_ms = 500").unwrap();
        let Motion::Easing { duration, curve } = c.animations.window_close.motion else {
            panic!("close should be an easing");
        };
        let Motion::Easing {
            curve: default_curve,
            ..
        } = d.window_close.motion
        else {
            panic!("close should be an easing");
        };
        assert_eq!((duration.as_millis(), curve), (500, default_curve));

        for bad in [
            "[animations.window_open]\nstyle = \"gnomed\"",
            "[animations.window_movement]\nstyle = \"fade\"",
            "[animations.workspace_switch]\nstyle = \"popin\"",
            "[animations.window_open]\ncurve = \"bounce\"",
            "[animations.window_open]\nduration_ms = 100\nspring = { stiffness = 5 }",
            "[animations.window_open]\nscale = 0",
            "[animations.window_resize]\nspring = { damping_ratio = 0 }",
            "[animations]\nstiffness = 800",
        ] {
            assert!(Config::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn errors_are_reported() {
        assert!(Config::parse("nonsense = 1").is_err());
        assert!(Config::parse("[binds]\n\"Mod+Q\" = \"fly\"").is_err());
        assert!(Config::parse("[binds]\n\"Hyper+Q\" = \"quit\"").is_err());
        assert!(Config::parse("[layout]\ndefault_width = 2").is_err());
        assert!(Config::parse("[layout]\ndefault = \"tabs\"").is_err());
        assert!(Config::parse("[layout]\nmaster_ratio = 1.0").is_err());
        let c = Config::parse("[layout]\ndefault = \"master\"").unwrap();
        assert_eq!(c.default_layout, agentwm_layout::LayoutKind::Master);
        assert!(Config::parse("mod_key = \"shift\"").is_err());
        assert!(
            Config::parse("[workspaces]\ncount = 4").is_err(),
            "workspaces are dynamic"
        );
        assert!(Config::parse("[workspaces]\nlayouts = [\"tabs\"]").is_err());
        let c = Config::parse("[workspaces]\nlayouts = [\"master\", \"dwindle\"]").unwrap();
        assert_eq!(c.workspaces.layouts[1], agentwm_layout::LayoutKind::Dwindle);
        assert!(Config::default().workspaces.layouts.is_empty());
        assert!(Config::default().animations.enabled);
        let c = Config::parse("[layout]\nenabled = [\"master\", \"dwindle\"]").unwrap();
        assert_eq!(
            c.enabled_layouts,
            [
                agentwm_layout::LayoutKind::Master,
                agentwm_layout::LayoutKind::Dwindle
            ]
        );
        assert_eq!(c.default_layout, agentwm_layout::LayoutKind::Master);
        assert_eq!(
            Config::default().enabled_layouts,
            agentwm_layout::LayoutKind::ALL
        );
        assert!(Config::parse("[layout]\nenabled = []").is_err());
        assert!(Config::parse("[layout]\nenabled = [\"master\", \"master\"]").is_err());
        assert!(Config::parse("[layout]\nenabled = [\"master\"]\ndefault = \"dwindle\"").is_err());
        assert!(
            Config::parse("[layout]\nenabled = [\"master\"]\n[workspaces]\nlayouts = [\"strip\"]")
                .is_err()
        );
        assert!(Config::parse("[animations]\nslowdown = 0").is_err());
    }

    #[test]
    fn agents_are_checked() {
        let c = Config::default();
        assert_eq!(c.agents.names, ["claude"]);
        assert_eq!(c.agents.screen, (1280, 800));
        assert_eq!(c.agents.layout, agentwm_layout::LayoutKind::Monocle);
        let c =
            Config::parse("[agents]\nnames = [\"claude\", \"codex-2\"]\nscreen = \"1920x1080\"")
                .unwrap();
        assert_eq!(c.agents.names, ["claude", "codex-2"]);
        assert_eq!(c.agents.screen, (1920, 1080));
        let c = Config::parse("[agents]\nlayout = \"dwindle\"").unwrap();
        assert_eq!(c.agents.layout, agentwm_layout::LayoutKind::Dwindle);
        assert!(
            Config::parse("[agents]\nnames = []")
                .unwrap()
                .agents
                .names
                .is_empty()
        );
        for bad in [
            "[agents]\nnames = [\"Claude\"]",
            "[agents]\nnames = [\"a b\"]",
            "[agents]\nnames = [\"\"]",
            "[agents]\nnames = [\"2x\"]",
            "[agents]\nnames = [\"a\", \"a\"]",
            "[agents]\nnames = [\"a/b\"]",
            "[agents]\nscreen = \"big\"",
            "[agents]\nscreen = \"100x100\"",
            "[agents]\nsize = \"1280x800\"",
            "[agents]\nlayout = \"tabs\"",
        ] {
            assert!(Config::parse(bad).is_err(), "{bad}");
        }
    }
}
