//! Shortcut strings such as `ctrl+s` or `ctrl+a Delete` turned into the keysym names the
//! compositor presses.

/// Splits `spec` into combos (separated by spaces), each a list of keysym names held together.
/// A letter in a combo with modifiers stands for its key, so `ctrl+S` is `ctrl+s`; add `shift`
/// for the shifted one.
pub fn parse(spec: &str) -> Result<Vec<Vec<String>>, String> {
    let combos: Vec<Vec<String>> = spec
        .split_whitespace()
        .map(combo)
        .collect::<Result<_, _>>()?;
    if combos.is_empty() {
        return Err("no keys given".into());
    }
    Ok(combos)
}

fn combo(text: &str) -> Result<Vec<String>, String> {
    let (rest, plus) = match text.strip_suffix("++") {
        Some(rest) => (rest, true),
        None if text == "+" => ("", true),
        None => (text, false),
    };
    let mut parts: Vec<&str> = if rest.is_empty() {
        Vec::new()
    } else {
        rest.split('+').collect()
    };
    if plus {
        parts.push("plus");
    }
    if parts.iter().any(|p| p.is_empty()) {
        return Err(format!("{text:?} has an empty key; write + as \"plus\""));
    }
    let several = parts.len() > 1;
    Ok(parts.into_iter().map(|p| name(p, several)).collect())
}

fn name(part: &str, in_combo: bool) -> String {
    let lower = part.to_ascii_lowercase();
    let alias = match lower.as_str() {
        "ctrl" | "control" => "Control_L",
        "shift" => "Shift_L",
        "alt" => "Alt_L",
        "altgr" => "ISO_Level3_Shift",
        "super" | "meta" | "win" | "logo" | "cmd" => "Super_L",
        "enter" | "return" => "Return",
        "esc" | "escape" => "Escape",
        "tab" => "Tab",
        "space" => "space",
        "backspace" => "BackSpace",
        "del" | "delete" => "Delete",
        "ins" | "insert" => "Insert",
        "up" => "Up",
        "down" => "Down",
        "left" => "Left",
        "right" => "Right",
        "pageup" | "pgup" => "Prior",
        "pagedown" | "pgdn" => "Next",
        "home" => "Home",
        "end" => "End",
        "menu" => "Menu",
        "plus" => "plus",
        "minus" => "minus",
        _ => "",
    };
    if !alias.is_empty() {
        return alias.into();
    }
    if let Some(n) = lower.strip_prefix('f')
        && n.parse::<u8>().is_ok_and(|n| (1..=35).contains(&n))
    {
        return format!("F{n}");
    }
    let mut chars = part.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) if in_combo && c.is_alphabetic() => c.to_lowercase().collect(),
        _ => part.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(spec: &str) -> Vec<Vec<&'static str>> {
        parse(spec)
            .unwrap()
            .into_iter()
            .map(|c| {
                c.into_iter()
                    .map(|s| &*Box::leak(s.into_boxed_str()))
                    .collect()
            })
            .collect()
    }

    #[test]
    fn shortcuts() {
        assert_eq!(p("ctrl+s"), [["Control_L", "s"]]);
        assert_eq!(p("Ctrl+S"), [["Control_L", "s"]]);
        assert_eq!(p("ctrl+shift+t"), [["Control_L", "Shift_L", "t"]]);
        assert_eq!(p("alt+F4"), [["Alt_L", "F4"]]);
        assert_eq!(
            p("ctrl+a Delete"),
            vec![vec!["Control_L", "a"], vec!["Delete"]]
        );
        assert_eq!(p("Return"), [["Return"]]);
        assert_eq!(p("enter"), [["Return"]]);
        assert_eq!(p("ctrl++"), [["Control_L", "plus"]]);
        assert_eq!(p("+"), [["plus"]]);
        assert_eq!(p("ctrl+ğ"), [["Control_L", "ğ"]]);
        assert_eq!(p("A"), [["A"]]);
        assert_eq!(p("ctrl+Page_Down"), [["Control_L", "Page_Down"]]);
        assert_eq!(p("pagedown"), [["Next"]]);
    }

    #[test]
    fn mistakes() {
        assert!(parse("").is_err());
        assert!(parse("   ").is_err());
        assert!(parse("ctrl+").is_err());
        assert!(parse("ctrl++s").is_err());
    }
}
