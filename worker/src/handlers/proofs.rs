//! A customer's decision on a proof: approve and sign, approve a 3D model, or ask for changes.

use super::*;

/// Saved prices, as stored (encrypted) on the order.
#[derive(Serialize, Deserialize)]
#[serde(untagged)]
pub(super) enum StoredInvoice {
    /// Rows saved before prices named their print proof.
    Items(Vec<InvoiceItem>),
    Quote(Quote),
}

/// Saved prices, with the print proof they were saved for (custom 3D prints only).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(super) struct Quote {
    pub(super) items: Vec<InvoiceItem>,
    pub(super) proof_id: Option<i64>,
}

impl Quote {
    /// These prices if they were saved for this print proof, otherwise none.
    pub(super) fn for_proof(self, proof_id: i64) -> Quote {
        if self.proof_id == Some(proof_id) && !self.items.is_empty() {
            self
        } else {
            Quote::default()
        }
    }
}

/// What a proof shows, for replacing an earlier proof with a new version.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ProofKind {
    Picture,
    Model,
    Print,
}

impl ProofKind {
    pub(super) fn of(content_type: &str) -> Self {
        match content_type {
            orders::MODEL_PROOF_TYPE => Self::Model,
            orders::PRINT_PROOF_TYPE => Self::Print,
            _ => Self::Picture,
        }
    }
}

/// Whether the customer approved the newest 3D model of an order. A model uploaded after an
/// approved one is a new version: the approval of the old one no longer counts.
pub(super) fn latest_model_approved(proofs: &[ProofMeta]) -> bool {
    proofs
        .iter()
        .filter(|p| p.content_type == orders::MODEL_PROOF_TYPE)
        .max_by_key(|p| p.id)
        .is_some_and(|p| p.state == ProofState::Approved)
}

/// The approved proof the customer signs again: the one their `signature` names, unless a newer
/// one of its kind has taken its place.
fn signed_proof(signature: &SignatureRecord, proofs: &[ProofMeta]) -> Option<i64> {
    let approved = |p: &&ProofMeta| {
        p.state == ProofState::Approved && p.content_type != orders::MODEL_PROOF_TYPE
    };
    let signed = match signature.proof_id {
        Some(id) => proofs.iter().filter(approved).find(|p| p.id == id),
        None => proofs.iter().filter(approved).max_by_key(|p| p.id),
    }?;
    let kind = ProofKind::of(&signed.content_type);
    proofs
        .iter()
        .all(|p| p.id <= signed.id || ProofKind::of(&p.content_type) != kind)
        .then_some(signed.id)
}

impl Ctx<'_> {
    /// What saving `items` does to the customer's signature: with another price than the one they
    /// signed for, it's taken back and they sign again. `status` is the one the order has now.
    pub(super) fn sign_again(
        &self,
        row: &OrderRow,
        status: OrderStatus,
        proofs: &[ProofMeta],
        items: &[InvoiceItem],
    ) -> R<Option<SignAgain>> {
        let pii = &row.order.pii;
        if FeedbackWrite::CLOSED.contains(&status)
            || !price_needs_new_signature(&self.invoice_items(pii)?, items)
        {
            return Ok(None);
        }
        let Some(signature) = self.signature(pii)? else {
            return Ok(None);
        };
        let proof_id = signed_proof(&signature, proofs);
        let waiting = proof_id.is_some() || proofs.iter().any(|p| p.state == ProofState::Pending);
        let to = match status {
            // It holds no day yet, and asking for a signature must not take one.
            _ if !DATE_HOLDING.contains(&status) => status,
            _ if waiting => OrderStatus::AwaitingFeedback,
            _ => OrderStatus::Confirmed,
        };
        Ok(Some(SignAgain {
            from: status,
            to,
            proof_id,
        }))
    }
}

/// The newest print proof of an order.
pub(super) fn latest_print_proof(proofs: &[ProofMeta]) -> Option<i64> {
    proofs
        .iter()
        .filter(|p| p.content_type == orders::PRINT_PROOF_TYPE)
        .map(|p| p.id)
        .max()
}

pub(super) async fn feedback(ctx: &Ctx<'_>, req: &ApiRequest) -> R<ApiResponse> {
    let r: FeedbackRequest = parse_json_up_to(req, MAX_FEEDBACK_BYTES)?;
    let message = r.message.trim();
    if message.chars().count() > MAX_MESSAGE_CHARS {
        return Err(one_field(
            "message",
            &format!("Please keep this under {MAX_MESSAGE_CHARS} characters."),
        ));
    }
    if !r.approve && message.is_empty() {
        return Err(one_field("message", "Please write your feedback."));
    }
    if r.approve && r.proof_id.is_none() {
        return Err(one_field(
            "proof_id",
            "Please choose the proof you're approving.",
        ));
    }
    // Approving is signing the sales agreement, except for a 3D model: its print proof is
    // signed later, and only once the studio has saved its price. The proof's type is known only after the lookup below, so the signature is
    // checked there.
    let mut signature = if r.approve { r.signature.clone() } else { None };
    // The saved prices a print approval was checked against.
    let mut checked_invoice = None;
    ctx.keys()?;
    ctx.rate_limit(req, "feedback", LIMIT_FEEDBACK).await?;
    ctx.turnstile(
        req,
        &r.turnstile_token,
        orders::turnstile_action::ORDER_STATUS,
    )
    .await?;
    let row = ctx.order_by_token(&r.token).await?;
    let status = row.order.status;
    if FeedbackWrite::CLOSED.contains(&status) {
        return Err(error(
            409,
            "This order is closed, so it can't take new messages. Please reply to our email instead.",
        ));
    }
    let mut model_only = false;
    // Another proof still waits for the customer once this one is answered.
    let mut others_pending = false;
    if let Some(pid) = r.proof_id {
        let proofs = ctx
            .store
            .proofs_for_order(row.id)
            .await
            .map_err(store_err)?;
        others_pending = proofs
            .iter()
            .any(|p| p.id != pid && p.state == ProofState::Pending);
        match ctx.store.proof_meta(pid).await.map_err(store_err)? {
            Some(p) if p.order_id == row.id && p.state == ProofState::Pending => {
                if r.approve && p.content_type == orders::MODEL_PROOF_TYPE {
                    // Approving the model only: the print proof, with the price, comes next.
                    model_only = true;
                    signature = None;
                } else if r.approve
                    && row.order.kind == OrderKind::Print3d
                    && p.content_type != orders::PRINT_PROOF_TYPE
                {
                    // A 3D print is signed only on its print proof, once the price is shown.
                    return Err(error(
                        409,
                        "This order is signed on the print proof, once its details and price are ready. You can approve the model now.",
                    ));
                } else if r.approve {
                    let problems = signature
                        .as_ref()
                        .map_or_else(|| SignatureInput::default().validate(), |s| s.validate());
                    if !problems.is_empty() {
                        return Err(field_error(problems));
                    }
                    if p.content_type == orders::PRINT_PROOF_TYPE {
                        // The model comes first: the print is sliced from the approved model.
                        if !latest_model_approved(&proofs) {
                            return Err(error(
                                409,
                                "Please approve the model first. You sign on the print proof after that.",
                            ));
                        }
                        // The customer signs for the price saved for this very proof.
                        if ctx.quote(&row.order.pii)?.for_proof(pid).items.is_empty() {
                            return Err(error(
                                409,
                                "The price for this print isn't ready yet. Please check back soon.",
                            ));
                        }
                        checked_invoice = Some(row.order.pii.invoice_enc.as_str());
                    }
                }
            }
            Some(p) if p.order_id == row.id => {
                return Err(error(409, "That proof has already been answered."));
            }
            _ => return Err(error(404, "We couldn't find that proof.")),
        }
        if FeedbackWrite::DECIDED.contains(&status) {
            return Err(error(
                409,
                "Your order is already finished, so proofs can't be changed now. Send us a message instead.",
            ));
        }
    }
    let now = ctx.now();
    let msg = (!message.is_empty())
        .then(|| -> R<MessageRow> {
            Ok(MessageRow {
                id: 0,
                order_id: row.id,
                created_at: now.clone(),
                author: Author::Customer,
                proof_id: r.proof_id,
                body_enc: ctx.enc(message)?,
            })
        })
        .transpose()?;
    let proof = r.proof_id.map(|pid| {
        let state = if r.approve {
            ProofState::Approved
        } else {
            ProofState::ChangesRequested
        };
        (pid, state)
    });
    // Signing starts production (In progress, which sends the invoice). Any other answer to a
    // proof that was waiting moves the order back to Confirmed while the studio revises it, or
    // slices the approved model, unless another proof still waits.
    let next = match status {
        _ if r.proof_id.is_none() => status,
        _ if r.approve && !model_only => OrderStatus::InProgress,
        OrderStatus::AwaitingFeedback if !others_pending => OrderStatus::Confirmed,
        _ => status,
    };
    // One order a day: signing on an order that doesn't hold its day yet would take it.
    if DATE_HOLDING.contains(&next)
        && !DATE_HOLDING.contains(&status)
        && ctx.day_taken(&row).await?.is_some()
    {
        return Err(error(
            409,
            "We still need to confirm your date before you sign. Please send us a message below.",
        ));
    }
    let signature_enc = signature
        .map(|sig| -> R<String> {
            let rec = SignatureRecord {
                mode: sig.mode,
                name: sig.name.trim().to_string(),
                strokes: if sig.mode == SignatureMode::Drawn {
                    sig.strokes
                } else {
                    vec![]
                },
                signed_at: now.clone(),
                proof_id: r.proof_id,
            };
            ctx.enc(&serde_json::to_string(&rec).map_err(|e| internal("json", e))?)
        })
        .transpose()?;
    let write = FeedbackWrite {
        order_id: row.id,
        message: msg.as_ref(),
        proof,
        // A message alone needs no particular status; an answer to a proof needs the one it was
        // checked against.
        status: r.proof_id.map(|_| (status, next)),
        signature_enc: signature_enc.as_deref(),
        invoice_enc: checked_invoice,
        clear_proof_type: None,
        now: &now,
    };
    if !ctx.store.apply_feedback(&write).await.map_err(store_err)? {
        return Err(error(
            409,
            "Your order changed while you were writing. Please reload the page and try again.",
        ));
    }
    ctx.notifier.notify(Notice::Feedback {
        order_number: row.order.order_number.clone(),
        what: match (r.proof_id, r.approve) {
            (Some(_), true) => FeedbackKind::Approved,
            (Some(_), false) => FeedbackKind::ChangesRequested,
            (None, _) => FeedbackKind::Message,
        },
    });
    // Signed, also when the admin had already moved the order to In progress: an invoice goes out
    // with this signature.
    if r.approve && !model_only {
        ctx.signed(&row.order.order_number).await?;
    }
    let row = ctx.reload(&row.order.order_number).await?;
    Ok(json(200, &ctx.status_view(&row).await?))
}
