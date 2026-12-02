//! Date conversions without pulling in a date crate.

/// Seconds between 1601-01-01 (FILETIME epoch) and 1970-01-01.
const FILETIME_TO_UNIX_SECS: i64 = 11_644_473_600;

/// Convert a FILETIME (100 ns ticks since 1601) to Unix seconds.
pub fn filetime_to_unix(ticks: i64) -> i64 {
    ticks / 10_000_000 - FILETIME_TO_UNIX_SECS
}

/// Days since 1970-01-01 for a civil date (Howard Hinnant's algorithm).
pub fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let m = i64::from(month);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Parse the registry `InstallDate` format `YYYYMMDD` into Unix seconds (UTC midnight).
pub fn parse_yyyymmdd(value: &str) -> Option<i64> {
    let s = value.trim();
    if s.len() != 8 || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let year: i64 = s[0..4].parse().ok()?;
    let month: u32 = s[4..6].parse().ok()?;
    let day: u32 = s[6..8].parse().ok()?;
    if !(1980..=2200).contains(&year) || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    Some(days_from_civil(year, month, day) * 86_400)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_install_dates() {
        assert_eq!(parse_yyyymmdd("19800101"), Some(315_532_800));
        assert_eq!(
            parse_yyyymmdd("19700101"),
            None,
            "implausible years are rejected"
        );
        assert_eq!(parse_yyyymmdd("20240229"), Some(1_709_164_800));
        assert_eq!(parse_yyyymmdd("2024-02-29"), None);
        assert_eq!(parse_yyyymmdd("20241301"), None);
        assert_eq!(parse_yyyymmdd(""), None);
    }

    #[test]
    fn converts_filetime() {
        // 2024-01-01T00:00:00Z
        assert_eq!(filetime_to_unix(133_485_408_000_000_000), 1_704_067_200);
    }
}
