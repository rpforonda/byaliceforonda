//! /hoksi-haus, the hand-painted banner studio. The old SvelteKit site linked to a Google Form;
//! here that is the on-site [`OrderForm`] in the `#order` section.

use crate::components::mail_link::MailLink;
use crate::components::order_form::OrderForm;
use crate::hoksi::{ADD_ONS, TURNAROUND_DAYS, photo_id, photo_ratio, photo_src, use_gallery};
use crate::seo::{HOKSI_HAUS_OG_IMAGE, PageMeta, use_title};
use leptos::prelude::*;
use orders::MAX_3D_PRINT_COLORS;
use orders::api::GalleryPhoto;
use orders::api::price_label;
use orders::form::{BannerSize, PrintTier};

pub fn meta() -> PageMeta {
    PageMeta::new(
        "/hoksi-haus",
        "Hoksi Haus | Custom Hand-Painted Banners, Painted Balls & 3D Prints",
        "Custom art to order: hand-painted banners for every kind of celebration in five sizes, hand-painted balls, 3D printed ornaments and custom pieces, and other custom artwork such as photo backdrops. Request yours with the order form on this page.",
    )
    .image(&HOKSI_HAUS_OG_IMAGE)
}

#[component]
pub fn Page() -> impl IntoView {
    use_title(&meta());
    let prices = crate::prices::use_prices();
    let gallery = use_gallery();

    view! {
        <section class="text-[#3c1f08]">
            <div class="page-shell flex flex-col items-center py-12 text-center md:py-16">
                <h1>
                    <img
                        src="/assets/hoksi/hoksi-haus-logo.svg"
                        alt="Hoksi Haus"
                        width="268"
                        height="220"
                        class="h-auto w-48 md:w-60"
                        fetchpriority="high"
                    />
                </h1>
                <p class="fluid-text-lg-xl mt-6 max-w-xl text-lg font-semibold md:text-xl">
                    "Custom hand-painted banners, painted balls, 3D prints and other custom artwork for birthdays, holidays, graduations, teams and every kind of celebration."
                </p>
                <div class="mt-6 flex flex-wrap justify-center gap-3">
                    <a href="#how-to-order" class="hoksi-button">"how to order"</a>
                    <a href="/hoksi-haus/order-status" rel="external" class="hoksi-button">"order status"</a>
                </div>
            </div>
        </section>

        <section aria-labelledby="gallery-heading" class="text-[#3c1f08]">
            <div class="page-shell py-8">
                <h2
                    id="gallery-heading"
                    class="fluid-text-2xl-3xl text-center text-2xl font-black lowercase tracking-[0.04em] md:text-3xl"
                >
                    "recent work"
                </h2>
                {move || {
                    let photos = gallery.get();
                    if photos.is_empty() {
                        view! {
                            <p class="hoksi-card mx-auto mt-6 max-w-md px-6 py-8 text-center">
                                "Photos of recent work are coming soon."
                            </p>
                        }
                            .into_any()
                    } else {
                        view! { <Carousel photos /> }.into_any()
                    }
                }}
            </div>
        </section>

        <section aria-labelledby="prices-heading" class="text-[#3c1f08]">
            <div class="page-shell py-8">
                <h2
                    id="prices-heading"
                    class="fluid-text-2xl-3xl text-center text-2xl font-black lowercase tracking-[0.04em] md:text-3xl"
                >
                    "sizes & prices"
                </h2>
                <div class="hoksi-card mx-auto mt-6 max-w-lg p-5 md:p-6">
                    <table class="w-full text-left">
                        <caption class="sr-only">"Banner sizes and prices"</caption>
                        <thead>
                            <tr class="border-b-2 border-[#3c1f08]/25 text-xs uppercase tracking-[0.12em]">
                                <th scope="col" class="pb-2">"size"</th>
                                <th scope="col" class="pb-2">"dimensions"</th>
                                <th scope="col" class="pb-2 text-right">"price"</th>
                            </tr>
                        </thead>
                        <tbody>
                            {BannerSize::ALL
                                .into_iter()
                                .map(|size| {
                                    view! {
                                        <tr class="border-b border-[#3c1f08]/15 last:border-0">
                                            <th scope="row" class="py-2.5 font-black">{size.code()}</th>
                                            <td class="py-2.5">{size.dimensions()}</td>
                                            <td class="py-2.5 text-right font-bold">{move || price_label(prices.get().banner(size))}</td>
                                        </tr>
                                    }
                                })
                                .collect_view()}
                        </tbody>
                    </table>

                    <h3 class="mt-6 text-lg font-black lowercase">"add-ons"</h3>
                    <ul class="mt-2 space-y-2">
                        {ADD_ONS
                            .iter()
                            .map(|add_on| {
                                let price = add_on.price;
                                view! {
                                    <li class="flex justify-between gap-4">
                                        <span>{add_on.label}</span>
                                        <span class="whitespace-nowrap font-bold">{move || (price)(&prices.get())}</span>
                                    </li>
                                }
                            })
                            .collect_view()}
                    </ul>

                    <p class="mt-6 border-t-2 border-[#3c1f08]/25 pt-4 font-semibold">
                        {format!("Standard turnaround is {TURNAROUND_DAYS} days.")}
                    </p>
                </div>

                <div class="hoksi-card mx-auto mt-6 max-w-lg p-5 md:p-6">
                    <h3 class="text-lg font-black lowercase">"painted balls"</h3>
                    <p class="mt-1">
                        "Volleyballs, footballs, basketballs and more, painted by hand with names, numbers and team colours. Bring your own ball or ask Hoksi Haus to buy one for you."
                    </p>
                    <p class="mt-5 border-t-2 border-[#3c1f08]/25 pt-4 font-semibold">
                        {move || match prices.get().ball_from_cents {
                            Some(c) => format!(
                                "From {}. The final price is confirmed by email after your request.",
                                price_label(c),
                            ),
                            None => "Prices for balls are confirmed by email after your request.".to_owned(),
                        }}
                    </p>
                </div>

                <div class="hoksi-card mx-auto mt-6 max-w-lg p-5 md:p-6">
                    <h3 class="text-lg font-black lowercase">
                        "3D prints "
                        <span class="hoksi-badge">"new"</span>
                    </h3>
                    <p class="mt-1">
                        {format!(
                            "Ornaments from Hoksi Haus templates, or a custom piece designed from your idea. Up to {MAX_3D_PRINT_COLORS} colours, in PETG, PLA or TPU.",
                        )}
                    </p>
                    <table class="mt-4 w-full text-left">
                        <caption class="sr-only">"Custom 3D print sizes and design fees"</caption>
                        <thead>
                            <tr class="border-b-2 border-[#3c1f08]/25 text-xs uppercase tracking-[0.12em]">
                                <th scope="col" class="pb-2">"size"</th>
                                <th scope="col" class="pb-2">"up to"</th>
                                <th scope="col" class="pb-2 text-right">"design fee"</th>
                            </tr>
                        </thead>
                        <tbody>
                            {PrintTier::CUSTOM
                                .iter()
                                .map(|&t| {
                                    let name = t.label().split(' ').next().unwrap_or_default();
                                    view! {
                                        <tr class="border-b border-[#3c1f08]/15 last:border-0">
                                            <th scope="row" class="py-2.5 font-black">{name}</th>
                                            <td class="py-2.5">
                                                {t.max_size()}
                                                <span class="block text-sm">
                                                    {format!("{} h printing", t.max_hours())}
                                                </span>
                                            </td>
                                            <td class="py-2.5 text-right font-bold">
                                                {move || t.design_fee(&prices.get()).unwrap_or_default()}
                                            </td>
                                        </tr>
                                    }
                                })
                                .collect_view()}
                        </tbody>
                    </table>
                    <ol class="mt-4 list-decimal space-y-1 pl-5">
                        <li>"Send your idea, the size and the colours with the order form."</li>
                        <li>"Hoksi Haus replies with a quote: the design fee plus the print cost (material and printing time)."</li>
                        <li>"Once you accept, the piece is designed and you check it as a 3D proof in your browser, with two rounds of changes included."</li>
                        <li>"The price is then fixed and the invoice is emailed."</li>
                    </ol>
                    <p class="mt-5 border-t-2 border-[#3c1f08]/25 pt-4 font-semibold">
                        {move || {
                            let p = prices.get();
                            let ornaments = match p.ornament_from_cents {
                                Some(c) => format!("Ornaments start at {}.", price_label(c)),
                                None => "Ornament prices are confirmed by email after your request.".to_owned(),
                            };
                            format!(
                                "Reorders of the same design skip the design fee. The minimum order is {}. {ornaments}",
                                price_label(p.print_minimum_cents),
                            )
                        }}
                    </p>
                </div>

                <div class="hoksi-card mx-auto mt-6 max-w-lg p-5 md:p-6">
                    <h3 class="text-lg font-black lowercase">"other custom artwork"</h3>
                    <p class="mt-1">
                        "Other custom artwork, like a foam-board photo backdrop for a party or a sign for an event. Choose \"Custom artwork\" on the order form and describe what you'd like made."
                    </p>
                    <p class="mt-5 border-t-2 border-[#3c1f08]/25 pt-4 font-semibold">
                        "The price is quoted by email after your request."
                    </p>
                </div>
            </div>
        </section>

        <section id="how-to-order" aria-labelledby="order-heading" class="scroll-mt-6 text-[#3c1f08] md:scroll-mt-[156px]">
            <div class="page-shell pt-8 pb-16 md:pb-20">
                <h2
                    id="order-heading"
                    class="fluid-text-2xl-3xl text-center text-2xl font-black lowercase tracking-[0.04em] md:text-3xl"
                >
                    "how to order"
                </h2>
                <ol class="mx-auto mt-6 grid max-w-4xl gap-4 md:grid-cols-3">
                    <li class="hoksi-card p-5">
                        <span class="hoksi-step" aria-hidden="true">
                            <span class="trim-text">"1"</span>
                        </span>
                        <h3 class="mt-3 text-lg font-black lowercase">"send a request"</h3>
                        <p class="mt-1">
                            "Fill in the "
                            <a href="#order" class="font-semibold underline underline-offset-2">"order form"</a>
                            " below with the date you need it, the size and your design ideas."
                        </p>
                    </li>
                    <li class="hoksi-card p-5">
                        <span class="hoksi-step" aria-hidden="true">
                            <span class="trim-text">"2"</span>
                        </span>
                        <h3 class="mt-3 text-lg font-black lowercase">"agree on the details"</h3>
                        <p class="mt-1">
                            "Hoksi Haus replies by email about the design, price and availability. Your order is confirmed then; sending the form doesn't reserve a date."
                        </p>
                    </li>
                    <li class="hoksi-card p-5">
                        <span class="hoksi-step" aria-hidden="true">
                            <span class="trim-text">"3"</span>
                        </span>
                        <h3 class="mt-3 text-lg font-black lowercase">"it's painted for you"</h3>
                        <p class="mt-1">
                            {format!(
                                "Your banner is painted by hand, with a standard turnaround of {TURNAROUND_DAYS} days.",
                            )}
                        </p>
                    </li>
                </ol>

                <div class="mt-10 flex flex-col items-center gap-4 text-center">
                    <a href="#order" class="hoksi-button">
                        "go to the order form "
                        <span aria-hidden="true">"↓"</span>
                    </a>
                    <p class="max-w-md text-sm">
                        "Under 13? Please ask a parent or guardian to send the request for you. What you send is used only to reply about your order. "
                        <a href="/privacy" class="font-semibold underline underline-offset-2">"Privacy"</a>
                    </p>
                </div>
            </div>
        </section>

        <section id="order" aria-labelledby="order-form-heading" class="scroll-mt-6 text-[#3c1f08] md:scroll-mt-[156px]">
            <div class="page-shell pt-8 pb-16 md:pb-20">
                <h2
                    id="order-form-heading"
                    class="fluid-text-2xl-3xl text-center text-2xl font-black lowercase tracking-[0.04em] md:text-3xl"
                >
                    "order form"
                </h2>
                <p class="mx-auto mt-4 max-w-xl text-center">
                    "No account needed. Questions first? Email "
                    <MailLink class="font-semibold underline underline-offset-2" />
                    ". Already ordered? Check your "
                    <a href="/hoksi-haus/order-status" rel="external" class="font-semibold underline underline-offset-2">"order status"</a>
                    "."
                </p>
                <div class="mx-auto mt-6 max-w-2xl">
                    <OrderForm />
                </div>
            </div>
        </section>
    }
}

// ---------- Endless carousel ----------
// The photos are rendered three times in a row, and the strip is kept within the middle set:
// whenever it passes either end of that set it jumps by one set's width, onto identical photos,
// so the jump can't be seen. The outer sets are hidden from screen readers and the keyboard;
// tapping one of their photos opens the same full-size view.
//
// It drifts left on its own and pauses while the mouse is over it, while a photo has keyboard
// focus, while a full-size photo is open, for a few seconds after a touch or after closing a
// photo, and when the pause button is pressed. Visitors who ask for reduced motion start
// paused. It's still a native scroll strip, so swiping and the arrow buttons work as before.

/// 1 is the real one.
const SETS: [usize; 3] = [0, 1, 2];

#[derive(Default)]
#[cfg_attr(not(feature = "hydrate"), allow(dead_code))]
struct Drift {
    set_width: f64,
    /// The strip's scroll position, kept as a fraction between frames.
    position: f64,
    hovering: bool,
    focused: bool,
    viewing: bool,
    holding: bool,
    hold_timer: Option<TimeoutHandle>,
    settle_timer: Option<TimeoutHandle>,
}

#[derive(Clone, Copy)]
#[cfg_attr(not(feature = "hydrate"), allow(dead_code))]
struct Strip {
    track: NodeRef<leptos::html::Ul>,
    /// Photos in one set (the strip holds several sets for the endless loop).
    count: usize,
    playing: RwSignal<bool>,
    drift: StoredValue<Drift>,
}

/// The animation-frame callback, which re-schedules itself until the page goes.
#[cfg(feature = "hydrate")]
type FrameLoop =
    std::rc::Rc<std::cell::RefCell<Option<wasm_bindgen::closure::Closure<dyn FnMut(f64)>>>>;

#[cfg(feature = "hydrate")]
impl Strip {
    /// Pixels per second, about a photo every 10 seconds.
    const SPEED: f64 = 30.0;
    const HOLD_MS: u64 = 3000;

    fn wrap(&self, x: f64) -> f64 {
        let w = self.drift.with_value(|d| d.set_width);
        if x < w {
            x + w
        } else if x >= 2.0 * w {
            x - w
        } else {
            x
        }
    }

    fn move_to(&self, x: f64) {
        let position = self.wrap(x);
        self.drift.update_value(|d| d.position = position);
        if let Some(track) = self.track.get_untracked() {
            track.set_scroll_left(position.round() as i32);
        }
    }

    /// A set's width from the first photo of one set to the first of the next, keeping the
    /// strip at the same point in the set when the photos change size (a resize changes their
    /// height).
    fn measure(&self) {
        let Some(track) = self.track.get_untracked() else {
            return;
        };
        let slides = track.children();
        let (Some(first), Some(next)) = (
            slides.item(0),
            slides.item(u32::try_from(self.count).unwrap_or(u32::MAX)),
        ) else {
            return;
        };
        let (old_width, position) = self.drift.with_value(|d| (d.set_width, d.position));
        let fraction = if old_width > 0.0 {
            (position - old_width) / old_width
        } else {
            0.0
        };
        // fractional, unlike offsetLeft, so the wrap lands exactly on the same spot
        let width =
            next.get_bounding_client_rect().left() - first.get_bounding_client_rect().left();
        self.drift.update_value(|d| d.set_width = width);
        self.move_to(width * (1.0 + fraction));
    }

    /// The arrow buttons jump about a screenful, straight there with no scrolling animation.
    fn step(&self, direction: f64) {
        let Some(track) = self.track.get_untracked() else {
            return;
        };
        let position = self.drift.with_value(|d| d.position);
        self.move_to(position + direction * f64::from(track.client_width()) * 0.8);
    }

    /// Scrolled by hand (swipe, trackpad, wheel): follow it, and wrap once it settles.
    fn scrolled(&self) {
        let Some(track) = self.track.get_untracked() else {
            return;
        };
        let left = f64::from(track.scroll_left());
        if (left - self.drift.with_value(|d| d.position)).abs() < 2.0 {
            return; // the drift's own move
        }
        let this = *self;
        self.drift.update_value(|d| {
            d.position = left;
            if let Some(t) = d.settle_timer.take() {
                t.clear();
            }
            d.settle_timer = set_timeout_with_handle(
                move || {
                    if let Some(track) = this.track.get_untracked() {
                        this.move_to(f64::from(track.scroll_left()));
                    }
                },
                std::time::Duration::from_millis(150),
            )
            .ok();
        });
    }

    fn hold_briefly(&self) {
        let this = *self;
        self.drift.update_value(|d| {
            d.holding = true;
            if let Some(t) = d.hold_timer.take() {
                t.clear();
            }
            d.hold_timer = set_timeout_with_handle(
                move || this.drift.update_value(|d| d.holding = false),
                std::time::Duration::from_millis(Self::HOLD_MS),
            )
            .ok();
        });
    }

    fn pointer(&self, event: &leptos::ev::PointerEvent) {
        let kind = event.type_();
        if event.pointer_type() == "mouse" {
            match kind.as_str() {
                "pointerenter" => self.drift.update_value(|d| d.hovering = true),
                "pointerleave" => self.drift.update_value(|d| d.hovering = false),
                _ => {}
            }
        } else if kind == "pointerdown" {
            self.drift.update_value(|d| {
                d.holding = true;
                if let Some(t) = d.hold_timer.take() {
                    t.clear();
                }
            });
        } else if kind == "pointerup" || kind == "pointercancel" {
            self.hold_briefly();
        }
    }

    /// Only keyboard focus: a photo clicked with the mouse keeps focus after the mouse has gone.
    fn focus(&self, event: &leptos::ev::FocusEvent) {
        use wasm_bindgen::JsCast;
        let visible = event.type_() == "focusin"
            && event
                .target()
                .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
                .is_some_and(|el| el.matches(":focus-visible").unwrap_or(false));
        self.drift.update_value(|d| d.focused = visible);
    }

    fn photo_toggled(&self, event: &leptos::ev::Event) {
        let open = js_sys::Reflect::get(event, &wasm_bindgen::JsValue::from_str("newState"))
            .ok()
            .and_then(|v| v.as_string())
            .is_some_and(|s| s == "open");
        self.drift.update_value(|d| d.viewing = open);
        if !open {
            self.hold_briefly();
        }
    }

    /// The photos' height follows the window's, so the width of a set does too.
    fn start(self) {
        use std::{cell::RefCell, rc::Rc};
        use wasm_bindgen::{JsCast, closure::Closure};

        self.measure();
        let resize = window_event_listener(leptos::ev::resize, move |_| self.measure());

        if window()
            .match_media("(prefers-reduced-motion: reduce)")
            .ok()
            .flatten()
            .is_some_and(|m| m.matches())
        {
            self.playing.set(false);
        }

        let frame_id = StoredValue::new(0i32);
        let last = Rc::new(RefCell::new(None::<f64>));
        let frame: FrameLoop = Rc::new(RefCell::new(None));
        let next = frame.clone();
        *frame.borrow_mut() = Some(Closure::new(move |now: f64| {
            // the page has gone: let the closure drop
            let Some(playing) = self.playing.try_get_untracked() else {
                next.borrow_mut().take();
                return;
            };
            let moving = playing
                && self.drift.with_value(|d| {
                    !d.hovering && !d.focused && !d.viewing && !d.holding && d.set_width > 0.0
                });
            let previous = last.borrow_mut().replace(now);
            if let (true, Some(previous)) = (moving, previous) {
                let position = self.drift.with_value(|d| d.position);
                self.move_to(position + Self::SPEED * (now - previous) / 1000.0);
            }
            if let Some(cb) = next.borrow().as_ref()
                && let Ok(id) = window().request_animation_frame(cb.as_ref().unchecked_ref())
            {
                frame_id.set_value(id);
            }
        }));
        if let Some(cb) = frame.borrow().as_ref()
            && let Ok(id) = window().request_animation_frame(cb.as_ref().unchecked_ref())
        {
            frame_id.set_value(id);
        }

        on_cleanup(move || {
            resize.remove();
            if let Some(id) = frame_id.try_get_value() {
                let _ = window().cancel_animation_frame(id);
            }
            self.drift.try_update_value(|d| {
                if let Some(t) = d.hold_timer.take() {
                    t.clear();
                }
                if let Some(t) = d.settle_timer.take() {
                    t.clear();
                }
            });
        });
    }
}

// Event handlers do nothing in the prerender.
#[cfg(not(feature = "hydrate"))]
impl Strip {
    fn step(&self, _: f64) {}
    fn scrolled(&self) {}
    fn pointer<E>(&self, _: &E) {}
    fn focus<E>(&self, _: &E) {}
    fn photo_toggled<E>(&self, _: &E) {}
}

#[component]
fn Carousel(photos: Vec<GalleryPhoto>) -> impl IntoView {
    let count = photos.len();
    let strip = Strip {
        track: NodeRef::new(),
        count,
        playing: RwSignal::new(true),
        drift: StoredValue::new(Drift::default()),
    };
    let playing = strip.playing;

    #[cfg(feature = "hydrate")]
    Effect::new(move |started: Option<bool>| {
        if started == Some(true) {
            return true;
        }
        if strip.track.get().is_none() {
            return false;
        }
        strip.start();
        true
    });

    let slides = SETS
        .iter()
        .flat_map(|&set| {
            photos.iter().enumerate().map(move |(i, banner)| {
                let real = set == 1;
                let id = photo_id(banner);
                let (popover_id, close_target) = (id.clone(), id.clone());
                let ratio = format!("--ratio: {}", photo_ratio(banner));
                let (title, src, alt) =
                    (banner.title.clone(), photo_src(banner), banner.alt.clone());
                let (width, height) = (banner.width.to_string(), banner.height.to_string());
                view! {
                    <li
                        class="carousel-slide"
                        aria-hidden=(!real).then_some("true")
                        aria-roledescription=real.then_some("slide")
                        aria-label=real.then(|| format!("{} of {count}", i + 1))
                    >
                        <button
                            type="button"
                            popovertarget=id
                            tabindex=(!real).then_some("-1")
                            class="banner-thumb hoksi-card block cursor-zoom-in overflow-hidden"
                            aria-label=format!("View {title} full size")
                        >
                            <img
                                src=src.clone()
                                alt=alt.clone()
                                width=width.clone()
                                height=height.clone()
                                class="carousel-image"
                                style=ratio.clone()
                                loading="lazy"
                                decoding="async"
                            />
                        </button>

                        // Closed popovers aren't rendered, so the lazy full-size photo only
                        // downloads when it's opened. Esc, a click outside or the close button
                        // shuts it.
                        {real
                            .then(|| {
                                view! {
                                    <div
                                        id=popover_id
                                        popover=""
                                        class="lightbox"
                                        role="dialog"
                                        aria-label=title
                                        on:toggle=move |e| strip.photo_toggled(&e)
                                    >
                                        <img
                                            src=src
                                            alt=alt
                                            width=width
                                            height=height
                                            class="lightbox-image"
                                            style=ratio
                                            loading="lazy"
                                            decoding="async"
                                        />
                                        <div class="mt-2 flex justify-end">
                                            <button
                                                type="button"
                                                popovertarget=close_target
                                                popovertargetaction="hide"
                                                class="hoksi-button compact"
                                            >
                                                "close "
                                                <span aria-hidden="true">"✕"</span>
                                            </button>
                                        </div>
                                    </div>
                                }
                            })}
                    </li>
                }
            })
        })
        .collect_view();

    // An endless filmstrip: the photos sit side by side at one height, each at its own width,
    // and drift slowly to the left. Tapping one opens it full size in a popover, with no
    // JavaScript.
    view! {
        <div
            class="mt-6"
            role="region"
            aria-roledescription="carousel"
            aria-labelledby="gallery-heading"
            on:pointerenter=move |e| strip.pointer(&e)
            on:pointerleave=move |e| strip.pointer(&e)
            on:pointerdown=move |e| strip.pointer(&e)
            on:pointerup=move |e| strip.pointer(&e)
            on:pointercancel=move |e| strip.pointer(&e)
            on:focusin=move |e| strip.focus(&e)
            on:focusout=move |e| strip.focus(&e)
        >
            <div class="relative">
                <ul node_ref=strip.track on:scroll=move |_| strip.scrolled() class="carousel-track">
                    {slides}
                </ul>
                <button
                    type="button"
                    class="carousel-button left-1"
                    on:click=move |_| strip.step(-1.0)
                    aria-label="Previous photos"
                >
                    <span class="trim-text" aria-hidden="true">"‹"</span>
                </button>
                <button
                    type="button"
                    class="carousel-button right-1"
                    on:click=move |_| strip.step(1.0)
                    aria-label="Next photos"
                >
                    <span class="trim-text" aria-hidden="true">"›"</span>
                </button>
            </div>
            <div class="flex justify-center">
                <button
                    type="button"
                    class="carousel-toggle"
                    on:click=move |_| playing.update(|p| *p = !*p)
                    aria-label=move || if playing.get() { "Pause the photos" } else { "Play the photos" }
                >
                    <span class="trim-text" aria-hidden="true">
                        {move || if playing.get() { "❚❚" } else { "▶" }}
                    </span>
                </button>
            </div>
        </div>
    }
}
