//! Minimal plain-text table rendering for terminal output.

use jiff::Timestamp;
use jiff::tz::TimeZone;

/// Renders rows as left-aligned columns separated by two spaces. When
/// `max_width` is set, the last column is truncated to fit it.
pub fn render(headers: &[&str], rows: &[Vec<String>], max_width: Option<usize>) -> String {
    let cols = headers.len();
    let mut widths: Vec<usize> = headers.iter().map(|h| h.chars().count()).collect();
    for row in rows {
        for (w, cell) in widths.iter_mut().zip(row) {
            *w = (*w).max(cell.chars().count());
        }
    }
    let fixed: usize = widths[..cols - 1].iter().map(|w| w + 2).sum();
    let last_width = max_width.map(|m| m.saturating_sub(fixed).max(10));

    let mut out = String::new();
    let mut line = |cells: Vec<&str>| {
        let mut l = String::new();
        for (i, cell) in cells.iter().enumerate() {
            if i == cols - 1 {
                l.push_str(&truncate(cell, last_width.unwrap_or(usize::MAX)));
            } else {
                l.push_str(&format!("{cell:<w$}  ", w = widths[i]));
            }
        }
        out.push_str(l.trim_end());
        out.push('\n');
    };
    line(headers.to_vec());
    for row in rows {
        line(row.iter().map(String::as_str).collect());
    }
    out
}

pub fn truncate(s: &str, max: usize) -> String {
    let s = s.lines().next().unwrap_or("").trim();
    if s.chars().count() <= max {
        return s.to_owned();
    }
    let mut t: String = s.chars().take(max.saturating_sub(1)).collect();
    t.push('…');
    t
}

/// Compact relative age: "now", "5m", "3h", "2d", else a local date.
pub fn ago(ts: Option<Timestamp>, now: Timestamp) -> String {
    ago_in(ts, now, &TimeZone::system())
}

fn ago_in(ts: Option<Timestamp>, now: Timestamp, tz: &TimeZone) -> String {
    let Some(ts) = ts else { return "-".into() };
    let secs = (now.as_second() - ts.as_second()).max(0);
    match secs {
        s if s < 60 => "now".into(),
        s if s < 3_600 => format!("{}m", s / 60),
        s if s < 86_400 => format!("{}h", s / 3_600),
        s if s < 86_400 * 30 => format!("{}d", s / 86_400),
        _ => ts.to_zoned_datetime(tz.clone()).strftime("%Y-%m-%d").to_string(),
    }
}

/// Terminal width when stdout is a terminal; `None` when piped.
pub fn terminal_width() -> Option<usize> {
    use std::io::IsTerminal;
    if !std::io::stdout().is_terminal() {
        return None;
    }
    crossterm::terminal::size().ok().map(|(w, _)| w as usize)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncates_last_column_only() {
        let rows = vec![vec!["a".into(), "a long title here".into()]];
        let out = render(&["X", "TITLE"], &rows, Some(13));
        assert_eq!(out, "X  TITLE\na  a long ti…\n", "row is exactly 13 columns wide");
    }

    #[test]
    fn ages() {
        let now: Timestamp = "2026-11-28T12:00:00Z".parse().unwrap();
        let at = |s: &str| Some(s.parse::<Timestamp>().unwrap());
        assert_eq!(ago(at("2026-11-28T11:59:30Z"), now), "now");
        assert_eq!(ago(at("2026-11-28T11:00:00Z"), now), "1h");
        assert_eq!(ago(at("2026-11-25T12:00:00Z"), now), "3d");
        assert_eq!(ago(None, now), "-");

        let old = at("2026-10-02T03:00:00Z");
        assert_eq!(ago_in(old, now, &TimeZone::UTC), "2026-10-02");
        let los_angeles = TimeZone::get("America/Los_Angeles").unwrap();
        assert_eq!(ago_in(old, now, &los_angeles), "2026-10-01", "dates use the local zone");
    }
}
