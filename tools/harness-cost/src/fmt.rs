//! Output helpers: number formatting, a fixed-width table, and the time
//! window shared by the `report` commands.

use anyhow::{Result, bail};
use jiff::civil::Date;
use jiff::{Timestamp, Zoned};

pub fn thousands(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

pub fn usd(x: f64) -> String {
    format!("${x:.2}")
}

pub fn short(s: &str, width: usize) -> String {
    if s.chars().count() <= width {
        s.to_owned()
    } else {
        let head: String = s.chars().take(width.saturating_sub(1)).collect();
        format!("{head}…")
    }
}

/// Epoch ms → local calendar day `YYYY-MM-DD`.
pub fn local_day(ms: i64) -> String {
    Timestamp::from_millisecond(ms)
        .map(|t| t.to_zoned(jiff::tz::TimeZone::system()).date().to_string())
        .unwrap_or_else(|_| "?".to_owned())
}

/// Epoch ms → local calendar month `YYYY-MM`.
pub fn local_month(ms: i64) -> String {
    Timestamp::from_millisecond(ms)
        .map(|t| {
            t.to_zoned(jiff::tz::TimeZone::system())
                .strftime("%Y-%m")
                .to_string()
        })
        .unwrap_or_else(|_| "?".to_owned())
}

pub fn local_datetime(ms: i64) -> String {
    Timestamp::from_millisecond(ms)
        .map(|t| {
            t.to_zoned(jiff::tz::TimeZone::system())
                .strftime("%Y-%m-%d %H:%M")
                .to_string()
        })
        .unwrap_or_else(|_| "?".to_owned())
}

pub fn duration(ms: i64) -> String {
    let s = ms.max(0) / 1000;
    let (h, m) = (s / 3600, (s % 3600) / 60);
    if h > 0 {
        format!("{h}h{m:02}m")
    } else {
        format!("{m}m{:02}s", s % 60)
    }
}

/// Inclusive-exclusive `[lo, hi)` epoch-ms window plus a label.
#[derive(Debug, Clone)]
pub struct Window {
    pub lo: Option<i64>,
    pub hi: Option<i64>,
    pub label: String,
}

impl Window {
    pub fn contains(&self, ms: i64) -> bool {
        self.lo.is_none_or(|lo| ms >= lo) && self.hi.is_none_or(|hi| ms < hi)
    }

    /// `--all`, `--days N`, or `--month YYYY-MM` (default: current month),
    /// in the local time zone.
    pub fn from_args(all: bool, days: Option<u32>, month: Option<&str>) -> Result<Self> {
        let tz = jiff::tz::TimeZone::system();
        let now: Zoned = Zoned::now().with_time_zone(tz.clone());
        if all {
            return Ok(Self {
                lo: None,
                hi: None,
                label: "all history".into(),
            });
        }
        if let Some(n) = days {
            if n == 0 {
                bail!("--days must be at least 1");
            }
            let start = now
                .start_of_day()?
                .checked_sub(jiff::Span::new().days(i64::from(n) - 1))?;
            return Ok(Self {
                lo: Some(start.timestamp().as_millisecond()),
                hi: None,
                label: format!("last {n} day(s), since {}", start.date()),
            });
        }
        let (y, m) = match month {
            Some(s) => {
                let (y, m) = s
                    .split_once('-')
                    .and_then(|(y, m)| Some((y.parse::<i16>().ok()?, m.parse::<i8>().ok()?)))
                    .filter(|(_, m)| (1..=12).contains(m))
                    .ok_or_else(|| anyhow::anyhow!("--month must be YYYY-MM, got '{s}'"))?;
                (y, m)
            }
            None => (now.year(), now.month()),
        };
        let start = Date::new(y, m, 1)?.to_zoned(tz.clone())?;
        let end = start.checked_add(jiff::Span::new().months(1))?;
        Ok(Self {
            lo: Some(start.timestamp().as_millisecond()),
            hi: Some(end.timestamp().as_millisecond()),
            label: format!("month {y}-{m:02}"),
        })
    }
}

/// Minimal left/right-aligned column table.
pub struct Table {
    headers: Vec<(String, bool)>, // (title, right-aligned)
    rows: Vec<Vec<String>>,
}

impl Table {
    pub fn new(cols: &[(&str, bool)]) -> Self {
        Self {
            headers: cols.iter().map(|(t, r)| ((*t).to_owned(), *r)).collect(),
            rows: Vec::new(),
        }
    }

    pub fn row(&mut self, cells: Vec<String>) {
        self.rows.push(cells);
    }

    pub fn print(&self) {
        let n = self.headers.len();
        let mut widths: Vec<usize> = self
            .headers
            .iter()
            .map(|(t, _)| t.chars().count())
            .collect();
        for r in &self.rows {
            for (i, c) in r.iter().enumerate().take(n) {
                widths[i] = widths[i].max(c.chars().count());
            }
        }
        let line = |cells: &[String]| {
            let mut s = String::new();
            for (i, (_, right)) in self.headers.iter().enumerate() {
                let c = cells.get(i).map_or("", String::as_str);
                let pad = widths[i] - c.chars().count();
                if i > 0 {
                    s.push_str("  ");
                }
                if *right {
                    s.push_str(&" ".repeat(pad));
                    s.push_str(c);
                } else {
                    s.push_str(c);
                    s.push_str(&" ".repeat(pad));
                }
            }
            s.trim_end().to_owned()
        };
        let head: Vec<String> = self.headers.iter().map(|(t, _)| t.clone()).collect();
        println!("{}", line(&head));
        println!("{}", "-".repeat(widths.iter().sum::<usize>() + 2 * (n - 1)));
        for r in &self.rows {
            println!("{}", line(r));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_month_is_yyyy_mm() {
        // 2026-06-15 12:00 UTC: mid-month, same month in any timezone.
        let ms = 1_781_524_800_000;
        let m = local_month(ms);
        assert_eq!(m.len(), 7);
        assert_eq!(m, "2026-06");
        assert!(local_day(ms).starts_with(&m));
    }
}
