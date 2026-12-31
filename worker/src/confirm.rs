//! Emails to the customer, sent through Resend (https://resend.com): the confirmation right
//! after an order (order number and the private status link) or a media inquiry (its
//! reference), fresh status links asked for on the status page, the invoice PDF with the signed
//! sales agreement, and a short note when the studio sends a message, a proof or a price. When
//! NOTIFY_TO is set to a valid address, the invoice also goes to it as a hidden copy (Bcc); that
//! copy carries the customer's details.
//!
//! This module only builds the messages and the Resend request body. The platform side
//! ([`crate::glue`]) sends them after the response has gone out, so a failed send never fails a
//! request; the confirmation screen still shows the same details.

use orders::form::OrderKind;
use serde::Serialize;

pub const RESEND_URL: &str = "https://api.resend.com/emails";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Confirmation {
    Order {
        order_number: String,
        kind: OrderKind,
        /// The status token, as returned to the browser.
        token: String,
    },
    Inquiry {
        reference: String,
    },
    /// Additional status links (order number, token), asked for on the status page; goes only to
    /// the email on the orders.
    StatusLinks {
        links: Vec<(String, String)>,
    },
    /// The invoice and signed sales agreement, as a PDF attachment.
    Invoice {
        order_number: String,
        pdf: Vec<u8>,
    },
    /// Something new for the customer on the order's status page. It says only what kind of
    /// thing is new, never what a message says or a proof shows, and carries no status link:
    /// an inbox can be read by others, and the status page is where the order's details live.
    Update {
        order_number: String,
        what: UpdateKind,
    },
}

/// What is new on an order, for [`Confirmation::Update`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateKind {
    /// The studio wrote to the customer.
    Message,
    /// The studio uploaded a proof, new or in place of an earlier one.
    Proof,
    /// The studio set or changed the order's prices.
    Price,
}

pub trait Mailer {
    /// Queue a confirmation to `to`. Must not block the response or report failure.
    fn confirm(&self, to: &str, confirmation: Confirmation);
    /// Queue the invoice email. `attempt` names this sending of it (see
    /// [`crate::store::Store::claim_invoice`]): a mailer that can retry or report back uses it to
    /// send that one no more than once, and to follow up on it alone.
    fn invoice(&self, to: &str, order_number: String, pdf: Vec<u8>, _attempt: &str) {
        self.confirm(to, Confirmation::Invoice { order_number, pdf });
    }
}

/// What became of an email given to Resend.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Handover {
    Accepted,
    /// Resend won't send it.
    Refused,
    /// No clear answer: it may or may not be sent.
    Unknown,
}

impl Handover {
    /// `status` is the HTTP status of Resend's answer, `None` if none arrived. 408 and 409 (the
    /// same email is still being worked on) don't rule out that it was taken.
    pub fn from_answer(status: Option<u16>) -> Self {
        match status {
            Some(200..=299) => Handover::Accepted,
            Some(408 | 409) => Handover::Unknown,
            Some(400..=499) => Handover::Refused,
            _ => Handover::Unknown,
        }
    }

    /// What is known after this email was given to Resend once more, under the same key. A
    /// refusal answers only that try: it doesn't say that an earlier one without a clear answer
    /// wasn't taken.
    #[must_use]
    pub fn then(self, retry: Self) -> Self {
        match (self, retry) {
            (Handover::Unknown, Handover::Accepted) => Handover::Accepted,
            (known, _) => known,
        }
    }
}

/// Used when confirmation emails aren't configured.
pub struct NoopMailer;

impl Mailer for NoopMailer {
    fn confirm(&self, _to: &str, _confirmation: Confirmation) {}
}

/// The address a confirmation may go to: the form's own check plus nothing that could make one
/// recipient field name several addresses or carry a header.
pub fn safe_recipient(s: &str) -> Option<&str> {
    let s = s.trim();
    let ok = orders::form::looks_like_email(s)
        && !s
            .chars()
            .any(|c| c.is_control() || matches!(c, ',' | ';' | '<' | '>' | '"' | '(' | ')'));
    ok.then_some(s)
}

impl Confirmation {
    /// Display name shown as the sender.
    pub fn sender_name(&self) -> &'static str {
        match self {
            Confirmation::Order { .. }
            | Confirmation::StatusLinks { .. }
            | Confirmation::Invoice { .. }
            | Confirmation::Update { .. } => "Hoksi Haus",
            Confirmation::Inquiry { .. } => "Catch up with Alice",
        }
    }

    pub fn subject(&self) -> String {
        match self {
            Confirmation::Order { order_number, .. } => {
                format!("Your Hoksi Haus order {order_number}")
            }
            Confirmation::Inquiry { reference } => {
                format!("We received your inquiry {reference}")
            }
            Confirmation::StatusLinks { links } => match links.as_slice() {
                [(n, _)] => format!("Your link for Hoksi Haus order {n}"),
                _ => "Your Hoksi Haus orders".to_string(),
            },
            Confirmation::Invoice { order_number, .. } => {
                format!("Invoice for your Hoksi Haus order {order_number}")
            }
            Confirmation::Update {
                order_number,
                what: UpdateKind::Message,
            } => format!("New message about your Hoksi Haus order {order_number}"),
            Confirmation::Update {
                order_number,
                what: UpdateKind::Proof,
            } => format!("A proof is ready for your Hoksi Haus order {order_number}"),
            Confirmation::Update {
                order_number,
                what: UpdateKind::Price,
            } => format!("The price for your Hoksi Haus order {order_number}"),
        }
    }

    /// Plain-text body. `origin` is the site's origin as the request saw it, so local dev
    /// (`wrangler dev`) links to its own pages.
    // TODO(copy): wording to be reviewed by Ro.
    pub fn text(&self, origin: &str) -> String {
        let origin = origin.trim_end_matches('/');
        match self {
            Confirmation::Order {
                order_number,
                kind,
                token,
            } => format!(
                "Thank you for your order request.\n\n\
                 Your order number is {order_number} ({kind}).\n\n\
                 Hoksi Haus will reply by email about the design, price and availability. \
                 Your order is confirmed then.\n\n\
                 Check your order's status and see proofs of your design here:\n\
                 {origin}/hoksi-haus/order-status#t={token}\n\n\
                 Please keep this link to yourself: anyone who has it can see your order. \
                 It works for {days} days. If it stops working or you lose it, enter your order \
                 number and this email address at {origin}/hoksi-haus/order-status and we'll \
                 email you a new one.\n\n\
                 Hoksi Haus\n",
                kind = kind.label(),
                days = crate::handlers::TOKEN_TTL_DAYS,
            ),
            Confirmation::StatusLinks { links } => {
                let lead = if links.len() == 1 {
                    format!("Here's a new link to your order {}:\n", links[0].0)
                } else {
                    "Here are new links to your open orders:\n".to_string()
                };
                let list: String = links
                    .iter()
                    .map(|(n, t)| {
                        if links.len() == 1 {
                            format!("{origin}/hoksi-haus/order-status#t={t}\n")
                        } else {
                            format!("\n{n}:\n{origin}/hoksi-haus/order-status#t={t}\n")
                        }
                    })
                    .collect();
                format!(
                    "{lead}{list}\n\
                     Each link works for {days} days. Earlier links keep working until they \
                     expire or Hoksi Haus revokes them.\n\n\
                     If you didn't ask for this, you can ignore this email; nobody else received \
                     the links.\n\n\
                     Hoksi Haus\n",
                    days = crate::handlers::TOKEN_TTL_DAYS,
                )
            }
            Confirmation::Invoice { order_number, .. } => format!(
                "Thank you for approving your design. Production of order {order_number} is \
                 starting.\n\n\
                 Attached is your invoice with the signed sales agreement. The invoice says how \
                 to pay; please use {order_number} as the payment reference for a bank \
                 transfer.\n\n\
                 Hoksi Haus\n"
            ),
            Confirmation::Update { order_number, what } => {
                let lead = match what {
                    UpdateKind::Message => {
                        format!("Hoksi Haus sent you a message about your order {order_number}.")
                    }
                    UpdateKind::Proof => format!(
                        "There's a new proof of your design for order {order_number}. Please \
                         look it over, then approve it or ask for changes."
                    ),
                    UpdateKind::Price => {
                        format!(
                            "Hoksi Haus set or updated the price for your order {order_number}."
                        )
                    }
                };
                format!(
                    "{lead}\n\n\
                     You'll find it on your order's status page, through the link in our \
                     earlier emails. Anything else new on your order is there too.\n\n\
                     If you no longer have the link, or it has stopped working, enter your \
                     order number and this email address at {origin}/hoksi-haus/order-status \
                     and we'll email you a new one.\n\n\
                     For your privacy, the details are only on the status page.\n\n\
                     Hoksi Haus\n"
                )
            }
            Confirmation::Inquiry { reference } => format!(
                "Thank you for getting in touch.\n\n\
                 Your reference is {reference}. Alice replies by email; \
                 please mention the reference if you write again.\n\n\
                 Catch up with Alice\n"
            ),
        }
    }
}

#[derive(Serialize)]
struct ResendEmail<'a> {
    from: String,
    to: [&'a str; 1],
    subject: String,
    text: String,
    /// A hidden copy, used only for the studio's copy of an invoice.
    #[serde(skip_serializing_if = "Option::is_none")]
    bcc: Option<[&'a str; 1]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reply_to: Option<&'a str>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    attachments: Vec<Attachment>,
}

#[derive(Serialize)]
pub struct Attachment {
    pub filename: String,
    /// Base64.
    pub content: String,
}

/// JSON body for Resend's `POST /emails`. `from_address` is a bare address on the domain
/// verified in Resend; the display name comes from the message kind.
pub fn resend_body(
    from_address: &str,
    to: &str,
    reply_to: Option<&str>,
    subject: String,
    text: String,
    sender_name: &str,
) -> String {
    resend_body_with(
        from_address,
        to,
        reply_to,
        subject,
        text,
        sender_name,
        Extras::default(),
    )
}

/// What only some emails carry: a hidden copy and file attachments.
#[derive(Default)]
struct Extras<'a> {
    bcc: Option<&'a str>,
    attachments: Vec<Attachment>,
}

fn resend_body_with(
    from_address: &str,
    to: &str,
    reply_to: Option<&str>,
    subject: String,
    text: String,
    sender_name: &str,
    Extras { bcc, attachments }: Extras<'_>,
) -> String {
    let bcc = bcc
        .and_then(safe_recipient)
        .filter(|b| !b.eq_ignore_ascii_case(to.trim()))
        .map(|b| [b]);
    let body = ResendEmail {
        from: format!("{sender_name} <{}>", from_address.trim()),
        to: [to],
        subject,
        text,
        bcc,
        reply_to,
        attachments,
    };
    serde_json::to_string(&body).unwrap_or_default()
}

/// The JSON body for one confirmation. `studio_copy` (NOTIFY_TO, when set) gets a hidden copy
/// of an invoice; other confirmations ignore it.
pub fn confirmation_body(
    from_address: &str,
    to: &str,
    reply_to: Option<&str>,
    studio_copy: Option<&str>,
    c: &Confirmation,
    origin: &str,
) -> String {
    use base64::Engine as _;
    let (attachments, bcc) = match c {
        Confirmation::Invoice { order_number, pdf } => (
            vec![Attachment {
                filename: format!("Invoice-{order_number}.pdf"),
                content: base64::engine::general_purpose::STANDARD.encode(pdf),
            }],
            studio_copy,
        ),
        _ => (vec![], None),
    };
    resend_body_with(
        from_address,
        to,
        reply_to,
        c.subject(),
        c.text(origin),
        c.sender_name(),
        Extras { bcc, attachments },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn order_text_has_number_and_status_link() {
        let c = Confirmation::Order {
            order_number: "HH-ABCD2345".into(),
            kind: OrderKind::Print3d,
            token: "tok_123".into(),
        };
        assert_eq!(c.subject(), "Your Hoksi Haus order HH-ABCD2345");
        let t = c.text("https://example.dev/");
        assert!(t.contains("HH-ABCD2345"));
        assert!(t.contains("https://example.dev/hoksi-haus/order-status#t=tok_123\n"));
        assert!(t.contains("email address at https://example.dev/hoksi-haus/order-status "));
    }

    #[test]
    fn inquiry_text_has_reference() {
        let c = Confirmation::Inquiry {
            reference: "IQ-ABCD2345".into(),
        };
        assert_eq!(c.subject(), "We received your inquiry IQ-ABCD2345");
        assert!(
            c.text("https://e")
                .contains("Your reference is IQ-ABCD2345.")
        );
    }

    #[test]
    fn status_links_and_invoice() {
        let one = Confirmation::StatusLinks {
            links: vec![("HH-1".into(), "t1".into())],
        };
        assert_eq!(one.subject(), "Your link for Hoksi Haus order HH-1");
        assert!(
            one.text("https://e")
                .contains("https://e/hoksi-haus/order-status#t=t1\n")
        );
        assert!(
            one.text("https://e")
                .contains("Earlier links keep working until they expire")
        );
        let two = Confirmation::StatusLinks {
            links: vec![("HH-1".into(), "t1".into()), ("HH-2".into(), "t2".into())],
        };
        let t = two.text("https://e");
        assert!(t.contains("HH-2:\nhttps://e/hoksi-haus/order-status#t=t2"));
        let inv = Confirmation::Invoice {
            order_number: "HH-1".into(),
            pdf: b"%PDF".to_vec(),
        };
        let v: serde_json::Value = serde_json::from_str(&confirmation_body(
            "a@b.co",
            "s@e.co",
            None,
            Some("studio@e.co"),
            &inv,
            "https://e",
        ))
        .unwrap();
        assert_eq!(v["attachments"][0]["filename"], "Invoice-HH-1.pdf");
        assert_eq!(v["attachments"][0]["content"], "JVBERg==");
        assert_eq!(v["bcc"][0], "studio@e.co");
        assert_eq!(v["to"][0], "s@e.co");
        // No copy to the customer's own address twice, and none for other mail.
        let same = confirmation_body("a@b.co", "s@e.co", None, Some("S@e.co"), &inv, "https://e");
        assert!(!same.contains("bcc"));
        let other = confirmation_body(
            "a@b.co",
            "s@e.co",
            None,
            Some("studio@e.co"),
            &two,
            "https://e",
        );
        assert!(!other.contains("bcc"));
    }

    #[test]
    fn recipient_must_be_one_plain_address() {
        assert_eq!(safe_recipient(" sam@example.com "), Some("sam@example.com"));
        for bad in [
            "sam@example.com,eve@example.com",
            "Sam <sam@example.com>",
            "sam@example.com\r\nBcc: eve@example.com",
            "sam@example",
            "a;b@example.com",
        ] {
            assert_eq!(safe_recipient(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn resend_body_shape() {
        let c = Confirmation::Inquiry {
            reference: "IQ-1".into(),
        };
        let b = confirmation_body(
            "hello@send.example.com",
            "sam@example.com",
            Some("ro@example.com"),
            Some("studio@example.com"),
            &c,
            "https://e",
        );
        let v: serde_json::Value = serde_json::from_str(&b).unwrap();
        assert_eq!(v["from"], "Catch up with Alice <hello@send.example.com>");
        assert_eq!(v["to"][0], "sam@example.com");
        assert_eq!(v["to"].as_array().unwrap().len(), 1);
        assert_eq!(v["reply_to"], "ro@example.com");
        assert_eq!(v["subject"], "We received your inquiry IQ-1");
        assert!(v.get("bcc").is_none());
        let none = confirmation_body("a@b.co", "sam@example.com", None, None, &c, "https://e");
        assert!(!none.contains("reply_to"));
    }
}
