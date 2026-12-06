//! The Hoksi Haus guest order form (no account), on /hoksi-haus#order. It replaces the Google
//! Form the page used to link to. It sends an [`OrderRequest`] to `POST /api/orders`, after
//! running the same [`OrderRequest::validate`] the Worker runs, and shows the order number and
//! the status link it gets back.

use crate::components::calendar::DayPicker;
use crate::components::mail_link::MailLink;
use crate::components::turnstile::{Turnstile, TurnstileControl, TurnstileState};
use crate::hoksi::ADD_ONS;
use leptos::prelude::*;
use orders::api::{PriceList, price_label};
use orders::filament::{FilamentList, can_add_color, is_hex_color};
use orders::form::{
    BallType, BannerSize, Delivery, FieldError, Occasion, OrderKind, OrderRequest, Payment,
    PrintTier, parse_date,
};
use orders::{MAX_3D_PRINT_COLORS, RUSH_DAYS};
use serde::Serialize;

/// Fields in the order they appear, for the error summary and for focusing the first problem.
const FIELD_ORDER: [&str; 18] = [
    "kind",
    "name",
    "email",
    "phone",
    "needed_by",
    "occasion",
    "banner_size",
    "ball_type",
    "print_tier",
    "print_material",
    "print_colors",
    "print_size",
    "design",
    "delivery",
    "address",
    "payment",
    "photo_permission",
    "turnstile_token",
];

/// An enum's JSON name, e.g. "painted_ball": used in ids and radio values.
fn slug<T: Serialize>(value: T) -> String {
    serde_json::to_value(value)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_default()
}

/// The element a field's error points at (and that gets focus).
fn target_id(field: &str) -> Option<String> {
    Some(match field {
        "kind" => format!("{}-{}", field_id("kind"), slug(OrderKind::ALL[0])),
        "banner_size" => format!("{}-{}", field_id("banner_size"), slug(BannerSize::ALL[0])),
        "ball_type" => format!("{}-{}", field_id("ball_type"), slug(BallType::ALL[0])),
        "print_tier" => format!("{}-{}", field_id("print_tier"), slug(PrintTier::ALL[0])),
        "delivery" => format!("{}-{}", field_id("delivery"), slug(Delivery::ALL[0])),
        "payment" => format!("{}-{}", field_id("payment"), slug(Payment::ALL[0])),
        "print_material" => "order-print-material-0".into(),
        "print_colors" => "order-print-color-0".into(),
        "photo_permission" => "order-photo-permission-yes".into(),
        "turnstile_token" => "order-turnstile".into(),
        f if FIELD_ORDER.contains(&f) => field_id(f),
        _ => return None,
    })
}

/// A field's id, e.g. "order-needed-by" (a radio's id adds its value: "order-kind-banner").
fn field_id(field: &str) -> String {
    format!("order-{}", field.replace('_', "-"))
}

/// The line under each choice of what to order.
fn kind_note(kind: OrderKind, prices: &PriceList) -> String {
    match kind {
        OrderKind::Banner => {
            let (min, max) = prices.banner_range();
            format!(
                "Sizes {} to {}, {} to {}",
                BannerSize::ALL[0].code(),
                BannerSize::ALL[BannerSize::ALL.len() - 1].code(),
                price_label(min),
                price_label(max),
            )
        }
        OrderKind::PaintedBall => match prices.ball_from_cents {
            Some(c) => format!("From {}, confirmed after your request", price_label(c)),
            None => "Price confirmed after your request".to_owned(),
        },
        OrderKind::Print3d => {
            format!(
                "Ornaments or custom pieces in 3 sizes, up to {MAX_3D_PRINT_COLORS} colours. Price quoted after your request"
            )
        }
        OrderKind::Custom => {
            "Other custom artwork, like a photo backdrop. Price quoted after your request"
                .to_owned()
        }
    }
}

/// A swatch's inline style; anything but "#rrggbb" draws grey.
fn swatch_style(hex: &str) -> String {
    let hex = if is_hex_color(hex) { hex } else { "#cccccc" };
    format!("background-color: {hex}")
}

fn error_id(field: &str) -> String {
    format!("order-{}-error", field.replace('_', "-"))
}

/// Whole days from `from` to `to` (both YYYY-MM-DD).
fn days_between(from: &str, to: &str) -> Option<i64> {
    fn days((y, m, d): (i32, u32, u32)) -> i64 {
        // days from civil (Howard Hinnant's algorithm)
        let y = i64::from(if m <= 2 { y - 1 } else { y });
        let era = y.div_euclid(400);
        let yoe = y - era * 400;
        let m = i64::from(m);
        let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(d) - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        era * 146_097 + doe
    }
    Some(days(parse_date(to)?) - days(parse_date(from)?))
}

#[cfg(feature = "hydrate")]
use crate::components::calendar::local_today;

#[cfg(feature = "hydrate")]
fn focus_id(id: String) {
    request_animation_frame(move || {
        if let Some(el) = document().get_element_by_id(&id) {
            use wasm_bindgen::JsCast;
            if let Ok(el) = el.dyn_into::<web_sys::HtmlElement>() {
                let _ = el.focus();
            }
        }
    });
}

/// The status page link for a new order.
fn status_path(token: &str) -> String {
    format!("/hoksi-haus/order-status#t={token}")
}

fn site_origin() -> String {
    #[cfg(feature = "hydrate")]
    {
        window().location().origin().unwrap_or_default()
    }
    #[cfg(not(feature = "hydrate"))]
    {
        String::new()
    }
}

/// A problem with sending the whole form (not with one field).
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(not(feature = "hydrate"), allow(dead_code))]
enum Problem {
    /// 403: the spam check failed.
    Spam,
    /// 429
    TooMany,
    /// 400 with no field errors: the Worker's message.
    Rejected(String),
    /// Network trouble or anything unexpected.
    Failed,
    /// Turnstile can't load here.
    Unavailable,
}

#[cfg(feature = "hydrate")]
enum Outcome {
    Created(orders::api::OrderCreated),
    Invalid(Vec<FieldError>),
    Problem(Problem),
}

#[cfg(feature = "hydrate")]
async fn send(request: &OrderRequest) -> Outcome {
    use gloo_net::http::Request;
    use orders::api::{ApiError, OrderCreated};
    let Ok(req) = Request::post("/api/orders").json(request) else {
        return Outcome::Problem(Problem::Failed);
    };
    let Ok(resp) = req.send().await else {
        return Outcome::Problem(Problem::Failed);
    };
    match resp.status() {
        201 | 200 => match resp.json::<OrderCreated>().await {
            Ok(created) => Outcome::Created(created),
            Err(_) => Outcome::Problem(Problem::Failed),
        },
        400 => match resp.json::<ApiError>().await {
            Ok(err) if !err.fields.is_empty() => Outcome::Invalid(err.fields),
            Ok(err) if !err.error.trim().is_empty() => {
                Outcome::Problem(Problem::Rejected(err.error))
            }
            _ => Outcome::Problem(Problem::Failed),
        },
        403 => Outcome::Problem(Problem::Spam),
        429 => Outcome::Problem(Problem::TooMany),
        _ => Outcome::Problem(Problem::Failed),
    }
}

/// Field errors, readable per field.
#[derive(Clone, Copy)]
struct Errors(RwSignal<Vec<FieldError>>);

impl Errors {
    fn message(self, field: &str) -> Option<String> {
        self.0.with(|e| {
            e.iter()
                .find(|e| e.field == field)
                .map(|e| e.message.clone())
        })
    }
    fn has(self, field: &str) -> bool {
        self.0.with(|e| e.iter().any(|e| e.field == field))
    }
    fn clear(self, field: &str) {
        if self
            .0
            .with_untracked(|e| e.iter().any(|e| e.field == field))
        {
            self.0.update(|e| e.retain(|e| e.field != field));
        }
    }
    /// `aria-invalid`
    fn invalid(
        self,
        field: &'static str,
    ) -> impl Fn() -> Option<&'static str> + Copy + Send + Sync + 'static {
        let this = self;
        move || this.has(field).then_some("true")
    }
    /// `aria-describedby`: the field's hint (if any), then its error (while it has one).
    fn described_by(
        self,
        field: &'static str,
        hint: Option<&'static str>,
    ) -> impl Fn() -> Option<String> + Copy + Send + Sync + 'static {
        let this = self;
        move || {
            let ids: Vec<String> = hint
                .map(str::to_owned)
                .into_iter()
                .chain(this.has(field).then(|| error_id(field)))
                .collect();
            (!ids.is_empty()).then(|| ids.join(" "))
        }
    }
    /// The message under a field.
    fn view(self, field: &'static str) -> impl IntoView + use<> {
        let this = self;
        move || {
            this.message(field).map(|m| {
                view! {
                    <p id=error_id(field) class="hoksi-field-error">
                        {m}
                    </p>
                }
            })
        }
    }
}

#[component]
pub fn OrderForm() -> impl IntoView {
    let kind = RwSignal::new(None::<OrderKind>);
    let name = RwSignal::new(String::new());
    let email = RwSignal::new(String::new());
    let phone = RwSignal::new(String::new());
    let needed_by = RwSignal::new(String::new());
    let occasion = RwSignal::new(None::<Occasion>);
    let banner_size = RwSignal::new(None::<BannerSize>);
    let ball_type = RwSignal::new(None::<BallType>);
    let print_tier = RwSignal::new(None::<PrintTier>);
    let buy_ball = RwSignal::new(false);
    let print_material = RwSignal::new(String::new());
    let print_colors = RwSignal::new(vec![String::new()]);
    let design = RwSignal::new(String::new());
    let rush = RwSignal::new(false);
    let delivery = RwSignal::new(None::<Delivery>);
    let address = RwSignal::new(String::new());
    let payment = RwSignal::new(None::<Payment>);
    let photo_permission = RwSignal::new(None::<bool>);
    let unavailable = RwSignal::new(Vec::<String>::new());
    let website = RwSignal::new(String::new());
    let token = RwSignal::new(String::new());

    let prices = crate::prices::use_prices();
    let filaments = crate::filaments::use_filaments();
    // set once the page is live, so the prerendered HTML and the first browser render match
    let today = RwSignal::new(String::new());
    let live = RwSignal::new(false);
    #[cfg(feature = "hydrate")]
    Effect::new(move |_| {
        today.set(local_today());
        live.set(true);
        wasm_bindgen_futures::spawn_local(async move {
            if let Ok(r) = gloo_net::http::Request::get("/api/availability")
                .send()
                .await
                && let Ok(a) = r.json::<orders::api::Availability>().await
            {
                unavailable.try_set(a.unavailable);
            }
        });
    });

    let sending = RwSignal::new(false);
    let errors = Errors(RwSignal::new(Vec::new()));
    let problem = RwSignal::new(None::<Problem>);
    let created = RwSignal::new(None::<orders::api::OrderCreated>);
    let turnstile = TurnstileControl::new();

    let request = move || {
        let kind_now = kind.get_untracked();
        let delivery_now = delivery.get_untracked();
        OrderRequest {
            kind: kind_now,
            name: name.get_untracked().trim().to_owned(),
            email: email.get_untracked().trim().to_owned(),
            phone: phone.get_untracked().trim().to_owned(),
            address: if delivery_now == Some(Delivery::Delivery) {
                address.get_untracked().trim().to_owned()
            } else {
                String::new()
            },
            needed_by: needed_by.get_untracked(),
            occasion: occasion.get_untracked(),
            banner_size: if kind_now == Some(OrderKind::Banner) {
                banner_size.get_untracked()
            } else {
                None
            },
            ball_type: if kind_now == Some(OrderKind::PaintedBall) {
                ball_type.get_untracked()
            } else {
                None
            },
            buy_ball: kind_now == Some(OrderKind::PaintedBall) && buy_ball.get_untracked(),
            print_colors: if kind_now == Some(OrderKind::Print3d) {
                print_colors
                    .get_untracked()
                    .iter()
                    .map(|c| c.trim().to_owned())
                    .filter(|c| !c.is_empty())
                    .collect()
            } else {
                Vec::new()
            },
            print_material: if kind_now == Some(OrderKind::Print3d)
                && filaments.with_untracked(FilamentList::offered)
            {
                print_material.get_untracked()
            } else {
                String::new()
            },
            print_tier: if kind_now == Some(OrderKind::Print3d) {
                print_tier.get_untracked()
            } else {
                None
            },
            print_size: String::new(),
            design: design.get_untracked().trim().to_owned(),
            rush: rush.get_untracked(),
            delivery: delivery_now,
            payment: payment.get_untracked(),
            photo_permission: photo_permission.get_untracked(),
            website: website.get_untracked(),
            turnstile_token: token.get_untracked(),
        }
    };

    // shows field errors in place, in page order, and moves focus to the first
    let show_errors = move |mut list: Vec<FieldError>| {
        list.sort_by_key(|e| {
            FIELD_ORDER
                .iter()
                .position(|f| *f == e.field)
                .unwrap_or(FIELD_ORDER.len())
        });
        let first = list.iter().find_map(|e| target_id(&e.field));
        errors.0.set(list);
        #[cfg(feature = "hydrate")]
        if let Some(id) = first {
            focus_id(id);
        }
        #[cfg(not(feature = "hydrate"))]
        let _ = first;
    };

    let on_submit = move |ev: leptos::ev::SubmitEvent| {
        ev.prevent_default();
        if sending.get_untracked() || !live.get_untracked() {
            return;
        }
        problem.set(None);
        let req = request();
        let today_now = today.get_untracked();
        let mut list = req
            .validate((!today_now.is_empty()).then_some(today_now.as_str()))
            .err()
            .unwrap_or_default();
        if req.kind == Some(OrderKind::Print3d) {
            for e in
                filaments.with_untracked(|f| f.check_choice(&req.print_material, &req.print_colors))
            {
                if !list.iter().any(|l| l.field == e.field) {
                    list.push(e);
                }
            }
        }
        let unavailable = turnstile.state_untracked() == TurnstileState::Unavailable;
        if req.turnstile_token.is_empty() && !unavailable {
            list.push(FieldError {
                field: "turnstile_token".into(),
                message: "Please finish the spam check just above the button.".into(),
            });
        }
        if !list.is_empty() {
            show_errors(list);
            return;
        }
        errors.0.set(Vec::new());
        if unavailable {
            problem.set(Some(Problem::Unavailable));
            return;
        }
        #[cfg(feature = "hydrate")]
        {
            sending.set(true);
            wasm_bindgen_futures::spawn_local(async move {
                let outcome = send(&req).await;
                if sending.try_set(false).is_some() {
                    return; // the form has gone
                }
                match outcome {
                    Outcome::Created(order) => {
                        created.set(Some(order));
                        focus_id("order-done-heading".into());
                        return;
                    }
                    Outcome::Invalid(list) => show_errors(list),
                    Outcome::Problem(p) => problem.set(Some(p)),
                }
                // tokens work once
                token.set(String::new());
                turnstile.reset();
            });
        }
        #[cfg(not(feature = "hydrate"))]
        let _ = req;
    };

    // ---------- pieces ----------

    let text_input = move |field: &'static str,
                           label: &'static str,
                           input_type: &'static str,
                           autocomplete: &'static str,
                           value: RwSignal<String>,
                           hint: Option<(&'static str, &'static str)>,
                           required: bool| {
        let id = target_id(field).unwrap_or_default();
        let for_id = id.clone();
        view! {
            <div class="hoksi-field">
                <label for=for_id class="hoksi-label">
                    {label}
                </label>
                {hint.map(|(hint_id, text)| view! { <p id=hint_id class="hoksi-hint">{text}</p> })}
                <input
                    id=id
                    name=field
                    type=input_type
                    autocomplete=autocomplete
                    required=required
                    maxlength="200"
                    class="hoksi-input"
                    prop:value=move || value.get()
                    on:input=move |ev| {
                        value.set(event_target_value(&ev));
                        errors.clear(field);
                    }
                    aria-invalid=errors.invalid(field)
                    aria-describedby=errors.described_by(field, hint.map(|(id, _)| id))
                />
                {errors.view(field)}
            </div>
        }
    };

    /// A radio group from an enum's values.
    fn radios<T: Copy + PartialEq + Serialize + Send + Sync + 'static>(
        field: &'static str,
        legend: &'static str,
        options: &[T],
        label: fn(T, &PriceList) -> String,
        note: Option<fn(T, &PriceList) -> String>,
        value: RwSignal<Option<T>>,
        errors: Errors,
        class: &'static str,
    ) -> impl IntoView + use<T> {
        let prefix = field_id(field);
        let options: Vec<T> = options.to_vec();
        let prices = crate::prices::use_prices();
        view! {
            <fieldset class="hoksi-field">
                <legend class="hoksi-label">{legend}</legend>
                <div class=class>
                    {options
                        .into_iter()
                        .map(|option| {
                            let id = format!("{prefix}-{}", slug(option));
                            let for_id = id.clone();
                            view! {
                                <label for=for_id class="hoksi-choice">
                                    <input
                                        type="radio"
                                        id=id
                                        name=field
                                        value=slug(option)
                                        required=true
                                        prop:checked=move || value.get() == Some(option)
                                        on:change=move |_| {
                                            value.set(Some(option));
                                            errors.clear(field);
                                        }
                                        aria-invalid=errors.invalid(field)
                                        aria-describedby=errors.described_by(field, None)
                                    />
                                    <span>
                                        <span class="font-bold">{move || label(option, &prices.get())}</span>
                                        {note.map(|note| view! { <span class="block text-sm">{move || note(option, &prices.get())}</span> })}
                                    </span>
                                </label>
                            }
                        })
                        .collect_view()}
                </div>
                {errors.view(field)}
            </fieldset>
        }
    }

    // While no filament is listed: colours in words, one box each.
    let color_text_fields = move || {
        view! {
            <fieldset class="hoksi-field">
                <legend class="hoksi-label">{format!("Colours (up to {MAX_3D_PRINT_COLORS})")}</legend>
                <p id="order-print-colors-hint" class="hoksi-hint">
                    {format!(
                        "One colour per box, for example red or white. Each piece can use up to {MAX_3D_PRINT_COLORS} colours for now.",
                    )}
                </p>
                <div class="grid gap-2 sm:grid-cols-2 mt-1.5">
                    <For
                        each=move || 0..print_colors.with(|c| c.len().max(1))
                        key=|i| *i
                        children=move |i| {
                            let id = format!("order-print-color-{i}");
                            let for_id = id.clone();
                            view! {
                                <div>
                                    <label for=for_id class="text-sm font-semibold">
                                        {format!("Colour {}", i + 1)}
                                    </label>
                                    <input
                                        id=id
                                        type="text"
                                        name="print_colors"
                                        maxlength="40"
                                        class="hoksi-input"
                                        prop:value=move || print_colors.with(|c| c.get(i).cloned().unwrap_or_default())
                                        on:input=move |ev| {
                                            let v = event_target_value(&ev);
                                            print_colors.update(|c| {
                                                if c.len() <= i {
                                                    c.resize(i + 1, String::new());
                                                }
                                                c[i] = v;
                                            });
                                            errors.clear("print_colors");
                                        }
                                        aria-invalid=errors.invalid("print_colors")
                                        aria-describedby=errors.described_by("print_colors", Some("order-print-colors-hint"))
                                    />
                                </div>
                            }
                        }
                    />
                </div>
                {move || {
                    (print_colors.with(|c| c.len().max(1)) < MAX_3D_PRINT_COLORS)
                        .then(|| {
                            view! {
                                <button
                                    type="button"
                                    class="hoksi-button compact mt-3"
                                    on:click=move |_| {
                                        let next = print_colors.with_untracked(|c| c.len().max(1));
                                        print_colors.update(|c| c.resize(next + 1, String::new()));
                                        #[cfg(feature = "hydrate")]
                                        focus_id(format!("order-print-color-{next}"));
                                        #[cfg(not(feature = "hydrate"))]
                                        let _ = next;
                                    }
                                >
                                    "+ add colour"
                                </button>
                            }
                        })
                }}
                {errors.view("print_colors")}
            </fieldset>
        }
    };

    // With filaments listed: pick a type, then up to the limit of its colours in stock.
    let filament_picker = move || {
        view! {
            <fieldset class="hoksi-field">
                <legend class="hoksi-label">"Filament"</legend>
                <p id="order-print-material-hint" class="hoksi-hint">
                    {format!(
                        "What's on hand now, by type. Choose a type, then up to {MAX_3D_PRINT_COLORS} of its colours.",
                    )}
                </p>
                <div class="grid gap-2 sm:grid-cols-2 mt-1.5">
                    {move || {
                        filaments
                            .with(|f| f.types.clone())
                            .into_iter()
                            .enumerate()
                            .map(|(i, t)| {
                                let id = format!("order-print-material-{i}");
                                let for_id = id.clone();
                                let name = t.name.clone();
                                let checked = name.clone();
                                let count = t.colors.len();
                                view! {
                                    <label for=for_id class="hoksi-choice">
                                        <input
                                            type="radio"
                                            id=id
                                            name="print_material"
                                            value=name.clone()
                                            required=true
                                            prop:checked=move || print_material.with(|m| *m == checked)
                                            on:change=move |_| {
                                                print_material.set(name.clone());
                                                print_colors.set(Vec::new());
                                                errors.clear("print_material");
                                                errors.clear("print_colors");
                                            }
                                            aria-invalid=errors.invalid("print_material")
                                            aria-describedby=errors.described_by("print_material", Some("order-print-material-hint"))
                                        />
                                        <span>
                                            <span class="font-bold">{t.name.clone()}</span>
                                            <span class="block text-sm">
                                                {if count == 1 { "1 colour".to_string() } else { format!("{count} colours") }}
                                            </span>
                                            <span class="filament-swatches" aria-hidden="true">
                                                {t.colors
                                                    .iter()
                                                    .map(|c| view! { <span class="filament-swatch" style=swatch_style(&c.hex) title=c.name.clone()></span> })
                                                    .collect_view()}
                                            </span>
                                        </span>
                                    </label>
                                }
                            })
                            .collect_view()
                    }}
                </div>
                {errors.view("print_material")}
            </fieldset>
            {move || {
                let chosen = print_material.get();
                let t = filaments.with(|f| f.find(&chosen).cloned())?;
                let ticked = move || print_colors.with(|v| v.iter().filter(|c| !c.trim().is_empty()).count());
                Some(view! {
                    <fieldset class="hoksi-field">
                        <legend class="hoksi-label">
                            {format!("{} colours (up to {MAX_3D_PRINT_COLORS})", t.name)}
                        </legend>
                        <div class="grid gap-2 sm:grid-cols-2 mt-1.5">
                            {t.colors
                                .iter()
                                .enumerate()
                                .map(|(j, c)| {
                                    let id = format!("order-print-color-{j}");
                                    let for_id = id.clone();
                                    let name = c.name.clone();
                                    let on = name.clone();
                                    let is_on = move || print_colors.with(|v| v.contains(&on));
                                    let is_on2 = is_on.clone();
                                    view! {
                                        <label for=for_id class="hoksi-choice items-center">
                                            <input
                                                type="checkbox"
                                                id=id
                                                name="print_colors"
                                                value=name.clone()
                                                prop:checked=is_on
                                                prop:disabled=move || !is_on2() && !can_add_color(ticked())
                                                on:change=move |ev| {
                                                    let tick = event_target_checked(&ev);
                                                    print_colors.update(|v| {
                                                        v.retain(|x| !x.trim().is_empty() && *x != name);
                                                        if tick {
                                                            v.push(name.clone());
                                                        }
                                                    });
                                                    errors.clear("print_colors");
                                                }
                                                aria-invalid=errors.invalid("print_colors")
                                                aria-describedby=errors.described_by("print_colors", None)
                                            />
                                            <span class="filament-swatch" style=swatch_style(&c.hex) aria-hidden="true"></span>
                                            <span class="font-bold">{c.name.clone()}</span>
                                        </label>
                                    }
                                })
                                .collect_view()}
                        </div>
                        {errors.view("print_colors")}
                    </fieldset>
                })
            }}
        }
    };

    let kind_fields = move || {
        match kind.get() {
        // A custom request is described in the design field below.
        None | Some(OrderKind::Custom) => ().into_any(),
        Some(OrderKind::Banner) => view! {
            {radios(
                "banner_size",
                "Banner size",
                &BannerSize::ALL,
                |s, p| format!("{} · {} · {}", s.code(), s.dimensions(), price_label(p.banner(s))),
                None,
                banner_size,
                errors,
                "grid gap-2 sm:grid-cols-2 mt-1.5",
            )}
            <p class="hoksi-hint">
                {move || format!("Add-on: {} {}.", ADD_ONS[1].label, (ADD_ONS[1].price)(&prices.get()))}
            </p>
        }
        .into_any(),
        Some(OrderKind::PaintedBall) => view! {
            {radios(
                "ball_type",
                "Kind of ball",
                &BallType::ALL,
                |b, _| b.label().to_owned(),
                None,
                ball_type,
                errors,
                "grid gap-2 sm:grid-cols-2 mt-1.5",
            )}
            <div class="hoksi-field">
                <label for="order-buy-ball" class="hoksi-check">
                    <input
                        type="checkbox"
                        id="order-buy-ball"
                        name="buy_ball"
                        aria-describedby="order-buy-ball-hint"
                        prop:checked=move || buy_ball.get()
                        on:change=move |ev| buy_ball.set(event_target_checked(&ev))
                    />
                    <span class="font-bold">"Buy the ball for me"</span>
                </label>
                <p id="order-buy-ball-hint" class="hoksi-hint">
                    "Leave this unticked if you'll bring your own ball."
                </p>
            </div>
        }
        .into_any(),
        Some(OrderKind::Print3d) => view! {
            {radios(
                "print_tier",
                "Ornament or custom piece?",
                &PrintTier::ALL,
                |t, _| t.label().to_owned(),
                Some(|t, p| t.summary(p)),
                print_tier,
                errors,
                "grid gap-2 sm:grid-cols-2 mt-1.5",
            )}
            {move || {
                if filaments.with(FilamentList::offered) {
                    filament_picker().into_any()
                } else {
                    color_text_fields().into_any()
                }
            }}
        }
        .into_any(),
    }
    };

    // a nudge when the chosen date is sooner than the standard turnaround
    let rush_nudge = move || {
        let soon = days_between(&today.get(), &needed_by.get())
            .is_some_and(|d| (0..i64::from(RUSH_DAYS)).contains(&d));
        (soon && !rush.get()).then(|| {
            view! {
                <p class="hoksi-hint font-bold">
                    {"That date is less than a week away, so please tick rush order.".to_string()}
                </p>
            }
        })
    };

    let problem_view = move || {
        problem.get().map(|p| {
            let email_too = matches!(p, Problem::Failed | Problem::Unavailable | Problem::Rejected(_));
            let text = match p {
                Problem::Spam => "The spam check didn't go through. Please try again.".to_owned(),
                Problem::TooMany => {
                    "There have been too many requests from your connection. Please try again later.".to_owned()
                }
                Problem::Rejected(message) => message,
                Problem::Failed => "Sorry, your request couldn't be sent.".to_owned(),
                Problem::Unavailable => "The order form can't be sent right now.".to_owned(),
            };
            view! {
                <p class="hoksi-alert">
                    {text}
                    {email_too
                        .then(|| {
                            view! {
                                " Please try again later, or email your request to "
                                <MailLink class="font-semibold underline underline-offset-2" />
                                "."
                            }
                        })}
                </p>
            }
        })
    };

    let summary = move || {
        errors.0.with(|list| {
            (!list.is_empty()).then(|| {
                let items = list
                    .iter()
                    .map(|e| {
                        let message = e.message.clone();
                        match target_id(&e.field) {
                            Some(id) => view! {
                                <li>
                                    <a href=format!("#{id}") class="underline underline-offset-2">
                                        {message}
                                    </a>
                                </li>
                            }
                            .into_any(),
                            None => view! { <li>{message}</li> }.into_any(),
                        }
                    })
                    .collect_view();
                let count = list.len();
                view! {
                    <div class="hoksi-alert">
                        <p class="font-black">
                            {if count == 1 {
                                "Please fix 1 thing before sending:".to_owned()
                            } else {
                                format!("Please fix {count} things before sending:")
                            }}
                        </p>
                        <ul class="mt-2 list-disc space-y-1 pl-5">{items}</ul>
                    </div>
                }
            })
        })
    };

    let form = move || {
        view! {
            <form class="hoksi-card hoksi-form p-5 md:p-8" method="post" novalidate=true on:submit=on_submit>
                <div role="alert">{summary}</div>

                {radios(
                    "kind",
                    "What would you like?",
                    &OrderKind::ALL,
                    |k, _| k.label().to_owned(),
                    Some(kind_note),
                    kind,
                    errors,
                    "grid gap-2 sm:grid-cols-2 lg:grid-cols-4 mt-1.5",
                )}

                {text_input("name", "Your name", "text", "name", name, None, true)}
                {text_input(
                    "email",
                    "Email",
                    "email",
                    "email",
                    email,
                    Some(("order-email-hint", "Hoksi Haus replies here about your order.")),
                    true,
                )}
                {text_input(
                    "phone",
                    "Phone (optional)",
                    "tel",
                    "tel",
                    phone,
                    Some(("order-phone-hint", "Only used for questions about delivery.")),
                    false,
                )}

                <div class="hoksi-field">
                    <p id="order-needed-by-label" class="hoksi-label">
                        "Date you need it by"
                    </p>
                    <p id="order-needed-by-hint" class="hoksi-hint">
                        "Hoksi Haus takes one order per day, so booked days can't be picked."
                    </p>
                    <DayPicker
                        id="order-needed-by"
                        value=needed_by
                        today=today
                        unavailable=unavailable
                        on_pick=move |d: String| {
                            needed_by.set(d);
                            errors.clear("needed_by");
                        }
                        invalid=Signal::derive(move || errors.has("needed_by"))
                        described_by=Signal::derive(errors.described_by("needed_by", Some("order-needed-by-hint")))
                    />
                    {errors.view("needed_by")}
                </div>

                <div class="hoksi-field">
                    <label for="order-occasion" class="hoksi-label">
                        "What's the occasion?"
                    </label>
                    <select
                        id="order-occasion"
                        name="occasion"
                        required=true
                        class="hoksi-input"
                        on:change=move |ev| {
                            let v = event_target_value(&ev);
                            occasion.set(Occasion::ALL.into_iter().find(|o| slug(*o) == v));
                            errors.clear("occasion");
                        }
                        aria-invalid=errors.invalid("occasion")
                        aria-describedby=errors.described_by("occasion", None)
                    >
                        <option value="" prop:selected=move || occasion.get().is_none()>
                            "Choose one"
                        </option>
                        {Occasion::ALL
                            .into_iter()
                            .map(|o| {
                                view! {
                                    <option value=slug(o) prop:selected=move || occasion.get() == Some(o)>
                                        {o.label()}
                                    </option>
                                }
                            })
                            .collect_view()}
                    </select>
                    {errors.view("occasion")}
                </div>

                {kind_fields}

                <div class="hoksi-field">
                    <label for="order-design" class="hoksi-label">
                        {move || {
                            if kind.get() == Some(OrderKind::Custom) {
                                "Describe what you'd like made"
                            } else {
                                "Describe your design"
                            }
                        }}
                    </label>
                    <p id="order-design-hint" class="hoksi-hint">
                        {move || {
                            if kind.get() == Some(OrderKind::Custom) {
                                "What it is and what it's for, roughly how big, where it will stand or hang, and the colours, names and wording. For example: a foam-board photo backdrop for a birthday, about 2 × 1.5 m. A link to a picture you like helps too."
                            } else {
                                "Themes, colours, characters, names and wording: anything that helps."
                            }
                        }}
                    </p>
                    <textarea
                        id="order-design"
                        name="design"
                        rows="5"
                        maxlength="4000"
                        required=true
                        class="hoksi-input"
                        prop:value=move || design.get()
                        on:input=move |ev| {
                            design.set(event_target_value(&ev));
                            errors.clear("design");
                        }
                        aria-invalid=errors.invalid("design")
                        aria-describedby=errors.described_by("design", Some("order-design-hint"))
                    ></textarea>
                    {errors.view("design")}
                </div>

                <div class="hoksi-field">
                    <label for="order-rush" class="hoksi-check">
                        <input
                            type="checkbox"
                            id="order-rush"
                            name="rush"
                            aria-describedby="order-rush-hint"
                            prop:checked=move || rush.get()
                            on:change=move |ev| rush.set(event_target_checked(&ev))
                        />
                        <span class="font-bold">"Rush order"</span>
                    </label>
                    <p id="order-rush-hint" class="hoksi-hint">
                        {move || format!(
                            "Need it in less than a week? That's a rush order. If Hoksi Haus can take it on, a {} rush fee is added.",
                            price_label(prices.get().rush_fee_cents),
                        )}
                    </p>
                    {rush_nudge}
                </div>

                {radios(
                    "delivery",
                    "Pick up or delivery?",
                    &Delivery::ALL,
                    |d, _| d.label().to_owned(),
                    None,
                    delivery,
                    errors,
                    "grid gap-2 mt-1.5",
                )}
                {move || {
                    (delivery.get() == Some(Delivery::Delivery))
                        .then(|| {
                            view! {
                                <div class="hoksi-field">
                                    <label for="order-address" class="hoksi-label">
                                        "Delivery address"
                                    </label>
                                    <textarea
                                        id="order-address"
                                        name="address"
                                        rows="3"
                                        maxlength="500"
                                        autocomplete="street-address"
                                        required=true
                                        class="hoksi-input"
                                        prop:value=move || address.get()
                                        on:input=move |ev| {
                                            address.set(event_target_value(&ev));
                                            errors.clear("address");
                                        }
                                        aria-invalid=errors.invalid("address")
                                        aria-describedby=errors.described_by("address", None)
                                    ></textarea>
                                    {errors.view("address")}
                                </div>
                            }
                        })
                }}

                {radios(
                    "payment",
                    "How would you like to pay?",
                    &Payment::ALL,
                    |p, _| p.label().to_owned(),
                    None,
                    payment,
                    errors,
                    "grid gap-2 mt-1.5",
                )}

                <fieldset class="hoksi-field">
                    <legend class="hoksi-label">"Photos for social media"</legend>
                    <div class="grid gap-2 mt-1.5">
                        {[(true, "yes", orders::agreement::PHOTO_YES), (false, "no", orders::agreement::PHOTO_NO)]
                            .into_iter()
                            .map(|(v, slug, text)| {
                                let id = format!("order-photo-permission-{slug}");
                                let for_id = id.clone();
                                view! {
                                    <label for=for_id class="hoksi-choice">
                                        <input
                                            type="radio"
                                            id=id
                                            name="photo_permission"
                                            value=slug
                                            required=true
                                            prop:checked=move || photo_permission.get() == Some(v)
                                            on:change=move |_| {
                                                photo_permission.set(Some(v));
                                                errors.clear("photo_permission");
                                            }
                                            aria-invalid=errors.invalid("photo_permission")
                                            aria-describedby=errors.described_by("photo_permission", None)
                                        />
                                        <span>{text}</span>
                                    </label>
                                }
                            })
                            .collect_view()}
                    </div>
                    {errors.view("photo_permission")}
                </fieldset>

                <div class="hoksi-field hoksi-notice">
                    <p class="font-bold">{orders::agreement::CANCELLATION_TITLE}</p>
                    <p class="text-sm">{orders::agreement::CANCELLATION}</p>
                </div>

                // real visitors never see or fill this in; bots do
                <div class="hoksi-hp" aria-hidden="true">
                    <label for="order-website">"Website (leave this empty)"</label>
                    <input
                        id="order-website"
                        name="website"
                        type="text"
                        tabindex="-1"
                        autocomplete="off"
                        aria-hidden="true"
                        prop:value=move || website.get()
                        on:input=move |ev| website.set(event_target_value(&ev))
                    />
                </div>

                <div id="order-turnstile" tabindex="-1" class="hoksi-field">
                    <Turnstile
                        action=orders::turnstile_action::ORDER
                        control=turnstile
                        on_token=move |t: String| {
                            if !t.is_empty() {
                                errors.clear("turnstile_token");
                            }
                            token.set(t);
                        }
                        fallback=|| {
                            view! {
                                <p class="hoksi-alert">
                                    "The order form can't be sent right now. Please email your request to "
                                    <MailLink class="font-semibold underline underline-offset-2" />
                                    " instead."
                                </p>
                            }
                        }
                    />
                    {errors.view("turnstile_token")}
                </div>

                <div role="alert">{problem_view}</div>

                <div class="mt-6 flex flex-col items-start gap-3">
                    <button
                        type="submit"
                        class="hoksi-button"
                        disabled=move || !live.get() || sending.get()
                        aria-disabled=move || sending.get().then_some("true")
                    >
                        {move || if sending.get() { "sending…" } else { "send request" }}
                    </button>
                    <p class="text-sm">
                        "Sending this doesn't reserve a date: Hoksi Haus confirms by email."
                    </p>
                </div>
            </form>
        }
    };

    let done = move |order: orders::api::OrderCreated| {
        let path = status_path(&order.status_token);
        let full = format!("{}{path}", site_origin());
        view! {
            <div class="hoksi-card p-5 md:p-8">
                <h3 id="order-done-heading" tabindex="-1" class="text-xl font-black lowercase">
                    "request sent, thank you!"
                </h3>
                <p class="mt-3">
                    "Your order number is " <strong class="font-black">{order.order_number}</strong> "."
                    " Hoksi Haus replies by email about the design, price and availability. Your order is confirmed then."
                </p>
                <p class="mt-4 font-bold">
                    "Keep this link: it's how you check your order's status and see proofs of your design."
                </p>
                <p class="mt-2 break-all">
                    // a full page load, so the status page always reads the link fresh
                    <a href=path rel="external" class="font-semibold underline underline-offset-2">
                        {full}
                    </a>
                </p>
                <p class="mt-4 text-sm">
                    "Lost it? You can also look up your order on the "
                    <a href="/hoksi-haus/order-status" rel="external" class="font-semibold underline underline-offset-2">
                        "order status page"
                    </a>  " with your email address."
                </p>
            </div>
        }
    };

    move || match created.get() {
        Some(order) => done(order).into_any(),
        None => form().into_any(),
    }
}
