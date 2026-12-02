//! The media / brand collaboration inquiry form on /collaborate. It sends an [`InquiryRequest`]
//! to `POST /api/inquiries`, after running the same [`InquiryRequest::validate`] the Worker
//! runs, and shows the reference it gets back. Built like the Hoksi Haus order form
//! (`order_form.rs`): per-field errors from either side, an error summary, a honeypot and
//! Turnstile. Nothing here takes payments.

use crate::components::turnstile::{Turnstile, TurnstileControl, TurnstileState};
use crate::pages::home::INSTAGRAM_URL;
use leptos::prelude::*;
use orders::api::{InquiryCreated, InquiryRequest, MAX_INQUIRY_MESSAGE_CHARS};
use orders::form::FieldError;

/// Fields in the order they appear, for the error summary and for focusing the first problem.
const FIELD_ORDER: [&str; 8] = [
    "name",
    "email",
    "company",
    "website",
    "budget",
    "timeline",
    "message",
    "turnstile_token",
];

/// The element a field's error points at (and that gets focus).
fn target_id(field: &str) -> Option<String> {
    FIELD_ORDER.contains(&field).then(|| field_id(field))
}

/// A field's id, e.g. "inquiry-company".
fn field_id(field: &str) -> String {
    format!("inquiry-{}", field.replace('_', "-"))
}

fn error_id(field: &str) -> String {
    format!("{}-error", field_id(field))
}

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
    Created(InquiryCreated),
    Invalid(Vec<FieldError>),
    Problem(Problem),
}

#[cfg(feature = "hydrate")]
async fn send(request: &InquiryRequest) -> Outcome {
    use gloo_net::http::Request;
    use orders::api::ApiError;
    let Ok(req) = Request::post("/api/inquiries").json(request) else {
        return Outcome::Problem(Problem::Failed);
    };
    let Ok(resp) = req.send().await else {
        return Outcome::Problem(Problem::Failed);
    };
    match resp.status() {
        201 | 200 => match resp.json::<InquiryCreated>().await {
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
        move || self.has(field).then_some("true")
    }
    /// `aria-describedby`: the field's hint (if any), then its error (while it has one).
    fn described_by(
        self,
        field: &'static str,
        hint: Option<&'static str>,
    ) -> impl Fn() -> Option<String> + Copy + Send + Sync + 'static {
        move || {
            let ids: Vec<String> = hint
                .map(str::to_owned)
                .into_iter()
                .chain(self.has(field).then(|| error_id(field)))
                .collect();
            (!ids.is_empty()).then(|| ids.join(" "))
        }
    }
    /// The message under a field.
    fn view(self, field: &'static str) -> impl IntoView + use<> {
        move || {
            self.message(field).map(|m| {
                view! { <p id=error_id(field) class="creator-field-error">{m}</p> }
            })
        }
    }
}

#[component]
pub fn InquiryForm() -> impl IntoView {
    let name = RwSignal::new(String::new());
    let email = RwSignal::new(String::new());
    let company = RwSignal::new(String::new());
    let website = RwSignal::new(String::new());
    let budget = RwSignal::new(String::new());
    let timeline = RwSignal::new(String::new());
    let message = RwSignal::new(String::new());
    let honeypot = RwSignal::new(String::new());
    let token = RwSignal::new(String::new());

    // set once the page is live, so the prerendered HTML and the first browser render match
    let live = RwSignal::new(false);
    #[cfg(feature = "hydrate")]
    Effect::new(move |_| live.set(true));

    let sending = RwSignal::new(false);
    let errors = Errors(RwSignal::new(Vec::new()));
    let problem = RwSignal::new(None::<Problem>);
    let created = RwSignal::new(None::<InquiryCreated>);
    let turnstile = TurnstileControl::new();

    let request = move || InquiryRequest {
        name: name.get_untracked().trim().to_owned(),
        email: email.get_untracked().trim().to_owned(),
        company: company.get_untracked().trim().to_owned(),
        website: website.get_untracked().trim().to_owned(),
        budget: budget.get_untracked().trim().to_owned(),
        timeline: timeline.get_untracked().trim().to_owned(),
        message: message.get_untracked().trim().to_owned(),
        honeypot: honeypot.get_untracked(),
        turnstile_token: token.get_untracked(),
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
        // a bot filled in the hidden field: let the Worker answer it as it does
        let mut list = if req.honeypot.trim().is_empty() {
            req.validate()
        } else {
            Vec::new()
        };
        let unavailable = turnstile.state_untracked() == TurnstileState::Unavailable;
        if req.turnstile_token.is_empty() && !unavailable && req.honeypot.trim().is_empty() {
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
                    Outcome::Created(c) => {
                        created.set(Some(c));
                        focus_id("inquiry-done-heading".into());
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

    let label_text = move |label: &'static str, required: bool| {
        view! {
            {label}
            {(!required).then(|| view! { <span class="creator-optional">" (optional)"</span> })}
        }
    };

    let text_input = move |field: &'static str,
                           label: &'static str,
                           input_type: &'static str,
                           autocomplete: &'static str,
                           value: RwSignal<String>,
                           hint: Option<(&'static str, &'static str)>,
                           required: bool| {
        let id = field_id(field);
        let for_id = id.clone();
        view! {
            <div class="creator-field">
                <label for=for_id class="creator-label">{label_text(label, required)}</label>
                {hint.map(|(hint_id, text)| view! { <p id=hint_id class="creator-hint">{text}</p> })}
                <input
                    id=id
                    name=field
                    type=input_type
                    autocomplete=autocomplete
                    required=required
                    maxlength="200"
                    class="creator-input"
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
        .into_any()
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
                                    <a href=format!("#{id}") class="underline underline-offset-2">{message}</a>
                                </li>
                            }
                            .into_any(),
                            None => view! { <li>{message}</li> }.into_any(),
                        }
                    })
                    .collect_view();
                let count = list.len();
                view! {
                    <div class="creator-alert">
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

    let instagram_too = || {
        view! {
            " Please try again later, or message Alice on "
            <a href=INSTAGRAM_URL target="_blank" rel="noopener noreferrer" class="font-semibold underline underline-offset-2">
                "Instagram"
            </a>
            "."
        }
    };

    let problem_view = move || {
        problem.get().map(|p| {
            let try_later = matches!(p, Problem::Failed | Problem::Unavailable | Problem::Rejected(_));
            let text = match p {
                Problem::Spam => "The spam check didn't go through. Please try again.".to_owned(),
                Problem::TooMany => {
                    "There have been too many inquiries from your connection. Please try again later.".to_owned()
                }
                Problem::Rejected(message) => message,
                Problem::Failed => "Sorry, your inquiry couldn't be sent.".to_owned(),
                Problem::Unavailable => "The inquiry form can't be sent right now.".to_owned(),
            };
            view! { <p class="creator-alert">{text} {try_later.then(instagram_too)}</p> }
        })
    };

    let message_count = move || message.with(|m| m.trim().chars().count());

    let form = move || {
        view! {
            <form class="creator-card creator-form p-5 md:p-8" method="post" novalidate=true on:submit=on_submit>
                <div role="alert">{summary}</div>

                <div class="grid gap-5 sm:grid-cols-2">
                    {text_input("name", "Your name", "text", "name", name, None, true)}
                    {text_input("email", "Email", "email", "email", email, None, true)}
                    {text_input("company", "Company or brand", "text", "organization", company, None, true)}
                    {text_input("website", "Website", "url", "url", website, None, false)}
                    {text_input(
                        "budget",
                        "Budget",
                        "text",
                        "off",
                        budget,
                        Some(("inquiry-budget-hint", "A range is fine.")),
                        false,
                    )}
                    {text_input(
                        "timeline",
                        "Timeline",
                        "text",
                        "off",
                        timeline,
                        Some(("inquiry-timeline-hint", "For example, when the content should go live.")),
                        false,
                    )}
                </div>

                <div class="creator-field">
                    <label for="inquiry-message" class="creator-label">"About the collaboration"</label>
                    <p id="inquiry-message-hint" class="creator-hint">
                        "What you have in mind: the product or campaign, the platforms and the kind of content."
                    </p>
                    <textarea
                        id="inquiry-message"
                        name="message"
                        rows="7"
                        required=true
                        class="creator-input"
                        prop:value=move || message.get()
                        on:input=move |ev| {
                            message.set(event_target_value(&ev));
                            errors.clear("message");
                        }
                        aria-invalid=errors.invalid("message")
                        aria-describedby=errors.described_by("message", Some("inquiry-message-hint"))
                    ></textarea>
                    <p class=move || {
                        if message_count() > MAX_INQUIRY_MESSAGE_CHARS {
                            "creator-hint text-right font-bold"
                        } else {
                            "creator-hint text-right"
                        }
                    }>
                        {move || format!("{} / {MAX_INQUIRY_MESSAGE_CHARS}", message_count())}
                    </p>
                    {errors.view("message")}
                </div>

                // real visitors never see or fill this in; bots do
                <div class="creator-hp" aria-hidden="true">
                    <label for="inquiry-hp">"Leave this empty"</label>
                    <input
                        id="inquiry-hp"
                        name="hp"
                        type="text"
                        tabindex="-1"
                        autocomplete="off"
                        aria-hidden="true"
                        prop:value=move || honeypot.get()
                        on:input=move |ev| honeypot.set(event_target_value(&ev))
                    />
                </div>

                <div id="inquiry-turnstile-token" tabindex="-1" class="creator-field">
                    <Turnstile
                        control=turnstile
                        on_token=move |t: String| {
                            if !t.is_empty() {
                                errors.clear("turnstile_token");
                            }
                            token.set(t);
                        }
                        fallback=move || {
                            view! {
                                <p class="creator-alert">
                                    "The inquiry form can't be sent right now."
                                    {instagram_too()}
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
                        class="creator-button"
                        disabled=move || !live.get() || sending.get()
                        aria-disabled=move || sending.get().then_some("true")
                    >
                        {move || if sending.get() { "sending…" } else { "send inquiry" }}
                    </button>
                    <p class="text-sm">
                        "What you send is used only to reply to your inquiry. "
                        <a href="/privacy" class="font-semibold underline underline-offset-2">"Privacy"</a>
                    </p>
                </div>
            </form>
        }
    };

    let done = move |c: InquiryCreated| {
        view! {
            <div class="creator-card p-5 md:p-8">
                <h3 id="inquiry-done-heading" tabindex="-1" class="text-xl font-black lowercase text-[#352f47]">
                    "inquiry sent, thank you!"
                </h3>
                <p class="mt-3">
                    "Your reference is " <strong class="font-black">{c.reference}</strong> "."
                    " Alice replies by email. Please mention the reference if you write again."
                </p>
                <p class="mt-4">
                    "In the meantime, have a look at the "
                    <a href="/media-kit" class="font-semibold underline underline-offset-2">"media kit"</a> "."
                </p>
            </div>
        }
    };

    move || match created.get() {
        Some(c) => done(c).into_any(),
        None => form().into_any(),
    }
}
