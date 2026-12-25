//! Days, as many since 1970 as in Unix time.
use crate::source::now;

pub fn today() -> i64 {
    (now() / 86400) as i64
}

pub fn text(day: i64, ru: bool) -> String {
    let z = day + 719_468;
    let of_era = z.rem_euclid(146_097);
    let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year + year / 4 - year / 100);
    let from_march = (5 * of_year + 2) / 153;
    let d = of_year - (153 * from_march + 2) / 5 + 1;
    let m = (from_march + 2) % 12 + 1;
    let y = year + z.div_euclid(146_097) * 400 + i64::from(m <= 2);
    if ru { format!("{d:02}.{m:02}.{y}") } else { format!("{y}-{m:02}-{d:02}") }
}

/// The day of an ISO time.
pub fn of_iso(time: &str, ru: bool) -> Option<String> {
    let day = time.get(..10)?;
    let [y, m, d] = day.split('-').collect::<Vec<_>>().try_into().ok()?;
    Some(if ru { format!("{d}.{m}.{y}") } else { day.into() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_in_words() {
        let dates = ["1970-01-01", "2024-02-29", "2024-03-01", "2026-12-24"];
        assert_eq!([0, 19782, 19783, 20811].map(|d| text(d, false)), dates);
        assert_eq!(text(20811, true), "24.12.2026");
        assert_eq!(of_iso("2026-12-24T18:35:42Z", true).as_deref(), Some("24.12.2026"));
        assert_eq!(of_iso("", true), None);
    }
}
