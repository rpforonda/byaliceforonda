//! Signing the sales agreement: the agreement text, a draw-or-type signature, and how a stored
//! signature is shown on the admin page. The text comes from `orders::agreement`, the same
//! source as the signed copy on the invoice PDF.

use leptos::prelude::*;
use orders::agreement as ag;
use orders::api::{
    OrderStatusView, SIGNATURE_HEIGHT, SIGNATURE_WIDTH, SignatureMode, SignatureRecord,
};
use orders::form::Delivery;

pub type Strokes = Vec<Vec<[u16; 2]>>;

/// An SVG path for the strokes, in pad coordinates (600 × 200). A one-point stroke is a dot.
pub fn strokes_path(strokes: &Strokes) -> String {
    let mut d = String::new();
    for s in strokes {
        let Some(first) = s.first() else { continue };
        d.push_str(&format!("M{} {}", first[0], first[1]));
        if s.len() == 1 {
            d.push_str(" l0.1 0");
        }
        for p in &s[1..] {
            d.push_str(&format!(" L{} {}", p[0], p[1]));
        }
        d.push(' ');
    }
    d
}

fn view_box() -> String {
    format!("0 0 {SIGNATURE_WIDTH} {SIGNATURE_HEIGHT}")
}

/// A stored signature: the drawn strokes, or the typed name in the signature font.
#[component]
pub fn SignatureShown(sig: SignatureRecord) -> impl IntoView {
    match sig.mode {
        SignatureMode::Drawn => view! {
            <svg
                viewBox=view_box()
                class="signature-shown"
                role="img"
                aria-label=format!("Drawn signature of {}", sig.name)
            >
                <path
                    d=strokes_path(&sig.strokes)
                    fill="none"
                    stroke="currentColor"
                    stroke-width="3"
                    stroke-linecap="round"
                    stroke-linejoin="round"
                />
            </svg>
        }
        .into_any(),
        SignatureMode::Typed => view! {
            <p class="signature-script text-3xl" aria-label=format!("Typed signature of {}", sig.name)>
                {sig.name.clone()}
            </p>
        }
        .into_any(),
    }
}

/// The sales agreement for this order, as the customer reads it before signing.
#[component]
pub fn AgreementText(order: OrderStatusView) -> impl IntoView {
    let delivered = order.delivery == Some(Delivery::Delivery);
    let picked_up = order.delivery == Some(Delivery::PickUp);
    let tick = |on: bool| if on { "☒" } else { "☐" };
    let photo = order.photo_permission;
    let (return_title, return_text) = (ag::CANCELLATION_TITLE, ag::CANCELLATION);
    view! {
        <div class="agreement-text">
            <h3>{ag::TITLE}</h3>
            <p>{format!("Order {}: {}, between {} and the customer.", order.order_number, order.kind.label(), ag::SELLER)}</p>
            <h4>{ag::PAYMENT_TITLE}</h4>
            <p>{ag::PAYMENT}</p>
            <h4>{ag::DELIVERY_TITLE}</h4>
            <p>{ag::DELIVERY_LEAD}</p>
            <ul class="agreement-checks">
                <li>{tick(picked_up)} " " {ag::PICKED_UP}</li>
                <li>{tick(delivered)} " " {ag::DELIVERED}</li>
            </ul>
            <p>{format!("{} {}", ag::DATE_LEAD, ag::long_date(&order.needed_by))}</p>
            <h4>{ag::PROOF_TITLE}</h4>
            <p>{ag::PROOF_INTRO}</p>
            <p>{ag::PROOF_CHECK_LEAD}</p>
            <ul class="agreement-list">
                {ag::PROOF_CHECKLIST.iter().map(|c| view! { <li>{*c}</li> }).collect_view()}
            </ul>
            <p>{ag::PROOF_CORRECTIONS}</p>
            <p>{ag::PROOF_PRODUCTION}</p>
            <h4>{ag::RETURNS_TITLE}</h4>
            <p>{ag::RETURNS}</p>
            <h4>{return_title}</h4>
            <p>{return_text}</p>
            <h4>{ag::PHOTO_TITLE}</h4>
            <ul class="agreement-checks">
                <li>{tick(photo == Some(true))} " " {ag::PHOTO_YES}</li>
                <li>{tick(photo == Some(false))} " " {ag::PHOTO_NO}</li>
            </ul>
            <h4>{ag::AGREEMENT_TITLE}</h4>
            <p>{ag::AGREEMENT}</p>
        </div>
    }
}

/// Draw-or-type signature input. `name` is the customer's full name; in typed mode it is
/// edited here too, in the signature font, and is the signature. `strokes` holds what's drawn.
#[component]
pub fn SignatureInputBox(
    id: &'static str,
    name: RwSignal<String>,
    mode: RwSignal<SignatureMode>,
    strokes: RwSignal<Strokes>,
) -> impl IntoView {
    let pad = NodeRef::<leptos::svg::Svg>::new();
    let drawing = RwSignal::new(false);

    let down = move |ev: leptos::ev::PointerEvent| {
        #[cfg(feature = "hydrate")]
        {
            ev.prevent_default();
            if let Some(p) = point(pad, &ev) {
                drawing.set(true);
                if let Some(t) = ev.target() {
                    use wasm_bindgen::JsCast;
                    if let Ok(el) = t.dyn_into::<web_sys::Element>() {
                        let _ = el.set_pointer_capture(ev.pointer_id());
                    }
                }
                strokes.update(|s| {
                    if s.len() < orders::api::MAX_SIGNATURE_STROKES {
                        s.push(vec![p]);
                    }
                });
            }
        }
        #[cfg(not(feature = "hydrate"))]
        let _ = (ev, drawing);
    };
    let moved = move |ev: leptos::ev::PointerEvent| {
        #[cfg(feature = "hydrate")]
        {
            if !drawing.get_untracked() {
                return;
            }
            ev.prevent_default();
            if let Some(p) = point(pad, &ev) {
                strokes.update(|s| {
                    let total: usize = s.iter().map(Vec::len).sum();
                    if total >= orders::api::MAX_SIGNATURE_POINTS {
                        return;
                    }
                    if let Some(last) = s.last_mut() {
                        let prev = last.last().copied().unwrap_or(p);
                        let dx = prev[0].abs_diff(p[0]);
                        let dy = prev[1].abs_diff(p[1]);
                        if dx + dy >= 2 {
                            last.push(p);
                        }
                    }
                });
            }
        }
        #[cfg(not(feature = "hydrate"))]
        let _ = ev;
    };
    let up = move |_: leptos::ev::PointerEvent| drawing.set(false);

    let pick = move |m: SignatureMode| {
        move |_| {
            mode.set(m);
        }
    };

    view! {
        <fieldset class="mt-4">
            <legend class="font-bold">"How would you like to sign?"</legend>
            <div class="mt-1 flex flex-wrap gap-4">
                <label class="flex items-center gap-2">
                    <input
                        type="radio"
                        name=format!("{id}-mode")
                        prop:checked=move || mode.get() == SignatureMode::Drawn
                        on:change=pick(SignatureMode::Drawn)
                    />
                    "Draw my signature"
                </label>
                <label class="flex items-center gap-2">
                    <input
                        type="radio"
                        name=format!("{id}-mode")
                        prop:checked=move || mode.get() == SignatureMode::Typed
                        on:change=pick(SignatureMode::Typed)
                    />
                    "Type my signature"
                </label>
            </div>
        </fieldset>
        <Show
            when=move || mode.get() == SignatureMode::Drawn
            fallback=move || view! {
                <div class="signature-box mt-3">
                    <input
                        id=format!("{id}-typed")
                        type="text"
                        autocomplete="name"
                        placeholder="Type your name"
                        maxlength=orders::api::MAX_SIGNATURE_NAME_CHARS.to_string()
                        class="signature-script signature-typed w-full bg-transparent text-center"
                        prop:value=move || name.get()
                        on:input=move |ev| name.set(event_target_value(&ev))
                    />
                    <label for=format!("{id}-typed") class="signature-line-label block">
                        "Type your signature (it is also your full name above)"
                    </label>
                </div>
            }
        >
            <div class="signature-box mt-3">
                <svg
                    node_ref=pad
                    viewBox=view_box()
                    class="signature-pad"
                    role="img"
                    aria-label="Signature pad: sign with your finger, pen or mouse"
                    on:pointerdown=down
                    on:pointermove=moved
                    on:pointerup=up
                    on:pointercancel=up
                    on:pointerleave=up
                >
                    <line
                        x1="20"
                        y1="160"
                        x2=(SIGNATURE_WIDTH - 20).to_string()
                        y2="160"
                        class="signature-baseline"
                    />
                    <path
                        d=move || strokes.with(strokes_path)
                        fill="none"
                        stroke="currentColor"
                        stroke-width="3"
                        stroke-linecap="round"
                        stroke-linejoin="round"
                    />
                </svg>
                <div class="flex items-center justify-between gap-3">
                    <p class="signature-line-label">"Sign above the line"</p>
                    <button
                        type="button"
                        class="order-button-outline compact"
                        on:click=move |_| strokes.set(Vec::new())
                    >
                        "clear"
                    </button>
                </div>
            </div>
        </Show>
    }
}

/// The pointer's position in pad coordinates, clamped to the pad.
#[cfg(feature = "hydrate")]
fn point(pad: NodeRef<leptos::svg::Svg>, ev: &leptos::ev::PointerEvent) -> Option<[u16; 2]> {
    let el = pad.get_untracked()?;
    let r = el.get_bounding_client_rect();
    if r.width() <= 0.0 || r.height() <= 0.0 {
        return None;
    }
    let x = (ev.client_x() as f64 - r.left()) * SIGNATURE_WIDTH as f64 / r.width();
    let y = (ev.client_y() as f64 - r.top()) * SIGNATURE_HEIGHT as f64 / r.height();
    Some([
        x.round().clamp(0.0, SIGNATURE_WIDTH as f64) as u16,
        y.round().clamp(0.0, SIGNATURE_HEIGHT as f64) as u16,
    ])
}
