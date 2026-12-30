//! What the order status page lets a guest do, and what the admin page asks before a change, as
//! plain functions.
//!
//! The Worker makes the final call on every step; these rules keep the page from offering a
//! step it would refuse. They take plain values, not signals, so they can be tested without a
//! browser (`cargo test -p app --lib --features ssr`).

use orders::api::{OrderStatus, ProofState, ProofView};
use orders::form::OrderKind;

/// Whether the order still takes proof decisions. The Worker refuses them once the order is
/// ready, completed or cancelled.
pub fn decidable(status: OrderStatus) -> bool {
    !matches!(
        status,
        OrderStatus::Ready | OrderStatus::Completed | OrderStatus::Cancelled
    )
}

/// Whether any proof waits on the guest's decision.
pub fn has_pending(status: OrderStatus, proofs: &[ProofView]) -> bool {
    decidable(status) && proofs.iter().any(|p| p.state == ProofState::Pending)
}

/// Whether the guest can still send a message about the order.
pub fn can_message(status: OrderStatus) -> bool {
    !matches!(status, OrderStatus::Completed | OrderStatus::Cancelled)
}

/// Whether a proof can be approved at all. On a 3D print order only the model (approved
/// without signing) and the print proof (signed) can be; any other proof there only takes
/// change requests. On other orders every proof can be approved.
pub fn approvable(content_type: &str, kind: OrderKind) -> bool {
    content_type == orders::MODEL_PROOF_TYPE
        || content_type == orders::PRINT_PROOF_TYPE
        || kind != OrderKind::Print3d
}

/// Whether the guest has approved the order's newest 3D model. A model uploaded after an
/// approved one is a new version, to approve again.
pub fn model_approved(proofs: &[ProofView]) -> bool {
    proofs
        .iter()
        .filter(|p| p.content_type == orders::MODEL_PROOF_TYPE)
        .max_by_key(|p| p.id)
        .is_some_and(|p| p.state == ProofState::Approved)
}

/// Whether signing this proof is held back. A print proof is signed only once the studio has
/// priced it and the guest has approved the model, so the guest sees what it costs first.
pub fn sign_blocked(content_type: &str, priced: bool, model_approved: bool) -> bool {
    content_type == orders::PRINT_PROOF_TYPE && (!priced || !model_approved)
}

/// Whether to tell the guest to approve the model first: the print proof is priced, but the
/// model isn't approved yet.
pub fn needs_model_first(content_type: &str, priced: bool, model_approved: bool) -> bool {
    content_type == orders::PRINT_PROOF_TYPE && priced && !model_approved
}

/// Whether to ask the admin before saving `selected` over the `shown` status: production is
/// about to start on an order the customer hasn't signed.
pub fn starts_unsigned(selected: OrderStatus, shown: OrderStatus, signed: bool) -> bool {
    selected == OrderStatus::InProgress && shown != OrderStatus::InProgress && !signed
}

/// What the cancel section says about cancelling.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CancelHint {
    /// The order was delivered.
    Delivered,
    /// The guest can cancel until this time (as the Worker sent it).
    OpenUntil(String),
    /// The guest can cancel; the cancellation period starts once they sign.
    OpenBeforeSigning,
    /// The cancellation period ended at this time.
    Ended(String),
    /// Cancelling isn't offered here.
    NotHere,
}

/// The cancel section: whether its button works, and what it says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CancelOffer {
    pub enabled: bool,
    pub hint: CancelHint,
}

/// The cancel section for an order, or `None` when the order is already cancelled (the
/// section is then left out).
pub fn cancel_offer(
    status: OrderStatus,
    can_cancel: bool,
    cancel_until: Option<&str>,
) -> Option<CancelOffer> {
    if status == OrderStatus::Cancelled {
        return None;
    }
    if status == OrderStatus::Completed {
        return Some(CancelOffer {
            enabled: false,
            hint: CancelHint::Delivered,
        });
    }
    let hint = match (can_cancel, cancel_until) {
        (true, Some(until)) => CancelHint::OpenUntil(until.to_string()),
        (true, None) => CancelHint::OpenBeforeSigning,
        (false, Some(until)) => CancelHint::Ended(until.to_string()),
        (false, None) => CancelHint::NotHere,
    };
    Some(CancelOffer {
        enabled: can_cancel,
        hint,
    })
}
