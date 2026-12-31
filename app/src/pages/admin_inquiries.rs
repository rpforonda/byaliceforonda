//! The admin page's collaboration inquiries (list, filter, detail, status and notes) and the
//! encryption key rotation action. Shares the admin page's [`Ctx`], so any 401/403 here shows
//! the same Access message. The fetch helpers are the admin page's `net` module.

use super::admin::{CopyContact, Ctx};
use crate::pages::order_status::fmt_date_time;
use crate::requests::Newest;
use leptos::prelude::*;
use orders::api::{AdminInquiryDetail, AdminInquirySummary, InquiryStatus};

fn status_name(s: InquiryStatus) -> &'static str {
    match s {
        InquiryStatus::New => "New",
        InquiryStatus::Replied => "Replied",
        InquiryStatus::Archived => "Archived",
    }
}

#[derive(Clone, PartialEq)]
#[cfg_attr(not(feature = "hydrate"), allow(dead_code))]
enum Load<T> {
    Loading,
    Loaded(T),
    Failed(String),
}

/// What the inquiries tab shares. All signals, so it is `Copy`.
#[derive(Clone, Copy)]
#[cfg_attr(not(feature = "hydrate"), allow(dead_code))]
struct InqCtx {
    page: Ctx,
    filter: RwSignal<String>,
    list: RwSignal<Load<Vec<AdminInquirySummary>>>,
    /// The newest list request: an answer to an older one (another filter) is ignored.
    list_request: StoredValue<Newest>,
    selected: RwSignal<Option<String>>,
    reload: RwSignal<u32>,
}

#[component]
pub(crate) fn InquiriesPanel(ctx: Ctx) -> impl IntoView {
    let q = InqCtx {
        page: ctx,
        filter: RwSignal::new(String::new()),
        list: RwSignal::new(Load::Loading),
        list_request: StoredValue::new(Newest::default()),
        selected: RwSignal::new(None),
        reload: RwSignal::new(0),
    };

    #[cfg(feature = "hydrate")]
    Effect::new(move |_| {
        let filter = q.filter.get();
        q.reload.track();
        net::load_list(q, filter);
    });

    move || match q.selected.get() {
        Some(reference) => view! { <InquiryDetail q=q reference=reference /> }.into_any(),
        None => view! { <InquiryList q=q /> }.into_any(),
    }
}

#[component]
fn InquiryList(q: InqCtx) -> impl IntoView {
    view! {
        <div class="flex flex-wrap items-end justify-between gap-3">
            <div>
                <label for="inquiry-filter" class="block text-sm font-bold">"Show"</label>
                <select
                    id="inquiry-filter"
                    class="order-input mt-1 w-auto"
                    prop:value=move || q.filter.get()
                    on:change=move |ev| q.filter.set(event_target_value(&ev))
                >
                    <option value="">"All inquiries"</option>
                    {InquiryStatus::ALL
                        .into_iter()
                        .map(|s| view! { <option value=s.as_str()>{status_name(s)}</option> })
                        .collect_view()}
                </select>
            </div>
            <button type="button" class="order-button-outline" on:click=move |_| q.reload.update(|n| *n += 1)>
                "Refresh"
            </button>
        </div>
        <div class="mt-4">
            {move || match q.list.get() {
                Load::Loading => view! {
                    <p class="hoksi-card p-5 text-center font-semibold" role="status">"Loading inquiries…"</p>
                }
                .into_any(),
                Load::Failed(msg) => view! {
                    <p class="hoksi-card p-5 text-center font-semibold" role="alert">{msg}</p>
                }
                .into_any(),
                Load::Loaded(list) if list.is_empty() => view! {
                    <p class="hoksi-card p-5 text-center">"No inquiries here."</p>
                }
                .into_any(),
                Load::Loaded(list) => view! { <InquiryTable q=q list=list /> }.into_any(),
            }}
        </div>
    }
}

#[component]
fn InquiryTable(q: InqCtx, list: Vec<AdminInquirySummary>) -> impl IntoView {
    let count = list.len();
    view! {
        <div class="hoksi-card overflow-x-auto p-3 md:p-4">
            <table class="admin-table w-full text-left text-sm">
                <caption class="sr-only">{format!("Inquiries, newest first ({count})")}</caption>
                <thead>
                    <tr class="border-b-2 border-[#3c1f08]/25 text-xs uppercase tracking-[0.12em]">
                        <th scope="col">"reference"</th>
                        <th scope="col">"company"</th>
                        <th scope="col">"name"</th>
                        <th scope="col">"received"</th>
                        <th scope="col">"status"</th>
                    </tr>
                </thead>
                <tbody>
                    {list
                        .into_iter()
                        .map(|i| {
                            let reference = i.reference.clone();
                            view! {
                                <tr class="border-b border-[#3c1f08]/15 last:border-0">
                                    <th scope="row">
                                        <button
                                            type="button"
                                            class="font-black underline underline-offset-2 whitespace-nowrap"
                                            on:click=move |_| q.selected.set(Some(reference.clone()))
                                        >
                                            {i.reference.clone()}
                                        </button>
                                    </th>
                                    <td>{i.company}</td>
                                    <td>{i.name}</td>
                                    <td class="whitespace-nowrap">{fmt_date_time(&i.created_at)}</td>
                                    <td>
                                        <span class=format!("order-badge status-{}", i.status.as_str())>
                                            {status_name(i.status)}
                                        </span>
                                    </td>
                                </tr>
                            }
                        })
                        .collect_view()}
                </tbody>
            </table>
        </div>
    }
}

/// One open inquiry's parts.
#[derive(Clone, Copy)]
#[cfg_attr(not(feature = "hydrate"), allow(dead_code))]
struct DetailCtx {
    q: InqCtx,
    reference: StoredValue<String>,
    state: RwSignal<Load<()>>,
    detail: RwSignal<Option<AdminInquiryDetail>>,
    busy: RwSignal<bool>,
    status_sel: RwSignal<String>,
    notes: RwSignal<String>,
    message: RwSignal<String>,
}

#[component]
fn InquiryDetail(q: InqCtx, reference: String) -> impl IntoView {
    let d = DetailCtx {
        q,
        reference: StoredValue::new(reference.clone()),
        state: RwSignal::new(Load::Loading),
        detail: RwSignal::new(None),
        busy: RwSignal::new(false),
        status_sel: RwSignal::new(String::new()),
        notes: RwSignal::new(String::new()),
        message: RwSignal::new(String::new()),
    };
    let heading = NodeRef::<leptos::html::H2>::new();

    #[cfg(feature = "hydrate")]
    {
        net::load_detail(d);
        Effect::new(move |_| {
            if let Some(h) = heading.get() {
                let _ = h.focus();
            }
        });
    }

    let back = move |_| {
        q.selected.set(None);
        q.reload.update(|n| *n += 1);
    };

    view! {
        <button type="button" class="order-button-outline" on:click=back>"← all inquiries"</button>
        <h2 node_ref=heading tabindex="-1" class="mt-4 text-2xl font-black tracking-[0.04em] outline-none">
            {format!("Inquiry {reference}")}
        </h2>
        {move || match d.state.get() {
            Load::Loading => view! {
                <p class="hoksi-card mt-4 p-5 text-center font-semibold" role="status">"Loading the inquiry…"</p>
            }
            .into_any(),
            Load::Failed(msg) => view! {
                <p class="hoksi-card mt-4 p-5 text-center font-semibold" role="alert">{msg}</p>
            }
            .into_any(),
            Load::Loaded(()) => view! {
                <div class="mt-4 grid gap-4 md:grid-cols-2">
                    <InquiryInfo d=d />
                    <InquiryStatusForm d=d />
                </div>
                <section class="hoksi-card mt-6 p-4 md:p-5">
                    <h3 class="text-lg font-black lowercase">"deletion"</h3>
                    <p class="mt-1 text-sm">
                        "Inquiries are deleted automatically " {orders::RETAIN_INQUIRY_DAYS}
                        " days after their last change."
                    </p>
                    <button
                        type="button"
                        class="order-button-outline mt-3"
                        prop:disabled=move || d.busy.get()
                        on:click=move |_| {
                            #[cfg(feature = "hydrate")]
                            if crate::pages::admin::confirm(&format!(
                                "Delete inquiry {} for good? This can't be undone.",
                                d.reference.get_value()
                            )) {
                                net::delete(d);
                            }
                        }
                    >
                        "delete inquiry"
                    </button>
                </section>
            }
            .into_any(),
        }}
    }
}

#[component]
fn InquiryInfo(d: DetailCtx) -> impl IntoView {
    move || {
        d.detail.get().map(|i| {
            let rows: Vec<(&'static str, String)> = vec![
                ("Status", status_name(i.status).to_string()),
                ("Received", fmt_date_time(&i.created_at)),
                ("Name", i.name.clone()),
                ("Email", i.email.clone()),
                ("Company", i.company.clone()),
                ("Website", i.website.clone()),
                ("Budget", i.budget.clone()),
                ("Timeline", i.timeline.clone()),
            ];
            let email = i.email.clone();
            let contact = [
                format!("Inquiry {}", i.reference),
                i.name.clone(),
                i.company.clone(),
                i.email.clone(),
                i.website.clone(),
            ]
            .into_iter()
            .filter(|l| !l.trim().is_empty())
            .collect::<Vec<_>>()
            .join("\n");
            view! {
                <div class="hoksi-card p-4 md:p-5">
                    <h3 class="text-lg font-black lowercase">"details"</h3>
                    <dl class="mt-2 text-sm">
                        {rows
                            .into_iter()
                            .filter(|(_, v)| !v.is_empty())
                            .map(|(k, val)| {
                                // shown as text only: a website typed into the form isn't made a link
                                let link = (k == "Email").then(|| format!("mailto:{email}"));
                                view! {
                                    <div class="flex justify-between gap-4 border-b border-[#3c1f08]/15 py-1.5 last:border-0">
                                        <dt class="font-bold">{k}</dt>
                                        <dd class="min-w-0 break-words text-right whitespace-pre-line">
                                            {match link {
                                                Some(href) => view! { <a href=href class="underline">{val}</a> }.into_any(),
                                                None => val.into_any(),
                                            }}
                                        </dd>
                                    </div>
                                }
                            })
                            .collect_view()}
                    </dl>
                    <CopyContact text=contact />
                    <h4 class="mt-4 font-black lowercase">"message"</h4>
                    <p class="mt-1 whitespace-pre-line break-words text-sm">{i.message.clone()}</p>
                </div>
            }
        })
    }
}

#[component]
fn InquiryStatusForm(d: DetailCtx) -> impl IntoView {
    let save = move |ev: leptos::ev::SubmitEvent| {
        ev.prevent_default();
        let Some(status) = InquiryStatus::parse(&d.status_sel.get_untracked()) else {
            d.message.set("Choose a status.".into());
            return;
        };
        let update = orders::api::AdminInquiryUpdate {
            status: Some(status),
            admin_notes: Some(d.notes.get_untracked()),
        };
        #[cfg(feature = "hydrate")]
        net::patch(d, update);
        #[cfg(not(feature = "hydrate"))]
        let _ = update;
    };
    view! {
        <form class="hoksi-card p-4 md:p-5" on:submit=save>
            <h3 class="text-lg font-black lowercase">"status & notes"</h3>
            <label for="inquiry-status" class="mt-2 block text-sm font-bold">"Status"</label>
            <select
                id="inquiry-status"
                class="order-input mt-1"
                prop:value=move || d.status_sel.get()
                on:change=move |ev| d.status_sel.set(event_target_value(&ev))
            >
                {InquiryStatus::ALL
                    .into_iter()
                    .map(|s| view! { <option value=s.as_str()>{status_name(s)}</option> })
                    .collect_view()}
            </select>
            <label for="inquiry-notes" class="mt-3 block text-sm font-bold">"Notes (only you see these)"</label>
            <textarea
                id="inquiry-notes"
                rows="6"
                class="order-input mt-1"
                prop:value=move || d.notes.get()
                on:input=move |ev| d.notes.set(event_target_value(&ev))
            ></textarea>
            <button type="submit" class="hoksi-button compact mt-3" prop:disabled=move || d.busy.get()>
                "save"
            </button>
            <p class="mt-2 text-sm font-semibold" role="status" aria-live="polite">{move || d.message.get()}</p>
        </form>
    }
}

// ---------- key rotation ----------

/// What one `POST /api/admin/rotate-keys` call rewrote.
#[cfg_attr(not(feature = "hydrate"), allow(unused_imports))]
use orders::api::RotateReport as RotateBatch;

#[derive(Clone, Copy, PartialEq)]
#[cfg_attr(not(feature = "hydrate"), allow(dead_code))]
enum Rotation {
    Idle,
    Confirming,
    Running,
    Done,
    Failed,
}

/// Re-encrypts every row onto the current key, a batch per call, until the Worker says it's done.
#[component]
pub(crate) fn KeyRotation(ctx: Ctx) -> impl IntoView {
    let state = RwSignal::new(Rotation::Idle);
    // running totals: orders, messages, inquiries, calls
    let totals = RwSignal::new((0u32, 0u32, 0u32, 0u32));
    let message = RwSignal::new(String::new());

    let start = move |_| {
        if state.get_untracked() == Rotation::Running {
            return;
        }
        totals.set((0, 0, 0, 0));
        message.set("Re-encrypting…".into());
        state.set(Rotation::Running);
        #[cfg(feature = "hydrate")]
        net::rotate(ctx, state, totals, message);
        #[cfg(not(feature = "hydrate"))]
        let _ = ctx;
    };

    view! {
        <details class="hoksi-card mx-auto mt-10 max-w-4xl p-4 md:p-5">
            <summary class="cursor-pointer font-black lowercase">"encryption key rotation"</summary>
            <p class="mt-3 text-sm">
                "After adding a new encryption key to the Worker, this re-encrypts every stored order, message \
                 and inquiry with it, a batch at a time. It's safe to run again; rows already on the new key \
                 are skipped."
            </p>
            {move || match state.get() {
                Rotation::Idle | Rotation::Done | Rotation::Failed => view! {
                    <button type="button" class="order-button-outline mt-3" on:click=move |_| state.set(Rotation::Confirming)>
                        "Rotate keys…"
                    </button>
                }
                .into_any(),
                Rotation::Confirming => view! {
                    <div class="mt-3 flex flex-wrap items-center gap-3" role="group" aria-label="Confirm key rotation">
                        <p class="w-full text-sm font-bold">"Re-encrypt all stored data with the current key now?"</p>
                        <button type="button" class="hoksi-button compact" on:click=start>"Yes, rotate"</button>
                        <button type="button" class="order-button-outline" on:click=move |_| state.set(Rotation::Idle)>
                            "Cancel"
                        </button>
                    </div>
                }
                .into_any(),
                Rotation::Running => view! {
                    <p class="mt-3 text-sm font-bold">"Working… keep this page open."</p>
                }
                .into_any(),
            }}
            <p class="mt-3 text-sm" role="status" aria-live="polite">
                {move || {
                    let (o, m, i, calls) = totals.get();
                    let text = message.get();
                    if calls == 0 {
                        text
                    } else {
                        format!("{text} Re-encrypted {o} orders, {m} messages and proofs, and {i} inquiries in {calls} batches.")
                    }
                }}
            </p>
        </details>
    }
}

#[cfg(feature = "hydrate")]
mod net {
    use super::{DetailCtx, InqCtx, Load, RotateBatch, Rotation};
    use crate::pages::admin::Ctx;
    use crate::pages::admin::net::{delete_request, encode, get, handle, run};
    use crate::requests::Newest;
    use gloo_net::http::Request;
    use leptos::prelude::*;
    use leptos::task::spawn_local;
    use orders::api::{AdminInquiryDetail, AdminInquirySummary, AdminInquiryUpdate};

    /// More batches than this means something's wrong (each call re-encrypts up to 40 rows).
    const MAX_BATCHES: u32 = 1000;

    pub(super) fn load_list(q: InqCtx, filter: String) {
        q.list.set(Load::Loading);
        let Some(request) = q.list_request.try_update_value(Newest::begin) else {
            return;
        };
        spawn_local(async move {
            let url = if filter.is_empty() {
                "/api/admin/inquiries".to_string()
            } else {
                format!("/api/admin/inquiries?status={}", encode(&filter))
            };
            let result = run::<Vec<AdminInquirySummary>>(get(&url)).await;
            // Gone with the panel, or overtaken by a newer request.
            if !q
                .list_request
                .try_get_value()
                .is_some_and(|n| n.is(request))
            {
                return;
            }
            match result {
                Ok(mut list) => {
                    list.sort_by(|a, b| b.created_at.cmp(&a.created_at));
                    q.page
                        .notice
                        .set(format!("{} inquiries loaded.", list.len()));
                    q.list.try_set(Load::Loaded(list));
                }
                Err(f) => {
                    if let Some(m) = handle(q.page, f) {
                        q.list.try_set(Load::Failed(m));
                    }
                }
            }
        });
    }

    fn url(d: DetailCtx) -> String {
        format!("/api/admin/inquiries/{}", encode(&d.reference.get_value()))
    }

    fn set_form(d: DetailCtx, detail: &AdminInquiryDetail) {
        d.status_sel.try_set(detail.status.as_str().to_string());
        d.notes.try_set(detail.admin_notes.clone());
    }

    pub(super) fn load_detail(d: DetailCtx) {
        spawn_local(async move {
            match run::<AdminInquiryDetail>(get(&url(d))).await {
                Ok(detail) => {
                    set_form(d, &detail);
                    d.detail.try_set(Some(detail));
                    d.state.try_set(Load::Loaded(()));
                    d.q.page
                        .notice
                        .set(format!("Inquiry {} loaded.", d.reference.get_value()));
                }
                Err(f) => {
                    if let Some(m) = handle(d.q.page, f) {
                        d.state.try_set(Load::Failed(m));
                    }
                }
            }
        });
    }

    pub(super) fn delete(d: DetailCtx) {
        if d.busy.get_untracked() {
            return;
        }
        d.busy.set(true);
        d.message.set("Deleting…".into());
        spawn_local(async move {
            let result = delete_request(&url(d)).await;
            d.busy.try_set(false);
            match result {
                Ok(()) => {
                    d.q.page
                        .notice
                        .set(format!("Inquiry {} deleted.", d.reference.get_value()));
                    d.q.selected.set(None);
                    d.q.reload.update(|n| *n += 1);
                }
                Err(f) => {
                    d.message.try_set(handle(d.q.page, f).unwrap_or_default());
                }
            }
        });
    }

    pub(super) fn patch(d: DetailCtx, body: AdminInquiryUpdate) {
        if d.busy.get_untracked() {
            return;
        }
        d.busy.set(true);
        d.message.set("Saving…".into());
        let request = Request::patch(&url(d)).json(&body);
        spawn_local(async move {
            let result = run::<AdminInquiryDetail>(request).await;
            d.busy.try_set(false);
            match result {
                Ok(detail) => {
                    set_form(d, &detail);
                    d.detail.try_set(Some(detail));
                    d.message.try_set("Saved.".into());
                }
                Err(f) => {
                    let m = handle(d.q.page, f);
                    d.message.try_set(m.unwrap_or_default());
                }
            }
        });
    }

    pub(super) fn rotate(
        ctx: Ctx,
        state: RwSignal<Rotation>,
        totals: RwSignal<(u32, u32, u32, u32)>,
        message: RwSignal<String>,
    ) {
        spawn_local(async move {
            loop {
                let request = Request::post("/api/admin/rotate-keys").build();
                match run::<RotateBatch>(request).await {
                    Ok(b) => {
                        let Some((o, m, i, calls)) = totals.try_update(|t| {
                            *t = (
                                t.0 + b.orders,
                                t.1 + b.messages + b.proofs,
                                t.2 + b.inquiries,
                                t.3 + 1,
                            );
                            *t
                        }) else {
                            return; // the page has gone
                        };
                        let _ = (o, m, i);
                        if b.done {
                            message.set("Done.".into());
                            state.set(Rotation::Done);
                            ctx.notice.set("Key rotation finished.".into());
                            return;
                        }
                        if calls >= MAX_BATCHES {
                            message.set("Stopped: too many batches. Please try again.".into());
                            state.set(Rotation::Failed);
                            return;
                        }
                    }
                    Err(f) => {
                        let m = handle(ctx, f);
                        message.try_set(format!("Stopped. {}", m.unwrap_or_default()));
                        state.try_set(Rotation::Failed);
                        return;
                    }
                }
            }
        });
    }
}
