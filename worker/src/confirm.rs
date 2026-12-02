//! Confirmation emails to the customer right after an order or a media inquiry, sent through
//! Resend (https://resend.com). An order's confirmation carries the order number and the private
//! status link, so the customer can find their order again; an inquiry's carries its reference.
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
    /// A fresh status link, asked for on the status page; goes only to the email on the order.
    StatusLink {
        order_number: String,
        token: String,
    },
}

pub trait Mailer {
    /// Queue a confirmation to `to`. Must not block the response or report failure.
    fn confirm(&self, to: &str, confirmation: Confirmation);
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
            Confirmation::Order { .. } | Confirmation::StatusLink { .. } => "Hoksi Haus",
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
            Confirmation::StatusLink { order_number, .. } => {
                format!("Your link for Hoksi Haus order {order_number}")
            }
        }
    }

    /// Plain-text body. `origin` is the site's origin as the request saw it, so a test deploy on
    /// workers.dev links to its own pages.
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
            Confirmation::StatusLink {
                order_number,
                token,
            } => format!(
                "Here's a new link to your order {order_number}:\n\
                 {origin}/hoksi-haus/order-status#t={token}\n\n\
                 It works for {days} days. Any earlier link to this order no longer works.\n\n\
                 If you didn't ask for this, you can ignore this email; nobody else received \
                 the link.\n\n\
                 Hoksi Haus\n",
                days = crate::handlers::TOKEN_TTL_DAYS,
            ),
            Confirmation::Inquiry { reference } => format!(
                "Thank you for getting in touch.\n\n\
                 Your reference is {reference}. Alice replies by email; \
                 please mention the reference if you write again.\n\n\
                 Until then, the media kit is here:\n\
                 {origin}/media-kit\n\n\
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
    #[serde(skip_serializing_if = "Option::is_none")]
    reply_to: Option<&'a str>,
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
    let body = ResendEmail {
        from: format!("{sender_name} <{}>", from_address.trim()),
        to: [to],
        subject,
        text,
        reply_to,
    };
    serde_json::to_string(&body).unwrap_or_default()
}

/// The JSON body for one confirmation.
pub fn confirmation_body(
    from_address: &str,
    to: &str,
    reply_to: Option<&str>,
    c: &Confirmation,
    origin: &str,
) -> String {
    resend_body(
        from_address,
        to,
        reply_to,
        c.subject(),
        c.text(origin),
        c.sender_name(),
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
            &c,
            "https://e",
        );
        let v: serde_json::Value = serde_json::from_str(&b).unwrap();
        assert_eq!(v["from"], "Catch up with Alice <hello@send.example.com>");
        assert_eq!(v["to"][0], "sam@example.com");
        assert_eq!(v["to"].as_array().unwrap().len(), 1);
        assert_eq!(v["reply_to"], "ro@example.com");
        assert_eq!(v["subject"], "We received your inquiry IQ-1");
        let none = confirmation_body("a@b.co", "sam@example.com", None, &c, "https://e");
        assert!(!none.contains("reply_to"));
    }
}
