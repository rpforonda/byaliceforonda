//! The admin page's analytics tab: each platform's own figures from the analytics database
//! (`GET /api/admin/analytics`), with connect, "update now" and disconnect. Platforms are never
//! added together here; each card shows one platform's numbers in its own terms.
//! Shares the admin page's [`Ctx`], so any 401/403 shows the same Access message.

use super::admin::Ctx;
use crate::pages::order_status::{fmt_date, fmt_date_time};
use leptos::prelude::*;
use orders::analytics::{
    AdminAnalytics, AdminPlatform, AudienceBreakdown, PostStats, Series, Stat, Unit,
};

/// 1234 → "1,234"; 0.0345 as a percent → "3.5%".
pub(crate) fn fmt_value(value: f64, unit: Unit) -> String {
    match unit {
        Unit::Percent => format!("{:.1}%", value * 100.0),
        Unit::Count => {
            let n = value.round() as i64;
            let digits = n.unsigned_abs().to_string();
            let mut out = String::new();
            for (i, c) in digits.chars().enumerate() {
                if i > 0 && (digits.len() - i) % 3 == 0 {
                    out.push(',');
                }
                out.push(c);
            }
            if n < 0 { format!("-{out}") } else { out }
        }
    }
}

/// 1234 → "1.2K", 2_500_000 → "2.5M", 950 → "950".
pub(crate) fn fmt_compact(value: f64) -> String {
    let v = value.abs();
    let (n, suffix) = if v >= 1_000_000.0 {
        (value / 1_000_000.0, "M")
    } else if v >= 10_000.0 {
        (value / 1_000.0, "K")
    } else {
        return fmt_value(value, Unit::Count);
    };
    let s = format!("{n:.1}");
    format!("{}{suffix}", s.trim_end_matches(".0"))
}

pub(crate) fn fmt_stat(s: &Stat) -> String {
    fmt_value(s.value, s.unit)
}

#[derive(Clone, PartialEq)]
#[cfg_attr(not(feature = "hydrate"), allow(dead_code))]
enum Load {
    Loading,
    Loaded(AdminAnalytics),
    Failed(String),
}

#[derive(Clone, Copy)]
#[cfg_attr(not(feature = "hydrate"), allow(dead_code))]
struct ACtx {
    page: Ctx,
    data: RwSignal<Load>,
    busy: RwSignal<bool>,
    /// A message after connecting or a failed action.
    flash: RwSignal<String>,
}

#[component]
pub(crate) fn AnalyticsPanel(ctx: Ctx) -> impl IntoView {
    let a = ACtx {
        page: ctx,
        data: RwSignal::new(Load::Loading),
        busy: RwSignal::new(false),
        flash: RwSignal::new(String::new()),
    };

    #[cfg(feature = "hydrate")]
    Effect::new(move |_| {
        net::take_connect_result(a);
        net::load(a);
    });

    view! {
        <div class="flex flex-wrap items-end justify-between gap-3">
            <p class="text-sm">
                "Each platform's own figures, collected once a day. Reach and views are different \
                 measures and are never added together."
            </p>
            <button
                type="button"
                class="order-button-outline"
                disabled=move || a.busy.get()
                on:click=move |_| {
                    #[cfg(feature = "hydrate")]
                    net::sync(a);
                }
            >
                {move || if a.busy.get() { "updating…" } else { "update now" }}
            </button>
        </div>
        {move || {
            let f = a.flash.get();
            (!f.is_empty()).then(|| view! { <p class="order-error mt-4" role="status">{f}</p> })
        }}
        {move || match a.data.get() {
            Load::Loading => view! { <p class="mt-6">"Loading analytics…"</p> }.into_any(),
            Load::Failed(m) => view! { <p class="order-error mt-6" role="alert">{m}</p> }.into_any(),
            Load::Loaded(data) => data
                .platforms
                .into_iter()
                .map(|p| view! { <PlatformCard a=a p=p /> })
                .collect_view()
                .into_any(),
        }}
    }
}

#[component]
fn PlatformCard(a: ACtx, p: AdminPlatform) -> impl IntoView {
    let platform = p.platform;
    let label = platform.label();
    let heading = if p.username.is_empty() {
        label.to_string()
    } else {
        format!("{label} · @{}", p.username)
    };
    let status = if p.connected {
        match &p.last_sync_at {
            Some(t) => format!("Connected. Last collected {}.", fmt_date_time(t)),
            None => "Connected. Not collected yet.".to_string(),
        }
    } else if p.can_connect {
        "Not connected.".to_string()
    } else {
        match platform {
            orders::analytics::Platform::Instagram => {
                "Not connected. The Worker needs INSTAGRAM_APP_ID and the INSTAGRAM_APP_SECRET \
                 secret before Instagram can be connected."
                    .to_string()
            }
            orders::analytics::Platform::Tiktok => {
                "Not connected. The Worker needs TIKTOK_CLIENT_KEY and the TIKTOK_CLIENT_SECRET \
                 secret before TikTok can be connected."
                    .to_string()
            }
            orders::analytics::Platform::Facebook => {
                "Not connected. The Worker needs FACEBOOK_APP_ID and the FACEBOOK_APP_SECRET \
                 secret before the Facebook Page can be connected."
                    .to_string()
            }
        }
    };
    let has_data = !p.latest.is_empty();
    let action = if p.connected {
        view! {
            <button
                type="button"
                class="order-button-outline compact"
                disabled=move || a.busy.get()
                on:click=move |_| {
                    #[cfg(feature = "hydrate")]
                    if super::admin::confirm(&format!(
                        "Disconnect {label}? Collected numbers stay; collection stops until you connect again."
                    )) {
                        net::disconnect(a, platform);
                    }
                }
            >
                "disconnect"
            </button>
        }
        .into_any()
    } else if p.can_connect {
        view! {
            <button
                type="button"
                class="hoksi-button compact"
                disabled=move || a.busy.get()
                on:click=move |_| {
                    #[cfg(feature = "hydrate")]
                    net::connect(a, platform);
                }
            >
                {format!("connect {}", label.to_lowercase())}
            </button>
        }
        .into_any()
    } else {
        ().into_any()
    };
    view! {
        <section class="hoksi-card mt-6 p-5" aria-label=label>
            <div class="flex flex-wrap items-start justify-between gap-3">
                <div>
                    <h2 class="text-xl font-black">{heading}</h2>
                    <p class="text-sm">{status}</p>
                </div>
                {action}
            </div>
            {(!p.last_error.is_empty()).then(|| view! { <p class="order-error mt-3" role="alert">{p.last_error.clone()}</p> })}
            {has_data.then(|| view! { <StatGrid stats=p.latest.clone() /> })}
            {(!p.series.is_empty()).then(|| view! {
                <div class="mt-5 grid gap-4 md:grid-cols-3">
                    {p.series.clone().into_iter().map(|s| view! { <Sparkline s=s /> }).collect_view()}
                </div>
            })}
            {(!p.top_posts.is_empty()).then(|| view! { <TopPosts posts=p.top_posts.clone() /> })}
            {(!p.audience.is_empty()).then(|| view! { <Audience audience=p.audience.clone() /> })}
        </section>
    }
}

#[component]
fn StatGrid(stats: Vec<Stat>) -> impl IntoView {
    view! {
        <dl class="mt-4 grid grid-cols-2 gap-3 md:grid-cols-4">
            {stats
                .into_iter()
                .map(|s| {
                    let value = fmt_stat(&s);
                    view! {
                        <div class="rounded-xl border-2 border-[#3c1f08] bg-white p-3">
                            <dt class="text-xs font-bold">{s.label}</dt>
                            <dd class="text-2xl font-black tabular-nums">{value}</dd>
                            {(!s.note.is_empty()).then(|| view! { <dd class="text-xs">{s.note}</dd> })}
                        </div>
                    }
                })
                .collect_view()}
        </dl>
    }
}

/// One line per series, scaled to its own range. The label carries the range for screen readers.
#[component]
fn Sparkline(s: Series) -> impl IntoView {
    const W: f64 = 300.0;
    const H: f64 = 60.0;
    let values: Vec<f64> = s.points.iter().map(|p| p.1).collect();
    let lo = values.iter().copied().fold(f64::INFINITY, f64::min);
    let hi = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let span = if hi > lo { hi - lo } else { 1.0 };
    let n = values.len();
    let points = values
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let x = if n > 1 {
                i as f64 * W / (n - 1) as f64
            } else {
                W / 2.0
            };
            let y = H - 4.0 - (v - lo) / span * (H - 8.0);
            format!("{x:.1},{y:.1}")
        })
        .collect::<Vec<_>>()
        .join(" ");
    let latest = values.last().copied().unwrap_or(0.0);
    let (first_day, last_day) = (
        s.points.first().map(|p| p.0.clone()).unwrap_or_default(),
        s.points.last().map(|p| p.0.clone()).unwrap_or_default(),
    );
    let summary = format!(
        "{}, {first_day} to {last_day}: lowest {}, highest {}, latest {}",
        s.label,
        fmt_value(lo, Unit::Count),
        fmt_value(hi, Unit::Count),
        fmt_value(latest, Unit::Count)
    );
    view! {
        <figure class="rounded-xl border-2 border-[#3c1f08] bg-white p-3">
            <figcaption class="flex justify-between text-xs font-bold">
                <span>{s.label.clone()}</span>
                <span class="tabular-nums">{fmt_value(latest, Unit::Count)}</span>
            </figcaption>
            <svg viewBox=format!("0 0 {W} {H}") class="mt-2 h-16 w-full" role="img" aria-label=summary preserveAspectRatio="none">
                {if n > 1 {
                    view! {
                        <polyline points=points fill="none" stroke="#3c1f08" stroke-width="2" vector-effect="non-scaling-stroke" />
                    }
                    .into_any()
                } else {
                    view! { <circle cx=W / 2.0 cy=H / 2.0 r="3" fill="#3c1f08" /> }.into_any()
                }}
            </svg>
            <p class="text-xs">{format!("{first_day} – {last_day}")}</p>
        </figure>
    }
}

#[component]
fn TopPosts(posts: Vec<PostStats>) -> impl IntoView {
    view! {
        <h3 class="mt-6 text-lg font-black lowercase">"top posts, last 90 days"</h3>
        <ol class="mt-2 divide-y divide-[#3a1a14]/15 text-sm">
            {posts
                .into_iter()
                .map(|p| {
                    let caption = if p.caption.is_empty() { p.kind.clone() } else { p.caption.clone() };
                    let figures = p
                        .metrics
                        .iter()
                        .map(|m| format!("{} {}", m.label, fmt_stat(m)))
                        .collect::<Vec<_>>()
                        .join(" · ");
                    let link = p.permalink.starts_with("https://").then(|| p.permalink.clone());
                    view! {
                        <li class="py-2">
                            <p>
                                <span class="mr-2 whitespace-nowrap font-bold">
                                    {fmt_date(&p.posted_at)}
                                </span>
                                {match link {
                                    Some(href) => view! {
                                        <a href=href target="_blank" rel="noopener noreferrer" class="underline underline-offset-2">{caption}</a>
                                    }
                                    .into_any(),
                                    None => view! { <span>{caption}</span> }.into_any(),
                                }}
                                <span class="ml-1 text-xs">{format!("({})", p.kind.replace('_', " "))}</span>
                            </p>
                            <p class="mt-0.5">{figures}</p>
                        </li>
                    }
                })
                .collect_view()}
        </ol>
    }
}

#[component]
fn Audience(audience: Vec<AudienceBreakdown>) -> impl IntoView {
    view! {
        <h3 class="mt-6 text-lg font-black lowercase">"followers by"</h3>
        <div class="mt-2 grid gap-4 md:grid-cols-2">
            {audience
                .into_iter()
                .map(|b| {
                    view! {
                        <div>
                            <h4 class="font-bold">{b.breakdown}</h4>
                            <ul class="mt-1 space-y-1 text-sm">
                                {b.buckets
                                    .into_iter()
                                    .map(|(bucket, share)| {
                                        let pct = fmt_value(share, Unit::Percent);
                                        view! {
                                            <li class="flex items-center gap-2">
                                                <span class="w-28 shrink-0 truncate">{bucket}</span>
                                                <span class="h-2 rounded bg-[#3c1f08]" style=format!("width: {:.0}%", (share * 60.0).max(1.0)) aria-hidden="true"></span>
                                                <span class="tabular-nums">{pct}</span>
                                            </li>
                                        }
                                    })
                                    .collect_view()}
                            </ul>
                        </div>
                    }
                })
                .collect_view()}
        </div>
    }
}

#[cfg(feature = "hydrate")]
mod net {
    use super::{ACtx, Load};
    use crate::pages::admin::net::{delete_request, handle, run};
    use gloo_net::http::Request;
    use leptos::prelude::*;
    use leptos::task::spawn_local;
    use orders::analytics::{AdminAnalytics, ConnectUrl, Platform};

    const URL: &str = "/api/admin/analytics";

    pub(super) fn load(a: ACtx) {
        spawn_local(async move {
            match run::<AdminAnalytics>(Request::get(URL).build()).await {
                Ok(d) => a.data.set(Load::Loaded(d)),
                Err(f) => {
                    if let Some(m) = handle(a.page, f) {
                        a.data.set(Load::Failed(m));
                    }
                }
            }
        });
    }

    fn after(a: ACtx, r: Result<AdminAnalytics, crate::pages::admin::net::Fail>, done: &str) {
        a.busy.set(false);
        match r {
            Ok(d) => {
                a.flash.set(String::new());
                a.page.notice.set(done.into());
                a.data.set(Load::Loaded(d));
            }
            Err(f) => {
                if let Some(m) = handle(a.page, f) {
                    a.flash.set(m);
                }
            }
        }
    }

    pub(super) fn sync(a: ACtx) {
        a.busy.set(true);
        spawn_local(async move {
            let r = run::<AdminAnalytics>(Request::post(&format!("{URL}/sync")).build()).await;
            after(a, r, "Analytics updated.");
        });
    }

    pub(super) fn disconnect(a: ACtx, p: Platform) {
        a.busy.set(true);
        spawn_local(async move {
            let url = format!("{URL}/{}", p.key());
            let r = match delete_request(&url).await {
                Ok(()) => run::<AdminAnalytics>(Request::get(URL).build()).await,
                Err(f) => Err(f),
            };
            after(a, r, "Disconnected.");
        });
    }

    /// The platform's own sign-in page; nothing else is ever opened.
    fn sign_in_page(p: Platform) -> Option<&'static str> {
        match p {
            Platform::Instagram => Some("https://www.instagram.com/oauth/authorize?"),
            Platform::Tiktok => Some("https://www.tiktok.com/v2/auth/authorize/?"),
            Platform::Facebook => Some("https://www.facebook.com/v26.0/dialog/oauth?"),
        }
    }

    pub(super) fn connect(a: ACtx, p: Platform) {
        a.busy.set(true);
        spawn_local(async move {
            let r = run::<ConnectUrl>(Request::post(&format!("{URL}/{}/connect", p.key())).build())
                .await;
            match r {
                Ok(c) if sign_in_page(p).is_some_and(|start| c.url.starts_with(start)) => {
                    if let Some(w) = web_sys::window() {
                        let _ = w.location().assign(&c.url);
                    }
                }
                Ok(_) => {
                    a.busy.set(false);
                    a.flash
                        .set("Something went wrong. Please try again.".into());
                }
                Err(f) => {
                    a.busy.set(false);
                    if let Some(m) = handle(a.page, f) {
                        a.flash.set(m);
                    }
                }
            }
        });
    }

    /// After a platform sends the browser back: say how it went, then tidy the address.
    pub(super) fn take_connect_result(a: ACtx) {
        let Some(w) = web_sys::window() else { return };
        let search = w.location().search().unwrap_or_default();
        let named = |prefix: &str| {
            Platform::ALL
                .into_iter()
                .find(|p| search.contains(&format!("{prefix}{}", p.key())))
        };
        if let Some(p) = named("connected=") {
            a.page.notice.set(format!("{} connected.", p.label()));
        } else if search.contains("connected=failed") {
            let label = named("platform=").map_or("The account", |p| p.label());
            a.flash.set(format!(
                "{label} wasn't connected. The reason is shown on its card."
            ));
        }
        if search.contains("connected=")
            && let Ok(h) = w.history()
        {
            let _ = h.replace_state_with_url(
                &wasm_bindgen::JsValue::NULL,
                "",
                Some("/admin/?view=analytics"),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        assert_eq!(fmt_value(1234567.4, Unit::Count), "1,234,567");
        assert_eq!(fmt_value(950.0, Unit::Count), "950");
        assert_eq!(fmt_value(0.0345, Unit::Percent), "3.5%");
        assert_eq!(fmt_compact(9_999.0), "9,999");
        assert_eq!(fmt_compact(12_340.0), "12.3K");
        assert_eq!(fmt_compact(20_000.0), "20K");
        assert_eq!(fmt_compact(2_500_000.0), "2.5M");
    }
}
