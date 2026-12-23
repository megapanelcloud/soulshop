//! The plugin's folder: the shop files, the ledger and the log.

use std::io::{self, Write as _};
use std::path::Path;

use crate::config::Problems;

/// The shops written on the first start: name, section file, shop file.
const DEFAULTS: &[(&str, &str, &str)] = &include!("../defaults/list.rs");

/// The largest file that is read; shops are a few kilobytes.
const MAX_FILE: u64 = 4 * 1024 * 1024;

/// The texts of all files.
#[derive(Debug, Default)]
pub struct Sources {
    pub config: String,
    /// Name, section file and shop file, by name.
    pub shops: Vec<(String, String, Option<String>)>,
}

/// Whether a section can have this name: it is part of a file name and of permission nodes.
pub fn is_name(name: &str) -> bool {
    (1..=48).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// Writes the default shops unless there is a `sections` folder already.
pub fn write_defaults(dir: &Path) -> io::Result<()> {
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
                "sections/{name}.yml: a section's name has letters, digits, _ and - only"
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

/// Seconds since 1970 as `2026-12-23 14:05:09` (UTC).
pub fn date(seconds: u64) -> String {
    let (days, rest) = (seconds / 86_400, seconds % 86_400);
    // Days to a date, counted in 400-year cycles from March 1st of year 0.
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z % 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + u64::from(month <= 2);
    format!(
        "{year}-{month:02}-{day:02} {:02}:{:02}:{:02}",
        rest / 3600,
        rest / 60 % 60,
        rest % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_are_right() {
        assert_eq!(date(0), "1970-01-01 00:00:00");
        assert_eq!(date(951_827_696), "2000-02-29 12:34:56");
        assert_eq!(date(1_798_034_709), "2026-12-23 14:05:09");
        assert_eq!(date(1_798_761_599), "2026-12-31 23:59:59");
    }

    #[test]
    fn names_cannot_leave_the_folder() {
        assert!(is_name("Blocks_2-a"));
        for bad in ["", "../x", "a/b", "a.b", "ä", "a b"] {
            assert!(!is_name(bad), "{bad}");
        }
    }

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
        // Only config.toml is missing here; the server writes it.
        assert_eq!(problems.len(), 1, "{problems:?}");
    }
}
