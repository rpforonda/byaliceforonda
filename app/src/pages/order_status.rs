//! `/hoksi-haus/order-status`: a guest's order, its proofs and the message thread.
//!
//! The status token comes from the URL fragment (`#t=...`), so it never reaches a server log.
//! It is kept only in memory (a signal) and sent in request bodies or the `x-order-token`
//! header; it is never shown, put in an image URL or saved to storage.
//! The prerendered page (and the first hydrate render) shows a neutral "Loading your order…"
//! state; the page switches state only after hydration.

use crate::components::confirm_popover::ConfirmPopover;
use crate::components::model_viewer::ModelViewer;
use crate::components::proof_image::ProofImage;
use crate::components::signature::{AgreementText, SignatureInputBox, Strokes};
use crate::components::turnstile::{Turnstile, TurnstileControl};
use crate::requests::PageRequests;
use crate::rules::{self, CancelHint};
use crate::seo::{PageMeta, use_title};
use leptos::prelude::*;
use orders::api::{
    MessageView, OrderStatus, OrderStatusView, ProofState, ProofView, SignatureInput, SignatureMode,
};
use orders::form::BallType;

pub fn meta() -> PageMeta {
    PageMeta::new(
        "/hoksi-haus/order-status",
        "Order status | Hoksi Haus",
        "Check your Hoksi Haus order, see proofs and send feedback.",
    )
    .noindex()
}

// ---------- helpers shared with the admin page ----------

const MONTHS: [&str; 12] = [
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

/// "2026-12-02" or "2026-12-02T10:15:00Z" → "2 December 2026". Anything else is shown as is.
pub(crate) fn fmt_date(s: &str) -> String {
    match s.get(..10).and_then(orders::form::parse_date) {
        Some((y, m, d)) => format!("{d} {} {y}", MONTHS[(m - 1) as usize]),
        None => s.to_string(),
    }
}

/// "2026-12-02T10:15:00Z" → "2 December 2026, 10:15" (the time as the server wrote it, UTC).
pub(crate) fn fmt_date_time(s: &str) -> String {
    let date = fmt_date(s);
    match s.get(11..16) {
        Some(t) if t.as_bytes().get(2) == Some(&b':') => format!("{date}, {t} UTC"),
        _ => date,
    }
}

pub(crate) fn proof_state_label(state: ProofState) -> &'static str {
    match state {
        ProofState::Pending => "Waiting for feedback",
        ProofState::Approved => "Approved",
        ProofState::ChangesRequested => "Changes requested",
    }
}

pub(crate) fn proof_state_class(state: ProofState) -> &'static str {
    match state {
        ProofState::Pending => "pending",
        ProofState::Approved => "approved",
        ProofState::ChangesRequested => "changes",
    }
}

pub(crate) fn ball_label(ball: BallType) -> &'static str {
    match ball {
        BallType::Other => "Other",
        b => b.label(),
    }
}

/// What was ordered, as label/value rows.
pub(crate) fn order_rows(o: &OrderStatusView) -> Vec<(&'static str, String)> {
    let mut rows = vec![("Order", o.kind.label().to_string())];
    if let Some(size) = o.banner_size {
        rows.push((
            "Banner size",
            format!("{} ({})", size.code(), size.dimensions()),
        ));
    }
    if let Some(ball) = o.ball_type {
        rows.push(("Ball", ball_label(ball).to_string()));
    }
    if !o.print_material.is_empty() {
        rows.push(("Filament", o.print_material.clone()));
    }
    if !o.print_colors.is_empty() {
        rows.push(("Print colors", o.print_colors.join(", ")));
    }
    rows.push(("Needed by", fmt_date(&o.needed_by)));
    rows.push(("Rush order", if o.rush { "Yes" } else { "No" }.to_string()));
    rows.push(("Requested on", fmt_date(&o.created_at)));
    if let Some(at) = &o.signed_at {
        rows.push(("Sales agreement signed", fmt_date(at)));
    }
    rows
}

/// "Proof 2" for a proof id, numbered in the order the proofs are listed.
pub(crate) fn proof_name(proofs: &[ProofView], id: i64) -> String {
    match proofs.iter().position(|p| p.id == id) {
        Some(i) => format!("Proof {}", i + 1),
        None => "a proof".to_string(),
    }
}

/// The message thread, oldest first.
#[component]
pub(crate) fn MessageList(
    messages: Vec<MessageView>,
    proofs: Vec<ProofView>,
    /// What to call the customer: "You" on the status page, their name on the admin page.
    #[prop(into)]
    customer_name: String,
) -> impl IntoView {
    view! {
        <ol class="mt-4 space-y-3" aria-label="Message thread">
            {messages
                .into_iter()
                .map(|m| {
                    let customer = m.author == orders::api::Author::Customer;
                    let who = if customer { customer_name.clone() } else { "Hoksi Haus".to_string() };
                    let about = m.proof_id.map(|id| format!(" · about {}", proof_name(&proofs, id)));
                    view! {
                        <li class=if customer { "order-message customer" } else { "order-message studio" }>
                            <p class="text-sm font-bold">
                                {who}
                                <span class="font-normal">
                                    " · "
                                    <time datetime=m.created_at.clone()>{fmt_date_time(&m.created_at)}</time>
                                    {about}
                                </span>
                            </p>
                            <p class="mt-1 whitespace-pre-line break-words">{m.body}</p>
                        </li>
                    }
                })
                .collect_view()}
        </ol>
    }
}

const STEPS: [&str; 5] = ["Received", "Confirmed", "In progress", "Ready", "Completed"];

fn step_index(status: OrderStatus) -> Option<usize> {
    match status {
        OrderStatus::Received => Some(0),
        OrderStatus::Confirmed => Some(1),
        OrderStatus::InProgress | OrderStatus::AwaitingFeedback => Some(2),
        OrderStatus::Ready => Some(3),
        OrderStatus::Completed => Some(4),
        OrderStatus::Cancelled => None,
    }
}

const CHECK_PENDING: &str = "Please wait for the spam check to finish, then try again.";

/// An always-present alert region; the styled message appears inside it when there is one.
#[component]
fn ErrorText(error: RwSignal<String>) -> impl IntoView {
    view! {
        <div role="alert">
            {move || {
                let e = error.get();
                (!e.is_empty()).then(|| view! { <p class="order-error">{e}</p> })
            }}
        </div>
    }
}

// ---------- page state ----------

#[derive(Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(feature = "hydrate"), allow(dead_code))]
enum Mode {
    Loading,
    Lookup,
    Loaded,
    Failed,
}

/// Everything the page's parts share. All signals, so it is `Copy`.
#[derive(Clone, Copy)]
struct Ctx {
    mode: RwSignal<Mode>,
    order: RwSignal<Option<OrderStatusView>>,
    /// The status token, in memory only.
    token: RwSignal<Option<String>>,
    /// A note shown above the lookup form (e.g. the link didn't work).
    lookup_note: RwSignal<String>,
    /// Polite announcements for screen readers.
    notice: RwSignal<String>,
    /// The current Turnstile response token, once the check has passed.
    turnstile: RwSignal<Option<String>>,
    /// The widget on screen, to reset it after each use (tokens are single-use).
    /// (widget number, control): cleared when that widget goes, so a reset never reaches a
    /// removed widget.
    turnstile_ctl: RwSignal<Option<(u32, TurnstileControl)>>,
    requests: RwSignal<PageRequests>,
}

impl Ctx {
    /// Whether something was sent and its answer isn't here yet.
    fn busy(self) -> bool {
        self.requests.with(|r| r.is_acting())
    }
}

#[component]
pub fn Page() -> impl IntoView {
    use_title(&meta());
    let ctx = Ctx {
        mode: RwSignal::new(Mode::Loading),
        order: RwSignal::new(None),
        token: RwSignal::new(None),
        lookup_note: RwSignal::new(String::new()),
        notice: RwSignal::new(String::new()),
        turnstile: RwSignal::new(None),
        turnstile_ctl: RwSignal::new(None),
        requests: RwSignal::new(PageRequests::default()),
    };

    #[cfg(feature = "hydrate")]
    {
        // Follows the router's copy of the hash, not only window.location: after a client-side
        // link click (the link on the order form's thank-you screen) this Effect can first run
        // before the address bar holds the new hash, so it reruns once the router has it.
        let hash = leptos_router::hooks::use_location().hash;
        Effect::new(move |_| {
            let from_router = net::token_in(&hash.get());
            match from_router.or_else(net::token_from_hash) {
                Some(t) => {
                    if ctx.token.get_untracked().as_deref() != Some(t.as_str()) {
                        net::load(ctx, t);
                    }
                }
                None => {
                    if ctx.token.get_untracked().is_none() {
                        ctx.mode.set(Mode::Lookup);
                    }
                }
            }
        });
        let handle = window_event_listener(leptos::ev::hashchange, move |_| {
            if let Some(t) = net::token_from_hash()
                && ctx.token.get_untracked().as_deref() != Some(t.as_str())
            {
                net::load(ctx, t);
            }
        });
        on_cleanup(move || handle.remove());
    }

    view! {
        <section class="text-[#3c1f08]">
            <div class="page-shell py-12 md:py-16">
                <div class="flex flex-col items-center text-center">
                    <a href="/hoksi-haus" class="block">
                        <img
                            src="/assets/hoksi/hoksi-haus-logo.svg"
                            alt="Hoksi Haus"
                            width="268"
                            height="220"
                            class="h-auto w-28 md:w-32"
                        />
                    </a>
                    <h1 class="fluid-text-2xl-3xl mt-4 text-2xl font-black lowercase tracking-[0.04em] md:text-3xl">
                        "order status"
                    </h1>
                </div>
                <p class="sr-only" role="status" aria-live="polite">
                    {move || ctx.notice.get()}
                </p>
                <div class="mx-auto mt-6 max-w-2xl">
                    {move || match ctx.mode.get() {
                        Mode::Loading => view! {
                            <div class="hoksi-card p-6 text-center" role="status" aria-live="polite">
                                <p class="font-semibold">"Loading your order…"</p>
                            </div>
                        }
                        .into_any(),
                        Mode::Lookup => view! { <LookupForm ctx=ctx /> }.into_any(),
                        Mode::Loaded => view! { <OrderView ctx=ctx /> }.into_any(),
                        Mode::Failed => view! {
                            <div class="hoksi-card p-6 text-center" role="alert">
                                <p class="font-semibold">
                                    "We couldn't load your order right now. Please try again in a moment."
                                </p>
                                <button
                                    type="button"
                                    class="hoksi-button compact mt-4"
                                    on:click=move |_| {
                                        #[cfg(feature = "hydrate")]
                                        net::load_from_hash(ctx);
                                    }
                                >
                                    "try again"
                                </button>
                            </div>
                        }
                        .into_any(),
                    }}
                </div>
            </div>
        </section>
    }
}

/// The Turnstile check, wired to the page's shared token signal.
#[component]
fn Check(ctx: Ctx) -> impl IntoView {
    // A new widget means a new check.
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let control = TurnstileControl::new();
    ctx.turnstile.set(None);
    ctx.turnstile_ctl.set(Some((n, control)));
    on_cleanup(move || {
        ctx.turnstile_ctl.try_update(|c| {
            if c.is_some_and(|(m, _)| m == n) {
                *c = None;
            }
        });
        ctx.turnstile.try_set(None);
    });
    view! {
        <Turnstile
            action=orders::turnstile_action::ORDER_STATUS
            on_token=Callback::new(move |t: String| ctx.turnstile.set((!t.is_empty()).then_some(t)))
            control=control
        />
    }
}

// ---------- lookup ----------

#[component]
fn LookupForm(ctx: Ctx) -> impl IntoView {
    let number = RwSignal::new(String::new());
    let email = RwSignal::new(String::new());
    let error = RwSignal::new(String::new());

    let submit = move |ev: leptos::ev::SubmitEvent| {
        ev.prevent_default();
        if untrack(|| ctx.busy()) {
            return;
        }
        let n = number.get_untracked().trim().to_uppercase();
        let e = email.get_untracked().trim().to_string();
        if !orders::form::looks_like_email(&e) {
            error.set("Enter the email address you ordered with.".into());
            return;
        }
        let Some(ts) = ctx.turnstile.get_untracked() else {
            error.set(CHECK_PENDING.into());
            return;
        };
        error.set(String::new());
        #[cfg(feature = "hydrate")]
        net::lookup(ctx, n, e, ts, error);
        #[cfg(not(feature = "hydrate"))]
        let _ = (n, e, ts);
    };

    view! {
        <div class="hoksi-card p-5 md:p-6">
            <h2 class="text-lg font-black lowercase">"find your order"</h2>
            <Show when=move || !ctx.lookup_note.get().is_empty()>
                <p class="mt-2 font-semibold">{move || ctx.lookup_note.get()}</p>
            </Show>
            <p class="mt-2">
                "Enter the email address you ordered with and we'll email you links to your open orders. Add the order number (it starts with HH-) if you only want that one."
            </p>
            <form class="mt-4 space-y-4" on:submit=submit novalidate>
                <div>
                    <label for="lookup-number" class="block font-bold">
                        "Order number " <span class="font-normal">"(optional)"</span>
                    </label>
                    <input
                        id="lookup-number"
                        name="order_number"
                        type="text"
                        autocomplete="off"
                        autocapitalize="characters"
                        spellcheck="false"
                        placeholder="HH-XXXXXXXX"
                        class="order-input mt-1"
                        prop:value=move || number.get()
                        on:input=move |ev| number.set(event_target_value(&ev))
                    />
                </div>
                <div>
                    <label for="lookup-email" class="block font-bold">"Email"</label>
                    <input
                        id="lookup-email"
                        name="email"
                        type="email"
                        required
                        autocomplete="email"
                        class="order-input mt-1"
                        prop:value=move || email.get()
                        on:input=move |ev| email.set(event_target_value(&ev))
                    />
                </div>
                <Check ctx=ctx />
                <ErrorText error=error />
                <button type="submit" class="hoksi-button" prop:disabled=move || ctx.busy()>
                    {move || if ctx.busy() { "sending…" } else { "email me a link" }}
                </button>
            </form>
        </div>
    }
}

// ---------- the order ----------

/// Whether the order still takes proof decisions (`rules::decidable`).
fn decidable(ctx: Ctx) -> bool {
    ctx.order
        .with(|o| o.as_ref().is_some_and(|o| rules::decidable(o.status)))
}

#[component]
fn OrderView(ctx: Ctx) -> impl IntoView {
    let has_pending = move || {
        ctx.order.with(|o| {
            o.as_ref()
                .is_some_and(|o| rules::has_pending(o.status, &o.proofs))
        })
    };
    let can_message = move || {
        ctx.order
            .with(|o| o.as_ref().is_some_and(|o| rules::can_message(o.status)))
    };

    view! {
        <div class="hoksi-card p-5 md:p-6">
            {move || ctx.order.get().map(|o| view! { <Summary order=o /> })}
        </div>

        <section aria-labelledby="proofs-heading" class="mt-8">
            <h2 id="proofs-heading" class="text-center text-xl font-black lowercase tracking-[0.04em]">
                "proofs"
            </h2>
            <Show
                when=move || ctx.order.with(|o| o.as_ref().is_some_and(|o| !o.proofs.is_empty()))
                fallback=|| view! {
                    <p class="hoksi-card mt-4 p-5 text-center">
                        "No proofs yet. We'll email you when there's one to look at."
                    </p>
                }
            >
                <Show when=has_pending>
                    <div class="hoksi-card mt-4 p-5">
                        <p class="font-semibold">
                            "Before you approve a proof or ask for changes, let the quick spam check below finish."
                        </p>
                        <div class="mt-3">
                            <Check ctx=ctx />
                        </div>
                    </div>
                </Show>
                <ul class="mt-4 space-y-4">
                    <For
                        each=move || {
                            ctx.order
                                .with(|o| {
                                    o.as_ref()
                                        .map(|o| o.proofs.iter().cloned().enumerate().collect::<Vec<_>>())
                                        .unwrap_or_default()
                                })
                        }
                        key=move |(i, p)| (*i, p.id, proof_state_class(p.state), decidable(ctx))
                        children=move |(i, p)| view! { <ProofCard ctx=ctx number=i + 1 proof=p /> }
                    />
                </ul>
            </Show>
        </section>

        <section aria-labelledby="messages-heading" class="mt-8">
            <h2 id="messages-heading" class="text-center text-xl font-black lowercase tracking-[0.04em]">
                "messages"
            </h2>
            {move || {
                ctx.order.get().map(|o| {
                    if o.messages.is_empty() {
                        view! { <p class="hoksi-card mt-4 p-5 text-center">"No messages yet."</p> }
                            .into_any()
                    } else {
                        view! { <MessageList messages=o.messages proofs=o.proofs customer_name="You" /> }
                            .into_any()
                    }
                })
            }}
            <Show when=can_message>
                <CommentBox ctx=ctx show_check=Signal::derive(move || !has_pending()) />
            </Show>
        </section>

        <CancelOrder ctx=ctx />
    }
}

/// Cancelling, behind a confirmation: any time before signing, then within the cancellation
/// period. Shown while the order is open; the button stays visible but disabled once the period
/// has ended. Delivery is final: on a completed (delivered) order it shows disabled with no
/// confirmation attached, so it can't open one or send a request; the server refuses closed
/// orders anyway. Hidden once cancelled.
#[component]
fn CancelOrder(ctx: Ctx) -> impl IntoView {
    let error = RwSignal::new(String::new());
    let cancel = move || {
        let completed = ctx.order.with_untracked(|o| {
            o.as_ref()
                .is_some_and(|o| o.status == OrderStatus::Completed)
        });
        if untrack(|| ctx.busy()) || completed {
            return;
        }
        let Some(ts) = ctx.turnstile.get_untracked() else {
            error.set(CHECK_PENDING.into());
            return;
        };
        let Some(token) = ctx.token.get_untracked() else {
            return;
        };
        error.set(String::new());
        #[cfg(feature = "hydrate")]
        net::cancel(
            ctx,
            orders::api::CancelRequest {
                token,
                turnstile_token: ts,
            },
            error,
        );
        #[cfg(not(feature = "hydrate"))]
        let _ = (ts, token);
    };
    move || {
        let (number, until, can, status) = ctx.order.with(|o| {
            o.as_ref().map(|o| {
                (
                    o.order_number.clone(),
                    o.cancel_until.clone(),
                    o.can_cancel,
                    o.status,
                )
            })
        })?;
        let offer = rules::cancel_offer(status, can, until.as_deref())?;
        let completed = offer.hint == CancelHint::Delivered;
        let can = offer.enabled;
        let hint = match offer.hint {
            CancelHint::Delivered => {
                "This order was delivered, so it can no longer be cancelled.".to_string()
            }
            CancelHint::OpenUntil(until) => format!(
                "You can cancel this order without penalty until {}. Cancelling can't be undone.",
                fmt_date_time(&until)
            ),
            CancelHint::OpenBeforeSigning => format!(
                "You can cancel this order without penalty. Once you approve a proof and sign, you have {} days to cancel.",
                orders::agreement::CANCELLATION_DAYS
            ),
            CancelHint::Ended(until) => format!(
                "The {}-day cancellation period ended on {}. To change or stop this order, send us a message.",
                orders::agreement::CANCELLATION_DAYS,
                fmt_date_time(&until)
            ),
            CancelHint::NotHere => {
                "This order can't be cancelled here. To change or stop it, send us a message."
                    .into()
            }
        };
        Some(view! {
            <section aria-labelledby="cancel-heading" class="hoksi-card mt-8 p-5">
                <h2 id="cancel-heading" class="text-lg font-black lowercase">"cancel order"</h2>
                <p id="cancel-hint" class="text-sm">{hint}</p>
                <button
                    type="button"
                    class="order-button-outline compact mt-3"
                    aria-describedby="cancel-hint"
                    popovertarget=(!completed).then_some("cancel-order")
                    prop:disabled=move || !can || ctx.busy()
                >
                    "cancel order"
                </button>
                <Show when=move || !completed>
                    <ConfirmPopover
                        id="cancel-order".to_string()
                        question=format!("Cancel order {number}?")
                        detail="Your order is cancelled without penalty, and the date you booked is released. This can't be undone."
                        confirm="cancel order"
                        dismiss="keep my order"
                        on_confirm=cancel
                    />
                </Show>
                <div class="mt-2"><ErrorText error=error /></div>
            </section>
        })
    }
}

#[component]
fn Summary(order: OrderStatusView) -> impl IntoView {
    let progress = match step_index(order.status) {
        Some(cur) => view! {
            <ol class="order-progress mt-4" aria-label="Order progress">
                {STEPS
                    .iter()
                    .enumerate()
                    .map(|(i, step)| {
                        let (state, sr) = if i < cur {
                            ("done", " (done)")
                        } else if i == cur {
                            ("current", " (current step)")
                        } else {
                            ("todo", "")
                        };
                        view! {
                            <li class=format!("order-step {state}") aria-current=(i == cur).then_some("step")>
                                <span class="order-step-dot" aria-hidden="true"></span>
                                <span class="order-step-label">{*step}</span>
                                <span class="sr-only">{sr}</span>
                            </li>
                        }
                    })
                    .collect_view()}
            </ol>
        }
        .into_any(),
        None => view! { <p class="mt-3">"This order was cancelled."</p> }.into_any(),
    };
    view! {
        <p class="text-xs font-bold uppercase tracking-[0.12em]">"order number"</p>
        <p class="text-2xl font-black tracking-[0.04em]">{order.order_number.clone()}</p>
        <p class="mt-3 text-lg font-bold">{order.status_label.clone()}</p>
        {progress}
        <dl class="mt-5 border-t-2 border-[#3c1f08]/25 pt-2">
            {order_rows(&order)
                .into_iter()
                .map(|(k, v)| view! {
                    <div class="flex justify-between gap-4 border-b border-[#3c1f08]/15 py-2 last:border-0">
                        <dt class="font-bold">{k}</dt>
                        <dd class="text-right">{v}</dd>
                    </div>
                })
                .collect_view()}
        </dl>
    }
}

#[component]
fn ProofCard(ctx: Ctx, number: usize, proof: ProofView) -> impl IntoView {
    let changes_open = RwSignal::new(false);
    let sign_open = RwSignal::new(false);
    let signer = RwSignal::new(String::new());
    let sign_mode = RwSignal::new(SignatureMode::Drawn);
    let strokes = RwSignal::new(Strokes::new());
    let changes = RwSignal::new(String::new());
    let error = RwSignal::new(String::new());
    let pending = proof.state == ProofState::Pending;
    let id = proof.id;
    let name = format!("Proof {number}");
    let token = ctx.token.get_untracked().unwrap_or_default();
    let note = proof.note.clone();
    // A 3D model is approved on its own; the print proof after it carries the price and the
    // signature.
    let model = proof.content_type == orders::MODEL_PROOF_TYPE;
    let print = proof.print;
    let priced = move || !print_price(ctx, id).is_empty();
    // On a 3D print order only the print proof is signed, and only once its price is here.
    // The model is approved without signing; any other proof can only take change requests.
    let approvable = ctx.order.with_untracked(|o| {
        o.as_ref()
            .is_none_or(|o| rules::approvable(&proof.content_type, o.kind))
    });
    let model_approved = move || {
        ctx.order
            .with(|o| o.as_ref().is_some_and(|o| rules::model_approved(&o.proofs)))
    };
    let content_type = StoredValue::new(proof.content_type.clone());
    let sign_blocked =
        move || content_type.with_value(|c| rules::sign_blocked(c, priced(), model_approved()));
    let needs_model_first = move || {
        content_type.with_value(|c| rules::needs_model_first(c, priced(), model_approved()))
    };

    let approve_model = move || {
        send(ctx, Some(id), true, String::new(), None, error, move || {
            ctx.notice.set(format!(
                "Thanks! The model in proof {number} is approved. We'll send the final print details and price next."
            ));
        });
    };

    let approve = move |ev: leptos::ev::SubmitEvent| {
        ev.prevent_default();
        let sig = SignatureInput {
            mode: sign_mode.get_untracked(),
            name: signer.get_untracked().trim().to_string(),
            strokes: match sign_mode.get_untracked() {
                SignatureMode::Drawn => strokes.get_untracked(),
                SignatureMode::Typed => Vec::new(),
            },
        };
        let problems = sig.validate();
        if !problems.is_empty() {
            error.set(
                problems
                    .iter()
                    .map(|f| f.message.as_str())
                    .collect::<Vec<_>>()
                    .join(" "),
            );
            return;
        }
        send(
            ctx,
            Some(id),
            true,
            String::new(),
            Some(sig),
            error,
            move || {
                ctx.notice.set(format!(
                    "Thanks! Proof {number} is approved and the agreement is signed."
                ));
            },
        );
    };
    let ask = move |ev: leptos::ev::SubmitEvent| {
        ev.prevent_default();
        let text = changes.get_untracked().trim().to_string();
        if text.is_empty() {
            error.set("Tell us what you'd like changed.".into());
            return;
        }
        send(ctx, Some(id), false, text, None, error, move || {
            ctx.notice.set(format!(
                "Thanks! We got your change request for proof {number}."
            ));
        });
    };

    view! {
        <li class="hoksi-card p-4 md:p-5">
            <div class="flex flex-wrap items-baseline justify-between gap-2">
                <h3 class="text-lg font-black lowercase">{name.clone()}</h3>
                <span class=format!("order-badge {}", proof_state_class(proof.state))>
                    {proof_state_label(proof.state)}
                </span>
            </div>
            <p class="text-sm">
                "Sent " <time datetime=proof.created_at.clone()>{fmt_date(&proof.created_at)}</time>
            </p>
            {if let Some(p) = print {
                view! { <PrintDetails ctx=ctx proof_id=id print=p /> }.into_any()
            } else {
                view! {
            <div class="mt-3 overflow-hidden rounded-xl border-2 border-[#3c1f08]/25 bg-white">
                {if model {
                    view! {
                        <ModelViewer src=format!("/api/orders/proofs/{id}") token=token alt=name.clone() />
                    }
                    .into_any()
                } else {
                    view! {
                        <ProofImage
                            src=format!("/api/orders/proofs/{id}")
                            token=token
                            alt=name.clone()
                            class="block h-auto w-full"
                        />
                    }
                    .into_any()
                }}
            </div>
                }
                .into_any()
            }}
            {(!note.is_empty()).then(|| view! { <p class="mt-3 whitespace-pre-line break-words">{note}</p> })}
            {(pending && decidable(ctx))
                .then(|| {
                    view! {
                        <div class="mt-4 flex flex-wrap gap-3">
                            {approvable.then(|| view! {
                            <button
                                type="button"
                                class="hoksi-button compact"
                                aria-expanded=(!model).then_some(move || sign_open.get().to_string())
                                aria-controls=(!model).then(|| format!("sign-form-{id}"))
                                popovertarget=model.then(|| format!("approve-model-{id}"))
                                prop:disabled=sign_blocked
                                on:click=move |_| {
                                    if !model {
                                        sign_open.update(|o| *o = !*o);
                                    }
                                    changes_open.set(false);
                                }
                            >
                                {if model { "Approve this model" } else { "Approve this proof" }}
                            </button>
                            })}
                            {move || needs_model_first().then(|| view! {
                                <p class="basis-full text-sm font-semibold">
                                    "Please approve the model first. Then you can sign here."
                                </p>
                            })}
                            <button
                                type="button"
                                class="order-button-outline"
                                aria-expanded=move || changes_open.get().to_string()
                                aria-controls=format!("changes-form-{id}")
                                on:click=move |_| {
                                    changes_open.update(|o| *o = !*o);
                                    sign_open.set(false);
                                }
                            >
                                "Ask for changes"
                            </button>
                        </div>
                        {model.then(|| view! {
                            <ConfirmPopover
                                id=format!("approve-model-{id}")
                                question=format!("Approve the model in proof {number}?")
                                detail="Approving the model lets us prepare it for printing. Next you'll get the final print details and price to approve, and that's when you sign the sales agreement."
                                confirm="approve the model"
                                on_confirm=approve_model
                            />
                        })}
                        <form
                            id=format!("sign-form-{id}")
                            class="mt-4"
                            class:hidden=move || model || !approvable || sign_blocked() || !sign_open.get()
                            on:submit=approve
                            novalidate
                        >
                            <p class="font-semibold">
                                "Approving the proof means signing this sales agreement. Please read it first."
                            </p>
                            <div class="agreement-scroll mt-3" tabindex="0" aria-label="Sales agreement">
                                {move || ctx.order.get().map(|o| view! { <AgreementText order=o /> })}
                            </div>
                            <label for=format!("signer-{id}") class="mt-4 block font-bold">
                                "Your full name"
                            </label>
                            <input
                                id=format!("signer-{id}")
                                type="text"
                                required
                                autocomplete="name"
                                maxlength=orders::api::MAX_SIGNATURE_NAME_CHARS.to_string()
                                class="order-input mt-1"
                                prop:value=move || signer.get()
                                on:input=move |ev| signer.set(event_target_value(&ev))
                            />
                            <SignatureInputBox id="sign" name=signer mode=sign_mode strokes=strokes />
                            <button
                                type="submit"
                                class="hoksi-button compact mt-4"
                                prop:disabled=move || ctx.busy() || sign_blocked()
                            >
                                {move || if ctx.busy() { "sending…" } else { "approve and sign" }}
                            </button>
                        </form>
                        <form
                            id=format!("changes-form-{id}")
                            class="mt-4"
                            class:hidden=move || !changes_open.get()
                            on:submit=ask
                            novalidate
                        >
                            <label for=format!("changes-{id}") class="block font-bold">
                                "What would you like changed?"
                            </label>
                            <textarea
                                id=format!("changes-{id}")
                                required
                                rows="4"
                                maxlength=orders::api::MAX_MESSAGE_CHARS.to_string()
                                class="order-input mt-1"
                                prop:value=move || changes.get()
                                on:input=move |ev| changes.set(event_target_value(&ev))
                            ></textarea>
                            <button
                                type="submit"
                                class="hoksi-button compact mt-3"
                                prop:disabled=move || ctx.busy()
                            >
                                "send change request"
                            </button>
                        </form>
                        <div class="mt-2"><ErrorText error=error /></div>
                    }
                })}
        </li>
    }
}

/// The price the studio saved for this print proof; empty when none was saved for it.
fn print_price(ctx: Ctx, proof_id: i64) -> Vec<orders::api::InvoiceItem> {
    ctx.order.with(|o| {
        o.as_ref()
            .filter(|o| o.print_price_proof == Some(proof_id))
            .map(|o| o.print_price.clone())
            .unwrap_or_default()
    })
}

/// A print proof: what the final print takes, and the price the studio set for it.
#[component]
fn PrintDetails(ctx: Ctx, proof_id: i64, print: orders::api::PrintProof) -> impl IntoView {
    let colors = ctx.order.with_untracked(|o| {
        o.as_ref()
            .map(|o| {
                let colors = o.print_colors.join(" and ");
                match (o.print_material.is_empty(), colors.is_empty()) {
                    (false, false) => format!("Filament: {} in {colors}.", o.print_material),
                    (false, true) => format!("Filament: {}.", o.print_material),
                    (true, false) => format!("Colours: {colors}."),
                    (true, true) => String::new(),
                }
            })
            .unwrap_or_default()
    });
    view! {
        <div class="mt-3 rounded-xl border-2 border-[#3c1f08]/25 bg-white p-4">
            <p class="font-bold">"The final print of your approved model"</p>
            <p class="mt-1">{format!("{}, from the printer's estimate.", print.summary())}</p>
            {(!colors.is_empty()).then(|| view! { <p class="mt-1">{colors}</p> })}
            {move || {
                let items = print_price(ctx, proof_id);
                if items.is_empty() {
                    view! {
                        <p class="mt-3 font-semibold">
                            "We'll add the price here shortly. You can approve once it's here."
                        </p>
                    }
                    .into_any()
                } else {
                    let total: i64 = items.iter().map(orders::api::InvoiceItem::total_cents).sum();
                    view! {
                        <table class="mt-3 w-full text-sm">
                            <caption class="sr-only">"Price"</caption>
                            <tbody>
                                {items
                                    .into_iter()
                                    .map(|i| {
                                        let label = if i.quantity == 1 {
                                            i.description.clone()
                                        } else {
                                            format!("{} × {}", i.quantity, i.description)
                                        };
                                        view! {
                                            <tr>
                                                <td class="py-1 pr-3">{label}</td>
                                                <td class="py-1 text-right whitespace-nowrap">
                                                    {orders::api::fmt_euro(i.total_cents())}
                                                </td>
                                            </tr>
                                        }
                                    })
                                    .collect_view()}
                                <tr class="border-t-2 border-[#3c1f08]/25 font-bold">
                                    <td class="py-1 pr-3">"Total"</td>
                                    <td class="py-1 text-right whitespace-nowrap">
                                        {orders::api::fmt_euro(total)}
                                    </td>
                                </tr>
                            </tbody>
                        </table>
                    }
                    .into_any()
                }
            }}
        </div>
    }
}

#[component]
fn CommentBox(ctx: Ctx, show_check: Signal<bool>) -> impl IntoView {
    let text = RwSignal::new(String::new());
    let error = RwSignal::new(String::new());
    let submit = move |ev: leptos::ev::SubmitEvent| {
        ev.prevent_default();
        let body = text.get_untracked().trim().to_string();
        if body.is_empty() {
            error.set("Write a message first.".into());
            return;
        }
        send(ctx, None, false, body, None, error, move || {
            text.set(String::new());
            ctx.notice.set("Thanks! Your message was sent.".into());
        });
    };
    view! {
        <form class="hoksi-card mt-4 p-5" on:submit=submit novalidate>
            <label for="order-comment" class="block text-lg font-black lowercase">
                "send us a message"
            </label>
            <p id="order-comment-hint" class="text-sm">
                "Questions or extra details about your order? Write them here."
            </p>
            <textarea
                id="order-comment"
                aria-describedby="order-comment-hint"
                required
                rows="4"
                maxlength=orders::api::MAX_MESSAGE_CHARS.to_string()
                class="order-input mt-2"
                prop:value=move || text.get()
                on:input=move |ev| text.set(event_target_value(&ev))
            ></textarea>
            <Show when=move || show_check.get()>
                <div class="mt-3">
                    <Check ctx=ctx />
                </div>
            </Show>
            <div class="mt-2"><ErrorText error=error /></div>
            <button type="submit" class="hoksi-button compact mt-3" prop:disabled=move || ctx.busy()>
                {move || if ctx.busy() { "sending…" } else { "send message" }}
            </button>
        </form>
    }
}

/// Sends feedback (an approval, a change request or a comment), then shows the returned order.
fn send(
    ctx: Ctx,
    proof_id: Option<i64>,
    approve: bool,
    message: String,
    signature: Option<SignatureInput>,
    error: RwSignal<String>,
    on_success: impl FnOnce() + 'static,
) {
    if untrack(|| ctx.busy()) {
        return;
    }
    if message.chars().count() > orders::api::MAX_MESSAGE_CHARS {
        error.set(format!(
            "Please keep it under {} characters.",
            orders::api::MAX_MESSAGE_CHARS
        ));
        return;
    }
    let Some(ts) = ctx.turnstile.get_untracked() else {
        error.set(CHECK_PENDING.into());
        return;
    };
    let Some(token) = ctx.token.get_untracked() else {
        return;
    };
    error.set(String::new());
    #[cfg(feature = "hydrate")]
    net::feedback(
        ctx,
        orders::api::FeedbackRequest {
            token,
            proof_id,
            approve,
            message,
            signature,
            turnstile_token: ts,
        },
        error,
        on_success,
    );
    #[cfg(not(feature = "hydrate"))]
    let _ = (ts, token, proof_id, approve, signature, on_success);
}

// ---------- network (browser only) ----------

#[cfg(feature = "hydrate")]
mod net {
    use super::{Ctx, Mode, PageRequests};
    use leptos::prelude::*;
    use leptos::task::spawn_local;
    use orders::api::{
        ApiError, CancelRequest, FeedbackRequest, LookupRequest, LookupResponse, OrderStatusView,
        StatusRequest,
    };

    const NOT_FOUND_LINK: &str = "That status link didn't work. You can look up your order below.";
    const GENERIC_ERROR: &str = "Something went wrong on our side. Please try again in a moment.";
    const NETWORK_ERROR: &str =
        "We couldn't reach the server. Check your connection and try again.";
    const SPAM_CHECK_ERROR: &str = "The spam check didn't go through. Please try again.";
    const RATE_LIMIT_ERROR: &str =
        "There have been too many requests from your connection. Please try again later.";

    pub(super) fn token_from_hash() -> Option<String> {
        token_in(&window().location().hash().ok()?)
    }

    /// The `t=` value of a URL fragment, with or without its leading `#`.
    pub(super) fn token_in(hash: &str) -> Option<String> {
        hash.trim_start_matches('#')
            .split('&')
            .find_map(|kv| kv.strip_prefix("t="))
            .filter(|t| !t.is_empty())
            .map(str::to_string)
    }

    /// Takes the link's token out of the address bar and this history entry, so it isn't left
    /// in the browser history or copied along with the address. It stays in memory.
    fn strip_hash() {
        if token_from_hash().is_none() {
            return;
        }
        let loc = window().location();
        let path = format!(
            "{}{}",
            loc.pathname().unwrap_or_default(),
            loc.search().unwrap_or_default()
        );
        if let Ok(h) = window().history() {
            let _ = h.replace_state_with_url(&wasm_bindgen::JsValue::NULL, "", Some(&path));
        }
    }

    /// Loads the order from the link in the address bar, or (on a retry, after the link was
    /// taken out of the address bar) from the token in memory.
    pub(super) fn load_from_hash(ctx: Ctx) {
        match token_from_hash().or_else(|| ctx.token.get_untracked()) {
            Some(t) => load(ctx, t),
            None => {
                ctx.token.set(None);
                ctx.mode.set(Mode::Lookup);
            }
        }
    }

    fn link_failed(ctx: Ctx) {
        ctx.token.set(None);
        ctx.order.set(None);
        ctx.lookup_note.set(NOT_FOUND_LINK.into());
        ctx.mode.set(Mode::Lookup);
    }

    /// Takes a used Turnstile token out and asks the widget for a fresh check.
    fn reset_check(ctx: Ctx) {
        ctx.turnstile.set(None);
        if let Some((_, control)) = ctx.turnstile_ctl.get_untracked() {
            control.reset();
        }
    }

    /// Whether the page still waits for `request`, whose whole answer is here. Ends the wait. An
    /// answer that nobody waits for, also because the page is gone, must change nothing.
    fn settle(ctx: Ctx, request: u32) -> bool {
        ctx.requests.try_update(|r| r.settle(request)) == Some(true)
    }

    /// [`settle`] for an action. Its Turnstile token is used up, so the next one needs a new check.
    fn settle_action(ctx: Ctx, request: u32) -> bool {
        let awaited = settle(ctx, request);
        if awaited {
            reset_check(ctx);
        }
        awaited
    }

    pub(super) fn load(ctx: Ctx, token: String) {
        let Some(request) = ctx.requests.try_update(PageRequests::begin_load) else {
            return;
        };
        ctx.token.set(Some(token.clone()));
        ctx.mode.set(Mode::Loading);
        spawn_local(async move {
            let response = match gloo_net::http::Request::post("/api/orders/status")
                .json(&StatusRequest { token })
            {
                Ok(r) => r.send().await.ok(),
                Err(_) => None,
            };
            let response = match response {
                Some(r) if r.ok() => Some(Ok(r.json::<OrderStatusView>().await)),
                Some(r) => Some(Err(r.status())),
                None => None,
            };
            if !settle(ctx, request) {
                return;
            }
            match response {
                Some(Ok(view)) => match view {
                    Ok(view) => {
                        ctx.order.set(Some(view));
                        ctx.mode.set(Mode::Loaded);
                        ctx.notice.set("Your order is loaded.".into());
                        strip_hash();
                    }
                    Err(_) => ctx.mode.set(Mode::Failed),
                },
                Some(Err(404 | 400)) => link_failed(ctx),
                _ => ctx.mode.set(Mode::Failed),
            }
        });
    }

    pub(super) fn lookup(
        ctx: Ctx,
        order_number: String,
        email: String,
        ts: String,
        error: RwSignal<String>,
    ) {
        let Some(request) = ctx
            .requests
            .try_update(PageRequests::begin_action)
            .flatten()
        else {
            return;
        };
        spawn_local(async move {
            let req = LookupRequest {
                order_number,
                email,
                turnstile_token: ts,
            };
            let answer = match gloo_net::http::Request::post("/api/orders/lookup").json(&req) {
                Ok(r) => r.send().await.ok(),
                Err(_) => None,
            };
            let failed = match answer {
                Some(r) if r.ok() => match r.json::<LookupResponse>().await {
                    Ok(_) => None,
                    Err(_) => Some(GENERIC_ERROR.into()),
                },
                Some(r) => Some(error_message(&r).await),
                None => Some(NETWORK_ERROR.into()),
            };
            if !settle_action(ctx, request) {
                return;
            }
            if let Some(message) = failed {
                error.try_set(message);
                return;
            }
            let msg = "If that matches an open order, we've emailed new links to \
                       the email address on the order. It can take a few minutes; \
                       check your spam folder too.";
            ctx.lookup_note.set(msg.into());
            ctx.notice.set(msg.into());
        });
    }

    pub(super) fn feedback(
        ctx: Ctx,
        req: FeedbackRequest,
        error: RwSignal<String>,
        on_success: impl FnOnce() + 'static,
    ) {
        post_for_view(ctx, "/api/orders/feedback", req, error, on_success);
    }

    pub(super) fn cancel(ctx: Ctx, req: CancelRequest, error: RwSignal<String>) {
        post_for_view(ctx, "/api/orders/cancel", req, error, move || {
            ctx.notice.set("Your order is cancelled.".into());
        });
    }

    /// Posts `req` and shows the order the Worker sends back.
    fn post_for_view<T: serde::Serialize + 'static>(
        ctx: Ctx,
        url: &'static str,
        req: T,
        error: RwSignal<String>,
        on_success: impl FnOnce() + 'static,
    ) {
        let Some(request) = ctx
            .requests
            .try_update(PageRequests::begin_action)
            .flatten()
        else {
            return;
        };
        spawn_local(async move {
            let answer = match gloo_net::http::Request::post(url).json(&req) {
                Ok(r) => r.send().await.ok(),
                Err(_) => None,
            };
            let outcome = match answer {
                Some(r) if r.ok() => match r.json::<OrderStatusView>().await {
                    Ok(view) => Outcome::Order(view),
                    Err(_) => Outcome::Failed(GENERIC_ERROR.into()),
                },
                Some(r) if r.status() == 404 => Outcome::LinkFailed,
                Some(r) => Outcome::Failed(error_message(&r).await),
                None => Outcome::Failed(NETWORK_ERROR.into()),
            };
            if !settle_action(ctx, request) {
                return;
            }
            match outcome {
                Outcome::Order(view) => {
                    on_success();
                    ctx.order.set(Some(view));
                }
                Outcome::LinkFailed => link_failed(ctx),
                Outcome::Failed(message) => {
                    error.try_set(message);
                }
            }
        });
    }

    /// What became of an action on an order.
    enum Outcome {
        /// Done: the order as it is now.
        Order(OrderStatusView),
        LinkFailed,
        /// The message for the customer.
        Failed(String),
    }

    /// 400 (the Worker's message), 403 (spam check), 429 (rate limit) and anything else.
    async fn error_message(r: &gloo_net::http::Response) -> String {
        match r.status() {
            400 => match r.json::<ApiError>().await {
                Ok(e) if !e.fields.is_empty() => e
                    .fields
                    .iter()
                    .map(|f| f.message.as_str())
                    .collect::<Vec<_>>()
                    .join(" "),
                Ok(e) if !e.error.is_empty() => e.error,
                _ => "Please check what you entered and try again.".into(),
            },
            403 => SPAM_CHECK_ERROR.into(),
            // The order changed (closed, or the proof was already decided): the Worker says how.
            409 => match r.json::<ApiError>().await {
                Ok(e) if !e.error.is_empty() => e.error,
                _ => "Your order changed. Please reload the page.".into(),
            },
            429 => RATE_LIMIT_ERROR.into(),
            _ => GENERIC_ERROR.into(),
        }
    }
}
