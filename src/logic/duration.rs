//! Times as texts.

/// `30s`, `15m`, `12h`, `1d`, `1w`, combined as in `1d12h`, or seconds alone.
pub fn seconds(text: &str) -> Option<u32> {
    let text = text.trim();
    if let Ok(n) = text.parse() {
        return Some(n);
    }
    let mut total = 0u32;
    let mut digits = String::new();
    for c in text.chars().filter(|c| !c.is_whitespace()) {
        if c.is_ascii_digit() {
            digits.push(c);
            continue;
        }
        let unit = match c.to_ascii_lowercase() {
            's' => 1,
            'm' => 60,
            'h' => 3600,
            'd' => 86_400,
            'w' => 604_800,
            _ => return None,
        };
        let n: u32 = digits.parse().ok()?;
        digits.clear();
        total = total.checked_add(n.checked_mul(unit)?)?;
    }
    (digits.is_empty() && !text.is_empty()).then_some(total)
}

/// Seconds as `1d 2h`, the two largest units.
pub fn time_left(seconds: u64) -> String {
    time_left_in(seconds, &["d", "h", "m", "s"])
}

/// [`time_left`] with the names of another language for days, hours, minutes and seconds.
pub fn time_left_in<S: AsRef<str>>(seconds: u64, names: &[S; 4]) -> String {
    let [day, hour, minute, second] = names;
    let units = [(86_400, day), (3600, hour), (60, minute), (1, second)];
    let mut rest = seconds;
    let mut out = String::new();
    let mut shown = 0;
    for (size, name) in units {
        let n = rest / size;
        rest %= size;
        if n > 0 {
            if shown > 0 {
                out.push(' ');
            }
            out.push_str(&n.to_string());
            out.push_str(name.as_ref());
            shown += 1;
        }
        if shown == 2 {
            break;
        }
    }
    if out.is_empty() {
        format!("0{}", second.as_ref())
    } else {
        out
    }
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
    fn times_read_and_show() {
        assert_eq!(seconds("90"), Some(90));
        assert_eq!(seconds("1d12h"), Some(129_600));
        assert_eq!(seconds("5x"), None);
        assert_eq!(seconds("m"), None);
        assert_eq!(seconds("99999999w"), None);
        assert_eq!(time_left(129_661), "1d 12h");
        assert_eq!(time_left(61), "1m 1s");
        assert_eq!(time_left(0), "0s");
        assert_eq!(time_left_in(90_060, &["T", "h", "min", "s"]), "1T 1h");
    }

    #[test]
    fn dates_are_right() {
        assert_eq!(date(0), "1970-01-01 00:00:00");
        assert_eq!(date(951_827_696), "2000-02-29 12:34:56");
        assert_eq!(date(1_798_034_709), "2026-12-23 14:05:09");
        assert_eq!(date(1_798_761_599), "2026-12-31 23:59:59");
    }
}
