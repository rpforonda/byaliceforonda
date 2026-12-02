//! The privacy page. Ported from `src/routes/privacy/+page.svelte` and updated for the
//! Cloudflare setup (hosting, the order Worker + D1, encryption, Turnstile); its styles are in
//! `styles/pages/privacy.css`. Lines marked `TODO(privacy)` state something not yet confirmed
//! for the new setup.
use crate::components::mail_link::MailLink;
use crate::seo::{PageMeta, use_title};
use leptos::prelude::*;

pub fn meta() -> PageMeta {
    PageMeta::new(
        "/privacy",
        "Privacy | Alice Foronda",
        "What happens to your information on catchupwithalice.com: no cookies or analytics, plus how the newsletter, collaboration inquiries and Hoksi Haus requests handle your details.",
    )
}

const CLOUDFLARE_PRIVACY_URL: &str = "https://www.cloudflare.com/privacypolicy/";
const RESEND_PRIVACY_URL: &str = "https://resend.com/legal/privacy-policy";

#[component]
pub fn Page() -> impl IntoView {
    use_title(&meta());
    view! {
        <section class="page-shell py-12 md:py-16">
            <div class="privacy mx-auto max-w-2xl text-[#4c465f]">
                <h1 class="fluid-text-4xl-5xl text-center text-4xl font-black lowercase tracking-[0.04em] text-[#352f47] md:text-5xl">
                    "privacy"
                </h1>
                // TODO(privacy): set to the date this version goes live.
                <p class="mt-2 text-center text-sm">"Last updated October 26, 2026"</p>

                <p class="mt-8">
                    "This page explains what happens to your information when you visit catchupwithalice.com, \
                     sign up for the newsletter, send a collaboration inquiry or request something from Hoksi Haus. \
                     The site is run by Alice Foronda."
                </p>

                <h2>"browsing this site"</h2>
                <ul>
                    // TODO(privacy): confirm Cloudflare sets no cookies on this zone (e.g. __cf_bm from
                    // bot protection) and that Cloudflare Web Analytics is off.
                    <li>"The site sets no cookies and has no analytics, ads or tracking."</li>
                    <li>
                        "Its fonts and images are served from the site itself, not from Google or other services."
                    </li>
                    // TODO(privacy): confirm what Cloudflare logs about visitors and for how long.
                    <li>
                        "The site is hosted on Cloudflare. Cloudflare logs every visitor's IP address for \
                         security purposes (see "
                        <a href=CLOUDFLARE_PRIVACY_URL target="_blank" rel="noopener noreferrer">
                            "Cloudflare's privacy policy"
                        </a> ")."
                    </li>
                </ul>

                <h2>"crosby's cosmic dash"</h2>
                <p>
                    "The game saves your best score in your browser's local storage. It stays on your device and \
                     is never sent anywhere. Sharing a score uses your device's own share menu, so it only goes \
                     where you choose to send it."
                </p>

                <h2>"newsletter"</h2>
                <p>
                    "On the book page, a sign-up window for Crosby's Crew opens after a few seconds or when you \
                     scroll down. It's provided by MailerLite, so your browser connects to MailerLite when the \
                     window appears. If you sign up, MailerLite stores your email address so Alice can send you \
                     the newsletter. Every email has an unsubscribe link. See "
                    <a
                        href="https://www.mailerlite.com/legal/privacy-policy"
                        target="_blank"
                        rel="noopener noreferrer"
                    >
                        "MailerLite's privacy policy"
                    </a>
                    "."
                </p>

                // TODO(privacy): the order form now also takes painted balls and 3D prints, not only banners.
                <h2>"hoksi haus banner requests"</h2>
                <p>
                    "The " <a href="/hoksi-haus">"Hoksi Haus"</a>
                    " order form sends your answers to the site's own server (a Cloudflare Worker), which \
                     stores them in a Cloudflare D1 database. Your name, email address, phone number, address \
                     and design notes are encrypted when they're stored."
                </p>
                <p>
                    "To block spam, the order form and the collaboration inquiry form use Cloudflare Turnstile. \
                     Only on the Hoksi Haus, order-status and collaborate pages, your browser loads a script from challenges.cloudflare.com to check that a person, \
                     not a bot, is sending the form (see "
                    <a href=CLOUDFLARE_PRIVACY_URL target="_blank" rel="noopener noreferrer">
                        "Cloudflare's privacy policy"
                    </a> ")."
                </p>
                <p>
                    "Right after you send an order or a collaboration inquiry, the site emails you a \
                     confirmation with your order number and status link, or your inquiry's reference. That \
                     email is sent through Resend, an email delivery service, which receives your email address \
                     and the confirmation's text to deliver it (see "
                    <a href=RESEND_PRIVACY_URL target="_blank" rel="noopener noreferrer">
                        "Resend's privacy policy"
                    </a> ")."
                </p>
                <ul>
                    // TODO(privacy): the order-status page also sends proof feedback and messages; say
                    // whether they're stored and encrypted.
                    <li>
                        <strong>"What's collected:"</strong>
                        " your name, email address, phone number (optional), your address if you'd like it \
                         delivered, the date you need it, the occasion, the size, your design ideas, whether you \
                         need it within a week, and how you'd like to receive it and pay."
                    </li>
                    <li>
                        <strong>"Why:"</strong>
                        " only to reply to your request, agree the design, price and date, and \
                         make your banner. It's never sold or used for marketing."
                    </li>
                    // TODO(privacy): confirm the Worker/D1 setup actually deletes orders once they're done.
                    <li>
                        <strong>"How long it's kept:"</strong>
                        " only as long as it's needed for your request and order, \
                         then it's deleted."
                    </li>
                    <li>
                        <strong>"Children under 13:"</strong>
                        " please ask a parent or guardian to send the request for \
                         you."
                    </li>
                </ul>

                <h2>"collaboration inquiries"</h2>
                <p>
                    "The inquiry form on the " <a href="/collaborate">"collaborate"</a>
                    " page is for companies and media who'd like to work with Alice. It sends your answers to \
                     the same server as the order form, which stores them in the same Cloudflare D1 database, \
                     encrypted when they're stored, just like orders. It's protected by Cloudflare Turnstile, as \
                     described above."
                </p>
                <ul>
                    <li>
                        <strong>"What's collected:"</strong>
                        " your name, email address, company or brand, and your message, plus your company's \
                         website, budget and timeline if you give them."
                    </li>
                    <li>
                        <strong>"Why:"</strong>
                        " only to reply to your inquiry and discuss a possible collaboration. It's never sold or \
                         used for marketing."
                    </li>
                    // TODO(privacy): confirm how long inquiries are kept and that they're deleted after.
                    <li>
                        <strong>"How long it's kept:"</strong>
                        " only as long as it's needed to discuss your inquiry, then it's deleted."
                    </li>
                </ul>

                <h2>"your choices"</h2>
                // TODO(privacy): give an address for inquiry data requests from someone who hasn't
                // had a reply yet (the only address on the site is Hoksi Haus's).
                <p>
                    "You can ask to see, correct or delete the details you sent with a banner request by emailing \
                     Hoksi Haus at " <MailLink /> ". For a collaboration inquiry, reply to Alice's email about it. To leave the newsletter, use the unsubscribe link in any email. \
                     If you live in the EU or UK, you can also complain to your local data protection authority."
                </p>

                <h2>"other sites"</h2>
                <p>
                    "Links to Amazon, Instagram and TikTok open those sites, and their own privacy \
                     policies apply there."
                </p>
            </div>
        </section>
    }
}
