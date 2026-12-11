use regex::Regex;
use serde::Deserialize;

use crate::Error;

/// A window rule: when a new window matches, its settings apply. Later rules override earlier
/// ones for the settings they give.
#[derive(Debug, Clone)]
pub struct Rule {
    pub app_id: Option<Regex>,
    pub title: Option<Regex>,
    pub floating: Option<bool>,
    /// One-based.
    pub workspace: Option<usize>,
    /// Floating size in logical pixels.
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub corner_radius: Option<f64>,
    pub border: Option<bool>,
    pub shadow: Option<bool>,
    pub opacity: Option<f64>,
}

impl PartialEq for Rule {
    fn eq(&self, other: &Self) -> bool {
        let re = |r: &Option<Regex>| r.as_ref().map(|r| r.as_str().to_owned());
        re(&self.app_id) == re(&other.app_id)
            && re(&self.title) == re(&other.title)
            && self.floating == other.floating
            && self.workspace == other.workspace
            && self.width == other.width
            && self.height == other.height
            && self.corner_radius == other.corner_radius
            && self.border == other.border
            && self.shadow == other.shadow
            && self.opacity == other.opacity
    }
}

/// What the matching rules decided for one window.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct WindowSettings {
    pub floating: Option<bool>,
    pub workspace: Option<usize>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub corner_radius: Option<f64>,
    pub border: Option<bool>,
    pub shadow: Option<bool>,
    pub opacity: Option<f64>,
}

impl Rule {
    pub fn matches(&self, app_id: &str, title: &str) -> bool {
        self.app_id.as_ref().is_none_or(|r| r.is_match(app_id))
            && self.title.as_ref().is_none_or(|r| r.is_match(title))
    }
}

pub fn settings_for(rules: &[Rule], app_id: &str, title: &str) -> WindowSettings {
    let mut s = WindowSettings::default();
    for r in rules.iter().filter(|r| r.matches(app_id, title)) {
        s.floating = r.floating.or(s.floating);
        s.workspace = r.workspace.or(s.workspace);
        s.width = r.width.or(s.width);
        s.height = r.height.or(s.height);
        s.corner_radius = r.corner_radius.or(s.corner_radius);
        s.border = r.border.or(s.border);
        s.shadow = r.shadow.or(s.shadow);
        s.opacity = r.opacity.or(s.opacity);
    }
    s
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RawRule {
    app_id: Option<String>,
    title: Option<String>,
    floating: Option<bool>,
    workspace: Option<usize>,
    width: Option<u32>,
    height: Option<u32>,
    corner_radius: Option<f64>,
    border: Option<bool>,
    shadow: Option<bool>,
    opacity: Option<f64>,
}

impl RawRule {
    pub(crate) fn build(self, n: usize) -> Result<Rule, Error> {
        let err = |m: String| Error(format!("rules[{n}]: {m}"));
        let re = |p: Option<String>, what: &str| {
            p.map(|p| Regex::new(&p).map_err(|e| err(format!("{what}: {e}"))))
                .transpose()
        };
        if self.app_id.is_none() && self.title.is_none() {
            return Err(err("needs app_id or title to match".into()));
        }
        if self.workspace == Some(0) {
            return Err(err("workspace numbers start at 1".into()));
        }
        if self.width == Some(0) || self.height == Some(0) {
            return Err(err("width and height must be above 0".into()));
        }
        if self
            .corner_radius
            .is_some_and(|r| !(r.is_finite() && r >= 0.0))
        {
            return Err(err("corner_radius must be 0 or more".into()));
        }
        if self.opacity.is_some_and(|o| !(0.0..=1.0).contains(&o)) {
            return Err(err("opacity must be between 0 and 1".into()));
        }
        Ok(Rule {
            app_id: re(self.app_id, "app_id")?,
            title: re(self.title, "title")?,
            floating: self.floating,
            workspace: self.workspace,
            width: self.width,
            height: self.height,
            corner_radius: self.corner_radius,
            border: self.border,
            shadow: self.shadow,
            opacity: self.opacity,
        })
    }
}
