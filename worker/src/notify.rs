//! Short notifications to the site owner when something needs a look: a new order, a new inquiry,
//! customer feedback on an order, an invoice waiting for prices or seller details or whose email
//! failed, or a cancellation by the customer. They carry only the reference and the kind of event, never
//! personal data, and a link to the admin page where the details are decrypted behind Access.
//!
//! The platform side ([`crate::glue`]) sends them after the response has gone out, so a failed
//! send never fails a request: through Cloudflare Email Routing's `send_email` binding when
//! NOTIFY_EMAIL is "on" and it is set up, otherwise through Resend when RESEND_API_KEY and
//! NOTIFY_TO are set.

use orders::form::OrderKind;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Notice {
    NewOrder {
        order_number: String,
        kind: OrderKind,
    },
    NewInquiry {
        reference: String,
    },
    Feedback {
        order_number: String,
        what: FeedbackKind,
    },
    /// The order is in progress but its invoice couldn't go out: no prices yet, or the seller
    /// details aren't set.
    InvoiceWaiting {
        order_number: String,
    },
    /// The invoice email to the customer couldn't be sent.
    InvoiceFailed {
        order_number: String,
    },
    /// The email service didn't say whether it took the invoice email.
    InvoiceUnconfirmed {
        order_number: String,
    },
    /// The customer cancelled the order on the status page.
    Cancelled {
        order_number: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeedbackKind {
    Approved,
    ChangesRequested,
    Message,
}

impl Notice {
    pub fn subject(&self) -> String {
        match self {
            Notice::NewOrder { order_number, kind } => {
                format!("New order {order_number}: {}", kind.label())
            }
            Notice::NewInquiry { reference } => format!("New media inquiry {reference}"),
            Notice::Feedback { order_number, what } => match what {
                FeedbackKind::Approved => format!("Proof approved on order {order_number}"),
                FeedbackKind::ChangesRequested => {
                    format!("Changes requested on order {order_number}")
                }
                FeedbackKind::Message => format!("New message on order {order_number}"),
            },
            Notice::InvoiceWaiting { order_number } => {
                format!("Invoice waiting for prices on order {order_number}")
            }
            Notice::InvoiceFailed { order_number } => {
                format!("Invoice email failed on order {order_number}")
            }
            Notice::InvoiceUnconfirmed { order_number } => {
                format!("Invoice email not confirmed on order {order_number}")
            }
            Notice::Cancelled { order_number } => {
                format!("Order {order_number} cancelled by the customer")
            }
        }
    }

    /// Plain-text body. `origin` is the site's origin as the request saw it, so local dev
    /// (`wrangler dev`) links to its own admin page.
    pub fn body(&self, origin: &str) -> String {
        let origin = origin.trim_end_matches('/');
        let (line, link) = match self {
            Notice::NewOrder { .. } => ("A new order came in.", format!("{origin}/admin")),
            Notice::NewInquiry { .. } => (
                "A new media inquiry came in.",
                format!("{origin}/admin#inquiries"),
            ),
            Notice::Feedback { .. } => {
                ("A customer replied on an order.", format!("{origin}/admin"))
            }
            Notice::InvoiceWaiting { .. } => (
                "The order is in progress, but its invoice hasn't gone out: add the prices on \
                 the admin page (or set the SELLER_ details) and it goes out when you save.",
                format!("{origin}/admin"),
            ),
            Notice::InvoiceFailed { .. } => (
                "The invoice email to the customer couldn't be sent. If the order shows the \
                 invoice as emailed, an earlier email still counts. Otherwise the customer doesn't \
                 have it. Open the order and choose \"send invoice now\" to try again.",
                format!("{origin}/admin"),
            ),
            Notice::InvoiceUnconfirmed { .. } => (
                "The email service didn't confirm the invoice email, so the customer may or may \
                 not have it. The order still shows it as emailed. A hidden copy in your own \
                 inbox means that it went out. Without one, ask the customer before you choose \
                 \"send invoice now\": it sends another email.",
                format!("{origin}/admin"),
            ),
            Notice::Cancelled { .. } => (
                "The customer cancelled the order. The day it held is free again.",
                format!("{origin}/admin"),
            ),
        };
        format!(
            "{line}\n\n{}\n\nOpen the admin page for the details:\n{link}\n\n\
             This notice holds no customer details on purpose.\n",
            self.subject()
        )
    }
}

pub trait Notifier {
    /// Queue a notice. Must not block the response or report failure to the caller.
    fn notify(&self, notice: Notice);
}

/// Used when notifications are switched off or not configured.
pub struct NoopNotifier;

impl Notifier for NoopNotifier {
    fn notify(&self, _notice: Notice) {}
}

/// Builds the raw RFC 5322 message that `EmailMessage` expects. Header values are ASCII-only
/// here: subjects are built from order numbers and fixed labels, and anything else is replaced.
pub fn raw_message(
    from: &str,
    to: &str,
    notice: &Notice,
    origin: &str,
    date: &str,
    id: &str,
) -> String {
    fn clean(s: &str) -> String {
        s.chars()
            .map(|c| {
                if c.is_ascii() && !c.is_ascii_control() {
                    c
                } else {
                    ' '
                }
            })
            .collect()
    }
    let domain = from.rsplit('@').next().unwrap_or("localhost");
    let body = notice.body(origin).replace('\n', "\r\n");
    format!(
        "From: Catch up with Alice <{from}>\r\n\
         To: {to}\r\n\
         Subject: {subject}\r\n\
         Date: {date}\r\n\
         Message-ID: <{id}@{domain}>\r\n\
         MIME-Version: 1.0\r\n\
         Content-Type: text/plain; charset=utf-8\r\n\
         Content-Transfer-Encoding: 8bit\r\n\
         \r\n\
         {body}",
        from = clean(from),
        to = clean(to),
        subject = clean(&notice.subject()),
        date = clean(date),
        id = clean(id),
        domain = clean(domain),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn body_has_no_pii_slots_and_links_admin() {
        let n = Notice::NewOrder {
            order_number: "HH-7K2M9".into(),
            kind: OrderKind::Print3d,
        };
        let b = n.body("https://x.workers.dev/");
        assert!(b.contains("https://x.workers.dev/admin"));
        assert!(b.contains("HH-7K2M9"));
    }

    #[test]
    fn raw_message_headers() {
        let n = Notice::NewInquiry {
            reference: "IQ-1".into(),
        };
        let m = raw_message(
            "orders@example.com",
            "ro@example.com",
            &n,
            "https://e",
            "d",
            "abc",
        );
        assert!(m.starts_with("From: Catch up with Alice <orders@example.com>\r\n"));
        assert!(m.contains("Subject: New media inquiry IQ-1\r\n"));
        assert!(m.contains("Message-ID: <abc@example.com>\r\n"));
        assert!(m.contains("\r\n\r\nA new media inquiry came in."));
    }
}
