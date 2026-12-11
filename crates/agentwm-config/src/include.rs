//! `include = ["theme.toml"]`: other config files read before the one that names them. Its own
//! settings win; sections that can repeat (`[[rules]]`) keep the entries of both.

use std::path::{Path, PathBuf};

use toml::{Table, Value};

use crate::Error;

/// How deep includes may nest, which also stops a file from including itself forever.
const DEPTH: usize = 8;

/// The text of `path` with everything it includes merged in, and every file read for it (the
/// first is `path`). None when it includes nothing, so errors keep their line numbers.
pub fn read(path: &Path) -> Result<Option<(String, Vec<PathBuf>)>, Error> {
    let mut files = Vec::new();
    let table = load(path, 0, &mut files)?;
    if files.len() == 1 {
        return Ok(None);
    }
    let text = toml::to_string(&table).map_err(|e| Error(e.to_string()))?;
    Ok(Some((text, files)))
}

/// The files `path` reads, itself first, as far as they can be read: a change to any of them
/// is a change to the config.
pub fn files(path: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let _ = load(path, 0, &mut files);
    if files.is_empty() {
        files.push(path.to_path_buf());
    }
    files
}

fn load(path: &Path, depth: usize, files: &mut Vec<PathBuf>) -> Result<Table, Error> {
    let at = |e: &dyn std::fmt::Display| Error(format!("{}: {e}", path.display()));
    if depth > DEPTH {
        return Err(at(&"includes nest too deep (does a file include itself?)"));
    }
    files.push(path.to_path_buf());
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if depth == 0 && e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(at(&e)),
    };
    let mut table: Table = text.parse().map_err(|e| at(&e))?;
    let names = match table.remove("include") {
        None => Vec::new(),
        Some(Value::String(name)) => vec![name],
        Some(Value::Array(names)) => names
            .into_iter()
            .map(|n| match n {
                Value::String(s) => Ok(s),
                _ => Err(at(&"include: expected file names")),
            })
            .collect::<Result<_, _>>()?,
        Some(_) => return Err(at(&"include: expected a file name or a list of them")),
    };
    let dir = path.parent().unwrap_or(Path::new("."));
    let mut merged = Table::new();
    for name in names {
        let included = load(&dir.join(expand(&name)), depth + 1, files)?;
        overlay(&mut merged, included);
    }
    overlay(&mut merged, table);
    Ok(merged)
}

fn expand(name: &str) -> PathBuf {
    match (name.strip_prefix("~/"), std::env::var_os("HOME")) {
        (Some(rest), Some(home)) => Path::new(&home).join(rest),
        _ => PathBuf::from(name),
    }
}

/// Puts `top` over `base`: tables merge key by key, lists of tables add up, the rest is replaced.
fn overlay(base: &mut Table, top: Table) {
    for (key, value) in top {
        match (base.get_mut(&key), value) {
            (Some(Value::Table(b)), Value::Table(t)) => overlay(b, t),
            (Some(Value::Array(b)), Value::Array(t)) if b.iter().chain(&t).all(Value::is_table) => {
                b.extend(t)
            }
            (_, value) => {
                base.insert(key, value);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Config;

    fn dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("agentwm-include-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn included_files_come_first_and_the_including_file_wins() {
        let d = dir("merge");
        std::fs::write(
            d.join("theme.toml"),
            "[theme]\npreset = \"nord\"\n[decoration]\ncorner_radius = 4\n\
             [[rules]]\napp_id = \"firefox\"\nopacity = 0.5\n",
        )
        .unwrap();
        std::fs::create_dir_all(d.join("more")).unwrap();
        std::fs::write(d.join("more/gaps.toml"), "[layout]\ngap = 20\n").unwrap();
        std::fs::write(
            d.join("config.toml"),
            "include = [\"theme.toml\", \"more/gaps.toml\"]\n[decoration]\ncorner_radius = 12\n\
             [[rules]]\napp_id = \"kate\"\nopacity = 0.8\n",
        )
        .unwrap();
        let c = Config::load(&d.join("config.toml")).unwrap();
        let nord = Config::parse("[theme]\npreset = \"nord\"\n").unwrap();
        assert_eq!(c.theme, nord.theme);
        assert_eq!(c.decoration.corner_radius, 12.0);
        assert_eq!(c.layout.gap, 20.0);
        let apps: Vec<_> = c.rules.iter().map(|r| r.app_id.clone()).collect();
        assert_eq!(apps.len(), 2, "{apps:?}");
        assert_eq!(
            files(&d.join("config.toml")),
            [
                d.join("config.toml"),
                d.join("theme.toml"),
                d.join("more/gaps.toml")
            ]
        );
        assert_eq!(files(&d.join("none.toml")), [d.join("none.toml")]);
    }

    #[test]
    fn broken_includes_are_errors_that_name_the_file() {
        let d = dir("broken");
        std::fs::write(d.join("a.toml"), "include = \"b.toml\"\n").unwrap();
        std::fs::write(d.join("b.toml"), "include = \"a.toml\"\n").unwrap();
        let e = Config::load(&d.join("a.toml")).unwrap_err().to_string();
        assert!(e.contains("too deep"), "{e}");
        std::fs::write(d.join("c.toml"), "include = \"missing.toml\"\n").unwrap();
        let e = Config::load(&d.join("c.toml")).unwrap_err().to_string();
        assert!(e.contains("missing.toml"), "{e}");
        std::fs::write(d.join("d.toml"), "include = \"e.toml\"\n").unwrap();
        std::fs::write(d.join("e.toml"), "[layout]\ngap = \"wide\"\n").unwrap();
        let e = Config::load(&d.join("d.toml")).unwrap_err().to_string();
        assert!(e.contains("gap"), "{e}");
        std::fs::write(d.join("f.toml"), "include = 3\n").unwrap();
        assert!(Config::load(&d.join("f.toml")).is_err());
    }
}
