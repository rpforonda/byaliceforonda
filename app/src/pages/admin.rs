//! `/admin`: the studio's order list and order details, the collaboration inquiries
//! (`admin_inquiries.rs`), creator analytics (`admin_analytics.rs`), and encryption key rotation.
//!
//! Cloudflare Access protects `/admin` and `/api/admin/*` at the edge; this page only calls the
//! admin API (the Access cookie goes along same-origin). Any 401/403 shows the sign-in note and
//! nothing else. Never linked from the nav; `noindex`, so the sitemap leaves it out.
//! The prerendered page shows "Loading orders…"; everything else happens after hydration.

use crate::components::calendar::{
    WEEKDAYS, day_label, month_of, month_title, month_weeks, shift_month,
};
use crate::components::confirm_popover::ConfirmPopover;
use crate::components::model_viewer::ModelViewer;
use crate::components::proof_image::ProofImage;
use crate::components::signature::SignatureShown;
use crate::pages::admin_analytics::AnalyticsPanel;
use crate::pages::admin_inquiries::{InquiriesPanel, KeyRotation};
use crate::pages::order_status::{
    MessageList, fmt_date, fmt_date_time, order_rows, proof_state_class,
};
use crate::seo::{PageMeta, use_title};
use leptos::prelude::*;
use orders::api::{
    AdminOrderDetail, AdminOrderSummary, InvoiceItem, OrderStatus, PrintProof, ProofState,
    fmt_euro, parse_euro,
};
use orders::form::OrderKind;

pub fn meta() -> PageMeta {
    PageMeta::new(
        "/admin",
        "Admin | Alice Foronda",
        "Orders and inquiries admin.",
    )
    .noindex()
}

pub(crate) const DENIED: &str =
    "You need to sign in through Cloudflare Access to see orders and inquiries.";

/// Which list the page shows.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Orders,
    Inquiries,
    Analytics,
}

/// Short status names for the studio.
fn status_name(s: OrderStatus) -> &'static str {
    match s {
        OrderStatus::Received => "Received",
        OrderStatus::Confirmed => "Confirmed",
        OrderStatus::InProgress => "In progress",
        OrderStatus::AwaitingFeedback => "Awaiting feedback",
        OrderStatus::Ready => "Ready",
        OrderStatus::Completed => "Completed",
        OrderStatus::Cancelled => "Cancelled",
    }
}

fn proof_state_name(s: ProofState) -> &'static str {
    match s {
        ProofState::Pending => "Waiting for the customer",
        ProofState::Approved => "Approved",
        ProofState::ChangesRequested => "Changes requested",
    }
}

fn kind_short(k: OrderKind) -> &'static str {
    match k {
        OrderKind::Banner => "Banner",
        OrderKind::PaintedBall => "Ball",
        OrderKind::Print3d => "3D print",
        OrderKind::Custom => "Custom art",
    }
}

/// 1234567 → "1.2 MB", 81234 → "82 KB".
#[cfg_attr(not(feature = "hydrate"), allow(dead_code))]
fn fmt_bytes(n: usize) -> String {
    if n >= 1_000_000 {
        format!("{:.1} MB", n as f64 / 1_000_000.0)
    } else {
        format!("{} KB", n.div_ceil(1000))
    }
}

#[derive(Clone, PartialEq)]
#[cfg_attr(not(feature = "hydrate"), allow(dead_code))]
enum ListState {
    Loading,
    Loaded(Vec<AdminOrderSummary>),
    Failed(String),
}

/// Shared by the page's parts. All signals, so it is `Copy`.
#[derive(Clone, Copy)]
pub struct Ctx {
    /// An admin call answered 401/403.
    pub(crate) denied: RwSignal<bool>,
    pub(crate) tab: RwSignal<Tab>,
    filter: RwSignal<String>,
    list: RwSignal<ListState>,
    /// The open order's number.
    selected: RwSignal<Option<String>>,
    /// Polite announcements for screen readers.
    pub(crate) notice: RwSignal<String>,
    /// Bumped to reload the list (e.g. after a status change).
    reload: RwSignal<u32>,
}

/// Copies the customer's contact details (order number, name, email, phone, address) for a reply
/// written in your own mail app. Nothing is sent from the site.
#[component]
pub(crate) fn CopyContact(text: String) -> impl IntoView {
    let copied = RwSignal::new(false);
    let _text = text.clone();
    let on_click = move |_| {
        #[cfg(feature = "hydrate")]
        {
            let text = _text.clone();
            wasm_bindgen_futures::spawn_local(async move {
                let Some(w) = web_sys::window() else { return };
                let p = w.navigator().clipboard().write_text(&text);
                if wasm_bindgen_futures::JsFuture::from(p).await.is_ok() {
                    copied.set(true);
                    gloo_timers::callback::Timeout::new(2000, move || copied.set(false)).forget();
                }
            });
        }
    };
    view! {
        <button type="button" class="hoksi-button compact mt-3" on:click=on_click>
            {move || if copied.get() { "copied" } else { "copy contact details" }}
        </button>
    }
}

#[component]
pub fn Page() -> impl IntoView {
    use_title(&meta());
    let ctx = Ctx {
        denied: RwSignal::new(false),
        tab: RwSignal::new(Tab::Orders),
        filter: RwSignal::new(String::new()),
        list: RwSignal::new(ListState::Loading),
        selected: RwSignal::new(None),
        notice: RwSignal::new(String::new()),
        reload: RwSignal::new(0),
    };

    // Back from connecting a platform (`/admin/?view=analytics`): open that tab.
    #[cfg(feature = "hydrate")]
    Effect::new(move |_| {
        let search = web_sys::window()
            .and_then(|w| w.location().search().ok())
            .unwrap_or_default();
        if search.contains("view=analytics") {
            ctx.tab.set(Tab::Analytics);
        }
    });

    #[cfg(feature = "hydrate")]
    Effect::new(move |_| {
        if ctx.tab.get() != Tab::Orders {
            return;
        }
        let filter = ctx.filter.get();
        ctx.reload.track();
        net::load_list(ctx, filter);
    });

    view! {
        <section class="text-[#3c1f08]">
            <div class="page-shell py-10 md:py-14">
                <p class="sr-only" role="status" aria-live="polite">{move || ctx.notice.get()}</p>
                {move || {
                    if ctx.denied.get() {
                        view! {
                            <p class="hoksi-card mx-auto max-w-lg p-6 text-center font-semibold" role="alert">
                                {DENIED}
                            </p>
                        }
                        .into_any()
                    } else {
                        view! {
                            <h1 class="fluid-text-2xl-3xl text-center text-2xl font-black lowercase tracking-[0.04em] md:text-3xl">
                                "admin"
                            </h1>
                            <TabSwitch ctx=ctx />
                            <div class="mx-auto mt-6 max-w-4xl">
                                {move || match ctx.tab.get() {
                                    Tab::Inquiries => view! { <InquiriesPanel ctx=ctx /> }.into_any(),
                                    Tab::Analytics => view! { <AnalyticsPanel ctx=ctx /> }.into_any(),
                                    Tab::Orders => match ctx.selected.get() {
                                        Some(number) => view! { <Detail ctx=ctx number=number /> }.into_any(),
                                        None => view! { <OrderList ctx=ctx /> }.into_any(),
                                    },
                                }}
                            </div>
                            <KeyRotation ctx=ctx />
                        }
                        .into_any()
                    }
                }}
            </div>
        </section>
    }
}

/// Orders | inquiries.
#[component]
fn TabSwitch(ctx: Ctx) -> impl IntoView {
    let tab = move |t: Tab, label: &'static str| {
        view! {
            <button
                type="button"
                class="admin-tab"
                aria-pressed=move || if ctx.tab.get() == t { "true" } else { "false" }
                on:click=move |_| ctx.tab.set(t)
            >
                {label}
            </button>
        }
    };
    view! {
        <div class="mt-4 flex justify-center gap-2" role="group" aria-label="Show">
            {tab(Tab::Orders, "orders")}
            {tab(Tab::Inquiries, "inquiries")}
            {tab(Tab::Analytics, "analytics")}
        </div>
    }
}

// ---------- list ----------

#[component]
fn OrderList(ctx: Ctx) -> impl IntoView {
    view! {
        <AdminCalendar ctx=ctx />
        <AdminPrices ctx=ctx />
        <AdminGallery ctx=ctx />
        <div class="mt-6 flex flex-wrap items-end justify-between gap-3">
            <div>
                <label for="status-filter" class="block text-sm font-bold">"Show"</label>
                <select
                    id="status-filter"
                    class="order-input mt-1 w-auto"
                    prop:value=move || ctx.filter.get()
                    on:change=move |ev| ctx.filter.set(event_target_value(&ev))
                >
                    <option value="">"All orders"</option>
                    {OrderStatus::ALL
                        .into_iter()
                        .map(|s| view! { <option value=s.as_str()>{status_name(s)}</option> })
                        .collect_view()}
                </select>
            </div>
            <button type="button" class="order-button-outline" on:click=move |_| ctx.reload.update(|n| *n += 1)>
                "Refresh"
            </button>
        </div>
        <div class="mt-4">
            {move || match ctx.list.get() {
                ListState::Loading => view! {
                    <p class="hoksi-card p-5 text-center font-semibold" role="status">"Loading orders…"</p>
                }
                .into_any(),
                ListState::Failed(msg) => view! {
                    <p class="hoksi-card p-5 text-center font-semibold" role="alert">{msg}</p>
                }
                .into_any(),
                ListState::Loaded(orders) if orders.is_empty() => view! {
                    <p class="hoksi-card p-5 text-center">"No orders here."</p>
                }
                .into_any(),
                ListState::Loaded(orders) => view! { <OrderTable ctx=ctx orders=orders /> }.into_any(),
            }}
        </div>
    }
}

#[component]
fn OrderTable(ctx: Ctx, orders: Vec<AdminOrderSummary>) -> impl IntoView {
    let count = orders.len();
    view! {
        <div class="hoksi-card overflow-x-auto p-3 md:p-4">
            <table class="admin-table w-full text-left text-sm">
                <caption class="sr-only">{format!("Orders, newest first ({count})")}</caption>
                <thead>
                    <tr class="border-b-2 border-[#3c1f08]/25 text-xs uppercase tracking-[0.12em]">
                        <th scope="col">"number"</th>
                        <th scope="col">"kind"</th>
                        <th scope="col">"name"</th>
                        <th scope="col">"needed by"</th>
                        <th scope="col">"rush"</th>
                        <th scope="col">"status"</th>
                    </tr>
                </thead>
                <tbody>
                    {orders
                        .into_iter()
                        .map(|o| {
                            let number = o.order_number.clone();
                            view! {
                                <tr class="border-b border-[#3c1f08]/15 last:border-0">
                                    <th scope="row">
                                        <button
                                            type="button"
                                            class="font-black underline underline-offset-2"
                                            on:click=move |_| ctx.selected.set(Some(number.clone()))
                                        >
                                            {o.order_number.clone()}
                                        </button>
                                    </th>
                                    <td>{kind_short(o.kind)}</td>
                                    <td>{o.name}</td>
                                    <td class="whitespace-nowrap">{fmt_date(&o.needed_by)}</td>
                                    <td>{if o.rush { "Rush" } else { "" }}</td>
                                    <td>
                                        <span class=format!("order-badge status-{}", o.status.as_str())>
                                            {status_name(o.status)}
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

// ---------- one order ----------

#[derive(Clone, PartialEq)]
#[cfg_attr(not(feature = "hydrate"), allow(dead_code))]
enum DetailState {
    Loading,
    Loaded,
    Failed(String),
}

/// What one open order's parts share.
#[derive(Clone, Copy)]
#[cfg_attr(not(feature = "hydrate"), allow(dead_code))]
struct DetailCtx {
    page: Ctx,
    number: StoredValue<String>,
    state: RwSignal<DetailState>,
    detail: RwSignal<Option<AdminOrderDetail>>,
    busy: RwSignal<bool>,
    /// The sliced file just uploaded as a print proof, to price on the invoice.
    sliced: RwSignal<Option<PrintProof>>,
}

#[component]
fn Detail(ctx: Ctx, number: String) -> impl IntoView {
    let d = DetailCtx {
        page: ctx,
        number: StoredValue::new(number.clone()),
        state: RwSignal::new(DetailState::Loading),
        detail: RwSignal::new(None),
        busy: RwSignal::new(false),
        sliced: RwSignal::new(None),
    };
    let status_sel = RwSignal::new(String::new());
    let notes = RwSignal::new(String::new());
    let heading = NodeRef::<leptos::html::H2>::new();

    #[cfg(feature = "hydrate")]
    {
        net::load_detail(d, status_sel, notes);
        Effect::new(move |_| {
            if let Some(h) = heading.get() {
                let _ = h.focus();
            }
        });
    }

    let back = move |_| {
        ctx.selected.set(None);
        ctx.reload.update(|n| *n += 1);
    };

    view! {
        <button type="button" class="order-button-outline" on:click=back>"← all orders"</button>
        <h2
            node_ref=heading
            tabindex="-1"
            class="mt-4 text-2xl font-black tracking-[0.04em] outline-none"
        >
            {format!("Order {number}")}
        </h2>
        {move || match d.state.get() {
            DetailState::Loading => view! {
                <p class="hoksi-card mt-4 p-5 text-center font-semibold" role="status">"Loading the order…"</p>
            }
            .into_any(),
            DetailState::Failed(msg) => view! {
                <p class="hoksi-card mt-4 p-5 text-center font-semibold" role="alert">{msg}</p>
            }
            .into_any(),
            DetailState::Loaded => view! {
                <div class="mt-4">
                    <Info d=d />
                </div>
                <Agreement d=d />
                <Proofs d=d />
                <Invoice d=d />
                <Messages d=d />
                <div class="mt-4">
                    <StatusForm d=d status_sel=status_sel notes=notes />
                </div>
                <Manage d=d />
            }
            .into_any(),
        }}
    }
}

/// Revoking the customer's links and deleting the order.
#[component]
fn Manage(d: DetailCtx) -> impl IntoView {
    let message = RwSignal::new(String::new());
    let revoke = move |_| {
        #[cfg(feature = "hydrate")]
        if confirm(
            "Stop every status link for this order? The customer can still get a new one by \
             entering their email on the order status page.",
        ) {
            net::revoke(d, message);
        }
    };
    let delete = move |_| {
        #[cfg(feature = "hydrate")]
        if confirm(&format!(
            "Delete order {} for good, with its proofs and messages? This can't be undone.",
            d.number.get_value()
        )) {
            net::delete(d, message);
        }
    };
    view! {
        <section class="hoksi-card mt-6 p-4 md:p-5">
            <h3 class="text-lg font-black lowercase">"links and deletion"</h3>
            <p class="mt-1 text-sm">
                "Completed and cancelled orders are deleted automatically after "
                {orders::RETAIN_CLOSED_ORDER_DAYS} " days."
            </p>
            <div class="mt-3 flex flex-wrap gap-3">
                <button
                    type="button"
                    class="order-button-outline"
                    prop:disabled=move || d.busy.get()
                    on:click=revoke
                >
                    "revoke customer links"
                </button>
                <button
                    type="button"
                    class="order-button-outline"
                    prop:disabled=move || d.busy.get()
                    on:click=delete
                >
                    "delete order"
                </button>
            </div>
            <p class="mt-2 text-sm font-semibold" role="status">{move || message.get()}</p>
        </section>
    }
}

/// The browser's own confirmation dialog.
#[cfg(feature = "hydrate")]
pub(crate) fn confirm(text: &str) -> bool {
    window().confirm_with_message(text).unwrap_or(false)
}

#[component]
fn Info(d: DetailCtx) -> impl IntoView {
    move || {
        d.detail.get().map(|o| {
            let v = &o.view;
            let mut rows: Vec<(&'static str, String)> = vec![
                ("Status", status_name(v.status).to_string()),
                ("Name", o.name.clone()),
                ("Email", o.email.clone()),
                ("Phone", o.phone.clone()),
                ("Address", o.address.clone()),
            ];
            rows.extend(order_rows(v));
            rows.push(("Occasion", o.occasion.label().to_string()));
            if v.ball_type.is_some() {
                rows.push(("Buy the ball", if o.buy_ball { "Yes" } else { "No, customer brings it" }.to_string()));
            }
            if !o.print_size.is_empty() {
                rows.push(("Print size", o.print_size.clone()));
            }
            rows.push(("Delivery", o.delivery.label().to_string()));
            rows.push(("Payment", o.payment.label().to_string()));
            rows.push((
                "Photos for social media",
                match o.photo_permission {
                    Some(true) => "Yes",
                    Some(false) => "No",
                    None => "Not asked",
                }
                .to_string(),
            ));
            let taken = o.date_taken_by.clone();
            let email = o.email.clone();
            let contact = [
                format!("Order {} ({})", v.order_number, kind_short(v.kind)),
                o.name.clone(),
                o.email.clone(),
                o.phone.clone(),
                o.address.clone(),
            ]
            .into_iter()
            .filter(|l| !l.trim().is_empty())
            .collect::<Vec<_>>()
            .join("\n");
            view! {
                <div class="hoksi-card p-4 md:p-5">
                    {taken.map(|t| {
                        let msg = if t == "blocked" {
                            "This date is blocked in the calendar.".to_string()
                        } else {
                            format!("Order {t} already holds this date.")
                        };
                        view! { <p class="order-error mb-3" role="note">{msg}</p> }
                    })}
                    <h3 class="text-lg font-black lowercase">"details"</h3>
                    <dl class="mt-2 text-sm">
                        {rows
                            .into_iter()
                            .filter(|(_, v)| !v.is_empty())
                            .map(|(k, val)| {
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
                    <h4 class="mt-4 font-black lowercase">"design"</h4>
                    <p class="mt-1 whitespace-pre-line break-words text-sm">{o.design.clone()}</p>
                </div>
            }
        })
    }
}

#[component]
fn StatusForm(
    d: DetailCtx,
    status_sel: RwSignal<String>,
    notes: RwSignal<String>,
) -> impl IntoView {
    let message = RwSignal::new(String::new());
    let save = move |ev: leptos::ev::SubmitEvent| {
        ev.prevent_default();
        let Some(status) = OrderStatus::parse(&status_sel.get_untracked()) else {
            message.set("Choose a status.".into());
            return;
        };
        let update = orders::api::AdminUpdate {
            status: Some(status),
            admin_notes: Some(notes.get_untracked()),
            ..Default::default()
        };
        #[cfg(feature = "hydrate")]
        net::patch(d, update, status_sel, notes, message);
        #[cfg(not(feature = "hydrate"))]
        let _ = update;
    };
    view! {
        <form class="hoksi-card p-4 md:p-5" on:submit=save>
            <h3 class="text-lg font-black lowercase">"status & notes"</h3>
            <label for="admin-status" class="mt-2 block text-sm font-bold">"Status"</label>
            <select
                id="admin-status"
                class="order-input mt-1"
                prop:value=move || status_sel.get()
                on:change=move |ev| status_sel.set(event_target_value(&ev))
            >
                {OrderStatus::ALL
                    .into_iter()
                    .map(|s| view! { <option value=s.as_str()>{status_name(s)}</option> })
                    .collect_view()}
            </select>
            <p class="mt-1 text-xs">
                "The customer sees: "
                {move || OrderStatus::parse(&status_sel.get()).map(|s| s.label()).unwrap_or("")}
            </p>
            <label for="admin-notes" class="mt-3 block text-sm font-bold">"Notes (only you see these)"</label>
            <textarea
                id="admin-notes"
                rows="5"
                class="order-input mt-1"
                prop:value=move || notes.get()
                on:input=move |ev| notes.set(event_target_value(&ev))
            ></textarea>
            <button type="submit" class="hoksi-button compact mt-3" prop:disabled=move || d.busy.get()>
                "save"
            </button>
            <p class="mt-2 text-sm font-semibold" role="status" aria-live="polite">{move || message.get()}</p>
        </form>
    }
}

#[component]
fn Proofs(d: DetailCtx) -> impl IntoView {
    let message = RwSignal::new(String::new());
    view! {
        <section aria-labelledby="admin-proofs-heading" class="hoksi-card mt-4 p-4 md:p-5">
            <h3 id="admin-proofs-heading" class="text-lg font-black lowercase">"proofs"</h3>
            {move || {
                d.detail.with(|o| {
                    let proofs = o.as_ref().map(|o| o.view.proofs.clone()).unwrap_or_default();
                    if proofs.is_empty() {
                        view! { <p class="mt-2 text-sm">"No proofs yet."</p> }.into_any()
                    } else {
                        view! {
                            <ul class="mt-3 grid grid-cols-2 gap-3 sm:grid-cols-3">
                                {proofs
                                    .into_iter()
                                    .enumerate()
                                    .map(|(i, p)| {
                                        let name = format!("Proof {}", i + 1);
                                        let remove_name = name.clone();
                                        view! {
                                            <li class="text-sm">
                                                <div class="overflow-hidden rounded-xl border-2 border-[#3c1f08]/25 bg-white">
                                                    {if let Some(print) = p.print {
                                                        view! {
                                                            <p class="p-3">
                                                                <span class="font-bold">"Sliced print: "</span>
                                                                {print.summary()}
                                                            </p>
                                                        }
                                                        .into_any()
                                                    } else if p.content_type == orders::MODEL_PROOF_TYPE {
                                                        view! {
                                                            <ModelViewer src=format!("/api/admin/proofs/{}", p.id) alt=name.clone() />
                                                        }
                                                        .into_any()
                                                    } else {
                                                        view! {
                                                            <ProofImage
                                                                src=format!("/api/admin/proofs/{}", p.id)
                                                                alt=name.clone()
                                                                class="block aspect-[4/3] w-full object-cover"
                                                            />
                                                        }
                                                        .into_any()
                                                    }}
                                                </div>
                                                <p class="mt-1 font-bold">{name}</p>
                                                <p>
                                                    <span class=format!("order-badge {}", proof_state_class(p.state))>
                                                        {proof_state_name(p.state)}
                                                    </span>
                                                </p>
                                                <p class="mt-1">{fmt_date_time(&p.created_at)}</p>
                                                {(!p.note.is_empty())
                                                    .then(|| view! { <p class="mt-1 whitespace-pre-line break-words">{p.note.clone()}</p> })}
                                                {(p.state != ProofState::Approved).then(|| {
                                                    view! { <RemoveProof d=d proof_id=p.id name=remove_name message=message /> }
                                                })}
                                            </li>
                                        }
                                    })
                                    .collect_view()}
                            </ul>
                        }
                        .into_any()
                    }
                })
            }}
            <p class="mt-2 text-sm font-semibold" role="status">{move || message.get()}</p>
            <Upload d=d />
        </section>
    }
}

/// The remove button under a proof the customer hasn't approved, with its confirmation.
#[component]
fn RemoveProof(
    d: DetailCtx,
    proof_id: i64,
    name: String,
    message: RwSignal<String>,
) -> impl IntoView {
    let popover = format!("remove-proof-{proof_id}");
    let question = format!("Remove {name}?");
    let remove = move || {
        #[cfg(feature = "hydrate")]
        net::remove_proof(d, proof_id, message);
        #[cfg(not(feature = "hydrate"))]
        let _ = (d, proof_id, message);
    };
    view! {
        <button
            type="button"
            class="order-button-outline compact mt-2"
            popovertarget=popover.clone()
            prop:disabled=move || d.busy.get()
        >
            "remove"
        </button>
        <ConfirmPopover
            id=popover
            question=question
            detail="The customer won't see it any more, and its file is deleted. Their messages about it stay. This can't be undone."
            confirm="remove proof"
            on_confirm=remove
        />
    }
}

#[component]
fn Upload(d: DetailCtx) -> impl IntoView {
    // The shrunk photo (WebP or JPEG) or the packed 3D model, with its content type, ready to send.
    let ready: RwSignal<Option<(Vec<u8>, &'static str)>> = RwSignal::new(None);
    let status = RwSignal::new(String::new());
    let note = RwSignal::new(String::new());
    let input = NodeRef::<leptos::html::Input>::new();
    // A file is chosen (it may still be shrinking or have failed to load).
    let picked = RwSignal::new(false);
    // The numbers from a sliced file, handed to the invoice once uploaded.
    let pending_print: RwSignal<Option<PrintProof>> = RwSignal::new(None);
    // 3D print orders take an STL model, then a sliced print; every other order takes photos.
    let three_d = move || {
        d.detail
            .with(|o| o.as_ref().map(|o| o.view.kind) == Some(OrderKind::Print3d))
    };

    let on_file = move |_ev: leptos::ev::Event| {
        ready.set(None);
        picked.set(false);
        pending_print.set(None);
        #[cfg(feature = "hydrate")]
        {
            let Some(file) = input.get().and_then(|i| i.files()).and_then(|f| f.get(0)) else {
                status.set(String::new());
                return;
            };
            picked.set(true);
            let lower = file.name().to_ascii_lowercase();
            let sliced_or_model = [".gcode", ".bgcode", ".stl"]
                .iter()
                .any(|ext| lower.ends_with(ext));
            let three_d_order = d
                .detail
                .with_untracked(|o| o.as_ref().map(|o| o.view.kind) == Some(OrderKind::Print3d));
            if sliced_or_model != three_d_order {
                status.set(if sliced_or_model {
                    "STL and G-code files are only for 3D print orders. This order takes photos."
                } else {
                    "3D print orders take an STL model or a sliced .gcode or .bgcode file, not photos."
                }
                .into());
                return;
            }
            if lower.ends_with(".gcode") || lower.ends_with(".bgcode") {
                status.set("Reading the sliced file…".into());
                let tier = d.detail.with_untracked(|o| {
                    o.as_ref()
                        .and_then(|o| orders::form::PrintTier::from_print_size(&o.print_size))
                });
                leptos::task::spawn_local(async move {
                    match print_proof(file, tier).await {
                        Ok((proof, msg)) => {
                            let _ = status.try_set(msg);
                            let _ = pending_print.try_set(Some(proof));
                            if let Ok(bytes) = serde_json::to_vec(&proof) {
                                let _ = ready.try_set(Some((bytes, orders::PRINT_PROOF_TYPE)));
                            }
                        }
                        Err(e) => {
                            let _ = status.try_set(e);
                        }
                    }
                });
                return;
            }
            if lower.ends_with(".stl") {
                status.set("Converting the STL…".into());
                leptos::task::spawn_local(async move {
                    match model_proof(file).await {
                        Ok((bytes, msg)) => {
                            let _ = status.try_set(msg);
                            let _ = ready.try_set(Some((bytes, orders::MODEL_PROOF_TYPE)));
                        }
                        Err(e) => {
                            let _ = status.try_set(e);
                        }
                    }
                });
                return;
            }
            status.set("Shrinking the image…".into());
            leptos::task::spawn_local(async move {
                match shrink::shrink(file).await {
                    Ok(out) => {
                        let mut msg = format!(
                            "Ready to upload: {} × {} px, {} ({} quality {}%).",
                            out.width,
                            out.height,
                            fmt_bytes(out.bytes.len()),
                            out.format(),
                            (out.quality * 100.0).round()
                        );
                        if out.bytes.len() > orders::MAX_PROOF_BYTES {
                            msg.push_str(&format!(
                                " That's still over the {} limit, so the upload will probably be refused.",
                                fmt_bytes(orders::MAX_PROOF_BYTES)
                            ));
                        }
                        let _ = status.try_set(msg);
                        let _ = ready.try_set(Some((out.bytes, out.content_type)));
                    }
                    Err(e) => {
                        let _ = status.try_set(e);
                    }
                }
            });
        }
    };

    let upload = move |ev: leptos::ev::SubmitEvent| {
        ev.prevent_default();
        let Some((bytes, content_type)) = ready.get_untracked() else {
            // Keep a "couldn't read that image" message visible; otherwise say what's missing.
            if !picked.get_untracked() {
                status.set(
                    "Choose an image, STL or sliced G-code first: tap Choose file above.".into(),
                );
            } else if status.with_untracked(|s| s.is_empty()) {
                status.set("That file isn't ready yet. Pick it again.".into());
            }
            return;
        };
        #[cfg(feature = "hydrate")]
        net::upload(
            d,
            bytes,
            content_type,
            note.get_untracked(),
            status,
            move || {
                if let Some(p) = pending_print.get_untracked() {
                    d.sliced.set(Some(p));
                }
                pending_print.set(None);
                ready.set(None);
                picked.set(false);
                note.set(String::new());
                if let Some(i) = input.get_untracked() {
                    i.set_value("");
                }
            },
        );
        #[cfg(not(feature = "hydrate"))]
        let _ = (bytes, content_type, &input);
    };

    view! {
        <form class="mt-5 border-t-2 border-[#3c1f08]/25 pt-4" on:submit=upload>
            <h4 class="font-black lowercase">"upload a proof"</h4>
            <p class="mt-1 text-sm">
                {move || if three_d() {
                    "An STL of the model first: the customer turns it in the browser, and it's deleted when the order is completed or cancelled. Once the customer approves the model, upload PrusaSlicer's .gcode or .bgcode as the final proof: only the filament weight and print time are read, the price is filled in below, and the customer signs when they approve it. A new proof replaces the earlier one of the same kind (model or print) unless that one was approved."
                } else {
                    "A photo of the design. A new photo replaces the earlier one unless that one was approved."
                }}
            </p>
            // The native file field is easy to miss on a phone, so a button-styled label opens it.
            <input
                id="proof-file"
                node_ref=input
                type="file"
                accept=move || if three_d() { ".stl,.gcode,.bgcode" } else { "image/*" }
                class="peer sr-only"
                aria-describedby="proof-file-status"
                on:change=on_file
            />
            <label
                for="proof-file"
                class="hoksi-button compact mt-2 inline-block cursor-pointer peer-focus-visible:outline-2 peer-focus-visible:outline-offset-2"
            >
                {move || if picked.get() { "choose another file" } else { "choose file" }}
            </label>
            <p id="proof-file-status" class="mt-2 text-sm font-semibold" role="status" aria-live="polite">
                {move || status.get()}
            </p>
            <label for="proof-note" class="mt-3 block text-sm font-bold">"Note for the customer (optional)"</label>
            <input
                id="proof-note"
                type="text"
                maxlength="500"
                class="order-input mt-1"
                prop:value=move || note.get()
                on:input=move |ev| note.set(event_target_value(&ev))
            />
            <button
                type="submit"
                class="hoksi-button compact mt-3"
                prop:disabled=move || {
                    d.busy.get()
                        || status.with(|s| {
                            s.starts_with("Shrinking") || s.starts_with("Converting") || s.starts_with("Reading")
                        })
                }
            >
                "upload proof"
            </button>
        </form>
    }
}

/// Reads an STL and packs it into a 3D proof. Returns the bytes and a line for the admin.
#[cfg(feature = "hydrate")]
async fn model_proof(file: web_sys::File) -> Result<(Vec<u8>, String), String> {
    let size = file.size() as usize;
    if size > crate::mesh::MAX_STL_BYTES {
        return Err(format!(
            "That STL is {}; the largest this page reads is {}.",
            fmt_bytes(size),
            fmt_bytes(crate::mesh::MAX_STL_BYTES)
        ));
    }
    let buf = wasm_bindgen_futures::JsFuture::from(file.array_buffer())
        .await
        .map_err(|_| "Couldn't read that file.".to_string())?;
    let stl = js_sys::Uint8Array::new(&buf).to_vec();
    let tris = crate::mesh::parse_stl(&stl)?;
    let packed = crate::mesh::encode(&tris)?;
    let mesh = crate::mesh::decode(&packed)?;
    let [w, dp, h] = mesh.size;
    if packed.len() > orders::MAX_PROOF_BYTES {
        return Err(format!(
            "That model packs to {}, over the {} limit for a proof. Please export it with fewer triangles and try again.",
            fmt_bytes(packed.len()),
            fmt_bytes(orders::MAX_PROOF_BYTES)
        ));
    }
    Ok((
        packed.clone(),
        format!(
            "Ready to upload: 3D model, {} triangles, {w:.0} × {dp:.0} × {h:.0} mm, {} (from a {} STL).",
            mesh.indices.len() / 3,
            fmt_bytes(packed.len()),
            fmt_bytes(stl.len())
        ),
    ))
}

/// Reads PrusaSlicer's filament weight and print time from a sliced file, without uploading
/// it: the start of a binary file or the end of a plain one. Returns them and a line for the
/// admin, with a warning past the order's print-time limit.
#[cfg(feature = "hydrate")]
async fn print_proof(
    file: web_sys::File,
    tier: Option<orders::form::PrintTier>,
) -> Result<(PrintProof, String), String> {
    use crate::gcode;
    async fn bytes(blob: &web_sys::Blob, start: f64, end: f64) -> Result<Vec<u8>, String> {
        let part = blob
            .slice_with_f64_and_f64(start, end)
            .map_err(|_| "Couldn't read that file.".to_string())?;
        let buf = wasm_bindgen_futures::JsFuture::from(part.array_buffer())
            .await
            .map_err(|_| "Couldn't read that file.".to_string())?;
        Ok(js_sys::Uint8Array::new(&buf).to_vec())
    }
    let size = file.size();
    let head = bytes(&file, 0.0, size.min(gcode::BINARY_HEAD_BYTES as f64)).await?;
    let info = if gcode::is_binary(&head) {
        gcode::read_binary(&head)?
    } else {
        let start = (size - gcode::TEXT_TAIL_BYTES as f64).max(0.0);
        gcode::read_text(&bytes(&file, start, size).await?)?
    };
    let proof = PrintProof::new(info.grams, info.seconds)?;
    let mut msg = format!("Ready to upload: final print, {}.", proof.summary());
    if let Some(t) = tier
        && info.seconds > u64::from(t.max_hours()) * 3600
    {
        msg.push_str(&format!(
            " That's over the {} h limit for a {} piece.",
            t.max_hours(),
            t.size_word()
        ));
    }
    Ok((proof, msg))
}

#[component]
fn Messages(d: DetailCtx) -> impl IntoView {
    let reply = RwSignal::new(String::new());
    let message = RwSignal::new(String::new());
    let send = move |ev: leptos::ev::SubmitEvent| {
        ev.prevent_default();
        let body = reply.get_untracked().trim().to_string();
        if body.is_empty() {
            message.set("Write a reply first.".into());
            return;
        }
        if body.chars().count() > orders::api::MAX_MESSAGE_CHARS {
            message.set(format!(
                "Keep it under {} characters.",
                orders::api::MAX_MESSAGE_CHARS
            ));
            return;
        }
        #[cfg(feature = "hydrate")]
        net::reply(d, body, message, move || reply.set(String::new()));
        #[cfg(not(feature = "hydrate"))]
        let _ = body;
    };
    view! {
        <section aria-labelledby="admin-messages-heading" class="hoksi-card mt-4 p-4 md:p-5">
            <h3 id="admin-messages-heading" class="text-lg font-black lowercase">"messages"</h3>
            {move || {
                d.detail.get().map(|o| {
                    if o.view.messages.is_empty() {
                        view! { <p class="mt-2 text-sm">"No messages yet."</p> }.into_any()
                    } else {
                        view! {
                            <MessageList messages=o.view.messages proofs=o.view.proofs customer_name=o.name />
                        }
                        .into_any()
                    }
                })
            }}
            <form class="mt-4" on:submit=send>
                <label for="admin-reply" class="block text-sm font-bold">"Reply to the customer"</label>
                <textarea
                    id="admin-reply"
                    rows="4"
                    maxlength=orders::api::MAX_MESSAGE_CHARS.to_string()
                    class="order-input mt-1"
                    prop:value=move || reply.get()
                    on:input=move |ev| reply.set(event_target_value(&ev))
                ></textarea>
                <button type="submit" class="hoksi-button compact mt-3" prop:disabled=move || d.busy.get()>
                    "send reply"
                </button>
                <p class="mt-2 text-sm font-semibold" role="status" aria-live="polite">{move || message.get()}</p>
            </form>
        </section>
    }
}

// ---------- calendar ----------

/// Statuses that reserve the order's date (as the Worker counts them).
fn holds_date(s: OrderStatus) -> bool {
    matches!(
        s,
        OrderStatus::Confirmed
            | OrderStatus::InProgress
            | OrderStatus::AwaitingFeedback
            | OrderStatus::Ready
    )
}

/// A price as typed in the admin: "15" or "12,50".
fn euro_input(cents: i64) -> String {
    if cents % 100 == 0 {
        (cents / 100).to_string()
    } else {
        format!("{},{:02}", cents / 100, (cents % 100).abs())
    }
}

/// The studio's price list: banners and add-ons, painted balls and 3D prints, shown on the Hoksi
/// Haus page and the order form, and used to fill in new invoices.
#[component]
fn AdminPrices(ctx: Ctx) -> impl IntoView {
    use orders::api::PriceList;
    use orders::form::{BannerSize, PrintTier};

    // Text fields, in this order: 5 banner sizes, rush fee, details from, details to, ball from,
    // ornament from, 3 design fees, 3D print minimum, then the print costs: filament per kg,
    // printer per hour, hands-on time per hour. Ball and ornament may be left empty.
    const N: usize = 17;
    const OPTIONAL: [usize; 2] = [8, 9];
    let fields: [RwSignal<String>; N] = std::array::from_fn(|_| RwSignal::new(String::new()));
    let loaded = RwSignal::new(false);
    let busy = RwSignal::new(false);
    let message = RwSignal::new(String::new());
    let markup = RwSignal::new(String::new());
    let fill = move |p: &PriceList| {
        for (i, c) in p.banner_cents.iter().enumerate() {
            fields[i].set(euro_input(*c));
        }
        fields[5].set(euro_input(p.rush_fee_cents));
        fields[6].set(euro_input(p.detail_from_cents));
        fields[7].set(euro_input(p.detail_to_cents));
        fields[8].set(p.ball_from_cents.map(euro_input).unwrap_or_default());
        fields[9].set(p.ornament_from_cents.map(euro_input).unwrap_or_default());
        for (i, c) in p.design_fee_cents.iter().enumerate() {
            fields[10 + i].set(euro_input(*c));
        }
        fields[13].set(euro_input(p.print_minimum_cents));
        let r = p.rates();
        fields[14].set(euro_input(r.filament_cents_per_kg));
        fields[15].set(euro_input(r.machine_cents_per_hour));
        fields[16].set(euro_input(r.hands_on_cents_per_hour));
        markup.set(r.markup_percent.to_string());
    };

    let open = move |_| {
        if loaded.get_untracked() {
            return;
        }
        loaded.set(true);
        #[cfg(feature = "hydrate")]
        net::load_prices(ctx, fill, message);
        #[cfg(not(feature = "hydrate"))]
        let _ = (fill, ctx);
    };

    let save = move |ev: leptos::ev::SubmitEvent| {
        ev.prevent_default();
        let mut cents = [None::<i64>; N];
        for (i, f) in fields.iter().enumerate() {
            let text = f.get_untracked();
            if text.trim().is_empty() && OPTIONAL.contains(&i) {
                continue;
            }
            match parse_euro(&text) {
                Some(c) => cents[i] = Some(c),
                None => {
                    message.set("Check the prices: use numbers like 35 or 12,50.".into());
                    return;
                }
            }
        }
        let c = |i: usize| cents[i].unwrap_or_default();
        let Ok(markup_percent) = markup
            .get_untracked()
            .trim()
            .trim_end_matches('%')
            .trim()
            .parse::<i64>()
        else {
            message.set("Markup: use a whole number of percent, like 30.".into());
            return;
        };
        let list = PriceList {
            banner_cents: [c(0), c(1), c(2), c(3), c(4)],
            rush_fee_cents: c(5),
            detail_from_cents: c(6),
            detail_to_cents: c(7),
            ball_from_cents: cents[8],
            ornament_from_cents: cents[9],
            design_fee_cents: [c(10), c(11), c(12)],
            print_minimum_cents: c(13),
            print_rates: Some(orders::api::PrintRates {
                filament_cents_per_kg: c(14),
                machine_cents_per_hour: c(15),
                hands_on_cents_per_hour: c(16),
                markup_percent,
            }),
        };
        let problems = list.validate();
        if !problems.is_empty() {
            message.set(problems.join(" "));
            return;
        }
        #[cfg(feature = "hydrate")]
        net::save_price_list(ctx, list, fill, busy, message);
        #[cfg(not(feature = "hydrate"))]
        let _ = list;
    };

    let field = move |i: usize, label: String| {
        let id = format!("price-{i}");
        view! {
            <div>
                <label for=id.clone() class="block text-sm font-bold">{label}</label>
                <input
                    id=id
                    type="text"
                    inputmode="decimal"
                    class="order-input mt-1"
                    prop:value=move || fields[i].get()
                    on:input=move |ev| fields[i].set(event_target_value(&ev))
                />
            </div>
        }
    };

    view! {
        <details class="hoksi-card mt-4 p-3 md:p-4" on:toggle=open>
            <summary class="cursor-pointer text-lg font-black lowercase">"prices"</summary>
            <form class="mt-2" on:submit=save>
                <p class="text-xs">
                    "Shown on the Hoksi Haus page and the order form, and used to fill in new invoices. Prices in euro, like 35 or 12,50. Saved invoices keep their own prices."
                </p>
                <h3 class="mt-3 font-black lowercase">"banners"</h3>
                <div class="mt-1 grid grid-cols-2 gap-3 sm:grid-cols-5">
                    {BannerSize::ALL
                        .iter()
                        .enumerate()
                        .map(|(i, s)| field(i, format!("{} ({})", s.code(), s.dimensions())))
                        .collect_view()}
                </div>
                <h3 class="mt-4 font-black lowercase">"add-ons"</h3>
                <div class="mt-1 grid grid-cols-1 gap-3 sm:grid-cols-3">
                    {field(5, "Rush fee".into())}
                    {field(6, "Detailed characters or borders, from".into())}
                    {field(7, "Detailed characters or borders, to".into())}
                </div>
                <h3 class="mt-4 font-black lowercase">"painted balls and ornaments"</h3>
                <p class="text-xs">
                    "Leave empty to say the price is confirmed by email after the request."
                </p>
                <div class="mt-1 grid grid-cols-1 gap-3 sm:grid-cols-2">
                    {field(8, "Painted balls, from".into())}
                    {field(9, "3D ornaments, from".into())}
                </div>
                <h3 class="mt-4 font-black lowercase">"custom 3D prints"</h3>
                <div class="mt-1 grid grid-cols-1 gap-3 sm:grid-cols-4">
                    {PrintTier::CUSTOM
                        .iter()
                        .enumerate()
                        .map(|(i, t)| {
                            let size = t.label().split(' ').next().unwrap_or_default();
                            let from = if *t == PrintTier::Large { " (shown as \"from\")" } else { "" };
                            field(10 + i, format!("Design fee, {}{from}", size.to_lowercase()))
                        })
                        .collect_view()}
                    {field(13, "Minimum order".into())}
                </div>
                <h3 class="mt-4 font-black lowercase">"3D print costs"</h3>
                <p class="text-xs">
                    "Only on this page. They price a print from its sliced file: filament (plus 10% for purge and supports) and printer time, plus 10% for failed prints, plus hands-on time, then the markup, then the design fee."
                </p>
                <div class="mt-1 grid grid-cols-1 gap-3 sm:grid-cols-4">
                    {field(14, "Filament per kg".into())}
                    {field(15, "Printer per hour".into())}
                    {field(16, "Hands-on time per hour".into())}
                    <div>
                        <label for="price-markup" class="block text-sm font-bold">"Markup, percent"</label>
                        <input
                            id="price-markup"
                            type="text"
                            inputmode="numeric"
                            class="order-input mt-1"
                            prop:value=move || markup.get()
                            on:input=move |ev| markup.set(event_target_value(&ev))
                        />
                    </div>
                </div>
                <div class="mt-3 flex flex-wrap items-center gap-3">
                    <button
                        type="submit"
                        class="hoksi-button compact"
                        prop:disabled=move || busy.get() || !loaded.get()
                    >
                        "save prices"
                    </button>
                    <p class="text-sm font-semibold" role="status" aria-live="polite">
                        {move || message.get()}
                    </p>
                </div>
            </form>
        </details>
    }
}

/// One photo on the gallery form. Its title and description have their own signals, so typing
/// doesn't redraw the list.
#[derive(Clone)]
struct GalleryRow {
    key: u64,
    src: String,
    width: u32,
    height: u32,
    title: RwSignal<String>,
    alt: RwSignal<String>,
}

/// The Hoksi Haus gallery: upload, describe, reorder and remove photos.
#[component]
fn AdminGallery(ctx: Ctx) -> impl IntoView {
    use orders::api::GalleryPhoto;

    let rows = RwSignal::new(Vec::<GalleryRow>::new());
    let next_key = StoredValue::new(0u64);
    let loaded = RwSignal::new(false);
    let busy = RwSignal::new(false);
    let message = RwSignal::new(String::new());

    let row_of = move |p: GalleryPhoto| {
        let key = next_key.get_value();
        next_key.set_value(key + 1);
        GalleryRow {
            key,
            src: p.src,
            width: p.width,
            height: p.height,
            title: RwSignal::new(p.title),
            alt: RwSignal::new(p.alt),
        }
    };
    let fill = move |list: Vec<GalleryPhoto>| rows.set(list.into_iter().map(row_of).collect());

    let open = move |_| {
        if loaded.get_untracked() {
            return;
        }
        loaded.set(true);
        #[cfg(feature = "hydrate")]
        net::load_gallery(ctx, fill, message);
        #[cfg(not(feature = "hydrate"))]
        let _ = (fill, ctx);
    };

    let shift = move |key: u64, by: isize| {
        rows.update(|r| {
            let Some(i) = r.iter().position(|x| x.key == key) else {
                return;
            };
            let Some(j) = i.checked_add_signed(by).filter(|&j| j < r.len()) else {
                return;
            };
            r.swap(i, j);
        });
    };
    let remove = move |key: u64| rows.update(|r| r.retain(|x| x.key != key));

    let add_files = move |ev: leptos::ev::Event| {
        #[cfg(feature = "hydrate")]
        {
            use wasm_bindgen::JsCast;
            let Some(input) = ev
                .target()
                .and_then(|t| t.dyn_into::<web_sys::HtmlInputElement>().ok())
            else {
                return;
            };
            let files: Vec<web_sys::File> = input
                .files()
                .map(|list| (0..list.length()).filter_map(|i| list.get(i)).collect())
                .unwrap_or_default();
            input.set_value("");
            if files.is_empty() || busy.get_untracked() {
                return;
            }
            use orders::api::MAX_GALLERY_PHOTOS;
            let room = MAX_GALLERY_PHOTOS.saturating_sub(rows.with_untracked(Vec::len));
            if files.len() > room {
                message.set(format!(
                    "The gallery holds at most {MAX_GALLERY_PHOTOS} photos. Remove some first."
                ));
                return;
            }
            net::upload_gallery_photos(
                ctx,
                files,
                move |p| rows.update(|r| r.push(row_of(p))),
                busy,
                message,
            );
        }
        #[cfg(not(feature = "hydrate"))]
        let _ = ev;
    };

    let save = move |ev: leptos::ev::SubmitEvent| {
        ev.prevent_default();
        let list: Vec<GalleryPhoto> = rows.with_untracked(|r| {
            r.iter()
                .map(|x| GalleryPhoto {
                    src: x.src.clone(),
                    title: x.title.get_untracked().trim().to_string(),
                    alt: x.alt.get_untracked().trim().to_string(),
                    width: x.width,
                    height: x.height,
                })
                .collect()
        });
        let problems: Vec<String> = list
            .iter()
            .enumerate()
            .flat_map(|(i, p)| p.problems(i + 1))
            .collect();
        if !problems.is_empty() {
            message.set(problems.join(" "));
            return;
        }
        #[cfg(feature = "hydrate")]
        net::save_gallery(ctx, list, fill, busy, message);
        #[cfg(not(feature = "hydrate"))]
        let _ = list;
    };

    view! {
        <details class="hoksi-card mt-4 p-3 md:p-4" on:toggle=open>
            <summary class="cursor-pointer text-lg font-black lowercase">"gallery photos"</summary>
            <form class="mt-2" on:submit=save>
                <p class="text-xs">
                    "The \"recent work\" photos on the Hoksi Haus page, in this order, and the first three on the home page. Uploads are resized and saved as WebP (JPEG on browsers that can't make WebP) in this browser, which also drops the photo's location data. Nothing changes on the site until you save; photos you remove are deleted then."
                </p>
                <ol class="mt-3 grid gap-3">
                    <For each=move || rows.get() key=|r| r.key let:row>
                        {
                            let key = row.key;
                            let n = move || {
                                rows.with(|r| r.iter().position(|x| x.key == key).map_or(0, |i| i + 1))
                            };
                            let title_id = format!("gallery-title-{key}");
                            let alt_id = format!("gallery-alt-{key}");
                            view! {
                                <li class="flex flex-wrap items-start gap-3 rounded-xl border-2 border-[#3c1f08]/20 p-2">
                                    <img
                                        src=row.src.clone()
                                        alt=""
                                        width=row.width.to_string()
                                        height=row.height.to_string()
                                        class="h-20 w-auto max-w-32 rounded-lg object-contain"
                                        loading="lazy"
                                    />
                                    <div class="min-w-48 flex-1">
                                        <label for=title_id.clone() class="block text-sm font-bold">
                                            {move || format!("Photo {} title", n())}
                                        </label>
                                        <input
                                            id=title_id
                                            type="text"
                                            maxlength="80"
                                            class="order-input mt-1"
                                            prop:value=move || row.title.get()
                                            on:input=move |ev| row.title.set(event_target_value(&ev))
                                        />
                                        <label for=alt_id.clone() class="mt-2 block text-sm font-bold">
                                            "What it shows (for screen readers)"
                                        </label>
                                        <textarea
                                            id=alt_id
                                            rows="2"
                                            maxlength="600"
                                            class="order-input mt-1"
                                            prop:value=move || row.alt.get()
                                            on:input=move |ev| row.alt.set(event_target_value(&ev))
                                        ></textarea>
                                    </div>
                                    <div class="flex flex-col gap-1">
                                        <button
                                            type="button"
                                            class="order-button-outline compact"
                                            aria-label=move || format!("Move photo {} up", n())
                                            on:click=move |_| shift(key, -1)
                                        >
                                            "↑"
                                        </button>
                                        <button
                                            type="button"
                                            class="order-button-outline compact"
                                            aria-label=move || format!("Move photo {} down", n())
                                            on:click=move |_| shift(key, 1)
                                        >
                                            "↓"
                                        </button>
                                        <button
                                            type="button"
                                            class="order-button-outline compact"
                                            aria-label=move || format!("Remove photo {}", n())
                                            on:click=move |_| remove(key)
                                        >
                                            "remove"
                                        </button>
                                    </div>
                                </li>
                            }
                        }
                    </For>
                </ol>
                <div class="mt-3 flex flex-wrap items-center gap-3">
                    <label class="order-button-outline compact cursor-pointer">
                        "add photos"
                        <input
                            type="file"
                            accept="image/*"
                            multiple
                            class="sr-only"
                            prop:disabled=move || busy.get() || !loaded.get()
                            on:change=add_files
                        />
                    </label>
                    <button
                        type="submit"
                        class="hoksi-button compact"
                        prop:disabled=move || busy.get() || !loaded.get()
                    >
                        "save gallery"
                    </button>
                    <p class="text-sm font-semibold" role="status" aria-live="polite">
                        {move || message.get()}
                    </p>
                </div>
            </form>
        </details>
    }
}

/// A month of orders by needed-by date, with days blocked by hand.
#[component]
fn AdminCalendar(ctx: Ctx) -> impl IntoView {
    let orders = RwSignal::new(Vec::<AdminOrderSummary>::new());
    let blocked = RwSignal::new(Vec::<String>::new());
    let today = RwSignal::new(String::new());
    let month = RwSignal::new(None::<(i32, u32)>);
    let message = RwSignal::new(String::new());
    let busy = RwSignal::new(false);

    #[cfg(feature = "hydrate")]
    Effect::new(move |_| {
        ctx.reload.track();
        today.set(crate::components::calendar::local_today());
        net::load_calendar(ctx, orders, blocked, message);
    });

    let shown = move || month.get().or_else(|| month_of(&today.get()));
    let toggle = move |day: String, block: bool| {
        #[cfg(feature = "hydrate")]
        net::block_day(ctx, day, block, blocked, busy, message);
        #[cfg(not(feature = "hydrate"))]
        let _ = (day, block, busy);
    };

    view! {
        <section class="hoksi-card p-3 md:p-4" aria-labelledby="admin-calendar-heading">
            <div class="flex flex-wrap items-center justify-between gap-2">
                <h2 id="admin-calendar-heading" class="text-lg font-black lowercase">"calendar"</h2>
                <div class="flex items-center gap-2">
                    <button
                        type="button"
                        class="order-button-outline compact"
                        aria-label="Previous month"
                        on:click=move |_| { if let Some(m) = shown() { month.set(Some(shift_month(m, -1))) } }
                    >
                        "‹"
                    </button>
                    <p class="min-w-36 text-center font-bold" aria-live="polite">
                        {move || shown().map(month_title).unwrap_or_default()}
                    </p>
                    <button
                        type="button"
                        class="order-button-outline compact"
                        aria-label="Next month"
                        on:click=move |_| { if let Some(m) = shown() { month.set(Some(shift_month(m, 1))) } }
                    >
                        "›"
                    </button>
                </div>
            </div>
            <p class="mt-1 text-xs">
                "One order per day. Bold orders hold their day (confirmed or later); others are requests. Block a day when Alice is busy."
            </p>
            {move || shown().map(|(y, m)| {
                let t = today.get();
                let all = orders.get();
                let off = blocked.get();
                view! {
                    <div class="mt-3 overflow-x-auto">
                        <table class="admin-calendar">
                            <caption class="sr-only">{format!("Orders in {}", month_title((y, m)))}</caption>
                            <thead>
                                <tr>{WEEKDAYS.iter().map(|d| view! { <th scope="col">{*d}</th> }).collect_view()}</tr>
                            </thead>
                            <tbody>
                                {month_weeks(y, m)
                                    .into_iter()
                                    .map(|week| view! {
                                        <tr>
                                            {week
                                                .into_iter()
                                                .map(|cell| match cell {
                                                    None => view! { <td class="empty"></td> }.into_any(),
                                                    Some(day) => {
                                                        let on_day: Vec<AdminOrderSummary> = all
                                                            .iter()
                                                            .filter(|o| o.needed_by == day && o.status != OrderStatus::Cancelled)
                                                            .cloned()
                                                            .collect();
                                                        let is_blocked = off.contains(&day);
                                                        let past = day.as_str() < t.as_str();
                                                        let held = on_day.iter().any(|o| holds_date(o.status));
                                                        let n = day[8..].trim_start_matches('0').to_string();
                                                        let label = day_label(&day);
                                                        let d2 = day.clone();
                                                        view! {
                                                            <td
                                                                class:past=past
                                                                class:blocked=is_blocked
                                                                class:held=held
                                                                aria-label=label
                                                            >
                                                                <span class="admin-calendar-day">{n}</span>
                                                                {on_day
                                                                    .into_iter()
                                                                    .map(|o| {
                                                                        let number = o.order_number.clone();
                                                                        let strong = holds_date(o.status);
                                                                        view! {
                                                                            <button
                                                                                type="button"
                                                                                class="admin-calendar-order"
                                                                                class:font-black=strong
                                                                                title=format!("{} · {} · {}", o.order_number, o.name, status_name(o.status))
                                                                                on:click=move |_| ctx.selected.set(Some(number.clone()))
                                                                            >
                                                                                {o.name.split_whitespace().next().unwrap_or("").to_string()}
                                                                                <span class="sr-only">{format!(" {} ({})", o.order_number, status_name(o.status))}</span>
                                                                            </button>
                                                                        }
                                                                    })
                                                                    .collect_view()}
                                                                {is_blocked.then(|| view! { <span class="admin-calendar-note">"blocked"</span> })}
                                                                {(!past).then(|| view! {
                                                                    <button
                                                                        type="button"
                                                                        class="admin-calendar-toggle"
                                                                        prop:disabled=move || busy.get()
                                                                        aria-label=format!("{} {}", if is_blocked { "Unblock" } else { "Block" }, day_label(&d2))
                                                                        on:click={
                                                                            let d3 = d2.clone();
                                                                            move |_| toggle(d3.clone(), !is_blocked)
                                                                        }
                                                                    >
                                                                        {if is_blocked { "unblock" } else { "block" }}
                                                                    </button>
                                                                })}
                                                            </td>
                                                        }
                                                        .into_any()
                                                    }
                                                })
                                                .collect_view()}
                                        </tr>
                                    })
                                    .collect_view()}
                            </tbody>
                        </table>
                    </div>
                }
            })}
            <p class="mt-2 text-sm font-semibold" role="status" aria-live="polite">{move || message.get()}</p>
        </section>
    }
}

// ---------- agreement and invoice ----------

/// The signed sales agreement: who signed, when, and how.
#[component]
fn Agreement(d: DetailCtx) -> impl IntoView {
    move || {
        d.detail.get().map(|o| {
            let body = match o.signature.clone() {
                Some(sig) => view! {
                    <p class="mt-1 text-sm">
                        {format!(
                            "Signed by {} on {} ({}), approving {}.",
                            sig.name,
                            fmt_date_time(&sig.signed_at),
                            match sig.mode {
                                orders::api::SignatureMode::Drawn => "drawn",
                                orders::api::SignatureMode::Typed => "typed",
                            },
                            sig.proof_id
                                .map(|id| crate::pages::order_status::proof_name(&o.view.proofs, id))
                                .unwrap_or_else(|| "a proof".into()),
                        )}
                    </p>
                    <div class="signature-box mt-2">
                        <SignatureShown sig=sig />
                    </div>
                }
                .into_any(),
                None => view! {
                    <p class="mt-1 text-sm">
                        "Not signed yet. The customer signs when they approve a proof."
                    </p>
                }
                .into_any(),
            };
            view! {
                <section class="hoksi-card mt-4 p-4 md:p-5">
                    <h3 class="text-lg font-black lowercase">"sales agreement"</h3>
                    {body}
                    <p class="mt-2 text-sm">
                        "The customer may cancel any time before signing, and within 14 days after signing, until the order is delivered."
                    </p>
                </section>
            }
        })
    }
}

/// One editable invoice line: description, quantity, unit price (as typed).
#[derive(Clone, Default)]
struct Line {
    description: RwSignal<String>,
    quantity: RwSignal<String>,
    price: RwSignal<String>,
}

impl Line {
    fn from(item: &InvoiceItem) -> Self {
        Line {
            description: RwSignal::new(item.description.clone()),
            quantity: RwSignal::new(item.quantity.to_string()),
            price: RwSignal::new(
                fmt_euro(item.unit_price_cents)
                    .trim_end_matches(" €")
                    .to_string(),
            ),
        }
    }
    fn blank() -> Self {
        Line {
            description: RwSignal::new(String::new()),
            quantity: RwSignal::new("1".into()),
            price: RwSignal::new(String::new()),
        }
    }
    /// Blank lines are skipped; anything else must parse.
    fn item(&self) -> Result<Option<InvoiceItem>, String> {
        let description = self.description.get_untracked().trim().to_string();
        let price = self.price.get_untracked();
        if description.is_empty() && price.trim().is_empty() {
            return Ok(None);
        }
        let quantity = self
            .quantity
            .get_untracked()
            .trim()
            .parse::<u32>()
            .map_err(|_| format!("Check the quantity of \"{description}\"."))?;
        let unit_price_cents =
            parse_euro(&price).ok_or_else(|| format!("Check the price of \"{description}\"."))?;
        Ok(Some(InvoiceItem {
            description,
            quantity,
            unit_price_cents,
        }))
    }
}

#[component]
fn Invoice(d: DetailCtx) -> impl IntoView {
    let (start, suggested) = d
        .detail
        .with_untracked(|o| {
            o.as_ref()
                .map(|o| (o.invoice_items.clone(), o.suggested_items.clone()))
        })
        .unwrap_or_default();
    // Nothing saved yet: start from the price list (banner size, rush fee) for the admin to check.
    let from_list = start.is_empty() && !suggested.is_empty();
    let lines = RwSignal::new(if !start.is_empty() {
        start.iter().map(Line::from).collect()
    } else if from_list {
        suggested.iter().map(Line::from).collect()
    } else {
        vec![Line::blank()]
    });
    let message = RwSignal::new(String::new());

    // Custom 3D prints: price the print from its print proof (the sliced file's numbers).
    let is_print =
        d.detail.with_untracked(|o| o.as_ref().map(|o| o.view.kind)) == Some(OrderKind::Print3d);
    let tier = d.detail.with_untracked(|o| {
        o.as_ref()
            .and_then(|o| orders::form::PrintTier::from_print_size(&o.print_size))
    });
    // The print proof just uploaded, else the newest one on the order.
    let latest_print = move || {
        d.sliced.get().or_else(|| {
            d.detail.with(|o| {
                o.as_ref()
                    .and_then(|o| o.view.proofs.iter().rev().find_map(|p| p.print))
            })
        })
    };
    let hands_on = RwSignal::new(orders::api::DEFAULT_HANDS_ON_MINUTES.to_string());
    let reorder = RwSignal::new(false);
    let prices: RwSignal<Option<orders::api::PriceList>> = RwSignal::new(None);
    let fill_print = move || {
        let Some(proof) = untrack(latest_print) else {
            message.set("Upload the sliced G-code as a proof first.".into());
            return;
        };
        let Some(list) = prices.get_untracked() else {
            message.set("The price list is still loading. Try again in a moment.".into());
            return;
        };
        let Some(minutes) = hands_on
            .get_untracked()
            .trim()
            .parse::<u32>()
            .ok()
            .filter(|m| *m <= orders::api::MAX_HANDS_ON_MINUTES)
        else {
            message.set(format!(
                "Hands-on minutes: use a whole number up to {}.",
                orders::api::MAX_HANDS_ON_MINUTES
            ));
            return;
        };
        let quote = list.print_quote(
            tier,
            proof.grams(),
            u64::from(proof.seconds),
            minutes,
            reorder.get_untracked(),
        );
        lines.update(|v| {
            v.retain(|l| {
                let text = l.description.get_untracked();
                let blank = text.trim().is_empty() && l.price.get_untracked().trim().is_empty();
                !blank && !text.starts_with("3D print") && !text.starts_with("Design fee")
            });
            let mut filled: Vec<Line> = quote.iter().map(Line::from).collect();
            filled.append(v);
            *v = filled;
        });
        let mut msg = "Filled in from the sliced file, not saved yet. Check the lines and save prices: the customer sees them with the print proof and can approve it once they're saved.".to_string();
        if let Some(t) = tier
            && u64::from(proof.seconds) > u64::from(t.max_hours()) * 3600
        {
            msg.push_str(&format!(
                " The print takes longer than the {} h limit for a {} piece.",
                t.max_hours(),
                t.size_word()
            ));
        }
        message.set(msg);
    };
    #[cfg(feature = "hydrate")]
    if is_print {
        net::load_prices(d.page, move |p| prices.set(Some(p.clone())), message);
        // A print proof was just uploaded: price it as soon as the list is here.
        Effect::new(move |_| {
            if d.sliced.get().is_some() && prices.with(Option::is_some) {
                untrack(fill_print);
            }
        });
    }

    let collect = move || -> Result<Vec<InvoiceItem>, String> {
        let mut items = Vec::new();
        for l in lines.get_untracked() {
            if let Some(i) = l.item()? {
                items.push(i);
            }
        }
        let problems = orders::api::validate_invoice_items(&items);
        if !problems.is_empty() {
            return Err(problems.join(" "));
        }
        Ok(items)
    };
    let total = move || {
        let cents: i64 = lines
            .get()
            .iter()
            .filter_map(|l| {
                let q = l.quantity.get().trim().parse::<i64>().ok()?;
                Some(q * parse_euro(&l.price.get())?)
            })
            .sum();
        fmt_euro(cents)
    };
    let save = move |ev: leptos::ev::SubmitEvent| {
        ev.prevent_default();
        match collect() {
            Err(e) => message.set(e),
            Ok(items) => {
                #[cfg(feature = "hydrate")]
                net::save_prices(d, items, message);
                #[cfg(not(feature = "hydrate"))]
                let _ = items;
            }
        }
    };
    let send = move |_| {
        #[cfg(feature = "hydrate")]
        if confirm("Email the invoice PDF to the customer now?") {
            net::send_invoice(d, message);
        }
    };

    view! {
        <form class="hoksi-card mt-4 p-4 md:p-5" on:submit=save>
            <h3 class="text-lg font-black lowercase">"invoice"</h3>
            <p class="mt-1 text-xs">
                "Prices go on the invoice PDF (invoice number = order number). It's emailed to the customer automatically once they approve a proof and prices are saved. Prices like 35 or 12,50."
            </p>
            {from_list.then(|| view! {
                <p class="mt-1 text-xs font-bold">
                    "Filled in from the price list, not saved yet. Add any details or delivery, then save prices."
                </p>
            })}
            {is_print.then(|| view! {
                <div class="mt-3 rounded-xl border-2 border-[#3c1f08]/25 p-3">
                    <h4 class="font-black lowercase">"price from the sliced file"</h4>
                    <p class="mt-1 text-xs">
                        {move || match latest_print() {
                            Some(p) => format!("Print proof: {}.", p.summary()),
                            None => "Upload PrusaSlicer's .gcode or .bgcode as a proof above to price the print.".to_string(),
                        }}
                    </p>
                    <div class="mt-2 flex flex-wrap items-end gap-3">
                        <div>
                            <label for="hands-on" class="block text-sm font-bold">"Hands-on minutes"</label>
                            <input
                                id="hands-on"
                                type="text"
                                inputmode="numeric"
                                class="order-input mt-1 w-24"
                                prop:value=move || hands_on.get()
                                on:input=move |ev| hands_on.set(event_target_value(&ev))
                            />
                        </div>
                        <label class="flex items-center gap-2 text-sm font-bold">
                            <input
                                type="checkbox"
                                prop:checked=move || reorder.get()
                                on:change=move |ev| reorder.set(event_target_checked(&ev))
                            />
                            "Reorder (no design fee)"
                        </label>
                        <button
                            type="button"
                            class="order-button-outline compact"
                            prop:disabled=move || latest_print().is_none()
                            on:click=move |_| fill_print()
                        >
                            "fill in the price"
                        </button>
                    </div>
                </div>
            })}
            <table class="admin-invoice mt-3 w-full text-sm">
                <thead>
                    <tr>
                        <th scope="col">"Item"</th>
                        <th scope="col" class="w-16">"Qty"</th>
                        <th scope="col" class="w-28">"Unit price €"</th>
                        <th scope="col" class="w-10"><span class="sr-only">"Remove"</span></th>
                    </tr>
                </thead>
                <tbody>
                    {move || lines
                        .get()
                        .into_iter()
                        .enumerate()
                        .map(|(i, l)| view! {
                            <tr>
                                <td>
                                    <input
                                        type="text"
                                        class="order-input"
                                        aria-label=format!("Item {}", i + 1)
                                        maxlength=orders::api::MAX_INVOICE_DESCRIPTION_CHARS.to_string()
                                        prop:value=move || l.description.get()
                                        on:input=move |ev| l.description.set(event_target_value(&ev))
                                    />
                                </td>
                                <td>
                                    <input
                                        type="text"
                                        inputmode="numeric"
                                        class="order-input"
                                        aria-label=format!("Quantity, item {}", i + 1)
                                        prop:value=move || l.quantity.get()
                                        on:input=move |ev| l.quantity.set(event_target_value(&ev))
                                    />
                                </td>
                                <td>
                                    <input
                                        type="text"
                                        inputmode="decimal"
                                        class="order-input"
                                        aria-label=format!("Unit price, item {}", i + 1)
                                        prop:value=move || l.price.get()
                                        on:input=move |ev| l.price.set(event_target_value(&ev))
                                    />
                                </td>
                                <td>
                                    <button
                                        type="button"
                                        class="order-button-outline compact"
                                        aria-label=format!("Remove item {}", i + 1)
                                        on:click=move |_| lines.update(|v| { v.remove(i); })
                                    >
                                        "×"
                                    </button>
                                </td>
                            </tr>
                        })
                        .collect_view()}
                </tbody>
            </table>
            <div class="mt-2 flex flex-wrap items-center justify-between gap-3">
                <button
                    type="button"
                    class="order-button-outline compact"
                    prop:disabled=move || lines.with(|v| v.len() >= orders::api::MAX_INVOICE_ITEMS)
                    on:click=move |_| lines.update(|v| v.push(Line::blank()))
                >
                    "+ add line"
                </button>
                <p class="font-bold">"Total " {total}</p>
            </div>
            <div class="mt-3 flex flex-wrap gap-3">
                <button type="submit" class="hoksi-button compact" prop:disabled=move || d.busy.get()>
                    "save prices"
                </button>
                <button
                    type="button"
                    class="order-button-outline"
                    prop:disabled=move || d.busy.get()
                    on:click=send
                >
                    "send invoice now"
                </button>
            </div>
            <p class="mt-2 text-sm">
                {move || d.detail.with(|o| match o.as_ref().and_then(|o| o.invoice_sent_at.clone()) {
                    Some(at) => format!("Last emailed {}.", fmt_date_time(&at)),
                    None => "Not emailed yet.".to_string(),
                })}
            </p>
            <p class="mt-1 text-sm font-semibold" role="status" aria-live="polite">{move || message.get()}</p>
        </form>
    }
}

// ---------- browser only ----------

/// Shrinks a photo in the browser: longest side ≤ [`orders::PROOF_MAX_DIMENSION`], WebP where
/// the browser can encode it (JPEG otherwise), quality stepped down from 0.85 until it fits
/// [`orders::MAX_PROOF_BYTES`].
#[cfg(feature = "hydrate")]
mod shrink {
    use leptos::prelude::*;
    use wasm_bindgen::{JsCast, JsValue, closure::Closure};
    use wasm_bindgen_futures::JsFuture;
    use web_sys::{Blob, CanvasRenderingContext2d, File, HtmlCanvasElement, ImageBitmap};

    pub struct Shrunk {
        pub bytes: Vec<u8>,
        pub width: u32,
        pub height: u32,
        pub quality: f64,
        /// `image/webp`, or `image/jpeg` when the browser can't encode WebP.
        pub content_type: &'static str,
    }

    impl Shrunk {
        /// The format's short name, for messages.
        pub fn format(&self) -> &'static str {
            if self.content_type == WEBP {
                "WebP"
            } else {
                "JPEG"
            }
        }
    }

    const WEBP: &str = "image/webp";
    const JPEG: &str = "image/jpeg";
    const QUALITIES: [f64; 7] = [0.85, 0.78, 0.7, 0.62, 0.55, 0.47, 0.4];

    pub async fn shrink(file: File) -> Result<Shrunk, String> {
        const UNREADABLE: &str = "This browser couldn't read that image. Try a JPEG or PNG.";
        let promise = window()
            .create_image_bitmap_with_blob(&file)
            .map_err(|_| UNREADABLE.to_string())?;
        let bitmap: ImageBitmap = JsFuture::from(promise)
            .await
            .ok()
            .and_then(|b| b.dyn_into().ok())
            .ok_or_else(|| UNREADABLE.to_string())?;
        let (w, h) = (bitmap.width().max(1), bitmap.height().max(1));
        let scale = (orders::PROOF_MAX_DIMENSION as f64 / w.max(h) as f64).min(1.0);
        let width = ((w as f64 * scale).round() as u32).max(1);
        let height = ((h as f64 * scale).round() as u32).max(1);

        const FAILED: &str = "Couldn't shrink the image in this browser.";
        let canvas: HtmlCanvasElement = document()
            .create_element("canvas")
            .ok()
            .and_then(|c| c.dyn_into().ok())
            .ok_or_else(|| FAILED.to_string())?;
        canvas.set_width(width);
        canvas.set_height(height);
        let ctx: CanvasRenderingContext2d = canvas
            .get_context("2d")
            .ok()
            .flatten()
            .and_then(|c| c.dyn_into().ok())
            .ok_or_else(|| FAILED.to_string())?;
        ctx.draw_image_with_image_bitmap_and_dw_and_dh(
            &bitmap,
            0.0,
            0.0,
            width as f64,
            height as f64,
        )
        .map_err(|_| FAILED.to_string())?;
        bitmap.close();

        // A browser that can't encode WebP hands back a PNG instead, so check what came out.
        let first = to_blob(&canvas, WEBP, QUALITIES[0])
            .await
            .ok_or_else(|| FAILED.to_string())?;
        let content_type = if first.type_() == WEBP {
            WEBP
        } else {
            // JPEG has no transparency: put PNG cut-outs on white, not black.
            ctx.set_global_composite_operation("destination-over")
                .map_err(|_| FAILED.to_string())?;
            ctx.set_fill_style_str("#ffffff");
            ctx.fill_rect(0.0, 0.0, width as f64, height as f64);
            JPEG
        };

        let mut last = None;
        for (i, quality) in QUALITIES.into_iter().enumerate() {
            let blob = if i == 0 && content_type == WEBP {
                first.clone()
            } else {
                to_blob(&canvas, content_type, quality)
                    .await
                    .ok_or_else(|| FAILED.to_string())?
            };
            let bytes = blob_bytes(&blob).await.ok_or_else(|| FAILED.to_string())?;
            let fits = bytes.len() <= orders::MAX_PROOF_BYTES;
            last = Some(Shrunk {
                bytes,
                width,
                height,
                quality,
                content_type,
            });
            if fits {
                break;
            }
        }
        // free the canvas memory now rather than at GC
        canvas.set_width(0);
        canvas.set_height(0);
        last.ok_or_else(|| FAILED.to_string())
    }

    async fn to_blob(canvas: &HtmlCanvasElement, content_type: &str, quality: f64) -> Option<Blob> {
        let canvas = canvas.clone();
        let promise = js_sys::Promise::new(&mut |resolve, reject| {
            let done = Closure::once_into_js(move |blob: JsValue| {
                let _ = resolve.call1(&JsValue::NULL, &blob);
            });
            if canvas
                .to_blob_with_type_and_encoder_options(
                    done.unchecked_ref(),
                    content_type,
                    &JsValue::from_f64(quality),
                )
                .is_err()
            {
                let _ = reject.call0(&JsValue::NULL);
            }
        });
        JsFuture::from(promise).await.ok()?.dyn_into::<Blob>().ok()
    }

    async fn blob_bytes(blob: &Blob) -> Option<Vec<u8>> {
        let buffer = JsFuture::from(blob.array_buffer()).await.ok()?;
        Some(js_sys::Uint8Array::new(&buffer).to_vec())
    }
}

#[cfg(feature = "hydrate")]
pub(crate) mod net {
    use super::Ctx;
    use super::{DENIED, DetailCtx, DetailState, ListState};
    use gloo_net::http::{Request, Response};
    use leptos::prelude::*;
    use leptos::task::spawn_local;
    use orders::api::{
        AdminMessage, AdminOrderDetail, AdminOrderSummary, AdminUpdate, ApiError, InvoiceItem,
    };

    const GENERIC: &str = "Something went wrong. Please try again.";
    const NETWORK: &str = "Couldn't reach the server. Check the connection and try again.";

    pub(crate) enum Fail {
        Denied,
        Message(String),
        /// 409: the Worker's message (e.g. the day is taken: confirm anyway?).
        Conflict(String),
    }

    pub(crate) fn encode(s: &str) -> String {
        js_sys::encode_uri_component(s)
            .as_string()
            .unwrap_or_default()
    }

    async fn error_text(r: &Response) -> String {
        match r.json::<ApiError>().await {
            Ok(e) if !e.error.is_empty() => e.error,
            _ => format!("{GENERIC} (error {})", r.status()),
        }
    }

    pub(crate) async fn run<T: serde::de::DeserializeOwned>(
        request: Result<Request, gloo_net::Error>,
    ) -> Result<T, Fail> {
        let request = request.map_err(|_| Fail::Message(GENERIC.into()))?;
        let r = request
            .send()
            .await
            .map_err(|_| Fail::Message(NETWORK.into()))?;
        match r.status() {
            401 | 403 => Err(Fail::Denied),
            409 => Err(Fail::Conflict(error_text(&r).await)),
            413 => Err(Fail::Message(format!(
                "That image is still too big (the limit is {}). Try a smaller or cropped photo.",
                super::fmt_bytes(orders::MAX_PROOF_BYTES)
            ))),
            _ if r.ok() => r
                .json::<T>()
                .await
                .map_err(|_| Fail::Message(GENERIC.into())),
            _ => Err(Fail::Message(error_text(&r).await)),
        }
    }

    pub(crate) fn get(url: &str) -> Result<Request, gloo_net::Error> {
        Request::get(url).build()
    }

    /// Shows the sign-in note for 401/403; returns other messages.
    pub(crate) fn handle(ctx: Ctx, fail: Fail) -> Option<String> {
        match fail {
            Fail::Denied => {
                ctx.denied.set(true);
                ctx.notice.set(DENIED.into());
                None
            }
            Fail::Message(m) | Fail::Conflict(m) => Some(m),
        }
    }

    pub(super) fn load_list(ctx: Ctx, filter: String) {
        ctx.list.set(ListState::Loading);
        spawn_local(async move {
            let url = if filter.is_empty() {
                "/api/admin/orders".to_string()
            } else {
                format!("/api/admin/orders?status={}", encode(&filter))
            };
            match run::<Vec<AdminOrderSummary>>(get(&url)).await {
                Ok(mut orders) => {
                    orders.sort_by(|a, b| b.created_at.cmp(&a.created_at));
                    ctx.notice.set(format!("{} orders loaded.", orders.len()));
                    ctx.list.set(ListState::Loaded(orders));
                }
                Err(f) => {
                    if let Some(m) = handle(ctx, f) {
                        ctx.list.set(ListState::Failed(m));
                    }
                }
            }
        });
    }

    fn order_url(d: DetailCtx, rest: &str) -> String {
        format!("/api/admin/orders/{}{rest}", encode(&d.number.get_value()))
    }

    fn set_form(detail: &AdminOrderDetail, status_sel: RwSignal<String>, notes: RwSignal<String>) {
        status_sel.try_set(detail.view.status.as_str().to_string());
        notes.try_set(detail.admin_notes.clone());
    }

    pub(super) fn load_detail(d: DetailCtx, status_sel: RwSignal<String>, notes: RwSignal<String>) {
        spawn_local(async move {
            match run::<AdminOrderDetail>(get(&order_url(d, ""))).await {
                Ok(detail) => {
                    set_form(&detail, status_sel, notes);
                    d.detail.try_set(Some(detail));
                    d.state.try_set(DetailState::Loaded);
                    d.page
                        .notice
                        .set(format!("Order {} loaded.", d.number.get_value()));
                }
                Err(f) => {
                    if let Some(m) = handle(d.page, f) {
                        d.state.try_set(DetailState::Failed(m));
                    }
                }
            }
        });
    }

    /// Runs a call that returns the updated order, keeping `busy` and messages up to date.
    fn update(
        d: DetailCtx,
        request: Result<Request, gloo_net::Error>,
        message: RwSignal<String>,
        working: &'static str,
        done: String,
        on_success: impl FnOnce(&AdminOrderDetail) + 'static,
    ) {
        if d.busy.get_untracked() {
            return;
        }
        d.busy.set(true);
        message.set(working.into());
        spawn_local(async move {
            let result = run::<AdminOrderDetail>(request).await;
            d.busy.try_set(false);
            match result {
                Ok(detail) => {
                    on_success(&detail);
                    d.detail.try_set(Some(detail));
                    message.try_set(done);
                }
                Err(f) => {
                    let m = handle(d.page, f);
                    message.try_set(m.unwrap_or_default());
                }
            }
        });
    }

    /// Saves the status and notes. When the day is taken or blocked, asks whether to confirm
    /// anyway and, on yes, saves again with `allow_double_booking`.
    pub(super) fn patch(
        d: DetailCtx,
        body: AdminUpdate,
        status_sel: RwSignal<String>,
        notes: RwSignal<String>,
        message: RwSignal<String>,
    ) {
        if d.busy.get_untracked() {
            return;
        }
        d.busy.set(true);
        message.set("Saving…".into());
        spawn_local(async move {
            let mut body = body;
            loop {
                let result =
                    run::<AdminOrderDetail>(Request::patch(&order_url(d, "")).json(&body)).await;
                match result {
                    Ok(detail) => {
                        set_form(&detail, status_sel, notes);
                        d.detail.try_set(Some(detail));
                        message.try_set("Saved.".into());
                    }
                    Err(Fail::Conflict(m)) if !body.allow_double_booking && super::confirm(&m) => {
                        body.allow_double_booking = true;
                        continue;
                    }
                    Err(Fail::Conflict(_)) => {
                        message.try_set("Not saved.".into());
                    }
                    Err(f) => {
                        let m = handle(d.page, f);
                        message.try_set(m.unwrap_or_default());
                    }
                }
                break;
            }
            d.busy.try_set(false);
        });
    }

    pub(super) fn save_prices(d: DetailCtx, items: Vec<InvoiceItem>, message: RwSignal<String>) {
        let request = Request::patch(&order_url(d, "")).json(&AdminUpdate {
            invoice_items: Some(items),
            ..Default::default()
        });
        update(
            d,
            request,
            message,
            "Saving…",
            "Prices saved.".into(),
            |_| {},
        );
    }

    pub(super) fn send_invoice(d: DetailCtx, message: RwSignal<String>) {
        let request = Request::post(&order_url(d, "/invoice")).build();
        update(
            d,
            request,
            message,
            "Sending…",
            "Invoice emailed.".into(),
            |_| {},
        );
    }

    pub(super) fn load_calendar(
        ctx: Ctx,
        orders: RwSignal<Vec<AdminOrderSummary>>,
        blocked: RwSignal<Vec<String>>,
        message: RwSignal<String>,
    ) {
        spawn_local(async move {
            match run::<Vec<AdminOrderSummary>>(get("/api/admin/orders")).await {
                Ok(list) => {
                    orders.try_set(list);
                }
                Err(f) => {
                    message.try_set(handle(ctx, f).unwrap_or_default());
                    return;
                }
            }
            match run::<Vec<String>>(get("/api/admin/blocked-days")).await {
                Ok(days) => {
                    blocked.try_set(days);
                }
                Err(f) => {
                    message.try_set(handle(ctx, f).unwrap_or_default());
                }
            }
        });
    }

    pub(super) fn load_prices(
        ctx: Ctx,
        fill: impl Fn(&orders::api::PriceList) + 'static,
        message: RwSignal<String>,
    ) {
        message.set("Loading…".into());
        spawn_local(async move {
            match run::<orders::api::PriceList>(Request::get("/api/admin/prices").build()).await {
                Ok(p) => {
                    fill(&p);
                    message.try_set(String::new());
                }
                Err(f) => {
                    message.try_set(handle(ctx, f).unwrap_or_default());
                }
            }
        });
    }

    /// The saved gallery, or the built-in photos if none has been saved.
    pub(super) fn load_gallery(
        ctx: Ctx,
        fill: impl Fn(Vec<orders::api::GalleryPhoto>) + 'static,
        message: RwSignal<String>,
    ) {
        message.set("Loading…".into());
        spawn_local(async move {
            match run::<Option<Vec<orders::api::GalleryPhoto>>>(get("/api/gallery")).await {
                Ok(list) => {
                    fill(list.unwrap_or_else(crate::hoksi::default_gallery));
                    message.try_set(String::new());
                }
                Err(f) => {
                    message.try_set(handle(ctx, f).unwrap_or_default());
                }
            }
        });
    }

    /// Shrinks and uploads each photo in turn; each is added to the form (unsaved) once stored.
    pub(super) fn upload_gallery_photos(
        ctx: Ctx,
        files: Vec<web_sys::File>,
        add: impl Fn(orders::api::GalleryPhoto) + 'static,
        busy: RwSignal<bool>,
        message: RwSignal<String>,
    ) {
        use base64::Engine as _;
        busy.set(true);
        spawn_local(async move {
            let total = files.len();
            let mut added = 0;
            for (i, file) in files.into_iter().enumerate() {
                message.try_set(format!("Uploading photo {} of {total}…", i + 1));
                let name = file.name();
                let shrunk = match super::shrink::shrink(file).await {
                    Ok(s) => s,
                    Err(e) => {
                        message.try_set(format!("{name}: {e}"));
                        break;
                    }
                };
                let request =
                    Request::post("/api/admin/gallery/images").json(&orders::api::GalleryUpload {
                        content_type: shrunk.content_type.into(),
                        data: base64::engine::general_purpose::STANDARD.encode(&shrunk.bytes),
                    });
                match run::<orders::api::GalleryImageCreated>(request).await {
                    Ok(created) => {
                        added += 1;
                        add(orders::api::GalleryPhoto {
                            src: created.src,
                            title: String::new(),
                            alt: String::new(),
                            width: shrunk.width,
                            height: shrunk.height,
                        });
                    }
                    Err(f) => {
                        message.try_set(format!("{name}: {}", handle(ctx, f).unwrap_or_default()));
                        break;
                    }
                }
            }
            if added == total {
                message.try_set(format!(
                    "Added {added}. Give each a title and description, then save the gallery."
                ));
            }
            busy.try_set(false);
        });
    }

    pub(super) fn save_gallery(
        ctx: Ctx,
        list: Vec<orders::api::GalleryPhoto>,
        fill: impl Fn(Vec<orders::api::GalleryPhoto>) + 'static,
        busy: RwSignal<bool>,
        message: RwSignal<String>,
    ) {
        if busy.get_untracked() {
            return;
        }
        busy.set(true);
        message.set("Saving…".into());
        spawn_local(async move {
            match run::<Vec<orders::api::GalleryPhoto>>(
                Request::put("/api/admin/gallery").json(&list),
            )
            .await
            {
                Ok(saved) => {
                    fill(saved);
                    message.try_set("Gallery saved. The site shows it now.".into());
                    ctx.notice.set("Gallery saved.".into());
                }
                Err(f) => {
                    message.try_set(handle(ctx, f).unwrap_or_default());
                }
            }
            busy.try_set(false);
        });
    }

    pub(super) fn save_price_list(
        ctx: Ctx,
        list: orders::api::PriceList,
        fill: impl Fn(&orders::api::PriceList) + 'static,
        busy: RwSignal<bool>,
        message: RwSignal<String>,
    ) {
        if busy.get_untracked() {
            return;
        }
        busy.set(true);
        message.set("Saving…".into());
        spawn_local(async move {
            match run::<orders::api::PriceList>(Request::put("/api/admin/prices").json(&list)).await
            {
                Ok(p) => {
                    fill(&p);
                    message.try_set("Prices saved. The site shows them now.".into());
                    ctx.notice.set("Prices saved.".into());
                }
                Err(f) => {
                    message.try_set(handle(ctx, f).unwrap_or_default());
                }
            }
            busy.try_set(false);
        });
    }

    pub(super) fn block_day(
        ctx: Ctx,
        day: String,
        block: bool,
        blocked: RwSignal<Vec<String>>,
        busy: RwSignal<bool>,
        message: RwSignal<String>,
    ) {
        if busy.get_untracked() {
            return;
        }
        busy.set(true);
        spawn_local(async move {
            let url = format!("/api/admin/blocked-days/{}", encode(&day));
            let request = if block {
                Request::put(&url).build()
            } else {
                Request::delete(&url).build()
            };
            match run::<Vec<String>>(request).await {
                Ok(days) => {
                    blocked.try_set(days);
                    let msg = format!(
                        "{} {}.",
                        crate::components::calendar::day_label(&day),
                        if block { "blocked" } else { "unblocked" }
                    );
                    ctx.notice.set(msg.clone());
                    message.try_set(msg);
                }
                Err(f) => {
                    message.try_set(handle(ctx, f).unwrap_or_default());
                }
            }
            busy.try_set(false);
        });
    }

    pub(super) fn reply(
        d: DetailCtx,
        body: String,
        message: RwSignal<String>,
        on_success: impl FnOnce() + 'static,
    ) {
        let request = Request::post(&order_url(d, "/messages")).json(&AdminMessage { body });
        update(
            d,
            request,
            message,
            "Sending…",
            "Reply sent.".into(),
            move |_| on_success(),
        );
    }

    pub(super) fn revoke(d: DetailCtx, message: RwSignal<String>) {
        let request = Request::post(&order_url(d, "/revoke-links")).build();
        update(
            d,
            request,
            message,
            "Revoking…",
            "Done. Every link the customer had stopped working.".into(),
            |_| {},
        );
    }

    pub(super) fn remove_proof(d: DetailCtx, proof_id: i64, message: RwSignal<String>) {
        let request = Request::delete(&order_url(d, &format!("/proofs/{proof_id}"))).build();
        update(
            d,
            request,
            message,
            "Removing…",
            "Proof removed.".into(),
            |_| {},
        );
    }

    /// Sends a DELETE and expects 204.
    pub(crate) async fn delete_request(url: &str) -> Result<(), Fail> {
        let r = Request::delete(url)
            .send()
            .await
            .map_err(|_| Fail::Message(NETWORK.into()))?;
        match r.status() {
            204 => Ok(()),
            401 | 403 => Err(Fail::Denied),
            _ => Err(Fail::Message(error_text(&r).await)),
        }
    }

    pub(super) fn delete(d: DetailCtx, message: RwSignal<String>) {
        if d.busy.get_untracked() {
            return;
        }
        d.busy.set(true);
        message.set("Deleting…".into());
        spawn_local(async move {
            let result = delete_request(&order_url(d, "")).await;
            d.busy.try_set(false);
            match result {
                Ok(()) => {
                    d.page
                        .notice
                        .set(format!("Order {} deleted.", d.number.get_value()));
                    d.page.selected.set(None);
                    d.page.reload.update(|n| *n += 1);
                }
                Err(f) => {
                    message.try_set(handle(d.page, f).unwrap_or_default());
                }
            }
        });
    }

    pub(super) fn upload(
        d: DetailCtx,
        bytes: Vec<u8>,
        content_type: &str,
        note: String,
        message: RwSignal<String>,
        on_success: impl FnOnce() + 'static,
    ) {
        use base64::Engine as _;
        let size = super::fmt_bytes(bytes.len());
        let request =
            Request::post(&order_url(d, "/proofs")).json(&orders::api::AdminProofUpload {
                note: note.trim().to_string(),
                content_type: content_type.into(),
                data: base64::engine::general_purpose::STANDARD.encode(&bytes),
            });
        update(
            d,
            request,
            message,
            "Uploading…",
            format!("Proof uploaded ({size})."),
            move |_| on_success(),
        );
    }
}
