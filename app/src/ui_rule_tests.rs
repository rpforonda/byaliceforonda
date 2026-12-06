//! Independent tests for the customer-facing status and gallery rules.

use crate::{hoksi, rules};
use orders::api::{GalleryPhoto, OrderStatus, ProofState, ProofView};
use orders::form::OrderKind;
use orders::{MODEL_PROOF_TYPE, PRINT_PROOF_TYPE};
use rules::{CancelHint, CancelOffer};

const PHOTO: &str = "image/jpeg";
const DEADLINE: &str = "2026-12-19T10:30:00Z";

fn proof(content_type: &str, state: ProofState) -> ProofView {
    ProofView {
        id: 1,
        created_at: "2026-12-05T10:30:00Z".into(),
        note: String::new(),
        state,
        content_type: content_type.into(),
        print: None,
    }
}

#[test]
fn order_status_controls_decisions_pending_and_messages_independently() {
    use OrderStatus::*;
    for status in OrderStatus::ALL {
        let (can_decide, can_message) = match status {
            Received | Confirmed | InProgress | AwaitingFeedback => (true, true),
            Ready => (false, true),
            Completed | Cancelled => (false, false),
        };
        assert_eq!(rules::decidable(status), can_decide, "{status:?}");
        assert_eq!(rules::can_message(status), can_message, "{status:?}");
        let resolved = [
            proof(PHOTO, ProofState::Approved),
            proof(MODEL_PROOF_TYPE, ProofState::ChangesRequested),
        ];
        assert!(!rules::has_pending(status, &[]), "{status:?}: empty");
        assert!(
            !rules::has_pending(status, &resolved),
            "{status:?}: resolved"
        );
        let [first, second] = resolved;
        let mixed = [first, second, proof(PRINT_PROOF_TYPE, ProofState::Pending)];
        assert_eq!(
            rules::has_pending(status, &mixed),
            can_decide,
            "{status:?}: mixed"
        );
    }
}

#[test]
fn only_model_and_print_proofs_are_approvable_for_3d_orders() {
    for kind in OrderKind::ALL {
        for (content, expected) in [
            (MODEL_PROOF_TYPE, true),
            (PRINT_PROOF_TYPE, true),
            (PHOTO, kind != OrderKind::Print3d),
            ("image/png", kind != OrderKind::Print3d),
        ] {
            assert_eq!(
                rules::approvable(content, kind),
                expected,
                "{kind:?}: {content}"
            );
        }
    }
}

#[test]
fn signing_and_model_first_hint_follow_the_price_and_model_matrix() {
    for (priced, approved, blocked, hint) in [
        (false, false, true, false),
        (false, true, true, false),
        (true, false, true, true),
        (true, true, false, false),
    ] {
        for (content, expected, expected_hint) in [
            (PRINT_PROOF_TYPE, blocked, hint),
            (MODEL_PROOF_TYPE, false, false),
            (PHOTO, false, false),
        ] {
            assert_eq!(
                rules::sign_blocked(content, priced, approved),
                expected,
                "{content}: priced={priced}, approved={approved}"
            );
            assert_eq!(
                rules::needs_model_first(content, priced, approved),
                expected_hint,
                "{content}: priced={priced}, approved={approved}"
            );
        }
    }
}

#[test]
fn only_an_approved_model_satisfies_the_model_requirement() {
    assert!(!rules::model_approved(&[]));
    let not_approved = [
        proof(PHOTO, ProofState::Approved),
        proof(PRINT_PROOF_TYPE, ProofState::Approved),
        proof(MODEL_PROOF_TYPE, ProofState::Pending),
        proof(MODEL_PROOF_TYPE, ProofState::ChangesRequested),
    ];
    assert!(!rules::model_approved(&not_approved));
    let mut mixed = Vec::from(not_approved);
    mixed.push(proof(MODEL_PROOF_TYPE, ProofState::Approved));
    assert!(rules::model_approved(&mixed));
}

#[test]
fn cancellation_hint_and_enabled_state_follow_open_order_flags() {
    use OrderStatus::*;
    for status in [Received, Confirmed, InProgress, AwaitingFeedback, Ready] {
        for (allowed, until, hint) in [
            (true, Some(DEADLINE), CancelHint::OpenUntil(DEADLINE.into())),
            (true, None, CancelHint::OpenBeforeSigning),
            (false, Some(DEADLINE), CancelHint::Ended(DEADLINE.into())),
            (false, None, CancelHint::NotHere),
        ] {
            assert_eq!(
                rules::cancel_offer(status, allowed, until),
                Some(CancelOffer {
                    enabled: allowed,
                    hint
                }),
                "{status:?}: allowed={allowed}, until={until:?}"
            );
        }
    }
}

#[test]
fn terminal_status_overrides_even_a_stale_cancellation_window() {
    for allowed in [false, true] {
        for until in [None, Some(DEADLINE)] {
            assert_eq!(
                rules::cancel_offer(OrderStatus::Cancelled, allowed, until),
                None
            );
            assert_eq!(
                rules::cancel_offer(OrderStatus::Completed, allowed, until),
                Some(CancelOffer {
                    enabled: false,
                    hint: CancelHint::Delivered
                }),
            );
        }
    }
}

#[test]
fn gallery_rewrites_only_builtin_jpeg_paths() {
    for (src, expected) in [
        (
            "/assets/hoksi/gallery/x.jpg",
            "/assets/hoksi/gallery/x.webp",
        ),
        (
            "/assets/hoksi/gallery/x.webp",
            "/assets/hoksi/gallery/x.webp",
        ),
        ("/assets/hoksi/gallery/x.png", "/assets/hoksi/gallery/x.png"),
        ("/api/gallery/12", "/api/gallery/12"),
        ("/assets/hoksi/other/x.jpg", "/assets/hoksi/other/x.jpg"),
        (
            "/assets/hoksi/gallery-other/x.jpg",
            "/assets/hoksi/gallery-other/x.jpg",
        ),
    ] {
        let photo = GalleryPhoto {
            src: src.into(),
            title: "Synthetic photo".into(),
            alt: "Synthetic photo".into(),
            width: 20,
            height: 10,
        };
        assert_eq!(hoksi::photo_src(&photo), expected, "{src}");
    }
}
