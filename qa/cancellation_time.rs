#[path = "../worker/src/time.rs"]
mod time;

#[test]
fn cancellation_date_preserves_time_and_crosses_calendar_boundaries() {
    use time::add_days;
    for (start, days, end) in [
        ("2026-12-02T09:00:00Z", 14, "2026-12-16T09:00:00Z"),
        ("2026-12-22T09:37:12Z", 14, "2027-01-05T09:37:12Z"),
        ("2028-02-28T15:12:05Z", 1, "2028-02-29T15:12:05Z"),
        ("2028-02-29T15:12:05Z", 1, "2028-03-01T15:12:05Z"),
        ("2026-02-28T15:12:05Z", 1, "2026-03-01T15:12:05Z"),
    ] {
        assert_eq!(add_days(start, days).as_deref(), Some(end), "{start}");
    }
}

#[test]
fn invalid_dates_are_not_normalized_into_deadlines() {
    for bad in [
        "",
        "2026-02-30T09:00:00Z",
        "2026-12-02 09:00:00Z",
        "2026-13-01T00:00:00Z",
        "2026-01-00T00:00:00Z",
    ] {
        assert_eq!(time::add_days(bad, 14), None, "{bad}");
    }
}
