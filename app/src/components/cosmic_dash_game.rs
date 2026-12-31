//! Crosby's Cosmic Dash: an endless runner in the starry world of Crosby's Cosmic Adventure.
//!
//! The game itself is the `cosmic-dash` crate: the simulation, the characters, and every screen
//! including the intro/character select are drawn on the canvas. This component is the shell
//! around it: sprites, input, the animation loop, the high score, screen-reader announcements,
//! and score sharing. The engine only exists in the `full` browser bundle (feature `full`); the
//! prerendered page has the same markup with nothing chosen yet, and the engine starts after
//! hydration.
//! Its styles are in `styles/pages/cosmic-dash.css`.
use leptos::html;
use leptos::prelude::*;

/// The engine lays the world out 480 or 720 units wide and always 280 tall.
#[cfg_attr(not(feature = "full"), allow(dead_code))]
const H: f64 = 280.0;

/// How far (px) a pointer may move and still be a tap.
#[cfg_attr(not(feature = "full"), allow(dead_code))]
const TAP_SLOP: f64 = 12.0;

/// How far (px) a finger moves down to duck.
#[cfg_attr(not(feature = "full"), allow(dead_code))]
const DUCK_SWIPE: f64 = 24.0;

/// The finger or mouse button on the canvas. A newer one takes over from it, and events from any
/// other pointer are ignored.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(not(feature = "full"), allow(dead_code))]
struct Press {
    pointer: i32,
    /// Where it went down, in page pixels.
    x: f64,
    y: f64,
    kind: PressKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(feature = "full"), allow(dead_code))]
enum PressKind {
    /// It went down during a run, and acted right away.
    InRun,
    /// Outside a run a tap counts when it's released, so scrolling the page with a finger on the
    /// game doesn't start one.
    MayTap,
    /// It moved too far for a tap. It stays that, also when it comes back.
    Dragged,
}

#[cfg_attr(not(feature = "full"), allow(dead_code))]
impl Press {
    /// The press after its pointer moved to `x`, `y`.
    fn moved_to(self, x: f64, y: f64) -> Self {
        let dragged = self.kind == PressKind::MayTap && (x - self.x).hypot(y - self.y) > TAP_SLOP;
        Press {
            kind: if dragged {
                PressKind::Dragged
            } else {
                self.kind
            },
            ..self
        }
    }

    /// Whether being at height `y` makes it a swipe down.
    fn ducks_at(self, y: f64) -> bool {
        self.kind == PressKind::InRun && y - self.y > DUCK_SWIPE
    }
}

/// The chosen character, as described by the engine (`Game::character`).
#[derive(Clone, Debug, PartialEq, Default)]
struct Friend {
    id: String,
    name: String,
    role: String,
    hero: bool,
    accent: String,
    flip: bool,
    passive_name: String,
    passive_text: String,
    special_name: String,
    special_cost: u32,
    special_text: String,
}

/// What the markup around the canvas shows.
#[derive(Clone, Copy)]
struct Ui {
    /// set on mount; iPhone Safari can't make an element full screen
    fullscreen_ok: RwSignal<bool>,
    is_fullscreen: RwSignal<bool>,
    friend: RwSignal<Option<Friend>>,
    /// "ready" | "running" | "paused" | "over"
    state: RwSignal<String>,
    charge: RwSignal<u32>,
    active: RwSignal<bool>,
    announcement: RwSignal<String>,
    /// how to play, from the engine (shown below the game on narrow screens)
    controls: RwSignal<String>,
    // Results shown on the game-over screen.
    last_score: RwSignal<f64>,
    last_is_best: RwSignal<bool>,
    share_msg: RwSignal<String>,
}

impl Ui {
    fn new() -> Self {
        Ui {
            fullscreen_ok: RwSignal::new(false),
            is_fullscreen: RwSignal::new(false),
            friend: RwSignal::new(None),
            state: RwSignal::new("ready".to_string()),
            charge: RwSignal::new(0),
            active: RwSignal::new(false),
            announcement: RwSignal::new(String::new()),
            controls: RwSignal::new(String::new()),
            last_score: RwSignal::new(0.0),
            last_is_best: RwSignal::new(false),
            share_msg: RwSignal::new(String::new()),
        }
    }
}

#[derive(Clone, Copy)]
#[cfg_attr(not(feature = "full"), allow(dead_code))]
struct Refs {
    wrapper: NodeRef<html::Div>,
    canvas: NodeRef<html::Canvas>,
    /// the bar under the canvas (star count, special button)
    strip: NodeRef<html::Div>,
}

#[component]
pub fn CosmicDashGame() -> impl IntoView {
    let ui = Ui::new();
    let refs = Refs {
        wrapper: NodeRef::new(),
        canvas: NodeRef::new(),
        strip: NodeRef::new(),
    };
    let ctl = Ctl::new(ui, refs);
    #[cfg(feature = "full")]
    ctl.mount();

    let strip_content = {
        let ctl = ctl.clone();
        move || {
            ui.friend.get().map(|f| {
                let ctl_fs = ctl.clone();
                let ctl_special = ctl.clone();
                let cost = f.special_cost;
                let name = f.special_name.clone();
                view! {
                    <span class="text-xs font-bold text-[#fff6e3]/80">
                        {move || {
                            if ui.active.get() {
                                format!("{name}!")
                            } else {
                                format!("stars {} / {}", ui.charge.get().min(cost), cost)
                            }
                        }}
                    </span>
                    <div class="flex items-center gap-4">
                        {move || {
                            let ctl = ctl_fs.clone();
                            ui.fullscreen_ok.get().then(move || view! {
                            // tabindex -1 and no focus on press, like the special button: keys go to the game (F toggles this)
                            <button
                                type="button"
                                tabindex="-1"
                                class="fs-btn grid h-10 w-10 place-items-center rounded-full text-[#fff6e3]"
                                aria-label=move || if ui.is_fullscreen.get() { "exit full screen" } else { "full screen" }
                                title=move || if ui.is_fullscreen.get() { "exit full screen (F)" } else { "full screen (F)" }
                                on:pointerdown=|ev| ev.prevent_default()
                                on:click=move |_| ctl.toggle_fullscreen()
                            >
                                <svg
                                    viewBox="0 0 20 20"
                                    class="h-5 w-5"
                                    fill="none"
                                    stroke="currentColor"
                                    stroke-width="2"
                                    stroke-linecap="round"
                                    stroke-linejoin="round"
                                    aria-hidden="true"
                                >
                                    <path d=move || {
                                        if ui.is_fullscreen.get() {
                                            "M7 3v4H3M13 3v4h4M7 17v-4H3M13 17v-4h4"
                                        } else {
                                            "M3 7V3h4M17 7V3h-4M3 13v4h4M17 13v4h-4"
                                        }
                                    } />
                                </svg>
                            </button>
                            })
                        }}
                        <button
                            type="button"
                            tabindex="-1"
                            class="special-btn rounded-full px-4 py-1.5 text-sm font-bold lowercase text-[#352f47] disabled:opacity-40"
                            style:background-color=f.accent.clone()
                            disabled=move || ui.state.get() != "running" || ui.active.get() || ui.charge.get() < cost
                            on:pointerdown=move |ev| ctl_special.special_pointer_down(ev)
                        >
                            "★ "
                            {f.special_name.clone()}
                        </button>
                    </div>
                }
                .into_any()
            })
        }
    };

    let ctl_over = ctl.clone();
    let over = move || {
        let f = ui.friend.get()?;
        if ui.state.get() != "over" {
            return None;
        }
        let ctl = ctl_over.clone();
        Some(view! {
            <div class="flex flex-col items-center gap-2">
                <p class="text-sm font-bold text-[#352f47]">
                    "You scored " {move || locale_string(ui.last_score.get())} " as " {f.name.clone()}
                    {move || ui.last_is_best.get().then_some(" — new best!")}
                </p>
                <button
                    type="button"
                    class="share-btn rounded-full px-5 py-2 text-sm font-bold lowercase text-white shadow-[0_6px_14px_rgba(210,35,76,0.3)]"
                    on:click=move |_| ctl.share_score()
                >
                    "🚀 share my score"
                </button>
                <p class="min-h-[1.1rem] text-xs text-[#4c465f]" aria-live="polite">
                    {move || ui.share_msg.get()}
                </p>
            </div>
        }
        .into_any())
    };

    let moves = move || {
        ui.friend.get().map(|f| {
            view! {
                <p>
                    <span class="font-bold">{f.name.clone()}</span>
                    " · "
                    {f.role.to_lowercase()}
                    {f.hero.then_some("\u{a0}· main hero")}
                </p>
                <p>
                    <span class="font-bold">"Passive · " {f.passive_name.clone()} ":"</span>
                    " "
                    {f.passive_text.clone()}
                </p>
                <p>
                    <span class="font-bold">
                        "Special · " {f.special_name.clone()} " (" {f.special_cost} " ★):"
                    </span>
                    " "
                    {f.special_text.clone()}
                </p>
                // in-run controls (the canvas shows how to start); the help text below already
                // describes the controls to screen readers
                <p class="text-xs text-[#4c465f]" aria-hidden="true">
                    {move || ui.controls.get()}
                </p>
            }
            .into_any()
        })
    };

    let (c1, c2, c3, c4, c5, c6, c7, c8) = (
        ctl.clone(),
        ctl.clone(),
        ctl.clone(),
        ctl.clone(),
        ctl.clone(),
        ctl.clone(),
        ctl.clone(),
        ctl,
    );

    view! {
        <div class="@container flex w-full flex-col items-center gap-4">
            <div
                node_ref=refs.wrapper
                class="game-frame relative w-full overflow-hidden rounded-[1.25rem] border-4 border-white bg-[#120f33] shadow-[0_10px_24px_rgba(53,47,71,0.22)]"
                tabindex="0"
                role="application"
                aria-label="Crosby's Cosmic Dash game"
                aria-describedby="cosmic-dash-help"
                on:keydown=move |ev| c1.key_down(ev)
                on:keyup=move |ev| c2.key_up(ev)
                on:focusout=move |ev| c3.focus_out(ev)
            >
                <canvas
                    node_ref=refs.canvas
                    class="block aspect-[720/280] w-full select-none"
                    style:touch-action=move || if ui.state.get() == "running" { "none" } else { "manipulation" }
                    on:pointerdown=move |ev| c4.pointer_down(ev)
                    on:pointermove=move |ev| c5.pointer_move(ev)
                    on:pointerup=move |ev| c6.pointer_up(ev)
                    on:pointercancel=move |ev| c7.pointer_lost(ev)
                    on:lostpointercapture=move |ev| c8.pointer_lost(ev)
                    on:contextmenu=|ev| ev.prevent_default()
                ></canvas>
                <div node_ref=refs.strip class="flex min-h-12 items-center justify-between gap-3 bg-[#241d4a] px-3 py-2">
                    {strip_content}
                </div>
            </div>

            {over}

            // Scaled down to a phone's width, the canvas is too small for paragraphs, so the engine skips
            // the chosen friend's moves and the controls there and they show here instead (568px is the
            // engine's 560px narrow layout plus the frame's border). Wider screens draw them on the
            // canvas, and this stays readable to screen readers only.
            <div class="sr-only mx-auto w-full max-w-xl space-y-2 px-1 text-left text-sm text-[#352f47] @max-[568px]:not-sr-only @max-[568px]:min-h-44">
                {moves}
            </div>

            <p id="cosmic-dash-help" class="sr-only">
                "Choose Crosby, Carla or Tank with the left and right arrow keys, then press space to start. Up arrow or space to jump, hold for a higher jump. Down arrow to duck. X for your special move, charged by collecting stars. P to pause. F for full screen. On a touch screen, tap a friend to choose and tap again to start, tap to jump, swipe down to duck, and use the star button under the game for your special."
            </p>
            <p class="sr-only" aria-live="polite">
                {move || ui.announcement.get()}
            </p>
        </div>
    }
    .into_any()
}

/// `n.toLocaleString()`, as the old SvelteKit site showed scores.
fn locale_string(n: f64) -> String {
    #[cfg(feature = "full")]
    {
        use wasm_bindgen::JsCast;
        if let Some(s) = js_sys::Reflect::get(&js_sys::Number::from(n), &"toLocaleString".into())
            .ok()
            .and_then(|f| f.dyn_into::<js_sys::Function>().ok())
            .and_then(|f| f.call0(&js_sys::Number::from(n)).ok())
            .and_then(|v| v.as_string())
        {
            return s;
        }
    }
    format!("{n}")
}

// ---------- the prerender has no engine: input handlers are never called there ----------

#[cfg(not(feature = "full"))]
#[derive(Clone)]
struct Ctl;

#[cfg(not(feature = "full"))]
impl Ctl {
    fn new(_ui: Ui, _refs: Refs) -> Self {
        Ctl
    }
    fn key_down(&self, _ev: leptos::ev::KeyboardEvent) {}
    fn key_up(&self, _ev: leptos::ev::KeyboardEvent) {}
    fn focus_out(&self, _ev: leptos::ev::FocusEvent) {}
    fn pointer_down(&self, _ev: leptos::ev::PointerEvent) {}
    fn pointer_move(&self, _ev: leptos::ev::PointerEvent) {}
    fn pointer_up(&self, _ev: leptos::ev::PointerEvent) {}
    fn pointer_lost(&self, _ev: leptos::ev::PointerEvent) {}
    fn special_pointer_down(&self, _ev: leptos::ev::PointerEvent) {}
    fn toggle_fullscreen(&self) {}
    fn share_score(&self) {}
}

#[cfg(feature = "full")]
use browser::Ctl;

#[cfg(feature = "full")]
mod browser {
    use super::{Friend, H, Press, PressKind, Refs, Ui, locale_string};
    use cosmic_dash::Game;
    use gloo_timers::callback::Timeout;
    use js_sys::{Array, Function, Object, Promise, Reflect};
    use leptos::__reexports::send_wrapper::SendWrapper;
    use leptos::leptos_dom::helpers::{document, window};
    use leptos::prelude::*;
    use std::cell::{Cell, RefCell};
    use std::rc::{Rc, Weak};
    use wasm_bindgen::{JsCast, JsValue, closure::Closure};
    use wasm_bindgen_futures::{JsFuture, spawn_local};
    use web_sys::{
        CanvasRenderingContext2d, Event, EventTarget, File, FilePropertyBag, HtmlCanvasElement,
        HtmlElement, HtmlImageElement, KeyboardEvent, Node, PointerEvent, ResizeObserver,
    };

    const SPRITES: [(&str, &str); 3] = [
        ("crosby", "/assets/game/crosby.webp"),
        ("carla", "/assets/game/carla.webp"),
        ("tank", "/assets/game/tank.webp"),
    ];

    // Colors for the share card (the in-game palette lives in the engine).
    const SKY_TOP: &str = "#120f33";
    const SKY_MID: &str = "#2b2466";
    const SKY_LOW: &str = "#4f3a8c";
    const TITLE: &str = "#f3d36f";
    const TITLE_SHADOW: &str = "#7c2b28";
    const TEXT: &str = "#fff6e3";
    const GOLD: &str = "#ffd28d";

    const HI_KEY: &str = "catchupwithalice-cosmic-dash-hi";

    const JUMP_KEYS: [&str; 4] = ["Space", "ArrowUp", "KeyW", "Enter"];
    const DUCK_KEYS: [&str; 2] = ["ArrowDown", "KeyS"];
    const SPECIAL_KEYS: [&str; 4] = ["KeyX", "KeyE", "ShiftLeft", "ShiftRight"];

    fn pick_delta(code: &str) -> Option<i32> {
        match code {
            "ArrowLeft" | "KeyA" => Some(-1),
            "ArrowRight" | "KeyD" => Some(1),
            _ => None,
        }
    }

    fn now() -> f64 {
        window().performance().map(|p| p.now()).unwrap_or(0.0)
    }

    fn coarse_pointer() -> bool {
        window()
            .match_media("(pointer: coarse)")
            .ok()
            .flatten()
            .is_some_and(|m| m.matches())
    }

    fn get(target: &JsValue, key: &str) -> JsValue {
        Reflect::get(target, &key.into()).unwrap_or(JsValue::UNDEFINED)
    }

    /// `target[name](...args)` if `target[name]` is a function (like JavaScript's `?.()`).
    fn call(target: &JsValue, name: &str, args: &[JsValue]) -> Option<Result<JsValue, JsValue>> {
        let f = get(target, name).dyn_into::<Function>().ok()?;
        Some(f.apply(target, &args.iter().collect::<Array>()))
    }

    /// Await what `call` returned, if it was a promise.
    async fn settle(v: Option<Result<JsValue, JsValue>>) -> Option<Result<JsValue, JsValue>> {
        match v? {
            Ok(v) => match v.dyn_into::<Promise>() {
                Ok(p) => Some(JsFuture::from(p).await),
                Err(v) => Some(Ok(v)),
            },
            Err(e) => Some(Err(e)),
        }
    }

    fn obj(pairs: &[(&str, JsValue)]) -> Object {
        let o = Object::new();
        for (k, v) in pairs {
            let _ = Reflect::set(&o, &(*k).into(), v);
        }
        o
    }

    fn fonts_ready() -> Option<Promise> {
        get(&get(&document(), "fonts"), "ready")
            .dyn_into::<Promise>()
            .ok()
    }

    fn load_hi_score() -> f64 {
        window()
            .local_storage()
            .ok()
            .flatten()
            .and_then(|s| s.get_item(HI_KEY).ok().flatten())
            .and_then(|v| v.trim().parse::<f64>().ok())
            .filter(|v| v.is_finite())
            .unwrap_or(0.0)
    }

    fn save_hi_score(score: f64) {
        // another tab may have stored a higher one since this page loaded
        let best = score.floor().max(load_hi_score());
        // storage unavailable (private mode etc.) — the score just won't persist
        if let Some(s) = window().local_storage().ok().flatten() {
            let _ = s.set_item(HI_KEY, &format!("{best}"));
        }
    }

    impl Friend {
        fn from_js(o: &JsValue) -> Friend {
            let s = |k: &str| get(o, k).as_string().unwrap_or_default();
            let b = |k: &str| get(o, k).as_bool().unwrap_or(false);
            Friend {
                id: s("id"),
                name: s("name"),
                role: s("role"),
                hero: b("hero"),
                accent: s("accent"),
                flip: b("flip"),
                passive_name: s("passiveName"),
                passive_text: s("passiveText"),
                special_name: s("specialName"),
                special_cost: get(o, "specialCost").as_f64().unwrap_or(0.0) as u32,
                special_text: s("specialText"),
            }
        }
    }

    #[derive(Default)]
    struct State {
        /// index of the friend last read from the engine (None before the first read)
        selected: Option<usize>,
        /// the world's logical width, 480 or 720
        w: f64,
        looping: bool,
        raf_id: i32,
        press: Option<Press>,
    }

    type Listener = (EventTarget, &'static str, Closure<dyn FnMut(Event)>);
    type FrameCallback = Closure<dyn FnMut(f64)>;
    type Resizer = (ResizeObserver, Closure<dyn FnMut()>);

    pub(super) struct Inner {
        ui: Ui,
        refs: Refs,
        /// the engine; created on mount, so it never runs during prerendering
        game: RefCell<Option<Game>>,
        st: RefCell<State>,
        images: RefCell<Vec<(&'static str, HtmlImageElement)>>,
        raf_cb: RefCell<Option<FrameCallback>>,
        resize: RefCell<Option<Resizer>>,
        listeners: RefCell<Vec<Listener>>,
        share_timer: RefCell<Option<Timeout>>,
        /// how many scores there were; names the one on the page
        scores: Cell<u32>,
        /// the score whose share is being prepared or has its sheet open
        sharing: Cell<Option<u32>>,
        destroyed: Cell<bool>,
    }

    /// A handle on the shell. Reactive closures in the view must be `Send + Sync`; the page only
    /// ever runs on the browser's one thread, so the wrapper just satisfies the bound.
    #[derive(Clone)]
    pub(super) struct Ctl(SendWrapper<Rc<Inner>>);

    impl Ctl {
        pub(super) fn new(ui: Ui, refs: Refs) -> Self {
            Ctl(SendWrapper::new(Rc::new(Inner {
                ui,
                refs,
                game: RefCell::new(None),
                st: RefCell::new(State {
                    w: 720.0,
                    ..State::default()
                }),
                images: RefCell::new(Vec::new()),
                raf_cb: RefCell::new(None),
                resize: RefCell::new(None),
                listeners: RefCell::new(Vec::new()),
                share_timer: RefCell::new(None),
                scores: Cell::new(0),
                sharing: Cell::new(None),
                destroyed: Cell::new(false),
            })))
        }

        fn weak(&self) -> Weak<Inner> {
            Rc::downgrade(&*self.0)
        }

        fn from_weak(w: &Weak<Inner>) -> Option<Ctl> {
            w.upgrade().map(|rc| Ctl(SendWrapper::new(rc)))
        }

        /// Start the engine once the component is in the page, and stop it when it leaves.
        pub(super) fn mount(&self) {
            // Wait for the wrapper and canvas to exist. On a full page load they are hydrated before
            // this runs, but after a link click the router can run it before the new page's nodes
            // are built; starting then left the engine with no canvas, so nothing was ever drawn.
            let this = self.clone();
            let refs = self.0.refs;
            Effect::new(move |_| {
                let ready = refs.wrapper.get().is_some() && refs.canvas.get().is_some();
                if ready {
                    untrack(|| this.start());
                }
            });
            let this = SendWrapper::new(self.clone());
            on_cleanup(move || this.take().destroy());
        }

        fn start(&self) {
            let inner = &self.0;
            if inner.destroyed.get() || inner.game.borrow().is_some() {
                return;
            }
            {
                let mut images = inner.images.borrow_mut();
                for (id, src) in SPRITES {
                    if let Ok(img) = HtmlImageElement::new() {
                        img.set_decoding("async");
                        img.set_src(src);
                        images.push((id, img));
                    }
                }
            }

            self.resize();
            let weak = self.weak();
            let on_resize = Closure::<dyn FnMut()>::new(move || {
                if let Some(c) = Ctl::from_weak(&weak) {
                    c.resize();
                }
            });
            if let (Ok(ro), Some(wrapper)) = (
                ResizeObserver::new(on_resize.as_ref().unchecked_ref()),
                inner.refs.wrapper.get_untracked(),
            ) {
                ro.observe(&wrapper);
                *inner.resize.borrow_mut() = Some((ro, on_resize));
            }

            let doc = document();
            let weak = self.weak();
            self.listen(doc.clone().into(), "visibilitychange", move |_| {
                if document().hidden()
                    && let Some(c) = Ctl::from_weak(&weak)
                {
                    c.pause();
                }
            });

            inner.ui.fullscreen_ok.set(doc.fullscreen_enabled());
            let weak = self.weak();
            self.listen(doc.into(), "fullscreenchange", move |_| {
                if let Some(c) = Ctl::from_weak(&weak) {
                    c.fullscreen_changed();
                }
            });

            let mut game = Game::new();
            game.set_hi_score(load_hi_score());
            *inner.game.borrow_mut() = Some(game);
            self.set_touch(coarse_pointer());
            for (id, img) in inner.images.borrow().iter() {
                if img.complete() {
                    self.with_game(|g| g.set_sprite(id, img.clone()));
                } else {
                    let weak = self.weak();
                    let (id, sprite) = (*id, img.clone());
                    let onload = Closure::once_into_js(move || {
                        if let Some(c) = Ctl::from_weak(&weak) {
                            c.with_game(|g| g.set_sprite(id, sprite));
                        }
                    });
                    img.set_onload(Some(onload.unchecked_ref()));
                }
            }

            let weak = self.weak();
            *inner.raf_cb.borrow_mut() = Some(Closure::<dyn FnMut(f64)>::new(move |t: f64| {
                if let Some(c) = Ctl::from_weak(&weak) {
                    c.frame(t);
                }
            }));

            self.resize();
            self.sync();
            // Redraw once web fonts are ready so canvas text uses Nunito.
            if let Some(ready) = fonts_ready() {
                let weak = self.weak();
                spawn_local(async move {
                    let _ = JsFuture::from(ready).await;
                    if let Some(c) = Ctl::from_weak(&weak) {
                        c.with_game(|g| g.draw());
                    }
                });
            }
        }

        fn destroy(self) {
            let inner = &self.0;
            inner.destroyed.set(true);
            let _ = window().cancel_animation_frame(inner.st.borrow().raf_id);
            inner.share_timer.borrow_mut().take();
            if let Some((ro, _cb)) = inner.resize.borrow_mut().take() {
                ro.disconnect();
            }
            for (target, event, cb) in inner.listeners.borrow_mut().drain(..) {
                let _ =
                    target.remove_event_listener_with_callback(event, cb.as_ref().unchecked_ref());
            }
            for (_, img) in inner.images.borrow().iter() {
                img.set_onload(None);
            }
            inner.raf_cb.borrow_mut().take();
            inner.game.borrow_mut().take();
        }

        fn listen(&self, target: EventTarget, event: &'static str, f: impl FnMut(Event) + 'static) {
            let cb = Closure::<dyn FnMut(Event)>::new(f);
            if target
                .add_event_listener_with_callback(event, cb.as_ref().unchecked_ref())
                .is_ok()
            {
                self.0.listeners.borrow_mut().push((target, event, cb));
            }
        }

        /// Run `f` on the engine, if it's loaded (like JavaScript's `game?.…`).
        fn with_game<R>(&self, f: impl FnOnce(&mut Game) -> R) -> Option<R> {
            self.0.game.borrow_mut().as_mut().map(f)
        }

        fn has_game(&self) -> bool {
            self.0.game.borrow().is_some()
        }

        // Copy what the UI shows out of the engine, and react to what changed since last time.
        fn sync(&self) {
            let inner = &self.0;
            let ui = inner.ui;
            let previous = inner.st.borrow().selected;
            // the character is only read back when the choice changed (it builds a JS object)
            let read = self.with_game(|g| {
                let sel = g.selected();
                let character = (previous != Some(sel)).then(|| g.character());
                (sel, character, g.mode(), g.special_active(), g.charge())
            });
            let Some((sel, character, mode, active, charge)) = read else {
                return;
            };

            if let Some(character) = character {
                inner.st.borrow_mut().selected = Some(sel);
                let f = Friend::from_js(&character);
                // the intro is drawn on the canvas, so read the choice out for screen readers
                if previous.is_some() {
                    ui.announcement.set(format!(
                        "{}, {}. Passive, {}: {} Special, {}, {} stars: {}",
                        f.name,
                        f.role,
                        f.passive_name,
                        f.passive_text,
                        f.special_name,
                        f.special_cost,
                        f.special_text
                    ));
                }
                ui.friend.set(Some(f));
            }
            let friend = ui.friend.get_untracked().unwrap_or_default();
            let ui_state = ui.state.get_untracked();
            if mode != ui_state {
                if mode == "running" && ui_state != "paused" {
                    ui.announcement.set(String::new());
                }
                if mode == "over" {
                    let (last, best, hi, bumped) = self
                        .with_game(|g| {
                            (
                                g.last_score(),
                                g.last_is_best(),
                                g.hi_score(),
                                g.bumped_into(),
                            )
                        })
                        .unwrap_or_default();
                    ui.last_score.set(last);
                    ui.last_is_best.set(best);
                    ui.share_msg.set(String::new());
                    inner.scores.update(|n| n + 1);
                    if best {
                        save_hi_score(hi);
                    }
                    ui.announcement.set(format!(
                        "{} bumped into {}. Score {}.",
                        friend.name, bumped, last
                    ));
                }
                ui.state.set(mode);
            }
            if active && !ui.active.get_untracked() {
                ui.announcement.set(format!("{}!", friend.special_name));
            }
            // only notify on change: this runs every frame
            if ui.active.get_untracked() != active {
                ui.active.set(active);
            }
            if ui.charge.get_untracked() != charge {
                ui.charge.set(charge);
            }
        }

        // The engine words its hints for touch or keys; keep the page's copy of the controls in step.
        fn set_touch(&self, touch: bool) {
            if let Some(controls) = self.with_game(|g| {
                g.set_touch(touch);
                g.controls()
            }) && controls != self.0.ui.controls.get_untracked()
            {
                self.0.ui.controls.set(controls);
            }
        }

        fn frame(&self, t: f64) {
            let looping = self.with_game(|g| g.frame(t)).unwrap_or(false);
            self.0.st.borrow_mut().looping = looping;
            self.sync();
            if looping {
                self.request_frame();
            }
        }

        fn request_frame(&self) {
            let id = self.0.raf_cb.borrow().as_ref().and_then(|cb| {
                window()
                    .request_animation_frame(cb.as_ref().unchecked_ref())
                    .ok()
            });
            if let Some(id) = id {
                self.0.st.borrow_mut().raf_id = id;
            }
        }

        // Call after any input: starts the frame loop if that input started or resumed a run.
        fn after_input(&self) {
            self.sync();
            let start = !self.0.st.borrow().looping && self.0.ui.state.get_untracked() == "running";
            if start {
                self.0.st.borrow_mut().looping = true;
                self.request_frame();
            }
        }

        fn press_jump(&self) {
            if self.with_game(|g| g.press_jump(now())).is_some() {
                self.after_input();
            }
        }

        fn release_jump(&self) {
            self.with_game(|g| g.release_jump());
        }

        fn set_duck(&self, on: bool) {
            self.with_game(|g| g.set_duck(on));
        }

        fn use_special(&self) {
            if self.with_game(|g| g.use_special(now())).is_some() {
                self.after_input();
            }
        }

        fn pick_step(&self, delta: i32) {
            if self.with_game(|g| g.pick_step(delta, now())).is_some() {
                self.sync();
            }
        }

        fn pause(&self) {
            if self.with_game(|g| g.pause()).is_some() {
                self.sync();
            }
        }

        pub(super) fn toggle_fullscreen(&self) {
            let doc = document();
            if doc.fullscreen_element().is_some() {
                doc.exit_fullscreen();
                return;
            }
            let Some(wrapper) = self.0.refs.wrapper.get_untracked() else {
                return;
            };
            // request synchronously, while the click still counts as the player's gesture
            let request = call(
                &wrapper,
                "requestFullscreen",
                &[obj(&[("navigationUI", "hide".into())]).into()],
            );
            spawn_local(async move {
                if !matches!(settle(request).await, Some(Ok(_))) {
                    return; // full screen refused: carry on as we are
                }
                // On phones, turn the game sideways: wide enough for the roomier layout (Android only).
                if coarse_pointer() {
                    let orientation = get(&get(&window(), "screen"), "orientation");
                    // the screen can't be turned: carry on as we are
                    let _ = settle(call(&orientation, "lock", &["landscape".into()])).await;
                }
            });
        }

        fn is_fullscreen(&self) -> bool {
            let wrapper = self.0.refs.wrapper.get_untracked();
            match (document().fullscreen_element(), wrapper) {
                (Some(el), Some(w)) => el.is_same_node(Some(&w)),
                _ => false,
            }
        }

        fn fullscreen_changed(&self) {
            let fs = self.is_fullscreen();
            self.0.ui.is_fullscreen.set(fs);
            if !fs {
                let orientation = get(&get(&window(), "screen"), "orientation");
                let _ = call(&orientation, "unlock", &[]);
                // the game jumps back to its place on the page, so give the player a moment
                self.pause();
            }
            self.resize();
            if !fs && let Some(wrapper) = self.0.refs.wrapper.get_untracked() {
                let _ = call(
                    &wrapper,
                    "scrollIntoView",
                    &[obj(&[("block", "nearest".into())]).into()],
                );
            }
        }

        // ---------- sizing & input ----------

        fn resize(&self) {
            let refs = self.0.refs;
            let (Some(wrapper), Some(canvas)) =
                (refs.wrapper.get_untracked(), refs.canvas.get_untracked())
            else {
                return;
            };
            let frame_w = wrapper.client_width() as f64;
            let w = if frame_w < 560.0 { 480.0 } else { 720.0 };
            self.0.st.borrow_mut().w = w;
            // Full screen: as big as fits above the strip, letterboxed on the night sky.
            let fs = self.is_fullscreen();
            let strip_h = refs
                .strip
                .get_untracked()
                .map(|s| s.offset_height() as f64)
                .unwrap_or(0.0);
            let css_w = if fs {
                frame_w.min((wrapper.client_height() as f64 - strip_h) * w / H)
            } else {
                frame_w
            };
            let style = HtmlElement::style(&canvas);
            let _ = style.set_property(
                "width",
                &if fs {
                    format!("{css_w}px")
                } else {
                    String::new()
                },
            );
            let dpr = window().device_pixel_ratio();
            let dpr = if dpr > 0.0 { dpr } else { 1.0 };
            canvas.set_width((css_w * dpr).round() as u32);
            canvas.set_height((css_w * dpr * H / w).round() as u32);
            let _ = style.set_property("aspect-ratio", &format!("{w} / {H}"));
            if !self.has_game() {
                return;
            }
            let ctx = canvas
                .get_context("2d")
                .ok()
                .flatten()
                .and_then(|c| c.dyn_into::<CanvasRenderingContext2d>().ok());
            if let Some(ctx) = ctx {
                let scale = canvas.width() as f64 / w;
                self.with_game(|g| g.set_context(ctx, w, scale));
            }
        }

        pub(super) fn key_down(&self, ev: KeyboardEvent) {
            // the browser's own shortcuts (Ctrl+F, Cmd+W, Alt+←) stay the browser's
            if ev.ctrl_key() || ev.meta_key() || ev.alt_key() {
                return;
            }
            self.set_touch(false);
            let code = ev.code();
            let code = code.as_str();
            if JUMP_KEYS.contains(&code) {
                ev.prevent_default();
                if !ev.repeat() {
                    self.press_jump();
                }
            } else if DUCK_KEYS.contains(&code) {
                ev.prevent_default();
                self.set_duck(true);
            } else if SPECIAL_KEYS.contains(&code) {
                ev.prevent_default();
                if !ev.repeat() {
                    self.use_special();
                }
            } else if let Some(delta) = pick_delta(code) {
                ev.prevent_default();
                self.pick_step(delta);
            } else if code == "KeyF" && self.0.ui.fullscreen_ok.get_untracked() {
                ev.prevent_default();
                if !ev.repeat() {
                    self.toggle_fullscreen();
                }
            } else if code == "KeyP" || code == "Escape" {
                self.pause();
            }
        }

        pub(super) fn key_up(&self, ev: KeyboardEvent) {
            let code = ev.code();
            if JUMP_KEYS.contains(&code.as_str()) {
                self.release_jump();
            } else if DUCK_KEYS.contains(&code.as_str()) {
                self.set_duck(false);
            }
        }

        pub(super) fn focus_out(&self, ev: web_sys::FocusEvent) {
            // keep playing when focus moves to the special button inside the game
            let related = ev.related_target().and_then(|t| t.dyn_into::<Node>().ok());
            let inside = self
                .0
                .refs
                .wrapper
                .get_untracked()
                .is_some_and(|w| w.contains(related.as_ref()));
            if !inside {
                self.pause();
            }
        }

        pub(super) fn pointer_down(&self, ev: PointerEvent) {
            if ev.button() > 0 {
                return;
            }
            if let Some(wrapper) = self.0.refs.wrapper.get_untracked() {
                let _ = call(
                    &wrapper,
                    "focus",
                    &[obj(&[("preventScroll", true.into())]).into()],
                );
            }
            if !self.has_game() {
                return;
            }
            self.set_touch(ev.pointer_type() == "touch");
            // Keeps the release coming here when it happens off the canvas.
            if let Some(canvas) = self.0.refs.canvas.get_untracked() {
                let _ = canvas.set_pointer_capture(ev.pointer_id());
            }
            // Whatever an earlier finger was holding ends here.
            self.release_jump();
            self.set_duck(false);
            let running = self.0.ui.state.get_untracked() == "running";
            let press = Press {
                pointer: ev.pointer_id(),
                x: ev.client_x() as f64,
                y: ev.client_y() as f64,
                kind: if running {
                    PressKind::InRun
                } else {
                    PressKind::MayTap
                },
            };
            self.0.st.borrow_mut().press = Some(press);
            if running {
                self.tap(press);
            }
        }

        /// Hands a tap to the engine in world units, so it can tell which friend or button it hit.
        fn tap(&self, press: Press) {
            let Some(canvas) = self.0.refs.canvas.get_untracked() else {
                return;
            };
            let rect = canvas.get_bounding_client_rect();
            let w = self.0.st.borrow().w;
            let x = (press.x - rect.left()) * w / rect.width();
            let y = (press.y - rect.top()) * H / rect.height();
            self.with_game(|g| g.tap(x, y, now()));
            self.after_input();
        }

        /// The press `ev` belongs to, if it's the one that counts.
        fn press_of(&self, ev: &PointerEvent) -> Option<Press> {
            self.0
                .st
                .borrow()
                .press
                .filter(|p| p.pointer == ev.pointer_id())
        }

        pub(super) fn pointer_move(&self, ev: PointerEvent) {
            let Some(press) = self.press_of(&ev) else {
                return;
            };
            let press = press.moved_to(ev.client_x() as f64, ev.client_y() as f64);
            self.0.st.borrow_mut().press = Some(press);
            // swipe down to duck on touch screens
            if press.ducks_at(ev.client_y() as f64) {
                self.release_jump();
                self.set_duck(true);
            }
        }

        pub(super) fn pointer_up(&self, ev: PointerEvent) {
            let Some(press) = self.press_of(&ev) else {
                return;
            };
            self.end_press();
            let press = press.moved_to(ev.client_x() as f64, ev.client_y() as f64);
            if press.kind == PressKind::MayTap {
                self.tap(press);
                // The finger is already up: nothing is held in the run this may have started.
                self.release_jump();
            }
        }

        /// The pointer won't report its release here any more: the browser took it over, to scroll
        /// the page for example, or the canvas lost its capture. After a normal release there's no
        /// press left, and this does nothing.
        pub(super) fn pointer_lost(&self, ev: PointerEvent) {
            if self.press_of(&ev).is_some() {
                self.end_press();
            }
        }

        fn end_press(&self) {
            self.0.st.borrow_mut().press = None;
            self.release_jump();
            self.set_duck(false);
        }

        pub(super) fn special_pointer_down(&self, ev: PointerEvent) {
            // don't steal keyboard focus from the game
            ev.prevent_default();
            ev.stop_propagation();
            self.use_special();
        }

        // ---------- sharing ----------

        // Share the score. Privacy-safe by design: the text and the score-card image are
        // built in the browser from the run's own numbers (no name, device, or identifier),
        // nothing is sent to any server, and it only runs when the player taps the button.
        // We hand them to the OS share sheet (Web Share API). The image is what actually
        // posts to Instagram/Facebook, which don't accept pre-filled text.
        fn share_text(&self) -> String {
            let ui = self.0.ui;
            let pts = locale_string(ui.last_score.get_untracked().floor());
            let best = if ui.last_is_best.get_untracked() {
                " (new best!)"
            } else {
                ""
            };
            let name = ui
                .friend
                .get_untracked()
                .map(|f| f.name)
                .unwrap_or_default();
            format!(
                "🚀 I scored {pts} as {name} in Crosby's Cosmic Dash!{best}\nPlay at {}/freebies/cosmic-dash",
                crate::seo::SITE_URL
            )
        }

        fn flash(&self, msg: String) {
            let share_msg = self.0.ui.share_msg;
            share_msg.set(msg);
            *self.0.share_timer.borrow_mut() =
                Some(Timeout::new(2600, move || share_msg.set(String::new())));
        }

        pub(super) fn share_score(&self) {
            // One share per score at a time. Some share sheets never report back, so a new score
            // doesn't wait for an earlier one's.
            let score = self.0.scores.get();
            if self.0.sharing.replace(Some(score)) == Some(score) {
                return;
            }
            let text = self.share_text();
            self.0.ui.share_msg.set(String::new());
            self.0.share_timer.borrow_mut().take();
            let this = self.clone();
            spawn_local(async move {
                this.share(text, score).await;
                if this.0.sharing.get() == Some(score) {
                    this.0.sharing.set(None);
                }
            });
        }

        /// Whether `score` is still the one on the page.
        fn is_shown(&self, score: u32) -> bool {
            !self.0.destroyed.get() && self.0.scores.get() == score
        }

        /// Shares `score`. Once a newer one is on the page, it says and saves nothing more.
        async fn share(&self, text: String, score: u32) {
            // so the card text uses Nunito, not a fallback
            if let Some(ready) = fonts_ready() {
                let _ = JsFuture::from(ready).await;
            }
            // on failure, fall back to text-only sharing
            let file = self.build_score_card().await.ok();
            if !self.is_shown(score) {
                return;
            }
            let nav = get(&window(), "navigator");
            let saved = "Saved your score card — post it on Instagram or Facebook!".to_string();
            let copied = "Copied — paste it anywhere!".to_string();

            let files = || -> JsValue { file.iter().cloned().collect::<Array>().into() };
            let can_share_file = file.is_some()
                && call(&nav, "canShare", &[obj(&[("files", files())]).into()])
                    .and_then(Result::ok)
                    .is_some_and(|v| v.is_truthy());
            let result: Result<(), JsValue> = if can_share_file {
                let data = obj(&[("files", files()), ("text", text.clone().into())]);
                settle(call(&nav, "share", &[data.into()]))
                    .await
                    .unwrap_or(Ok(JsValue::UNDEFINED))
                    .map(drop)
            } else if get(&nav, "share").is_function() {
                let data = obj(&[("text", text.clone().into())]);
                settle(call(&nav, "share", &[data.into()]))
                    .await
                    .unwrap_or(Ok(JsValue::UNDEFINED))
                    .map(drop)
            } else if let Some(file) = &file {
                // desktop browsers without Web Share: save the card to post manually
                download_file(file);
                self.flash(saved.clone());
                Ok(())
            } else if let Some(write) = settle(call(
                &get(&nav, "clipboard"),
                "writeText",
                &[text.clone().into()],
            ))
            .await
            {
                write.map(|_| {
                    if self.is_shown(score) {
                        self.flash(copied.clone());
                    }
                })
            } else {
                self.flash(format!("Copy: {text}"));
                Ok(())
            };

            let Err(err) = result else { return };
            // AbortError = the player dismissed the share sheet; nothing to report.
            let dismissed = get(&err, "name").as_string().as_deref() == Some("AbortError");
            if dismissed || !self.is_shown(score) {
                return;
            }
            if let Some(file) = &file {
                download_file(file);
                self.flash(saved);
            } else {
                let copy = settle(call(&get(&nav, "clipboard"), "writeText", &[text.into()])).await;
                if !self.is_shown(score) {
                    return;
                }
                match copy {
                    Some(Ok(_)) => self.flash(copied),
                    _ => self.flash("Couldn't share — long-press to copy your score.".to_string()),
                }
            }
        }

        // Draw a 1080×1080 share card on an off-screen canvas and return it as a PNG File.
        // All inputs are local (game numbers + same-origin sprites), so the canvas is never
        // tainted and nothing leaves the device.
        async fn build_score_card(&self) -> Result<File, JsValue> {
            const S: f64 = 1080.0;
            let ui = self.0.ui;
            let friend = ui.friend.get_untracked().unwrap_or_default();
            let last_score = ui.last_score.get_untracked();
            let last_is_best = ui.last_is_best.get_untracked();

            let cv: HtmlCanvasElement = document().create_element("canvas")?.dyn_into()?;
            cv.set_width(S as u32);
            cv.set_height(S as u32);
            let g: CanvasRenderingContext2d = cv
                .get_context("2d")?
                .ok_or_else(|| JsValue::from_str("no 2d context"))?
                .dyn_into()?;

            // deep-space background
            let grad = g.create_linear_gradient(0.0, 0.0, 0.0, S);
            grad.add_color_stop(0.0, SKY_TOP)?;
            grad.add_color_stop(0.55, SKY_MID)?;
            grad.add_color_stop(1.0, SKY_LOW)?;
            g.set_fill_style_canvas_gradient(&grad);
            g.fill_rect(0.0, 0.0, S, S);

            // scattered stars
            let rnd = js_sys::Math::random;
            for _ in 0..80 {
                g.set_global_alpha(0.35 + rnd() * 0.6);
                g.set_fill_style_str("#fff6e3");
                g.begin_path();
                g.arc(
                    rnd() * S,
                    rnd() * S * 0.85,
                    rnd() * 2.4 + 0.6,
                    0.0,
                    std::f64::consts::TAU,
                )?;
                g.fill();
            }
            g.set_global_alpha(1.0);
            g.set_text_align("center");

            // title
            g.set_font("700 54px Nunito, sans-serif");
            g.set_fill_style_str(TEXT);
            g.fill_text("CROSBY'S COSMIC DASH", S / 2.0, 135.0)?;

            // character sprite (reuse the already-loaded, same-origin game image)
            let img = self
                .0
                .images
                .borrow()
                .iter()
                .find(|(id, _)| *id == friend.id)
                .map(|(_, img)| img.clone());
            if let Some(img) = img.filter(|i| i.complete() && i.natural_width() > 0) {
                let h = 330.0;
                let w = img.natural_width() as f64 / img.natural_height() as f64 * h;
                let top = 175.0;
                g.save();
                if friend.flip {
                    g.translate(S / 2.0 + w / 2.0, top)?;
                    g.scale(-1.0, 1.0)?;
                    g.draw_image_with_html_image_element_and_dw_and_dh(&img, 0.0, 0.0, w, h)?;
                } else {
                    g.draw_image_with_html_image_element_and_dw_and_dh(
                        &img,
                        S / 2.0 - w / 2.0,
                        top,
                        w,
                        h,
                    )?;
                }
                g.restore();
            }

            let pts = locale_string(last_score.floor());
            // big score with maroon drop shadow in the cover palette
            g.set_font("700 190px Nunito, sans-serif");
            g.set_fill_style_str(TITLE_SHADOW);
            g.fill_text(&pts, S / 2.0 + 7.0, 727.0)?;
            g.set_fill_style_str(TITLE);
            g.fill_text(&pts, S / 2.0, 720.0)?;

            g.set_font("700 46px Nunito, sans-serif");
            g.set_fill_style_str(TEXT);
            g.fill_text(&format!("points as {}", friend.name), S / 2.0, 795.0)?;

            if last_is_best {
                g.set_font("700 40px Nunito, sans-serif");
                g.set_fill_style_str(GOLD);
                g.fill_text("★ NEW BEST! ★", S / 2.0, 862.0)?;
            }

            g.set_font("700 42px Nunito, sans-serif");
            g.set_fill_style_str("rgba(255,246,227,0.85)");
            g.fill_text("catchupwithalice.com", S / 2.0, S - 72.0)?;

            let blob = JsFuture::from(Promise::new(&mut |resolve: Function, _reject| {
                let failed = resolve.clone();
                let done = Closure::once_into_js(move |blob: JsValue| {
                    let _ = resolve.call1(&JsValue::NULL, &blob);
                });
                if cv
                    .to_blob_with_type(done.unchecked_ref(), "image/png")
                    .is_err()
                {
                    let _ = failed.call1(&JsValue::NULL, &JsValue::NULL);
                }
            }))
            .await?;
            if blob.is_null() || blob.is_undefined() {
                return Err(JsValue::from_str("toBlob failed"));
            }
            let opts = FilePropertyBag::new();
            opts.set_type("image/png");
            File::new_with_blob_sequence_and_options(
                &Array::of1(&blob),
                "cosmic-dash-score.png",
                &opts,
            )
        }
    }

    fn download_file(file: &File) {
        let Ok(url) = web_sys::Url::create_object_url_with_blob(file) else {
            return;
        };
        let doc = document();
        if let Ok(a) = doc.create_element("a") {
            let _ = a.set_attribute("href", &url);
            let _ = a.set_attribute("download", &file.name());
            if let Some(body) = doc.body() {
                let _ = body.append_child(&a);
            }
            if let Some(a) = a.dyn_ref::<HtmlElement>() {
                a.click();
            }
            a.remove();
        }
        Timeout::new(1000, move || {
            let _ = web_sys::Url::revoke_object_url(&url);
        })
        .forget();
    }
}

#[cfg(test)]
mod reviewer_pointer_tests {
    use super::{Press, PressKind};

    fn press(kind: PressKind) -> Press {
        Press {
            pointer: 17,
            x: 100.0,
            y: 200.0,
            kind,
        }
    }

    #[test]
    fn tap_slop_is_radial_and_includes_the_boundary() {
        let waiting = press(PressKind::MayTap);
        assert_eq!(waiting.moved_to(112.0, 200.0), waiting);
        assert_eq!(waiting.moved_to(100.0, 188.0), waiting);
        assert_eq!(waiting.moved_to(111.999, 200.0), waiting);
        assert_eq!(
            waiting.moved_to(112.001, 200.0).kind,
            PressKind::Dragged
        );
        assert_eq!(waiting.moved_to(109.0, 209.0).kind, PressKind::Dragged);
    }

    #[test]
    fn an_excursion_disqualifies_tap_even_after_returning_to_origin() {
        let waiting = press(PressKind::MayTap);
        let dragged = waiting.moved_to(120.0, 200.0);
        assert_eq!(dragged.kind, PressKind::Dragged);
        assert_eq!(dragged.pointer, waiting.pointer);
        assert_eq!((dragged.x, dragged.y), (waiting.x, waiting.y));
        assert_eq!(dragged.moved_to(100.0, 200.0), dragged);
    }

    #[test]
    fn running_press_never_becomes_a_waiting_or_dragged_tap() {
        let running = press(PressKind::InRun);
        assert_eq!(running.moved_to(400.0, 600.0), running);
        assert_eq!(running.moved_to(0.0, 0.0), running);
        assert_eq!(running.moved_to(100.0, 200.0), running);
    }

    #[test]
    fn downward_swipe_requires_running_and_strictly_more_than_24_pixels() {
        let running = press(PressKind::InRun);
        for y in [0.0, 200.0, 223.999, 224.0] {
            assert!(!running.ducks_at(y));
        }
        assert!(running.ducks_at(224.001));
        assert!(running.ducks_at(260.0));
        for kind in [PressKind::MayTap, PressKind::Dragged] {
            assert!(!press(kind).ducks_at(260.0));
        }
    }
}
