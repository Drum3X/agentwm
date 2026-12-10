//! Turns characters and key names into key presses in a keyboard layout, so an agent can type
//! text and press shortcuts by what they mean rather than by key position.

use smithay::input::keyboard::{Keysym, xkb};

/// Linux evdev codes: the key, and the modifier keys to hold while pressing it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stroke {
    pub key: u32,
    pub mods: Vec<u32>,
}

/// The keysym a character types; line breaks and tabs are the Return and Tab keys.
pub fn char_keysym(c: char) -> Keysym {
    match c {
        '\n' | '\r' => Keysym::Return,
        '\t' => Keysym::Tab,
        c => xkb::utf32_to_keysym(c as u32),
    }
}

/// A keysym by its name (`Return`, `Control_L`, `slash`) or its one character (`s`, `/`, `ğ`),
/// matching case only when it matters.
pub fn named_keysym(name: &str) -> Option<Keysym> {
    let mut chars = name.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        return Some(char_keysym(c)).filter(|k| k.raw() != xkb::keysyms::KEY_NoSymbol);
    }
    [xkb::KEYSYM_NO_FLAGS, xkb::KEYSYM_CASE_INSENSITIVE]
        .into_iter()
        .map(|flags| xkb::keysym_from_name(name, flags))
        .find(|k| k.raw() != xkb::keysyms::KEY_NoSymbol)
}

/// The key that types `keysym` in `layout`, with the fewest modifiers. Caps Lock is never used.
pub fn stroke_for(keymap: &xkb::Keymap, layout: u32, keysym: Keysym) -> Option<Stroke> {
    if keysym.raw() == xkb::keysyms::KEY_NoSymbol {
        return None;
    }
    let mut best: Option<Stroke> = None;
    keymap.key_for_each(|keymap, key| {
        for level in 0..keymap.num_levels_for_key(key, layout) {
            if !keymap
                .key_get_syms_by_level(key, layout, level)
                .contains(&keysym)
            {
                continue;
            }
            let mut masks = [0; 16];
            let n = keymap.key_get_mods_for_level(key, layout, level, &mut masks);
            for &mask in &masks[..n] {
                let Some(mods) = mod_keys(keymap, layout, mask) else {
                    continue;
                };
                if best.as_ref().is_none_or(|b| mods.len() < b.mods.len()) {
                    best = Some(Stroke {
                        key: key.raw() - 8,
                        mods,
                    });
                }
            }
        }
    });
    best
}

/// Keys that together set exactly the modifiers in `mask`, or `None` when one of them has no
/// key of its own (or is Caps Lock).
fn mod_keys(keymap: &xkb::Keymap, layout: u32, mask: xkb::ModMask) -> Option<Vec<u32>> {
    let mut keys = Vec::new();
    for index in 0..keymap.num_mods() {
        if mask & (1 << index) == 0 {
            continue;
        }
        let keysym = match keymap.mod_get_name(index) {
            xkb::MOD_NAME_SHIFT => Keysym::Shift_L,
            xkb::MOD_NAME_CTRL => Keysym::Control_L,
            xkb::MOD_NAME_ALT => Keysym::Alt_L,
            xkb::MOD_NAME_LOGO => Keysym::Super_L,
            xkb::MOD_NAME_ISO_LEVEL3_SHIFT => Keysym::ISO_Level3_Shift,
            "Mod3" | "LevelFive" => Keysym::ISO_Level5_Shift,
            _ => return None,
        };
        keys.push(plain_key(keymap, layout, keysym)?);
    }
    Some(keys)
}

/// The key whose first level is `keysym`, preferring the usual left modifier keys and right
/// Alt over the virtual keys some layouts add.
fn plain_key(keymap: &xkb::Keymap, layout: u32, keysym: Keysym) -> Option<u32> {
    const USUAL: [u32; 5] = [42, 29, 56, 125, 100];
    let mut found: Vec<u32> = Vec::new();
    keymap.key_for_each(|keymap, key| {
        if keymap
            .key_get_syms_by_level(key, layout, 0)
            .contains(&keysym)
        {
            found.push(key.raw() - 8);
        }
    });
    found
        .iter()
        .copied()
        .find(|k| USUAL.contains(k))
        .or_else(|| found.first().copied())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHIFT: u32 = 42;
    const ALTGR: u32 = 100;

    fn keymap(layout: &str) -> xkb::Keymap {
        let context = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
        xkb::Keymap::new_from_names(&context, "evdev", "pc105", layout, "", None, 0)
            .expect("keymap")
    }

    fn stroke(keymap: &xkb::Keymap, c: char) -> Option<(u32, Vec<u32>)> {
        stroke_for(keymap, 0, char_keysym(c)).map(|s| (s.key, s.mods))
    }

    #[test]
    fn turkish_letters_are_typed_by_meaning() {
        let tr = keymap("tr");
        assert_eq!(stroke(&tr, 'a'), Some((30, vec![])));
        assert_eq!(stroke(&tr, 'ğ'), Some((26, vec![])));
        assert_eq!(stroke(&tr, 'ı'), Some((23, vec![])));
        assert_eq!(stroke(&tr, 'i'), Some((40, vec![])));
        assert_eq!(stroke(&tr, 'İ'), Some((40, vec![SHIFT])));
        assert_eq!(stroke(&tr, 'I'), Some((23, vec![SHIFT])));
        assert_eq!(stroke(&tr, '@'), Some((16, vec![ALTGR])));
        assert_eq!(stroke(&tr, '\n'), Some((28, vec![])));
        assert_eq!(stroke(&tr, '中'), None);
    }

    #[test]
    fn key_names_find_their_keys() {
        let us = keymap("us");
        let key = |name: &str| stroke_for(&us, 0, named_keysym(name)?).map(|s| s.key);
        assert_eq!(key("Control_L"), Some(29));
        assert_eq!(key("control_l"), Some(29));
        assert_eq!(key("Return"), Some(28));
        assert_eq!(key("s"), Some(31));
        assert_eq!(key("F5"), Some(63));
        assert_eq!(key("/"), Some(53));
        assert_eq!(key("slash"), Some(53));
        assert_eq!(named_keysym("nonsense"), None);
        assert_eq!(stroke(&us, 'S'), Some((31, vec![SHIFT])));
    }
}
