//! The plugin's folder: the shop files, the ledger and the log. The only module that loads
//! and saves.

pub mod shops;

use std::io::{self, Write as _};
use std::path::Path;

use crate::config::Problems;
use crate::lang;
use crate::logic::amounts::is_name;

/// The shops written on the first start: name, section file, shop file.
pub const DEFAULTS: &[(&str, &str, &str)] = &include!("../../defaults/list.rs");

/// The largest file that is read; shops are a few kilobytes.
const MAX_FILE: u64 = 4 * 1024 * 1024;

/// The texts of all files.
#[derive(Debug, Default)]
pub struct Sources {
    pub config: String,
    /// Name, section file and shop file, by name.
    pub shops: Vec<(String, String, Option<String>)>,
    /// The language files of `lang/` as (language, content).
    pub languages: Vec<(String, String)>,
}

/// The section of this name that is shipped: its name and file.
pub fn shipped_section(name: &str) -> Option<(&'static str, &'static str)> {
    DEFAULTS
        .iter()
        .find(|(shipped, ..)| shipped.eq_ignore_ascii_case(name))
        .map(|&(shipped, section, _)| (shipped, section))
}

/// Writes the language files that are missing, and the default shops unless there is a
/// `sections` folder already.
pub fn write_defaults(dir: &Path) -> io::Result<()> {
    let lang = dir.join("lang");
    std::fs::create_dir_all(&lang)?;
    for (code, text) in lang::SHIPPED {
        let path = lang.join(format!("{code}.json"));
        if !path.exists() {
            write(&path, text)?;
        }
    }
    let (sections, shops) = (dir.join("sections"), dir.join("shops"));
    if sections.exists() {
        return Ok(());
    }
    std::fs::create_dir_all(&shops)?;
    std::fs::create_dir_all(&sections)?;
    for (name, section, shop) in DEFAULTS {
        std::fs::write(shops.join(format!("{name}.yml")), shop)?;
        std::fs::write(sections.join(format!("{name}.yml")), section)?;
    }
    Ok(())
}

pub fn read_text(path: &Path) -> io::Result<String> {
    if std::fs::metadata(path)?.len() > MAX_FILE {
        return Err(io::Error::other("the file is too large"));
    }
    std::fs::read_to_string(path)
}

/// Reads every file; one that cannot be read is named in `problems`.
pub fn read(dir: &Path, problems: &mut Problems) -> io::Result<Sources> {
    let mut out = Sources {
        config: read_text(&dir.join("config.toml")).unwrap_or_else(|e| {
            problems.push(format!("config.toml: {e}; the defaults are used"));
            String::new()
        }),
        shops: Vec::new(),
        languages: languages(&dir.join("lang"), problems),
    };
    let mut names = Vec::new();
    for entry in std::fs::read_dir(dir.join("sections"))? {
        let file = entry?.file_name();
        let Some(name) = file.to_str().and_then(|f| f.strip_suffix(".yml")) else {
            continue;
        };
        if is_name(name) {
            names.push(name.to_owned());
        } else {
            problems.push(format!(
                "sections/{name}.yml: a section's name has letters, digits, _ and - only, \
                 and is not search or others"
            ));
        }
    }
    names.sort_by_key(|n| n.to_ascii_lowercase());
    names.dedup_by(|b, a| {
        let same = a.eq_ignore_ascii_case(b);
        if same {
            problems.push(format!("sections/{b}.yml: there is a section {a} already"));
        }
        same
    });
    for name in names {
        let file = |kind: &str| dir.join(kind).join(format!("{name}.yml"));
        let section = match read_text(&file("sections")) {
            Ok(text) => text,
            Err(e) => {
                problems.push(format!("sections/{name}.yml: {e}"));
                continue;
            }
        };
        let shop = match read_text(&file("shops")) {
            Ok(text) => Some(text),
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(e) => {
                problems.push(format!("shops/{name}.yml: {e}"));
                continue;
            }
        };
        out.shops.push((name, section, shop));
    }
    Ok(out)
}

fn languages(folder: &Path, problems: &mut Problems) -> Vec<(String, String)> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let file = entry.file_name();
        let Some(code) = file.to_str().and_then(|f| f.strip_suffix(".json")) else {
            continue;
        };
        match read_text(&entry.path()) {
            Ok(text) => found.push((code.to_owned(), text)),
            Err(e) => problems.push(format!("lang/{code}.json cannot be read: {e}")),
        }
    }
    found.sort();
    found
}

/// Replaces a file as a whole: after a crash there is the old one or the new one.
pub fn write(path: &Path, text: &str) -> io::Result<()> {
    let new = path.with_extension("new");
    let mut file = std::fs::File::create(&new)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    drop(file);
    std::fs::rename(&new, path)
}

pub fn append(path: &Path, text: &str) -> io::Result<()> {
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?
        .write_all(text.as_bytes())
}

/// The file of stock, limits and demand.
pub const LEDGER: &str = "market.tsv";

/// The ledger's text. One that cannot be read is set aside, so that the next save does not
/// destroy it. It has no size limit: the plugin wrote it.
pub fn read_ledger(dir: &Path) -> Option<String> {
    match std::fs::read_to_string(dir.join(LEDGER)) {
        Ok(text) => Some(text),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => {
            set_ledger_aside(dir);
            soulshale_plugin::error!("{LEDGER} cannot be read, stock and limits start again: {e}");
            None
        }
    }
}

/// Keeps a copy of a ledger that did not read as it should.
pub fn set_ledger_aside(dir: &Path) {
    let copy = dir.join(format!("{LEDGER}.bad"));
    if let Err(e) = std::fs::copy(dir.join(LEDGER), &copy) {
        soulshale_plugin::error!("{LEDGER} cannot be copied to {}: {e}", copy.display());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_shops_are_read_back() {
        let dir = std::env::temp_dir().join(format!("soulshop-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        write_defaults(&dir).unwrap();
        let mut problems = Vec::new();
        let sources = read(&dir, &mut problems).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(sources.shops.len(), DEFAULTS.len());
        assert!(sources.shops.iter().all(|(_, _, shop)| shop.is_some()));
        assert_eq!(sources.languages.len(), lang::SHIPPED.len());
        // Only config.toml is missing here; the server writes it.
        assert_eq!(problems.len(), 1, "{problems:?}");
    }
}
