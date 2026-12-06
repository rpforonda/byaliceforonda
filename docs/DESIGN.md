# Design documentation — catchupwithalice.com

The visual language for Alice Foronda's site. The tone is **warm, playful, and
child-friendly** — a warm off-white page, deep brown ink, a confident vermilion accent,
rounded shapes, gentle motion, and lowercase navigation. This document records the design as
it is actually built, so it can be reproduced and extended consistently.

> For stack, structure, and how to run the site, see the [README](../README.md).

> **Where things are.** Pages are Leptos components in `app/src/pages/`, shared pieces in
> `app/src/components/`, the header and footer in `app/src/layout.rs`. Shared CSS is in
> `styles/app.css`, per-page CSS in `styles/pages/`, fonts in `styles/fonts.css`; images,
> fonts and PDFs are in `public/`. The site is centred on Alice's brand collaborations
> (`/collaborate`), with the book and Hoksi Haus as their own pages. Page view transitions and
> responsive image `srcset` from the old SvelteKit site were not ported. The
> Content-Security-Policy and the other security headers are set in `public/_headers`.

---

## 1. Color

Colors are applied as **inline hex values and Tailwind utilities** directly in the markup
(e.g. `bg-[#fbf7f2]`, `text-[#3a1a14]`) and in the page CSS. Tailwind is the v4 standalone
CLI (`scripts/tailwind.sh`). There are no theme tokens yet: a former `tailwind.config.js`
palette was never read by Tailwind v4 and has been removed; its values are kept below as
reference. Treat the values below as the source of truth.

### Palette A (in use)

Taken from the header logo. The shell (header, nav, footer, focus outlines) and every page use
it; the home page and `/collaborate` use it throughout, with their shared pieces
(`.creator-card`, `.creator-button`, `.creator-eyebrow`) in `styles/pages/creator.css`.

| Role                   | Value     | Where                                                    |
| ---------------------- | --------- | -------------------------------------------------------- |
| **Page**               | `#fbf7f2` | App shell and section backgrounds                        |
| **Ink**                | `#3a1a14` | Headings, the nav strip and footer base, outline buttons |
| **Body text**          | `#5c3d33` | Paragraph copy                                           |
| **Blush**              | `#fbe3e3` | The home page's opening section only; light text on ink  |
| **Accent (vermilion)** | `#c8260a` | Buttons, menu button, focus outlines (hover `#a51f08`)   |
| **Sage**               | `#4a5a40` | Small uppercase labels (`.creator-eyebrow`)              |
| **Footer band**        | `#f2e6db` | Footer band and logo disc                                |
| **Surface white**      | `#ffffff` | Header bar, menu panel, cards                            |
| **Characters section** | `blue-900`| `/book`: the dark section behind the character cards     |

Ink is 14.7:1 on the page, body text 9.1:1, and white on the accent 5.6:1 (7.5:1 on hover).
The site's first palette (sky `#d7e6ff`, ink `#352f47`, body `#4c465f`, rose `#d2234c`) is
left only in the text under the Cosmic Dash game and the focus outlines on the order status
page.

### Brand reference tokens (not wired up)

Kept as the intended broader palette should the project move tokens into an `@theme` block:

- **primary** — `#d2234c` · dark `#b31d41` · light `#e8365e` · red `#db2108`
- **accent** — gold `#ffd28d` · blue `#8fd3ff` · pink `#ffb4c6` · light-blue `#c7e9ff` ·
  orange `#f09a58` · green `#7fa66d` · dark-green `#25533F` · olive `#6b8a32`
- **text** — dark `#1b1b1d` · dark-blue `#0b1a2d` · navy `#052238`
- **bg** — pink-light `#ffe0ec` · pink-soft `#ffe8f0` · blue-soft `#e6f0ff`

> **Recommendation:** promote the in-use values into an `@theme` block in `styles/app.css` so
> color is defined once and referenced as utilities. Until then, new work should reuse the hex
> values in the *Palette A* table rather than invent shades.

### Hoksi Haus palette (`/hoksi-haus`)

The banner studio's page keeps the site shell (header, nav, footer, page background) and uses
the studio's own colors inside it. The order status and admin pages use the same cards and
buttons (`styles/pages/hoksi-haus.css`), and the home page's Hoksi Haus section uses its
colors and button.

| Role             | Value     | Where                                          |
| ---------------- | --------- | ---------------------------------------------- |
| **Hoksi brown**  | `#3c1f08` | Logo, text, buttons, card borders, step badges |
| **Hoksi cream**  | `#fff6e3` | Cards, button text                             |
| **Button hover** | `#5a3214` | Hover fill for the brown buttons               |

Brown text is 14.0:1 on cream and 14.2:1 on the page, and cream text on the brown buttons is
14.0:1 (10.3:1 on hover). Cream on the page is only 1.01:1, so cream cards always get a 2px
brown border and a soft brown shadow (`.hoksi-card`) to show their edges. The logo is
brown only, so it needs a light background.

---

## 2. Typography

**Nunito** is the primary typeface, applied at the shell via inline
`font-family: 'Nunito', sans-serif`. Headings lean heavy and lowercase for a playful,
approachable feel (`font-black`, `lowercase`, slight letter-spacing e.g. `tracking-[0.04em]`).

- **Body & UI:** Nunito (400 / 600 / 700)
- **Header wordmark:** Momo Signature 400 (`.header-wordmark`)
- **Typed signatures:** Playwrite TZ 400, the same face as on the invoice PDF
- **Secondary:** Poppins 400 (declared, `.poppins-regular`; no page uses it today)
- **About-page letter only:** Lora 400 and 400 italic (body, with the book title in italic)
  and Ms Madi 400 (the "Hello." and the signature). They're in deep red `#912d2f` on cream
  paper `#f2f1e9`, matching the original letter artwork. They're declared with the others
  but used only on `/about`, so browsers download them only there.

Fonts are **self-hosted** — the `@fontsource` `.woff2` subsets are committed under
`public/fonts/` (with their OFL licences) and declared in `styles/fonts.css`, which the build
puts in front of the Tailwind output, so the build needs no npm. There are **no third-party
font requests**, so no visitor IPs are sent to Google and the site stays cookieless — matching
its privacy posture. The character names on `/book` ask for `Inter`, which is not bundled, so
they fall back to the system sans.

### Type treatment conventions

- Page titles: `text-4xl`/`text-5xl`, `font-black`, `lowercase`, ink `#3a1a14`.
- Navigation: `lowercase`, `font-semibold`, `tracking-[0.05em]`.
- Body copy: `text-base`/`text-lg`, body text `#5c3d33`, generous max-width.
- Sizes that pair a mobile and a desktop size (titles 36→48px, section headings 24→30px, body
  16→18px) grow smoothly between a 375px phone and the 1100px page width
  (`fluid-text-*` classes, CSS `progress()`). They fall back to the jump at `md` in browsers
  without it.

---

## 3. Layout & spacing

- **Container:** `.page-shell` (defined in `styles/app.css`) centers content and caps width at
  **68.75rem (~1100px)** with responsive side gutters — `100% − 2rem` on mobile, `−3rem` at
  `sm`, `−4rem` at `xl`. Use it for every content section.
- **Header:** fixed on desktop (`md:fixed top-0`), static on mobile. Two stacked bars — a white
  bar with the round logo and the wordmark over an ink (`#3a1a14`) nav strip. `<main>` adds top padding
  (`md:pt-36 lg:pt-40`) to clear the fixed header.
- **Sections:** full-bleed colored bands (page `#fbf7f2`, blush, ink, cream, `blue-900`, etc.)
  with inner content constrained by `.page-shell`. Sections use `overflow-hidden` to contain
  decorative art.
- **Footer:** layered bands (page → `#f2e6db` → ink `#3a1a14`) with a circular author logo
  straddling the seam, a centered wordmark, social icons, the nav again, and a copyright line
  that links to the privacy page.
- **Breakpoints:** standard Tailwind (`sm` 640, `md` 768, `lg` 1024, `xl` 1280). Mobile-first;
  the desktop nav (`hidden md:flex`) swaps to a button-triggered dropdown menu below `md`.

---

## 4. Components & patterns

| Component            | Behavior                                                                 |
| -------------------- | ------------------------------------------------------------------------ |
| **Header + nav**     | Logo links home; desktop shows inline lowercase nav; mobile shows a vermilion "Menu" button opening a dropdown (`app/src/layout.rs`). |
| **Mobile menu**      | Toggled on click; closes on outside click or `Escape` (returns focus to the button); `aria-expanded` / `aria-controls` wired up. |
| **Buttons / CTAs**   | Rounded pills: `.creator-button` (vermilion fill, white text) and `.creator-button-outline` (ink border) on Alice's pages, `.hoksi-button` (brown) on the Hoksi Haus, order status and admin pages. Button and pill labels are trimmed to cap height and baseline (`.trim-text`, where `text-box` is supported), so they sit optically centered at the same size. |
| **Character cards**  | `/book`: Carla, Crosby, Tank in the `blue-900` characters section under falling stars, each with art + a short bio (`components/characters.rs`). |
| **Newsletter popup** | `/book`: a "Join Crosby's Crew" button opens a modal with a backdrop, a close button and the MailerLite `<iframe>` (fixed `src`). Nothing loads from MailerLite until the button is pressed. It closes on `Escape`, a backdrop click or the close button (`components/newsletter_popup.rs`). |
| **Buy button**       | Single "buy on amazon" button opening the Amazon listing in a new tab with `rel="noopener noreferrer"` (the Shopify store is closed). |
| **Freebie tiles**    | Coloring-page thumbnails linking to printable PDFs in a new tab.         |
| **Page backdrop**    | `/book`: the night-sky illustration fills the screen below the header and stays put; the content starts 80% of the way down the first screen, then scrolls up over it (`components/page_backdrop.rs`). No tint. |
| **About letter**     | `/about`: Alice's photo shows first, at its own size at most, with rounded corners and a soft shadow; then it fades out as her hello letter (real text on cream paper) fades in in the same spot. |
| **Cosmic Dash game** | Canvas endless-runner on its own page, promoted on `/freebies` (see §4a). |
| **Collaborate page** | `/collaborate`: what a collaboration can look like, how it works, an "In numbers" block with a few public figures per platform (shown only once there are figures; never added across platforms), and the inquiry form (`components/inquiry_form.rs`). |
| **Hoksi Haus page**  | Five full-width sheets that stack as you scroll (see §5): the logo with "how to order" and "order status" buttons; an endless "recent work" filmstrip (photos side by side at one height drifting slowly left, brown round arrow buttons at its sides and a small pause/play button below; a "coming soon" card until there are photos); a sizes & prices card (prices from the admin page's price list); three numbered "how to order" cards; and the on-site order form (`components/order_form.rs`). The gallery starts with the photos that ship with the site and switches to the list saved on the admin page (`/api/gallery`). Uses the Hoksi Haus palette (§1). |
| **Order form**       | Guest order form on `/hoksi-haus#order`: per-field errors from the browser and the Worker, an error summary, a month calendar that greys out days that are taken or blocked (`components/calendar.rs`), filament types and colours in stock for 3D prints, a honeypot and Turnstile. |
| **Full-size photo**  | Tapping a gallery photo opens it in a popover (no script): a cream card with a brown edge over a dimmed page, sized to fit the screen, with a close button under it. Neither the carousel nor this view shows captions; each photo's title is only in its button label and the popover's accessible name. It closes on Esc, a click outside or the button, and focus returns to the photo. It appears and disappears without animation. |
| **Order status page** | `/hoksi-haus/order-status`: the order, its proofs (photos, a 3D model turned with WebGL in `components/model_viewer.rs`, or a print proof with its price), the message thread, signing the sales agreement (`components/signature.rs`), cancelling, and asking for a fresh link by email. |
| **Admin page**       | `/admin`, behind Cloudflare Access, not in the nav: tabs for orders (with the calendar of blocked days, price list, filaments and gallery), inquiries and analytics. |
| **Confirmations**    | A step that can't be undone asks first in a small popover (`components/confirm_popover.rs`). |
| **Privacy page**     | Plain-language notice with lowercase section headings and underlined links; the footer's copyright line links to it. |
| **Shop page**        | `/shop`: a "coming soon" note, not in the nav and `noindex`. |
| **404 page**         | "page not found" with a link home; Workers Static Assets serves it for unknown paths. |

### 4a. Crosby's Cosmic Dash (game)

A `<canvas>` endless-runner (engine and in-game palette in `cosmic-dash/src/`, UI in
`app/src/components/cosmic_dash_game.rs`) themed to the book's characters —
the brand's most interactive surface. It is designed to feel like a storybook toy rather than
an arcade game.

- **Framing:** sits in a rounded, white-bordered "game-frame" over the page background with a
  soft drop shadow — the same rounded language as the rest of the site.
- **Where it lives:** its own page, `/freebies/cosmic-dash`. `/freebies` promotes it above
  the coloring pages with a **game card**: the white-bordered rounded frame around a night-sky
  gradient (`#120f33 → #2b2466 → #4f3a8c`) with a few gold `★` / `✦` sparkles, a small
  "FREE GAME" kicker in `#ffd28d`, the title in the cover's yellow `#f3d36f` with a maroon
  `#7c2b28` offset shadow, a one-line pitch, a vermilion `#c8260a` "play now ▶" pill, and the three
  sprites standing on a strip of the lavender moon ground. The whole card is one link.
- **Everything in the canvas (wide screens):** there's no picker or skill card around the game.
  The **intro screen is the character select**, drawn on the canvas over the live scene in a
  translucent `rgba(18,15,51,0.72)` panel: the yellow/maroon title; three friend cards (sprite
  on a small glow, name, 5 gold power stars) with the chosen one filled and ringed in its
  accent (Crosby `#7dbd55`, Carla `#d68a4c`, Tank `#e8a24a`) and the others dimmed; the chosen
  friend's name in gold with their role (and "main hero" for Crosby); gold "Passive · …" and
  "Special · … (n ★)" labels with the descriptions wrapped beside them; and the controls in
  `#ffd28d` along the bottom. Hints use touch wording ("tap a friend…") or key names depending
  on the last input. The crash screen adds an outlined "◀ choose a friend" pill.
- **Narrow screens:** below 560 CSS px the 480-unit world is drawn at about 0.6–0.7× scale,
  so canvas text there is at least 18 units (about 12px on a 375px phone), shrinking only to
  fit its box. The intro keeps the title, the friend cards and a two-line gold hint ("tap a
  friend to choose" / "tap again to start"), and the page shows the friend's name, role,
  passive, special and the in-run controls as left-aligned `text-sm` `#352f47` text below the
  game. On wide screens that text is visually hidden, for screen readers. The high score is
  left off the narrow intro (no room beside the title); the in-run HUD shows it.
- **Load failure:** if the engine can't load, the game area says "The game didn't load. Check
  your connection, then reload the page." with a "reload the page" pill, or that the
  browser has WebAssembly turned off and how to play anyway. The strip under the game is
  hidden then.
- **Special button:** a ★ button tinted in the chosen friend's accent sits in a dark `#241d4a`
  strip under the canvas with the star count, and pulses gold when charged.
- **Size and full screen:** the game is up to 1024px wide (never narrower than the 768px text
  column, never taller than the window below the header); phones keep the page margins. A
  round outlined corner-arrows button left of the special button (and the F key) makes the
  frame full screen: the canvas is as big as fits above the strip, letterboxed on `#120f33`,
  and Android phones turn sideways into the wide layout. Leaving full screen pauses a run and
  scrolls the game back into view. The button is hidden where element full screen isn't
  available (iPhone Safari).
- **Characters:** colored sprites (`public/assets/game/`) made by painting the pencil sketches
  in the book-cover palette with the pencil kept on top (multiply), so they read like the
  book's watercolor art.
- **Art direction:** deep space drawn procedurally on the canvas — a `#120f33 → #4f3a8c` sky,
  twinkling parallax star layers, gold storybook stars, nebulae, ringed/blue planets, shooting
  stars, a lavender cratered moon surface, moon rocks, glowing teal/pink space crystals, and
  star-faced comets. Every 500 points the nebulae shift to a new zone palette with a
  "✦ entering the … ✦" banner. Titles keep the cover's yellow `#f3d36f` with maroon `#7c2b28`
  drop shadow; canvas text uses **Nunito** (redrawn once `document.fonts.ready`).
- **Motion:** continuous `requestAnimationFrame` loop while playing; a short particle "burst"
  on game-over. Note this canvas animation does **not** currently consult
  `prefers-reduced-motion` (acceptable because play is user-initiated and pausable, but worth a
  future toggle).
- **Share score:** the game-over screen shows the final score and a vermilion "share my score"
  button. It draws a 1080×1080 score-card **image** on an off-screen canvas (space gradient +
  the chosen character sprite + the score in the cover's gold/maroon, footer URL) and shares
  the image plus a caption via the Web Share API — an image is what Instagram/Facebook actually
  post, since they ignore pre-filled text. Fallbacks: text-only share, or saving the card on
  desktop. The card and text are built entirely client-side from the run's own numbers — **no
  name, identifier, or server call**, same-origin sprites so the canvas isn't tainted — so
  sharing adds no privacy surface.
- **Focus/affordances:** a 3px `#c8260a` focus-visible outline on the frame matches the
  site-wide focus treatment; the site's global image-hover zoom is disabled on the promo
  card's sprites so they don't jostle.

---

## 5. Motion

Motion is deliberate and soft, always gated for accessibility.

- **Page transitions:** not ported. The old SvelteKit site cross-faded routes with the View
  Transitions API; `styles/app.css` still has its `::view-transition-*` rules, but nothing
  starts a view transition on the Leptos site.
- **Decorative:** animated "falling stars" in the characters section on `/book`, driven by
  per-star CSS custom properties (`--size`, `--rotate`, randomized duration/delay).
- **Fades:** on `/about` the photo fades out as the letter fades in; on `/book` the content
  over the backdrop fades in after a moment (`.fade-in-late`).
- **Hover:** images inside links and buttons scale to `1.05`, and links/buttons ease
  color/transform changes, using a slow `cubic-bezier(0.165, 0.84, 0.44, 1)` (600–800ms) for a
  gentle feel.
- **Carousel drift (`/hoksi-haus`):** the "recent work" photos drift left at 30 px/s and loop forever. They pause on mouse hover, keyboard focus, touch (resuming 3 s later), an open photo and the pause button, and start paused for visitors who ask for reduced motion.
- **Stacked sheets (home, collaborate, hoksi haus):** on pages with more than one top-level section, each section is a full-width sheet that sticks under the header while the next one slides up over it, with a soft shadow along the incoming sheet's top edge. It's plain `position: sticky` with no animation, so it works in every browser, including iPhone and iPad. Single-section pages are unchanged.

**All of the above respects `prefers-reduced-motion: reduce`**, which collapses animation and
transition durations to ~0 and disables smooth scroll.

---

## 6. Accessibility

Baked in throughout:

- **Skip link** — "Skip to main content" appears on focus and jumps to `#main-content`.
- **Focus-visible** — 2px `#c8260a` outline with offset on all interactive elements; form
  controls get a matching high-contrast ring.
- **Keyboard** — mobile menu is fully operable, closes on `Escape`, and restores focus.
- **ARIA** — labeled nav toggle, social links, close buttons, and the newsletter iframe.
- **Reduced motion** — honored globally (see §5).
- **Images** — all carry `alt` text; `img { max-width:100%; height:auto; display:block }`
  keeps them responsive, and `width`/`height` attributes in the markup reserve space before
  they load. The non-editable body hides the text caret while preserving it on real form
  fields.

---

## 7. Imagery & voice

- **Art style:** soft, rounded, storybook character illustrations (Crosby, Tank, Carla) and
  decorative "blob" shapes; the warm off-white page `#fbf7f2` is the connective background
  throughout.
- **Assets:** images live in `public/assets/` (mostly WebP) and are served as-is, one size
  for every screen. The Hoksi Haus gallery photos that ship with the site are in
  `public/assets/hoksi/gallery/`, and photos added
  on the admin page come from `/api/gallery/{id}`. Printable freebies are PDFs in `public/`.
  The favicon is a 32px PNG plus a 180px `apple-touch-icon` cut from the round author logo.
- **Voice:** friendly, lowercase, kid-oriented ("join crosby's crew", "shop coming soon"),
  warm and encouraging in character bios.

---

## 8. Known design/implementation gaps

Documented so they aren't mistaken for intent:

1. **No color tokens** — colors are hardcoded hex values; move Palette A into `@theme` in
   `styles/app.css`.
2. **Old palette left over** — the text under the Cosmic Dash game and the order status
   page's focus outlines still use the first palette (§1).
3. **Text in artwork** — the book description on `/book` is an image with a hidden text
   transcript; real HTML text styled to match would be better for SEO and accessibility.
4. **Game & reduced motion** — Cosmic Dash's canvas loop ignores `prefers-reduced-motion`;
   consider a reduced-motion or "pause animations" affordance for motion-sensitive players.
5. **Game text is drawn, not HTML** — on wide screens the intro (character descriptions,
   controls) is painted on the canvas, so it can't be selected or zoomed as text. The component
   also renders the chosen friend's details as visually hidden text (visible on narrow screens),
   taking the controls wording from the engine (`Game::controls`), plus `aria-live`
   announcements of each character choice. The visually hidden help paragraph is still written
   separately; keep it in sync when the controls change.
