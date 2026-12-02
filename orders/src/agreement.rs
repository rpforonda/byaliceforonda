//! The sales agreement the customer signs when approving the final proof. The order status page
//! shows it before signing, and the invoice PDF carries the signed copy, so both read it from
//! here. Plain ASCII apostrophes only: the PDF uses a standard font.
// TODO(copy): wording to be reviewed by Ro.

pub const TITLE: &str = "Sales agreement";
pub const SELLER: &str = "Hoksi Haus";

pub const PAYMENT_TITLE: &str = "Payment terms";
pub const PAYMENT: &str = "Payment is due either in cash on pick-up or by bank transfer (IBAN) at \
least 24 hours before delivery.";

pub const DELIVERY_TITLE: &str = "Pick-up or delivery";
pub const DELIVERY_LEAD: &str = "The products will be:";
pub const PICKED_UP: &str = "Picked up by the customer.";
pub const DELIVERED: &str = "Delivered to the customer.";
pub const DATE_LEAD: &str = "Estimated delivery or completion date:";

pub const PROOF_TITLE: &str = "Personalized product proof approval";
pub const PROOF_INTRO: &str = "For all personalized or custom-made products, Hoksi Haus provides a \
digital proof, mock-up or design preview for the customer to review before production begins, \
when applicable.";
pub const PROOF_CHECK_LEAD: &str =
    "The customer is responsible for carefully reviewing the proof for:";
pub const PROOF_CHECKLIST: [&str; 5] = [
    "spelling and grammar",
    "names, dates and other personalized information",
    "colors and fonts",
    "images, logos and graphics",
    "layout, sizing and overall design",
];
pub const PROOF_CORRECTIONS: &str = "The customer agrees to tell Hoksi Haus about any corrections \
or changes before giving final approval.";
pub const PROOF_APPROVED: &str = "Approved as shown.";
pub const PROOF_PRODUCTION: &str = "Once the customer has approved the final proof, production \
begins. By approving the proof, the customer confirms that all details are correct. Hoksi Haus \
is not responsible for errors in the finished product if those errors were present in the proof. \
If the finished product does not match the approved proof because of an error by Hoksi Haus, \
Hoksi Haus will work with the customer to correct it.";

pub const RETURNS_TITLE: &str = "Returns and exchanges";
pub const RETURNS: &str = "Custom-made or personalized items may not be eligible for return or \
exchange unless they arrive damaged or contain an error caused by Hoksi Haus. Any issues should \
be reported within 7 days of receiving the order.";

pub const NO_WITHDRAWAL_TITLE: &str = "No right of withdrawal";
/// Required before the customer orders (Art. 246a § 1 (3) no. 1 EGBGB), so the order form shows
/// it too.
pub const NO_WITHDRAWAL: &str = "Every item is made to the customer's specifications or \
personalized, so the customer cannot withdraw from (cancel) this contract (§ 312g (2) no. 1 BGB).";

pub const CANCELLATION_TITLE: &str = "Cancellation right";
/// Painting a ball the customer supplies is a contract for work, where the exception above
/// doesn't apply (BGH I ZR 96/20), so those orders keep a cancellation right.
pub const CANCELLATION: &str = "The customer supplies their own ball for this order, so the \
customer may cancel this contract within 14 days after the date of the contract without penalty \
or obligation. The contract must be cancelled by written notice to Hoksi Haus by email.";

/// Whether this order keeps the 14-day cancellation right.
pub fn can_cancel(kind: crate::form::OrderKind, buy_ball: bool) -> bool {
    kind == crate::form::OrderKind::PaintedBall && !buy_ball
}

pub const PHOTO_TITLE: &str = "Photo and social media permission";
pub const PHOTO_YES: &str = "Yes: I give Hoksi Haus permission to photograph my order and/or \
event setup and to share the photos on social media and in other promotional materials.";
pub const PHOTO_NO: &str = "No: I do not give permission for photos of my order and/or event \
setup to be shared for promotional purposes.";

pub const AGREEMENT_TITLE: &str = "Agreement";
pub const AGREEMENT: &str = "By signing, both parties confirm that they have read, understood \
and agree to the terms of this sales agreement.";

/// "2026-11-13" → "November 13, 2026"; anything else unchanged.
pub fn long_date(ymd: &str) -> String {
    const MONTHS: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    match crate::form::parse_date(ymd.get(..10).unwrap_or(ymd)) {
        Some((y, m, d)) => format!("{} {d}, {y}", MONTHS[(m - 1) as usize]),
        None => ymd.to_string(),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn long_date() {
        assert_eq!(super::long_date("2026-11-13"), "November 13, 2026");
        assert_eq!(super::long_date("2026-12-02T22:00:00Z"), "December 2, 2026");
        assert_eq!(super::long_date("soon"), "soon");
    }
}
