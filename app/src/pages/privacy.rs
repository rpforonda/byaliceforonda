//! The privacy page. Ported from `src/routes/privacy/+page.svelte` and updated for the
//! Cloudflare setup (hosting, the order Worker + D1, encryption, Turnstile); its styles are in
//! `styles/pages/privacy.css`.
use crate::components::mail_link::MailLink;
use crate::seo::{PageMeta, use_title};
use leptos::prelude::*;

pub fn meta() -> PageMeta {
    PageMeta::new(
        "/privacy",
        "Privacy | Alice Foronda",
        "What happens to your information on catchupwithalice.com: no cookies or analytics of its own, plus how the newsletter, collaboration inquiries and Hoksi Haus requests handle your details.",
    )
}

const CLOUDFLARE_PRIVACY_URL: &str = "https://www.cloudflare.com/privacypolicy/";
const RESEND_PRIVACY_URL: &str = "https://resend.com/legal/privacy-policy";

#[component]
pub fn Page() -> impl IntoView {
    use_title(&meta());
    view! {
        <section class="page-shell py-12 md:py-16">
            <div class="privacy mx-auto max-w-2xl text-[#5c3d33]">
                <h1 class="fluid-text-4xl-5xl text-center text-4xl font-black lowercase tracking-[0.04em] text-[#3a1a14] md:text-5xl">
                    "privacy"
                </h1>
                // Update to the switch-over date when catchupwithalice.com moves to this site.
                <p class="mt-2 text-center text-sm">"Last updated December 2, 2026"</p>

                <p class="mt-8">
                    "This page explains what happens to your information when you visit catchupwithalice.com, \
                     sign up for the newsletter, send a collaboration inquiry or request something from Hoksi Haus. \
                     The site is run by Alice Foronda."
                </p>

                <h2>"browsing this site"</h2>
                <ul>
                    <li>
                        "The site's own pages set no cookies and have no analytics, ads or tracking. The \
                         services named below (Cloudflare's spam check on the forms, and MailerLite's sign-up \
                         window if you open it) may set their own cookies, for their purposes only."
                    </li>
                    <li>
                        "Its fonts and images are served from the site itself, not from Google or other services."
                    </li>
                    <li>
                        "The site is hosted on Cloudflare, which processes every visitor's IP address to \
                         deliver the pages and protect the site from attacks (see "
                        <a href=CLOUDFLARE_PRIVACY_URL target="_blank" rel="noopener noreferrer">
                            "Cloudflare's privacy policy"
                        </a> ")."
                    </li>
                    <li>
                        "When you send a form or open an order's status page, the site's server keeps a \
                         short technical log of the request for up to 7 days, to find and fix faults. The log \
                         may name your order number or inquiry reference, but not your name, contact details \
                         or answers."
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
                    "On the book page, the \"Join Crosby's Crew\" button opens a sign-up window. It's provided \
                     by MailerLite, so your browser connects to MailerLite only when you open the window; \
                     MailerLite may set its own cookies inside it. If you sign up, MailerLite stores your email address so Alice can send you \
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

                <h2>"hoksi haus requests"</h2>
                <p>
                    "The " <a href="/hoksi-haus">"Hoksi Haus"</a>
                    " order form sends your answers to the site's own server (a Cloudflare Worker), which \
                     stores them in a Cloudflare D1 database. This covers painted banners, painted balls \
                     and 3D prints. Your name, email address, phone number, address \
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
                    <li>
                        <strong>"What's collected:"</strong>
                        " what you'd like made (a banner, a painted ball or a 3D print), your name, email \
                         address, phone number (optional), your address if you'd like it delivered, the date \
                         you need it, the occasion, your design ideas, whether you need it within a week, and \
                         how you'd like to receive it and pay. Depending on what you order, also the banner \
                         size, the kind of ball and whether Hoksi Haus should buy it, or the 3D print's size and colours. You also say whether Hoksi Haus may photograph your order and share the \
                         photos on social media."
                    </li>
                    <li>
                        <strong>"Why:"</strong>
                        " only to reply to your request, agree the design, price and date, and \
                         make what you ordered. It's never sold or used for marketing."
                    </li>
                    <li>
                        <strong>"Messages and proofs:"</strong>
                        " the messages, change requests and proof images on your order's status page are \
                         stored encrypted, like the rest of your order. A 3D print's proof model is deleted \
                         as soon as the order is completed or cancelled."
                    </li>
                    <li>
                        <strong>"Signing and invoice:"</strong>
                        " when you approve a proof, you sign the sales agreement by drawing or typing your \
                         signature. Your signature, the name you type and the time are stored encrypted with \
                         the order. They're printed on the signed agreement that comes with your invoice, a PDF \
                         emailed to you through Resend with the prices Hoksi Haus set. Hoksi Haus gets a \
                         copy of every invoice by email and keeps it for its records, as German tax law \
                         requires."
                    </li>
                    <li>
                        <strong>"Your status link:"</strong>
                        " it works for " {orders::TOKEN_TTL_DAYS} " days. If you ask for new links, they're \
                         emailed to the address on the order and the old ones stop working."
                    </li>
                    <li>
                        <strong>"How long it's kept:"</strong>
                        " an order is deleted automatically " {orders::RETAIN_CLOSED_ORDER_DAYS} " days after \
                         it's completed or cancelled, and any order is deleted after "
                        {orders::RETAIN_ANY_ORDER_DAYS} " days without a change. You can ask for it to be \
                         deleted sooner. Cloudflare's database backups keep deleted data for up to 30 days, \
                         and Resend keeps copies of the emails it delivered for its own retention period."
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
                    <li>
                        <strong>"How long it's kept:"</strong>
                        " an inquiry is deleted automatically " {orders::RETAIN_INQUIRY_DAYS} " days after its \
                         last change, or sooner if you ask. Backups keep it for up to 30 days after that."
                    </li>
                </ul>

                <h2>"your choices"</h2>
                <p>
                    "You can ask to see, correct or delete the details you sent with a Hoksi Haus request by \
                     emailing Hoksi Haus at " <MailLink /> ". For a collaboration inquiry, reply to the \
                     confirmation email you received after sending it. To leave the newsletter, use the unsubscribe link in any email. \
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
