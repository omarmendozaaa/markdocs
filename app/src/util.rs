//! Formatos de texto en español.

use chrono::{DateTime, Datelike, Local, TimeZone};
use std::path::Path;

fn decimal(v: f64, digits: usize) -> String {
    let s = format!("{v:.digits$}");
    let s = if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.') } else { &s };
    s.replace('.', ",")
}

pub fn size(bytes: u64) -> String {
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut v = bytes as f64 / 1024.0;
    let mut unit = "KB";
    for u in ["MB", "GB"] {
        if v >= 1024.0 {
            v /= 1024.0;
            unit = u;
        }
    }
    format!("{} {unit}", decimal(v, if v < 10.0 { 1 } else { 0 }))
}

pub fn duration(ms: u64) -> String {
    match ms {
        0..1000 => format!("{ms} ms"),
        1000..60_000 => format!("{} s", decimal(ms as f64 / 1000.0, 1)),
        _ => format!("{} min {} s", ms / 60_000, ms % 60_000 / 1000),
    }
}

pub fn date(ms: f64) -> String {
    match Local.timestamp_millis_opt(ms as i64).single() {
        Some(d) => relative(d, Local::now()),
        None => "—".into(),
    }
}

fn relative(d: DateTime<Local>, now: DateTime<Local>) -> String {
    const MONTHS: [&str; 12] = ["ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sept", "oct", "nov", "dic"];
    match (now.date_naive() - d.date_naive()).num_days() {
        0 => format!("Hoy {}", d.format("%H:%M")),
        1 => "Ayer".into(),
        _ if d.year() == now.year() => format!("{} {}", d.day(), MONTHS[d.month0() as usize]),
        _ => format!("{} {} {}", d.day(), MONTHS[d.month0() as usize], d.year()),
    }
}

pub fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// Clave de ordenación alfabética sin mayúsculas ni tildes.
pub fn sort_key(t: &str) -> String {
    t.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'á' | 'à' | 'ä' | 'â' => 'a',
            'é' | 'è' | 'ë' | 'ê' => 'e',
            'í' | 'ì' | 'ï' | 'î' => 'i',
            'ó' | 'ò' | 'ö' | 'ô' => 'o',
            'ú' | 'ù' | 'ü' | 'û' => 'u',
            c => c,
        })
        .collect()
}

pub fn reveal(p: &Path) {
    let p = p.to_owned();
    // En Linux habla por D-Bus y puede tardar.
    std::thread::spawn(move || {
        let done = p.exists() && opener::reveal(&p).is_ok();
        if !done {
            let dir = p.ancestors().skip(1).find(|d| d.is_dir()).unwrap_or(&p);
            let _ = opener::open(dir);
        }
    });
}

pub fn open(p: &Path) {
    let p = p.to_owned();
    std::thread::spawn(move || opener::open(p));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spanish_formats() {
        assert_eq!((size(900), size(1536), size(20 << 20)), ("900 B".into(), "1,5 KB".into(), "20 MB".into()));
        assert_eq!((duration(500), duration(1500), duration(125_000)), ("500 ms".into(), "1,5 s".into(), "2 min 5 s".into()));
        let now = Local.with_ymd_and_hms(2026, 3, 10, 12, 0, 0).unwrap();
        let at = |y, m, d| relative(Local.with_ymd_and_hms(y, m, d, 9, 5, 0).unwrap(), now);
        assert_eq!(
            (at(2026, 3, 10), at(2026, 3, 9), at(2026, 1, 2), at(2025, 12, 31)),
            ("Hoy 09:05".into(), "Ayer".into(), "2 ene".into(), "31 dic 2025".into())
        );
    }
}
