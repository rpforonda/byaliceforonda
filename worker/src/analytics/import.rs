//! Reading the platforms' own insights exports (CSV) into the common data model.
//!
//! Files are recognised by their column headers, not by a fixed layout, so the same reader takes
//! Meta Business Suite's exports (Instagram: one file per metric with "Date" and
//! "Primary" columns, or a per-post content file) and TikTok Studio's downloads (a daily overview,
//! follower history, per-video content). A header the reader doesn't know is left out and named
//! in the summary, never guessed.

use super::store::{AccountRow, AnalyticsStore, Change, ConnectionChange, PostRow};
use super::{CHANGE_TRIES, DAY_MS, admin_view, db, new_id};
use crate::handlers::{Ctx, MAX_JSON_BYTES, R, error, json, store_err};
use crate::http::{ApiRequest, ApiResponse};
pub use crate::time::days_from_civil;
use crate::time::{civil_from_days, rfc3339, utc_date};
use orders::analytics::{
    ImportResult, ManualFigures, PERIOD_CHOICES, PERIOD_DAYS, Platform, metric, metric_label,
    period_figure_name, period_label, post_metric_label,
};
use std::collections::{BTreeMap, BTreeSet};

pub use orders::analytics::{MAX_IMPORT_BYTES, parse_number};
/// Most data rows read from one file.
pub const MAX_ROWS: usize = 5_000;

/// What one column holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Date,
    /// Meta's per-metric files: the value column; the metric comes from the file's name or title.
    Primary,
    PostId,
    Permalink,
    PublishTime,
    Caption,
    PostType,
    /// The account's handle or the Page's name.
    Username,
    Reach,
    Views,
    Likes,
    Comments,
    Shares,
    Saves,
    Interactions,
    /// New follows that day.
    Follows,
    /// Total followers that day.
    Followers,
    /// Net change in followers that day.
    FollowerChange,
    ProfileVisits,
}

fn norm(s: &str) -> String {
    s.trim()
        .trim_matches('"')
        .to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// The field a header names, by the words the platforms use (English and German exports).
pub fn classify(header: &str) -> Option<Field> {
    use Field::*;
    let h = norm(header);
    let is = |names: &[&str]| names.iter().any(|n| h == *n);
    let has = |names: &[&str]| names.iter().any(|n| h.contains(n));
    // Clicks aren't part of the model ("Link clicks" would otherwise read as a link).
    if has(&["clicks", "klicks"]) {
        return None;
    }
    Some(if is(&["date", "datum", "day", "tag"]) {
        Date
    } else if is(&["primary", "primär", "value", "wert"]) {
        Primary
    } else if is(&[
        "account username",
        "username",
        "page name",
        "account name",
        "seitenname",
    ]) {
        Username
    } else if is(&["post id", "video id", "media id", "beitrags id", "id"]) {
        PostId
    } else if has(&["permalink", "link", "url"]) {
        Permalink
    } else if has(&[
        "publish time",
        "post time",
        "posted",
        "published",
        "veröffentlich",
        "create time",
    ]) {
        PublishTime
    } else if has(&[
        "description",
        "caption",
        "title",
        "video name",
        "beschreibung",
        "titel",
    ]) {
        Caption
    } else if has(&["post type", "media type", "beitragstyp"]) {
        PostType
    } else if has(&["follower change", "difference in followers", "net follow"]) {
        FollowerChange
    } else if is(&["followers", "follower", "total followers", "follower count"]) {
        Followers
    } else if has(&["follows", "new followers", "neue follower"]) {
        Follows
    } else if has(&[
        "profile view",
        "profile visit",
        "profilaufruf",
        "profilbesuch",
    ]) {
        ProfileVisits
    } else if has(&[
        "reactions comments and shares",
        "content interactions",
        "interactions",
        "engagement",
        "interaktionen",
    ]) {
        Interactions
    } else if has(&["reach", "reichweite", "viewers", "accounts reached"]) {
        Reach
    } else if has(&["views", "plays", "aufrufe", "wiedergaben"]) {
        Views
    } else if has(&["likes", "reactions", "gefällt", "reaktionen"]) {
        Likes
    } else if has(&["comments", "kommentare"]) {
        Comments
    } else if has(&["shares", "geteilt"]) {
        Shares
    } else if has(&["saves", "saved", "gespeichert"]) {
        Saves
    } else {
        return None;
    })
}

/// A Meta per-metric file's metric, from its file name or title line ("Reach.csv", "Views").
pub fn primary_field(name: &str) -> Option<Field> {
    let n = norm(name.trim_end_matches(".csv").trim_end_matches(".CSV"));
    match classify(&n) {
        Some(Field::Date | Field::Primary | Field::PostId | Field::Permalink) | None => None,
        Some(f) => Some(f),
    }
}

/// Text from the file's bytes: UTF-8 (with or without a BOM) or UTF-16 with a BOM, as Meta's
/// exports sometimes are.
pub fn decode(bytes: &[u8]) -> Result<String, String> {
    let utf16 = |le: bool| {
        let units: Vec<u16> = bytes[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&pair| {
                if le {
                    u16::from_le_bytes(pair)
                } else {
                    u16::from_be_bytes(pair)
                }
            })
            .collect();
        String::from_utf16(&units).map_err(|_| "The file's text couldn't be read.".to_string())
    };
    match bytes {
        [0xFF, 0xFE, ..] => utf16(true),
        [0xFE, 0xFF, ..] => utf16(false),
        [0xEF, 0xBB, 0xBF, rest @ ..] => {
            String::from_utf8(rest.to_vec()).map_err(|_| "The file isn't plain text.".into())
        }
        [0x50, 0x4B, ..] => Err(
            "That looks like an Excel file. Choose CSV when downloading, or save it as CSV first."
                .into(),
        ),
        _ => String::from_utf8(bytes.to_vec())
            .map_err(|_| "The file isn't plain text. Upload the CSV file.".into()),
    }
}

/// Rows of a CSV, comma, semicolon or tab separated, with quoted fields. A leading "sep=" line
/// (Excel's) is followed and dropped.
pub fn parse_csv(text: &str) -> Vec<Vec<String>> {
    let mut text = text.trim_start_matches('\u{feff}');
    let mut delim = None;
    if let Some(first) = text.lines().next()
        && let Some(d) = first.trim().strip_prefix("sep=")
    {
        delim = d.chars().next();
        text = &text[first.len()..];
        text = text.trim_start_matches(['\r', '\n']);
    }
    let delim = delim.unwrap_or_else(|| {
        let sample: String = text.lines().take(10).collect::<Vec<_>>().join("\n");
        [',', ';', '\t']
            .into_iter()
            .max_by_key(|d| sample.matches(*d).count())
            .unwrap_or(',')
    });
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    field.push('"');
                    chars.next();
                } else {
                    quoted = false;
                }
            } else {
                field.push(c);
            }
        } else if c == '"' && field.trim().is_empty() {
            field.clear();
            quoted = true;
        } else if c == delim {
            row.push(std::mem::take(&mut field));
        } else if c == '\n' || c == '\r' {
            if c == '\r' && chars.peek() == Some(&'\n') {
                chars.next();
            }
            row.push(std::mem::take(&mut field));
            if row.iter().any(|f| !f.trim().is_empty()) {
                rows.push(std::mem::take(&mut row));
            } else {
                row.clear();
            }
            if rows.len() > MAX_ROWS + 20 {
                break;
            }
        } else {
            field.push(c);
        }
    }
    row.push(field);
    if row.iter().any(|f| !f.trim().is_empty()) {
        rows.push(row);
    }
    rows
}

const MONTHS: [&str; 12] = [
    "january",
    "february",
    "march",
    "april",
    "may",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
];
const MONATE: [&str; 12] = [
    "januar",
    "februar",
    "märz",
    "april",
    "mai",
    "juni",
    "juli",
    "august",
    "september",
    "oktober",
    "november",
    "dezember",
];

/// A month from its name or an abbreviation of at least three letters ("Nov", "Sept.", "März").
/// A word that only starts like a month ("Market", "Augsburg") isn't one.
fn month_of(word: &str) -> Option<u32> {
    let w = word.to_lowercase();
    let w = w.trim_end_matches('.');
    if w.chars().count() < 3 {
        return None;
    }
    MONTHS
        .iter()
        .position(|m| m.starts_with(w))
        .or_else(|| MONATE.iter().position(|m| m.starts_with(w)))
        .map(|i| i as u32 + 1)
}

fn ymd(y: i64, m: u32, d: u32) -> Option<String> {
    (1..=12).contains(&m).then_some(())?;
    (1..=31).contains(&d).then_some(())?;
    (2000..=2100).contains(&y).then_some(())?;
    // 31 February isn't a day.
    (civil_from_days(days_from_civil(y, m, d)) == (y, m, d)).then_some(())?;
    Some(format!("{y:04}-{m:02}-{d:02}"))
}

/// A date as "YYYY-MM-DD" from the forms the exports use: "2026-11-03", "2026-11-03T07:00:00",
/// "11/03/2026" (US), "03.11.2026" (German), "Nov 3, 2026", "3 November 2026", "November 3"
/// (no year: the latest such date not after `today`).
pub fn parse_date(s: &str, today: &str) -> Option<String> {
    let s = s.trim().trim_matches('"');
    let b = s.as_bytes();
    if b.len() >= 10 && b[4] == b'-' && b[7] == b'-' {
        let y = s[..4].parse().ok()?;
        return ymd(y, s[5..7].parse().ok()?, s[8..10].parse().ok()?);
    }
    let first = s.split([' ', 'T']).next().unwrap_or(s);
    if first.contains('/') {
        let p: Vec<&str> = first.split('/').collect();
        if p.len() == 3 {
            let y: i64 = p[2].parse().ok()?;
            let y = if y < 100 { 2000 + y } else { y };
            return ymd(y, p[0].parse().ok()?, p[1].parse().ok()?);
        }
    }
    if first.matches('.').count() >= 2 {
        let p: Vec<&str> = first.split('.').filter(|x| !x.is_empty()).collect();
        if p.len() == 3 && p.iter().all(|x| x.chars().all(|c| c.is_ascii_digit())) {
            let y: i64 = p[2].parse().ok()?;
            let y = if y < 100 { 2000 + y } else { y };
            return ymd(y, p[1].parse().ok()?, p[0].parse().ok()?);
        }
    }
    // Month names.
    let words: Vec<&str> = s.split([' ', ',']).filter(|w| !w.is_empty()).collect();
    let month = words.iter().find_map(|w| month_of(w))?;
    let nums: Vec<i64> = words
        .iter()
        .filter_map(|w| w.trim_end_matches('.').parse().ok())
        .collect();
    let (day, year) = match nums.as_slice() {
        [d] => (*d, None),
        [d, y, ..] if *y > 31 => (*d, Some(*y)),
        [y, d, ..] if *y > 31 => (*d, Some(*y)),
        _ => return None,
    };
    let day = u32::try_from(day).ok()?;
    match year {
        Some(y) => ymd(y, month, day),
        None => {
            let ty: i64 = today.get(..4)?.parse().ok()?;
            let this = ymd(ty, month, day)?;
            if this.as_str() <= today {
                Some(this)
            } else {
                ymd(ty - 1, month, day)
            }
        }
    }
}

/// The day-level metric a field is stored as.
pub fn day_metric(f: Field) -> Option<&'static str> {
    Some(match f {
        Field::Reach => metric::REACH_DAY,
        Field::Views => metric::VIEWS_DAY,
        Field::Followers => metric::FOLLOWERS,
        Field::FollowerChange => metric::FOLLOWER_CHANGE_DAY,
        Field::Follows => metric::FOLLOWS_DAY,
        Field::ProfileVisits => metric::PROFILE_VISITS_DAY,
        Field::Interactions => metric::INTERACTIONS_DAY,
        Field::Likes => "likes",
        Field::Comments => "comments",
        Field::Shares => "shares",
        Field::Saves => "saved",
        _ => return None,
    })
}

/// A post's stored metric name.
pub fn post_metric(f: Field) -> Option<&'static str> {
    Some(match f {
        Field::Reach => "reach",
        Field::Views => "views",
        Field::Likes => "likes",
        Field::Comments => "comments",
        Field::Shares => "shares",
        Field::Saves => "saved",
        Field::Interactions => "total_interactions",
        _ => return None,
    })
}

/// What a file turned out to be.
#[derive(Debug, Clone, PartialEq)]
pub enum Parsed {
    /// (day, metric, value), oldest first.
    Daily(Vec<(String, String, f64)>),
    Posts(Vec<ParsedPost>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParsedPost {
    pub id: String,
    pub posted_at: String,
    pub permalink: String,
    pub caption: String,
    pub kind: String,
    pub metrics: Vec<(String, f64)>,
}

pub struct Reading {
    pub parsed: Parsed,
    /// The account's handle or Page name, when the file names it.
    pub username: String,
    /// Headers that weren't recognised and were left out.
    pub skipped: Vec<String>,
}

fn cell(r: &[String], i: usize) -> &str {
    r.get(i).map(String::as_str).unwrap_or("")
}

/// Reads one export. `name` is the file's name (Meta names per-metric files after the metric).
pub fn read(bytes: &[u8], name: &str, today: &str) -> Result<Reading, String> {
    if bytes.len() > MAX_IMPORT_BYTES {
        return Err("The file is over 1 MB. Export a shorter date range.".into());
    }
    let text = decode(bytes)?;
    let rows = parse_csv(&text);
    // The header row is the first with a column we know that also carries a date or a post link.
    let mut title = String::new();
    let mut header_at = None;
    for (i, r) in rows.iter().enumerate().take(15) {
        let fields: Vec<Option<Field>> = r.iter().map(|h| classify(h)).collect();
        let has = |f: Field| fields.contains(&Some(f));
        if (has(Field::Date) && fields.iter().flatten().count() >= 2)
            || has(Field::Permalink)
            || (has(Field::PostId) && fields.iter().flatten().count() >= 3)
        {
            header_at = Some(i);
            break;
        }
        if r.len() == 1 && title.is_empty() {
            title = r[0].clone();
        }
    }
    let Some(h) = header_at else {
        return Err(
            "No date or post column was found. Upload the CSV exactly as the platform exported it."
                .into(),
        );
    };
    let header = &rows[h];
    let mut cols: Vec<(usize, Field)> = Vec::new();
    let mut skipped = Vec::new();
    for (i, name) in header.iter().enumerate() {
        match classify(name) {
            Some(f) if !cols.iter().any(|(_, g)| *g == f) => cols.push((i, f)),
            Some(_) => {}
            None if name.trim().is_empty() => {}
            None => skipped.push(name.trim().to_string()),
        }
    }
    let data = &rows[h + 1..rows.len().min(h + 1 + MAX_ROWS)];
    let col = |f: Field| cols.iter().find(|(_, g)| *g == f).map(|(i, _)| *i);

    let is_posts = col(Field::Permalink).is_some()
        || (col(Field::PostId).is_some() && col(Field::Date).is_none());
    if is_posts {
        let mut posts = Vec::new();
        for r in data {
            let permalink = col(Field::Permalink)
                .map(|i| cell(r, i).trim().to_string())
                .filter(|l| l.starts_with("https://"))
                .unwrap_or_default();
            let id = col(Field::PostId)
                .map(|i| cell(r, i).trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| permalink.clone());
            if id.is_empty() {
                continue;
            }
            let posted_at = col(Field::PublishTime)
                .or(col(Field::Date))
                .and_then(|i| parse_date(cell(r, i), today))
                .unwrap_or_default();
            let metrics = cols
                .iter()
                .filter_map(|(i, f)| {
                    Some((post_metric(*f)?.to_string(), parse_number(cell(r, *i))?))
                })
                .collect();
            posts.push(ParsedPost {
                id: id.chars().take(200).collect(),
                posted_at,
                permalink: permalink.chars().take(500).collect(),
                caption: col(Field::Caption)
                    .map(|i| cell(r, i).chars().take(140).collect())
                    .unwrap_or_default(),
                kind: col(Field::PostType)
                    .map(|i| cell(r, i).trim().to_lowercase().chars().take(30).collect())
                    .unwrap_or_default(),
                metrics,
            });
        }
        if posts.is_empty() {
            return Err("The file has no posts in it.".into());
        }
        let username = col(Field::Username)
            .and_then(|i| {
                data.iter()
                    .map(|r| cell(r, i).trim())
                    .find(|s| !s.is_empty())
            })
            .unwrap_or_default()
            .trim_start_matches('@')
            .chars()
            .take(100)
            .collect();
        return Ok(Reading {
            parsed: Parsed::Posts(posts),
            username,
            skipped,
        });
    }

    let date_col = col(Field::Date).ok_or("No date column was found.")?;
    // Meta's per-metric files: the "Primary" column is the metric the file is named after.
    let primary = if col(Field::Primary).is_some() {
        Some(
            primary_field(name)
                .or_else(|| primary_field(&title))
                .ok_or(
                    "This file doesn't say which figure it holds. Keep the file name Meta gave it, \
                     such as Reach.csv.",
                )?,
        )
    } else {
        None
    };
    let mut out = Vec::new();
    for r in data {
        let Some(day) = parse_date(cell(r, date_col), today) else {
            continue;
        };
        for (i, f) in &cols {
            let f = if *f == Field::Primary {
                match primary {
                    Some(p) => p,
                    None => continue,
                }
            } else {
                *f
            };
            if let (Some(m), Some(v)) = (day_metric(f), parse_number(cell(r, *i))) {
                out.push((day.clone(), m.to_string(), v));
            }
        }
    }
    if out.is_empty() {
        return Err("No dated figures were found in the file.".into());
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(Reading {
        parsed: Parsed::Daily(out),
        username: String::new(),
        skipped,
    })
}

// ---- endpoints -------------------------------------------------------------------------------

/// Oldest day an import or typed figure may describe.
const OLDEST_DAYS: i64 = 3 * 366;

/// Days since 1970-01-01 for "YYYY-MM-DD".
fn day_number(day: &str) -> Option<i64> {
    let y = day.get(..4)?.parse().ok()?;
    let m = day.get(5..7)?.parse().ok()?;
    let d = day.get(8..10)?.parse().ok()?;
    Some(days_from_civil(y, m, d))
}

/// The platform's 28-day total of a day-by-day count, for the last day the file covers all 28
/// days of: (day, total). Only for counts that add up (views, interactions), never reach.
pub fn period_total(per_day: &BTreeMap<String, f64>) -> Option<(String, f64)> {
    let (last, _) = per_day.iter().next_back()?;
    let end = day_number(last)?;
    let days: BTreeSet<i64> = per_day.keys().filter_map(|d| day_number(d)).collect();
    let covered = (end - 27..=end).all(|d| days.contains(&d));
    covered.then(|| {
        let total = per_day
            .iter()
            .filter(|(d, _)| day_number(d).is_some_and(|n| n > end - 28))
            .map(|(_, v)| v)
            .sum();
        (last.clone(), total)
    })
}

/// The 28-day views and interactions an imported day-by-day file adds up to.
pub fn derived_totals(rows: &[(String, String, f64)]) -> Vec<(String, String, f64)> {
    let mut views = BTreeMap::new();
    let mut inter = BTreeMap::new();
    let mut parts: BTreeMap<String, f64> = BTreeMap::new();
    for (day, m, v) in rows {
        match m.as_str() {
            metric::VIEWS_DAY => {
                views.insert(day.clone(), *v);
            }
            metric::INTERACTIONS_DAY => {
                inter.insert(day.clone(), *v);
            }
            "likes" | "comments" | "shares" | "saved" => {
                *parts.entry(day.clone()).or_default() += v;
            }
            _ => {}
        }
    }
    if inter.is_empty() {
        inter = parts;
    }
    let mut out = Vec::new();
    if let Some((d, v)) = period_total(&views) {
        out.push((d, metric::VIEWS_28D.to_string(), v));
    }
    if let Some((d, v)) = period_total(&inter) {
        out.push((d, metric::INTERACTIONS_28D.to_string(), v));
    }
    // These are 28-day totals, whatever period was typed for those days before.
    let days: BTreeSet<String> = out.iter().map(|r| r.0.clone()).collect();
    out.extend(
        days.into_iter()
            .map(|d| (d, metric::PERIOD.to_string(), f64::from(PERIOD_DAYS))),
    );
    out
}

/// A TikTok video's id from its link (…/video/7301234567890), so imported and collected videos
/// are the same row.
fn tiktok_id(link: &str) -> Option<String> {
    let rest = link.split("/video/").nth(1)?;
    let id: String = rest.chars().take_while(char::is_ascii_digit).collect();
    (!id.is_empty()).then_some(id)
}

/// Figures the admin brings, for [`store_import`].
enum Import<'a> {
    Daily(&'a [(String, String, f64)]),
    Posts(&'a [PostRow]),
    /// Typed in: one day's values.
    Manual(&'a str, &'a [(String, f64)]),
}

/// Stores what the admin brings, together with what it says about the platform: it shows on the
/// dashboard with its figures marked as imported, or stays as it is when an account is connected
/// through the API. Returns the names of figures removed because they covered another period.
async fn store_import(
    store: &dyn AnalyticsStore,
    p: Platform,
    username: &str,
    import: Import<'_>,
    stamp: &str,
) -> R<Vec<String>> {
    for _ in 0..CHANGE_TRIES {
        let stored = store.connection(p).await.map_err(store_err)?;
        let revision = new_id()?;
        let row = imported_account(stored.account, p, username, stamp);
        let c = ConnectionChange {
            account: row.as_ref().map_or(Change::Keep, Change::Set),
            ..ConnectionChange::new(p, &stored.revision, &revision, stamp)
        };
        let removed = match import {
            Import::Daily(rows) => store.put_daily_rows(rows, "import", &c).await,
            Import::Posts(rows) => store
                .put_posts(rows, &c)
                .await
                .map(|stored| stored.then(Vec::new)),
            Import::Manual(day, values) => store.put_daily(day, values, "manual", &c).await,
        };
        if let Some(removed) = removed.map_err(store_err)? {
            return Ok(removed);
        }
    }
    Err(error(
        409,
        "The platform's connection changed in the meantime, so nothing was stored. Reload the \
         page, check whose figures it shows, and try again.",
    ))
}

/// The account row once figures were imported, or `None` when one is connected through the API.
fn imported_account(
    existing: Option<AccountRow>,
    p: Platform,
    username: &str,
    stamp: &str,
) -> Option<AccountRow> {
    if existing.as_ref().is_some_and(|a| a.source == "api") {
        return None;
    }
    let mut row = existing.unwrap_or(AccountRow {
        platform: p,
        account_id: String::new(),
        username: String::new(),
        source: "import".into(),
        connected_at: stamp.into(),
        last_sync_at: None,
        last_error: String::new(),
    });
    if !username.trim().is_empty() {
        row.username = username
            .trim()
            .trim_start_matches('@')
            .chars()
            .take(100)
            .collect();
    }
    row.last_sync_at = Some(stamp.into());
    row.last_error.clear();
    Some(row)
}

fn labels<'a>(names: impl Iterator<Item = &'a str>, post: bool) -> Vec<String> {
    let set: BTreeSet<&str> = names.filter(|n| *n != metric::PERIOD).collect();
    set.into_iter()
        .map(|n| {
            if post {
                post_metric_label(n).to_string()
            } else {
                metric_label(n).to_string()
            }
        })
        .collect()
}

/// `POST /api/admin/analytics/{platform}/import?name=<file name>`: one exported CSV as the body.
pub async fn upload(ctx: &Ctx<'_>, req: &ApiRequest, p: Platform) -> R<ApiResponse> {
    let store = db(ctx)?;
    if req.body.is_empty() {
        return Err(error(400, "Choose a file to upload."));
    }
    if req.body.len() > MAX_IMPORT_BYTES {
        return Err(error(
            413,
            "The file is over 1 MB. Export a shorter date range.",
        ));
    }
    let now = ctx.clock.now_ms();
    let today = utc_date(now);
    let oldest = utc_date(now - OLDEST_DAYS * DAY_MS);
    let stamp = rfc3339(now);
    let name: String = req
        .query_param("name")
        .unwrap_or_default()
        .chars()
        .take(200)
        .collect();
    let reading = read(&req.body, &name, &today).map_err(|m| error(422, &m))?;
    let mut result = ImportResult {
        skipped: reading.skipped.iter().take(12).cloned().collect(),
        ..Default::default()
    };
    match reading.parsed {
        Parsed::Daily(rows) => {
            let rows: Vec<_> = rows
                .into_iter()
                .filter(|(d, _, _)| d.as_str() <= today.as_str() && d.as_str() >= oldest.as_str())
                .collect();
            if rows.is_empty() {
                return Err(error(
                    422,
                    "None of the file's dates are in the last three years.",
                ));
            }
            let days: BTreeSet<&str> = rows.iter().map(|r| r.0.as_str()).collect();
            result.kind = "daily".into();
            result.from = days.first().map(|d| d.to_string()).unwrap_or_default();
            result.to = days.last().map(|d| d.to_string()).unwrap_or_default();
            result.days = days.len() as u32;
            let derived = derived_totals(&rows);
            result.stored = labels(rows.iter().chain(&derived).map(|r| r.1.as_str()), false);
            if rows.iter().any(|r| r.1 == metric::REACH_DAY) && p != Platform::Tiktok {
                result.notes.push(
                    "Daily reach can't be added up into a 28-day reach (the same person counts \
                     on several days). Type the 28-day reach from the insights screen below."
                        .into(),
                );
            }
            let mut all = rows;
            all.extend(derived);
            let removed =
                store_import(store, p, &reading.username, Import::Daily(&all), &stamp).await?;
            result.notes.extend(removed_note(&removed));
        }
        Parsed::Posts(posts) => {
            let mut undated = 0;
            let rows: Vec<PostRow> = posts
                .into_iter()
                .filter(|post| {
                    let ok = !post.posted_at.is_empty();
                    undated += usize::from(!ok);
                    ok
                })
                .map(|post| PostRow {
                    post_id: match p {
                        Platform::Tiktok => tiktok_id(&post.permalink).unwrap_or(post.id),
                        _ => post.id,
                    },
                    kind: post.kind,
                    posted_at: post.posted_at,
                    permalink: post.permalink,
                    caption: post.caption,
                    metrics: post.metrics.into_iter().collect(),
                })
                .collect();
            if rows.is_empty() {
                return Err(error(
                    422,
                    "None of the posts has a date the file could be read for.",
                ));
            }
            if undated > 0 {
                result.notes.push(format!(
                    "{undated} posts without a readable date were left out."
                ));
            }
            result.kind = "posts".into();
            result.posts = rows.len() as u32;
            result.from = rows
                .iter()
                .map(|r| r.posted_at.clone())
                .min()
                .unwrap_or_default();
            result.to = rows
                .iter()
                .map(|r| r.posted_at.clone())
                .max()
                .unwrap_or_default();
            result.stored = labels(
                rows.iter()
                    .flat_map(|r| r.metrics.iter().map(|m| m.0.as_str())),
                true,
            );
            store_import(store, p, &reading.username, Import::Posts(&rows), &stamp).await?;
        }
    }
    result.analytics = admin_view(ctx).await?;
    Ok(json(200, &result))
}

/// Says which stored figures a write removed because they covered another period.
fn removed_note(removed: &[String]) -> Option<String> {
    let names: Vec<&str> = removed
        .iter()
        .filter_map(|m| period_figure_name(m))
        .collect();
    (!names.is_empty()).then(|| {
        format!(
            "Removed the stored {} for that day, because the new figures cover a different \
             period. Type them again for this period if you have them.",
            names.join(", ")
        )
    })
}

/// `POST /api/admin/analytics/{platform}/manual`: figures typed from the insights screen.
pub async fn manual(ctx: &Ctx<'_>, req: &ApiRequest, p: Platform) -> R<ApiResponse> {
    let store = db(ctx)?;
    if req.body.len() > MAX_JSON_BYTES {
        return Err(error(413, "The request is too large."));
    }
    let f: ManualFigures = serde_json::from_slice(&req.body)
        .map_err(|_| error(400, "We couldn't read the figures."))?;
    let now = ctx.clock.now_ms();
    let today = utc_date(now);
    let day = Some(f.day.trim())
        .filter(|d| d.len() == 10)
        .and_then(|d| parse_date(d, &today))
        .filter(|d| {
            d.as_str() <= today.as_str()
                && d.as_str() >= utc_date(now - OLDEST_DAYS * DAY_MS).as_str()
        })
        .ok_or_else(|| {
            error(
                400,
                "Give the last day the figures cover, no later than today.",
            )
        })?;
    if f.period_days.is_some_and(|d| !PERIOD_CHOICES.contains(&d)) {
        return Err(error(
            400,
            "Choose a period the insights screen offers: 7, 14, 28, 30, 60 or 90 days.",
        ));
    }
    let values = f.values();
    if values.is_empty() {
        return Err(error(400, "Type at least one figure."));
    }
    if values
        .iter()
        .any(|(_, v)| !v.is_finite() || *v < 0.0 || *v > 1e11)
    {
        return Err(error(400, "Figures must be whole numbers of zero or more."));
    }
    let stamp = rfc3339(now);
    let rows: Vec<(String, f64)> = values
        .iter()
        .map(|(k, v)| (k.to_string(), v.round()))
        .collect();
    let removed = store_import(store, p, &f.username, Import::Manual(&day, &rows), &stamp).await?;
    let result = ImportResult {
        notes: removed_note(&removed).into_iter().collect(),
        kind: "manual".into(),
        from: day.clone(),
        to: day,
        days: 1,
        stored: values
            .iter()
            .filter(|(k, _)| *k != metric::PERIOD)
            .map(|(k, _)| period_label(k, f.period()).unwrap_or_else(|| metric_label(k).into()))
            .collect(),
        analytics: admin_view(ctx).await?,
        ..Default::default()
    };
    Ok(json(200, &result))
}

#[cfg(test)]
mod tests {
    use super::*;

    const TODAY: &str = "2026-12-03";

    #[test]
    fn dates() {
        for (s, want) in [
            ("2026-11-03", "2026-11-03"),
            ("2026-11-03T07:00:00", "2026-11-03"),
            ("11/03/2026", "2026-11-03"),
            ("03.11.2026", "2026-11-03"),
            ("Nov 3, 2026", "2026-11-03"),
            ("3 November 2026", "2026-11-03"),
            ("November 3", "2026-11-03"),
            ("December 24", "2025-12-24"),
            ("3. Nov. 2026", "2026-11-03"),
        ] {
            assert_eq!(parse_date(s, TODAY).as_deref(), Some(want), "{s}");
        }
        assert_eq!(parse_date("Total", TODAY), None);
    }

    #[test]
    fn csv_quotes_and_separators() {
        let rows = parse_csv("sep=;\n\"a;b\";\"say \"\"hi\"\"\"\r\n1;2\n");
        assert_eq!(rows, vec![vec!["a;b", "say \"hi\""], vec!["1", "2"]]);
        let rows = parse_csv("x\ty\n1\t2");
        assert_eq!(rows[1], vec!["1", "2"]);
    }

    #[test]
    fn utf16_meta_export() {
        let text = "sep=,\n\"Reach\"\n\"Date\",\"Primary\"\n\"2026-11-01T00:00:00\",\"120\"\n";
        let mut bytes = vec![0xFF, 0xFE];
        for u in text.encode_utf16() {
            bytes.extend(u.to_le_bytes());
        }
        let r = read(&bytes, "export.csv", TODAY).unwrap();
        assert_eq!(
            r.parsed,
            Parsed::Daily(vec![("2026-11-01".into(), "reach".into(), 120.0)])
        );
    }

    #[test]
    fn excel_is_refused_with_a_reason() {
        assert!(decode(b"PK\x03\x04rest").unwrap_err().contains("CSV"));
    }
}
