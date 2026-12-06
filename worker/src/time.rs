//! Time without a date library: the Worker only needs "now" as RFC 3339 UTC and today's date.

pub trait Clock {
    /// Milliseconds since the Unix epoch.
    fn now_ms(&self) -> i64;
}

/// A clock that always says the same time (tests).
pub struct FixedClock(pub std::cell::Cell<i64>);

impl FixedClock {
    pub fn new(ms: i64) -> Self {
        FixedClock(std::cell::Cell::new(ms))
    }
    pub fn advance_secs(&self, s: i64) {
        self.0.set(self.0.get() + s * 1000);
    }
}

impl Clock for FixedClock {
    fn now_ms(&self) -> i64 {
        self.0.get()
    }
}

/// (year, month, day) of a day count since 1970-01-01 (H. Hinnant's civil_from_days).
pub fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// Days since 1970-01-01 of a (year, month, day) (H. Hinnant's days_from_civil).
pub fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = i64::from(m);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// `rfc3339` ("2026-12-02T09:30:00Z") moved `days` whole days, at the same time of day. `None`
/// unless it starts with a real "YYYY-MM-DD" date followed by a time.
pub fn add_days(rfc3339: &str, days: i64) -> Option<String> {
    let (date, time) = (rfc3339.get(..10)?, rfc3339.get(10..)?);
    let bytes = date.as_bytes();
    if bytes[4] != b'-' || bytes[7] != b'-' || !time.starts_with('T') {
        return None;
    }
    let y: i64 = date.get(..4)?.parse().ok()?;
    let m: u32 = date.get(5..7)?.parse().ok()?;
    let d: u32 = date.get(8..10)?.parse().ok()?;
    let day = days_from_civil(y, m, d);
    // Reject dates that don't exist (2026-02-30), which would otherwise roll over.
    if civil_from_days(day) != (y, m, d) {
        return None;
    }
    let (y, m, d) = civil_from_days(day + days);
    Some(format!("{y:04}-{m:02}-{d:02}{time}"))
}

/// "2026-12-02T09:30:00Z"
pub fn rfc3339(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let (y, m, d) = civil_from_days(secs.div_euclid(86_400));
    let s = secs.rem_euclid(86_400);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        s / 3600,
        s % 3600 / 60,
        s % 60
    )
}

/// "2026-12-02" (UTC)
pub fn utc_date(ms: i64) -> String {
    rfc3339(ms)[..10].to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn formats() {
        assert_eq!(rfc3339(0), "1970-01-01T00:00:00Z");
        assert_eq!(rfc3339(1_796_202_000_000), "2026-12-02T09:00:00Z");
        assert_eq!(rfc3339(951_782_400_000), "2000-02-29T00:00:00Z");
        assert_eq!(utc_date(1_796_202_000_000), "2026-12-02");
    }
}
