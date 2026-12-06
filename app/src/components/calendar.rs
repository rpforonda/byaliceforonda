//! Month grids: the day picker on the order form and the admin calendar share them.
//! Days are "YYYY-MM-DD" strings, weeks start on Monday.

use leptos::prelude::*;
use orders::form::parse_date;

pub const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
pub const WEEKDAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

fn days_in_month(y: i32, m: u32) -> u32 {
    match m {
        2 if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Days since 1970-01-01 (Howard Hinnant's days_from_civil).
fn civil_days(y: i32, m: u32, d: u32) -> i64 {
    let y = i64::from(if m <= 2 { y - 1 } else { y });
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = i64::from(m);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(d) - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

/// 0 = Monday.
fn weekday(y: i32, m: u32, d: u32) -> usize {
    (civil_days(y, m, d) + 3).rem_euclid(7) as usize
}

/// The visitor's own date, YYYY-MM-DD (only known in the browser).
#[cfg(feature = "hydrate")]
pub fn local_today() -> String {
    let now = js_sys::Date::new_0();
    ymd(
        now.get_full_year() as i32,
        now.get_month() + 1,
        now.get_date(),
    )
}

pub fn ymd(y: i32, m: u32, d: u32) -> String {
    format!("{y:04}-{m:02}-{d:02}")
}

/// The month's days in weeks of seven, padded with `None`.
pub fn month_weeks(y: i32, m: u32) -> Vec<[Option<String>; 7]> {
    let mut weeks = Vec::new();
    let mut week: [Option<String>; 7] = Default::default();
    let mut col = weekday(y, m, 1);
    for d in 1..=days_in_month(y, m) {
        week[col] = Some(ymd(y, m, d));
        col += 1;
        if col == 7 {
            weeks.push(std::mem::take(&mut week));
            col = 0;
        }
    }
    if col > 0 {
        weeks.push(week);
    }
    weeks
}

/// The month after (`+1`) or before (`-1`).
pub fn shift_month((y, m): (i32, u32), by: i32) -> (i32, u32) {
    let i = y * 12 + m as i32 - 1 + by;
    (i.div_euclid(12), (i.rem_euclid(12) + 1) as u32)
}

pub fn month_of(day: &str) -> Option<(i32, u32)> {
    parse_date(day.get(..10)?).map(|(y, m, _)| (y, m))
}

pub fn month_title((y, m): (i32, u32)) -> String {
    format!("{} {y}", MONTHS[(m - 1) as usize])
}

/// "Wednesday, 20 January 2027"
pub fn day_label(day: &str) -> String {
    const NAMES: [&str; 7] = [
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
        "Sunday",
    ];
    match parse_date(day) {
        Some((y, m, d)) => format!(
            "{}, {d} {} {y}",
            NAMES[weekday(y, m, d)],
            MONTHS[(m - 1) as usize]
        ),
        None => day.to_string(),
    }
}

/// The order form's date picker: today and later, minus the unavailable days, which are
/// greyed out and can't be picked.
#[component]
pub fn DayPicker(
    id: &'static str,
    value: RwSignal<String>,
    /// YYYY-MM-DD, empty until the page is live.
    today: RwSignal<String>,
    unavailable: RwSignal<Vec<String>>,
    #[prop(into)] on_pick: Callback<String>,
    #[prop(into)] invalid: Signal<bool>,
    #[prop(into)] described_by: Signal<Option<String>>,
) -> impl IntoView {
    let shown = RwSignal::new(None::<(i32, u32)>);
    let month = move || {
        shown
            .get()
            .or_else(|| month_of(&value.get()))
            .or_else(|| month_of(&today.get()))
    };
    let can_go_back = move || {
        let (Some(cur), Some(t)) = (month(), month_of(&today.get())) else {
            return false;
        };
        cur > t
    };
    view! {
        <div
            id=id
            class="day-picker"
            role="group"
            tabindex="-1"
            aria-labelledby=format!("{id}-label")
            aria-invalid=move || invalid.get().then_some("true")
            aria-describedby=move || described_by.get()
        >
            {move || match month() {
                None => view! { <p class="hoksi-hint">"Loading the calendar…"</p> }.into_any(),
                Some(cur) => {
                    let t = today.get();
                    let picked = value.get();
                    let taken = unavailable.get();
                    view! {
                        <div class="day-picker-head">
                            <button
                                type="button"
                                class="day-picker-nav"
                                aria-label="Previous month"
                                disabled=move || !can_go_back()
                                on:click=move |_| shown.set(Some(shift_month(cur, -1)))
                            >
                                "‹"
                            </button>
                            <p class="font-bold" aria-live="polite">{month_title(cur)}</p>
                            <button
                                type="button"
                                class="day-picker-nav"
                                aria-label="Next month"
                                on:click=move |_| shown.set(Some(shift_month(cur, 1)))
                            >
                                "›"
                            </button>
                        </div>
                        <table class="day-picker-grid">
                            <thead>
                                <tr>
                                    {WEEKDAYS.iter().map(|d| view! { <th scope="col" abbr=*d>{&d[..2]}</th> }).collect_view()}
                                </tr>
                            </thead>
                            <tbody>
                                {month_weeks(cur.0, cur.1)
                                    .into_iter()
                                    .map(|week| {
                                        view! {
                                            <tr>
                                                {week
                                                    .into_iter()
                                                    .map(|cell| match cell {
                                                        None => view! { <td></td> }.into_any(),
                                                        Some(day) => {
                                                            let past = day.as_str() < t.as_str();
                                                            let booked = taken.contains(&day);
                                                            let off = past || booked;
                                                            let selected = day == picked;
                                                            let n = day[8..].trim_start_matches('0').to_string();
                                                            let label = format!(
                                                                "{}{}",
                                                                day_label(&day),
                                                                if booked && !past { ", not available" } else { "" },
                                                            );
                                                            let d2 = day.clone();
                                                            view! {
                                                                <td>
                                                                    <button
                                                                        type="button"
                                                                        class="day-picker-day"
                                                                        class:booked=booked && !past
                                                                        class:selected=selected
                                                                        disabled=off
                                                                        aria-pressed=selected.to_string()
                                                                        aria-label=label
                                                                        on:click=move |_| on_pick.run(d2.clone())
                                                                    >
                                                                        {n}
                                                                    </button>
                                                                </td>
                                                            }
                                                            .into_any()
                                                        }
                                                    })
                                                    .collect_view()}
                                            </tr>
                                        }
                                    })
                                    .collect_view()}
                            </tbody>
                        </table>
                    }
                    .into_any()
                }
            }}
            <p class="hoksi-hint mt-2" aria-live="polite">
                {move || {
                    let v = value.get();
                    if v.is_empty() {
                        "No date chosen yet. Crossed-out days are already booked.".to_string()
                    } else {
                        format!("Chosen: {}", day_label(&v))
                    }
                }}
            </p>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid() {
        // 1 December 2026 is a Tuesday.
        let w = month_weeks(2026, 12);
        assert_eq!(w[0][0], None);
        assert_eq!(w[0][1].as_deref(), Some("2026-12-01"));
        assert_eq!(w.last().unwrap()[3].as_deref(), Some("2026-12-31"));
        assert_eq!(shift_month((2026, 12), 1), (2027, 1));
        assert_eq!(shift_month((2027, 1), -1), (2026, 12));
        assert_eq!(day_label("2027-01-20"), "Wednesday, 20 January 2027");
    }
}
