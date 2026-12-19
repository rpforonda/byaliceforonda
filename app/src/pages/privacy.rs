//! The privacy page: who runs the site, which services see your details, what each form
//! collects, why, on what legal basis and for how long. Its styles are in
//! `styles/pages/privacy.css`.
use crate::components::mail_link::MailLink;
use crate::seo::{PageMeta, use_title};
use leptos::prelude::*;

pub fn meta() -> PageMeta {
    PageMeta::new(
        "/privacy",
        "Privacy | Alice Foronda",
        "What happens to your information on catchupwithalice.com: who runs the site, which services see your details, and what the newsletter, collaboration inquiries and Hoksi Haus orders collect and keep.",
    )
}

const CLOUDFLARE_PRIVACY_URL: &str = "https://www.cloudflare.com/privacypolicy/";
const RESEND_PRIVACY_URL: &str = "https://resend.com/legal/privacy-policy";
const MAILERLITE_PRIVACY_URL: &str = "https://www.mailerlite.com/legal/privacy-policy";
const GOOGLE_PRIVACY_URL: &str = "https://policies.google.com/privacy";

/// One service the site uses: its name, what it does for the site, and its privacy policy.
#[component]
fn Provider(name: &'static str, role: &'static str, url: &'static str) -> impl IntoView {
    view! {
        <li>
            <strong>{name}</strong>
            ": "
            {role}
            " ("
            <a href=url target="_blank" rel="noopener noreferrer">
                "privacy policy"
            </a>
            ")"
        </li>
    }
}

#[component]
pub fn Page() -> impl IntoView {
    use_title(&meta());
    view! {
        <section class="page-shell py-12 md:py-16">
            <div class="privacy mx-auto max-w-2xl text-[#5c3d33]">
                <h1 class="fluid-text-4xl-5xl text-center text-4xl font-black lowercase tracking-[0.04em] text-[#3a1a14] md:text-5xl">
                    "privacy"
                </h1>
                <p class="mt-2 text-center text-sm">"Last updated December 6, 2026"</p>

                <p class="mt-8">
                    "This page explains what happens to your information when you visit \
                     catchupwithalice.com, sign up for the newsletter, send a collaboration inquiry or \
                     order from Hoksi Haus."
                </p>

                <h2>"who's responsible"</h2>
                <p>
                    "catchupwithalice.com is run by Alice Foronda. Hoksi Haus orders are handled by \
                     Hoksi Haus. For any question about your data, email " <MailLink /> "."
                </p>

                <h2>"the short version"</h2>
                <ul>
                    <li>"The site sets no cookies of its own and has no analytics, ads or tracking."</li>
                    <li>"Its fonts and images come from the site itself, not from Google or others."</li>
                    <li>
                        "What you send in an order or inquiry is used only to answer you and do what \
                         you asked. It's never sold or used for marketing. Photos of your order are \
                         shared only if you said yes."
                    </li>
                    <li>
                        "In orders and inquiries, your name, contact details, design notes, messages, \
                         proofs and signature are stored encrypted."
                    </li>
                    <li>"The newsletter is separate and run by MailerLite (see below)."</li>
                </ul>

                <h2>"services the site uses"</h2>
                <ul>
                    <Provider
                        name="Cloudflare"
                        role="hosts the site and stores form answers. It sees every visitor's IP address \
                              to deliver pages and block attacks, and runs the spam check on the forms, \
                              which may set its own cookie. Short error logs are kept for up to 7 days."
                        url=CLOUDFLARE_PRIVACY_URL
                    />
                    <Provider
                        name="Resend"
                        role="sends the site's emails: order and inquiry confirmations, status links, \
                              order update emails and invoices. It receives your email address and each \
                              email's content, including the invoice PDF."
                        url=RESEND_PRIVACY_URL
                    />
                    <Provider
                        name="MailerLite"
                        role="runs the newsletter. Its sign-up window loads only when you open it, and \
                              may set its own cookies."
                        url=MAILERLITE_PRIVACY_URL
                    />
                    <Provider
                        name="Google (Gmail)"
                        role="Hoksi Haus's email inbox. It holds emails you send to Hoksi Haus and the \
                              copies of invoices sent to it."
                        url=GOOGLE_PRIVACY_URL
                    />
                </ul>
                <p>
                    "Cloudflare, Resend and Google are US companies, so your data may be handled in the \
                     US. Each says it is certified under the EU-US Data Privacy Framework and also uses \
                     the EU's standard contractual clauses, the safeguards the GDPR requires for this."
                </p>

                <h2>"hoksi haus orders"</h2>
                <ul>
                    <li>
                        <strong>"What's collected:"</strong>
                        " what you'd like made and its details (size, colours, the kind of ball), your \
                         name, email, phone number (optional), your address if you want delivery, the \
                         date you need it, the occasion, your design ideas, rush, pick-up or delivery, \
                         how you'll pay, and whether Hoksi Haus may share photos of your order."
                    </li>
                    <li>
                        <strong>"Messages, proofs and signing:"</strong>
                        " the messages and proofs on your order's status page, and the signature you \
                         give when you approve the final proof and agree to the order, are stored with \
                         your order. The signed agreement \
                         is printed on your invoice, which is emailed to you."
                    </li>
                    <li>
                        <strong>"Why and on what basis:"</strong>
                        " to agree the details, make and hand over your order (to carry out the order you \
                         asked for, GDPR Art. 6(1)(b)). Sharing photos of your order only if you said yes \
                         (your consent, Art. 6(1)(a)); you can withdraw it at any time by email. Keeping \
                         invoices because tax law requires it (Art. 6(1)(c))."
                    </li>
                    <li>
                        <strong>"Your status link:"</strong>
                        " works for " {orders::TOKEN_TTL_DAYS} " days. A new link, sent to the email on \
                         the order, leaves earlier links valid until they expire or Hoksi Haus revokes them."
                    </li>
                    <li>
                        <strong>"How long it's kept:"</strong>
                        " a completed or cancelled order is deleted automatically "
                        {orders::RETAIN_CLOSED_ORDER_DAYS}
                        " days after its last change, and any order after " {orders::RETAIN_ANY_ORDER_DAYS}
                        " days without a change. A 3D model proof is removed from the site's storage \
                         when the order closes, though backups keep it for a while (see below). \
                         Invoices are kept as long as German tax law requires. You can ask for anything \
                         else to be deleted sooner."
                    </li>
                    <li>
                        <strong>"Under 13:"</strong>
                        " please ask a parent or guardian to send the request for you."
                    </li>
                </ul>

                <h2>"collaboration inquiries"</h2>
                <ul>
                    <li>
                        <strong>"What's collected:"</strong>
                        " your name, email, company or brand and message, and your website, budget and \
                         timeline if you give them."
                    </li>
                    <li>
                        <strong>"Why and on what basis:"</strong>
                        " to reply and discuss working together (steps toward an agreement you asked \
                         about, GDPR Art. 6(1)(b))."
                    </li>
                    <li>
                        <strong>"How long it's kept:"</strong>
                        " deleted automatically " {orders::RETAIN_INQUIRY_DAYS} " days after its last \
                         change, or sooner if you ask."
                    </li>
                </ul>

                <h2>"newsletter"</h2>
                <p>
                    "If you join Crosby's Crew on the book page, MailerLite keeps your email address so \
                     Alice can send you the newsletter (your consent, GDPR Art. 6(1)(a)). Every email has \
                     an unsubscribe link, and unsubscribing withdraws your consent."
                </p>

                <h2>"spam checks and security"</h2>
                <p>
                    "Delivering the site, blocking attacks, the spam check on the forms and limiting how \
                     often a form can be sent all rely on keeping the site working and safe (legitimate \
                     interest, GDPR Art. 6(1)(f)). For the limit, the site keeps coded identifiers based on \
                     your network address or, when you ask for new status links, the email on your \
                     order, with a count of requests. A daily cleanup clears old records."
                </p>

                <h2>"crosby's cosmic dash"</h2>
                <p>
                    "The game keeps your best score on your own device. It's never sent anywhere."
                </p>

                <h2>"backups"</h2>
                <p>
                    "Cloudflare's database backups keep deleted data for up to 30 days. Resend keeps copies \
                     of the emails it delivered for its own retention period."
                </p>

                <h2>"your rights"</h2>
                <p>
                    "You can ask to see, correct, delete or receive a copy of your data, to limit its use, \
                     or object to it. Email " <MailLink /> ", or for a collaboration inquiry, reply to its \
                     confirmation email. You can also complain to a data protection authority, for example \
                     the one where you live."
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
