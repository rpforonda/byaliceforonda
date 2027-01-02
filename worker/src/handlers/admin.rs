//! Admin endpoints for orders: the list, updates, messages and proofs.

use super::*;

/// "https://example.com:8787" -> "example.com".
pub(super) fn host_of(origin: &str) -> &str {
    let rest = origin.split_once("://").map_or(origin, |(_, r)| r);
    rest.split([':', '/']).next().unwrap_or(rest)
}

/// Whether this Access login may use the admin API. With no ADMIN_EMAILS set, the Access
/// application's own policy is the only check, and each call says so in the log.
pub(super) fn is_listed_admin(admins: &[String], email: Option<&str>) -> bool {
    if admins.is_empty() {
        log("ADMIN_EMAILS is not set; accepting any login Cloudflare Access lets in");
        return true;
    }
    email
        .map(|e| e.trim().to_ascii_lowercase())
        .is_some_and(|e| admins.contains(&e))
}

/// Whether a state-changing admin call came from this site's own pages. Browsers send
/// Sec-Fetch-Site; older ones send at least Origin. A request with neither is refused.
pub(super) fn same_site_request(req: &ApiRequest, origin: &str) -> bool {
    match req.get_header("sec-fetch-site") {
        Some(site) => site == "same-origin",
        None => req
            .get_header("origin")
            .is_some_and(|o| !origin.is_empty() && o == origin),
    }
}

pub(super) async fn admin(
    ctx: &Ctx<'_>,
    req: &ApiRequest,
    m: &str,
    segs: &[&str],
) -> R<ApiResponse> {
    let cfg = ctx.config;
    let claims = match access::verify(
        req.get_header("cf-access-jwt-assertion"),
        cfg.access_aud.as_deref(),
        cfg.access_team_domain.as_deref(),
        ctx.clock.now_ms(),
        ctx.jwks,
        ctx.jwks_cache,
    )
    .await
    {
        Ok(claims) => claims,
        Err(e) => {
            if e == access::AccessError::NotConfigured {
                log("admin refused: ACCESS_AUD or ACCESS_TEAM_DOMAIN is not set");
            }
            return Err(error(403, "Forbidden."));
        }
    };
    if !is_listed_admin(&cfg.admin_emails, claims.email.as_deref()) {
        log("admin refused: the Access login is not in ADMIN_EMAILS");
        return Err(error(403, "Forbidden."));
    }
    // Belt and braces against cross-site requests riding on the Access cookie.
    if m != "GET" && !same_site_request(req, ctx.origin) {
        return Err(error(403, "Forbidden."));
    }
    ctx.keys()?;
    let is_json = || {
        req.get_header("content-type").is_some_and(|c| {
            c.split(';')
                .next()
                .unwrap_or("")
                .trim()
                .eq_ignore_ascii_case("application/json")
        })
    };
    match (m, segs) {
        (_, ["analytics", rest @ ..]) => crate::analytics::admin(ctx, req, m, rest).await,
        ("GET", ["orders"]) => admin_list(ctx, req).await,
        ("GET", ["orders", n]) => Ok(json(200, &ctx.admin_detail(&ctx.reload(n).await?).await?)),
        ("PATCH", ["orders", n]) if is_json() => admin_update(ctx, req, n).await,
        ("POST", ["orders", n, "messages"]) if is_json() => admin_message(ctx, req, n).await,
        ("POST", ["orders", n, "proofs"]) if is_json() => admin_upload_proof(ctx, req, n).await,
        ("DELETE", ["orders", n, "proofs", id]) => admin_remove_proof(ctx, n, id).await,
        ("POST", ["orders", n, "revoke-links"]) => {
            let row = ctx.reload(n).await?;
            ctx.store.revoke_tokens(row.id).await.map_err(store_err)?;
            Ok(json(200, &ctx.admin_detail(&row).await?))
        }
        ("DELETE", ["orders", n]) => {
            let row = ctx.reload(n).await?;
            ctx.store.delete_order(row.id).await.map_err(store_err)?;
            Ok(ApiResponse {
                status: 204,
                headers: base_headers("text/plain; charset=utf-8"),
                body: Vec::new(),
            })
        }
        ("GET", ["proofs", id]) => {
            let id: i64 = id.parse().map_err(|_| error(404, "No such proof."))?;
            let meta = ctx
                .store
                .proof_meta(id)
                .await
                .map_err(store_err)?
                .ok_or_else(|| error(404, "No such proof."))?;
            ctx.proof_image(&meta).await
        }
        ("POST", ["orders", n, "invoice"]) => {
            let row = ctx.reload(n).await?;
            if ctx.config.seller.is_none() {
                return Err(error(
                    409,
                    "Set the SELLER_NAME, SELLER_ADDRESS and SELLER_IBAN secrets in Cloudflare first.",
                ));
            }
            match ctx.send_invoice(&row, true).await? {
                InvoiceMail::Sent | InvoiceMail::AlreadySent => {}
                InvoiceMail::Waiting => {
                    return Err(error(
                        409,
                        "Add the prices first (and check the customer's email address).",
                    ));
                }
                InvoiceMail::Outdated => {
                    return Err(error(
                        409,
                        "The order changed while the invoice was made, so it wasn't sent. Please try again.",
                    ));
                }
            }
            Ok(json(200, &ctx.admin_detail(&ctx.reload(n).await?).await?))
        }
        ("GET", ["blocked-days"]) => Ok(json(
            200,
            &ctx.store
                .blocked_days(&ctx.today())
                .await
                .map_err(store_err)?,
        )),
        ("PUT" | "DELETE", ["blocked-days", day]) => {
            let day = day.trim();
            if day.len() != 10 || orders::form::parse_date(day).is_none() {
                return Err(error(400, "Use a date like 2026-12-24."));
            }
            if m == "PUT" {
                if day < ctx.today().as_str() {
                    return Err(error(400, "That day is in the past."));
                }
                ctx.store
                    .block_day(day, &ctx.now())
                    .await
                    .map_err(store_err)?;
            } else {
                ctx.store.unblock_day(day).await.map_err(store_err)?;
            }
            Ok(json(
                200,
                &ctx.store
                    .blocked_days(&ctx.today())
                    .await
                    .map_err(store_err)?,
            ))
        }
        ("GET", ["prices"]) => Ok(json(200, &ctx.price_list().await?)),
        ("PUT", ["prices"]) if is_json() => {
            let p: PriceList = parse_json(req)?;
            let problems = p.validate();
            if !problems.is_empty() {
                return Err(error(400, &problems.join(" ")));
            }
            let v = serde_json::to_string(&p).map_err(|e| internal("json", e))?;
            ctx.store
                .set_setting(PRICE_LIST_KEY, &v, &ctx.now())
                .await
                .map_err(store_err)?;
            Ok(json(200, &p))
        }
        ("GET", ["filaments"]) => Ok(json(200, &ctx.filaments().await?)),
        ("PUT", ["filaments"]) if is_json() => {
            let list: FilamentList = parse_json(req)?;
            let list = list.tidy();
            let problems = list.validate();
            if !problems.is_empty() {
                return Err(error(400, &problems.join(" ")));
            }
            let v = serde_json::to_string(&list).map_err(|e| internal("json", e))?;
            ctx.store
                .set_setting(FILAMENTS_KEY, &v, &ctx.now())
                .await
                .map_err(store_err)?;
            Ok(json(200, &list))
        }
        ("PUT", ["gallery"]) if is_json() => admin_save_gallery(ctx, req).await,
        ("POST", ["gallery", "images"]) if is_json() => admin_upload_gallery_image(ctx, req).await,
        ("GET", ["gallery", "images", id]) => admin_gallery_image(ctx, id).await,
        ("POST", ["rotate-keys"]) => rotate(ctx).await,
        ("GET", ["inquiries"]) => admin_list_inquiries(ctx, req).await,
        ("GET", ["inquiries", r]) => Ok(json(
            200,
            &inquiry_detail(ctx, &reload_inquiry(ctx, r).await?)?,
        )),
        ("PATCH", ["inquiries", r]) if is_json() => admin_update_inquiry(ctx, req, r).await,
        ("DELETE", ["inquiries", r]) => {
            let row = reload_inquiry(ctx, r).await?;
            ctx.store.delete_inquiry(row.id).await.map_err(store_err)?;
            Ok(ApiResponse {
                status: 204,
                headers: base_headers("text/plain; charset=utf-8"),
                body: Vec::new(),
            })
        }
        ("PUT", ["prices"] | ["filaments"] | ["gallery"])
        | ("POST", ["gallery", "images"])
        | ("PATCH", ["orders", _] | ["inquiries", _])
        | ("POST", ["orders", _, "messages"] | ["orders", _, "proofs"]) => Err(error(
            415,
            "Please send JSON (content-type: application/json).",
        )),
        _ => Err(error(404, "Not found.")),
    }
}

pub(super) async fn admin_list(ctx: &Ctx<'_>, req: &ApiRequest) -> R<ApiResponse> {
    let status = match req.query_param("status").filter(|s| !s.is_empty()) {
        None => None,
        Some(s) => Some(OrderStatus::parse(&s).ok_or_else(|| error(400, "Unknown status."))?),
    };
    let mut out = Vec::new();
    for row in ctx.store.list_orders(status).await.map_err(store_err)? {
        let o = &row.order;
        out.push(AdminOrderSummary {
            order_number: o.order_number.clone(),
            kind: o.kind,
            status: o.status,
            created_at: o.created_at.clone(),
            needed_by: o.needed_by.clone(),
            name: ctx.dec(&o.pii.name_enc)?,
            rush: o.rush,
        });
    }
    Ok(json(200, &out))
}

/// The order changed between being read and being written. 412, not 409: the admin page offers
/// "confirm anyway" on a 409, and there is nothing to confirm here.
fn order_moved(now: OrderStatus) -> ApiResponse {
    error(
        412,
        &format!(
            "This order changed in the meantime (now: {}). Nothing was saved. Open it again and check it first.",
            now.label().trim_end_matches('.')
        ),
    )
}

/// The prices or the signature aren't the ones that the admin edited from.
fn prices_changed() -> ApiResponse {
    error(
        412,
        "The prices changed, the customer signed, or the order moved since you opened it, so \
         nothing was saved. Open the order again and check it first.",
    )
}

pub(super) async fn admin_update(ctx: &Ctx<'_>, req: &ApiRequest, n: &str) -> R<ApiResponse> {
    let u: AdminUpdate = parse_json(req)?;
    let row = ctx.reload(n).await?;
    let now = ctx.now();
    if let Some(notes) = &u.admin_notes
        && notes.chars().count() > MAX_ADMIN_NOTES_CHARS
    {
        return Err(one_field(
            "admin_notes",
            &format!("Please keep notes under {MAX_ADMIN_NOTES_CHARS} characters."),
        ));
    }
    if let Some(items) = &u.invoice_items {
        let problems = validate_invoice_items(items);
        if !problems.is_empty() {
            return Err(field_error(
                problems
                    .into_iter()
                    .map(|m| FieldError::new("invoice_items", m))
                    .collect(),
            ));
        }
    }
    // The page chose the new status or prices looking at an order that has moved since (the
    // customer cancelled or signed, say): saving would undo that, so the admin looks again first.
    if (u.status.is_some() || u.invoice_items.is_some())
        && u.status_was.is_some_and(|was| was != row.order.status)
    {
        return Err(order_moved(row.order.status));
    }
    // The prices were edited from ones that were replaced, or before the customer signed.
    if u.invoice_items.is_some() {
        let pii = &row.order.pii;
        let current = match &u.agreement_was {
            Some(was) => *was == agreement_revision(pii),
            None => pii.signature_enc.is_empty(),
        };
        if !current {
            return Err(prices_changed());
        }
    }
    // One order a day: confirming onto a day another order holds (or a blocked day) needs a
    // deliberate second click.
    let takes_day = u
        .status
        .is_some_and(|s| DATE_HOLDING.contains(&s) && !DATE_HOLDING.contains(&row.order.status));
    if takes_day
        && !u.allow_double_booking
        && let Some(taken) = ctx.day_taken(&row).await?
    {
        return Err(error(409, &format!("{taken} Confirm anyway?")));
    }
    let mut change = StatusMove {
        order_id: row.id,
        from: row.order.status,
        to: u.status.unwrap_or(row.order.status),
        needs_free_day: takes_day && !u.allow_double_booking,
        // 3D proofs are the customer's design files: they go as soon as the order closes.
        clear_proof_type: u
            .status
            .is_some_and(|to| to != row.order.status && FeedbackWrite::CLOSED.contains(&to))
            .then_some(orders::MODEL_PROOF_TYPE),
        now: &now,
    };
    let notes_enc = u.admin_notes.as_deref().map(|n| ctx.enc(n)).transpose()?;
    // The prices the customer saw before this save, to tell them only when those change.
    // Read only when prices are saved: they bind to the latest print proof.
    let proofs = match u.invoice_items {
        Some(_) => ctx
            .store
            .proofs_for_order(row.id)
            .await
            .map_err(store_err)?,
        None => Vec::new(),
    };
    let shown_before = ctx.visible_quote(&row.order.pii, &proofs)?.items;
    let mut sign_again = None;
    if let Some(items) = &u.invoice_items {
        let items: Vec<InvoiceItem> = items
            .iter()
            .map(|it| InvoiceItem {
                description: it.description.trim().to_string(),
                ..it.clone()
            })
            .collect();
        // A custom print's prices are for its latest print proof.
        let proof_id = if row.order.kind == OrderKind::Print3d {
            latest_print_proof(&proofs)
        } else {
            None
        };
        let enc = if items.is_empty() {
            String::new()
        } else {
            let stored = StoredInvoice::Quote(Quote {
                items: items.clone(),
                proof_id,
            });
            ctx.enc(&serde_json::to_string(&stored).map_err(|e| internal("json", e))?)?
        };
        if let Some((to, again)) = ctx.sign_again(&row, change.to, &proofs, &items)? {
            change.to = to;
            sign_again = Some(again);
        }
        // With the status and the notes in one write, so that a refusal saves none of them.
        let saved = ctx
            .store
            .save_prices(&PriceWrite {
                order: change.clone(),
                admin_notes_enc: notes_enc.as_deref(),
                invoice_enc: &enc,
                invoice_was: &row.order.pii.invoice_enc,
                signature_was: &row.order.pii.signature_enc,
                sign_again,
            })
            .await
            .map_err(store_err)?;
        if !saved {
            return Err(prices_changed());
        }
    } else {
        // The move first: it's the only part that can be refused, and then nothing is saved.
        if change.to != change.from && !ctx.store.move_order(&change).await.map_err(store_err)? {
            return Err(order_moved(ctx.reload(n).await?.order.status));
        }
        if let Some(notes) = &notes_enc {
            ctx.store
                .set_admin_notes(row.id, notes, &now)
                .await
                .map_err(store_err)?;
        }
    }
    let status = change.to;
    let became_started = status == OrderStatus::InProgress
        && (row.order.status != OrderStatus::InProgress || u.invoice_items.is_some());
    let mut invoice_sent = false;
    if became_started {
        // Moved to In progress, or prices added while it was: the invoice goes out once. Prices
        // saved without a status change don't nag the admin again.
        let fresh = ctx.reload(n).await?;
        match ctx.send_invoice(&fresh, false).await? {
            InvoiceMail::Sent => invoice_sent = true,
            InvoiceMail::Waiting
                if row.order.status != OrderStatus::InProgress
                    && fresh.invoice_sent_at.is_none() =>
            {
                ctx.notifier.notify(Notice::InvoiceWaiting {
                    order_number: fresh.order.order_number.clone(),
                });
            }
            InvoiceMail::Waiting | InvoiceMail::AlreadySent | InvoiceMail::Outdated => {}
        }
    }
    // Prices the customer can now see that differ from what they saw. The invoice email
    // already carries the prices, and a closed order needs no nudge.
    // Both are read again, since a proof may have been replaced or removed meanwhile.
    if u.invoice_items.is_some() && !invoice_sent {
        let fresh = ctx.reload(n).await?;
        if !FeedbackWrite::CLOSED.contains(&fresh.order.status) {
            let proofs_now = ctx
                .store
                .proofs_for_order(fresh.id)
                .await
                .map_err(store_err)?;
            let shown = ctx.visible_quote(&fresh.order.pii, &proofs_now)?.items;
            if !shown.is_empty() && shown != shown_before {
                ctx.tell_customer(&fresh, UpdateKind::Price).await;
            } else if sign_again.is_some_and(|a| a.proof_id.is_some()) {
                // No price on the page, but a proof that waits for a signature again.
                ctx.tell_customer(&fresh, UpdateKind::Proof).await;
            }
        }
    }
    Ok(json(200, &ctx.admin_detail(&ctx.reload(n).await?).await?))
}

pub(super) async fn admin_message(ctx: &Ctx<'_>, req: &ApiRequest, n: &str) -> R<ApiResponse> {
    let m: AdminMessage = parse_json(req)?;
    let body = m.body.trim();
    if body.is_empty() {
        return Err(one_field("body", "Please write a message."));
    }
    if body.chars().count() > MAX_MESSAGE_CHARS {
        return Err(one_field(
            "body",
            &format!("Please keep this under {MAX_MESSAGE_CHARS} characters."),
        ));
    }
    let row = ctx.reload(n).await?;
    let msg = MessageRow {
        id: 0,
        order_id: row.id,
        created_at: ctx.now(),
        author: Author::Studio,
        proof_id: None,
        body_enc: ctx.enc(body)?,
    };
    ctx.store.insert_message(&msg).await.map_err(store_err)?;
    ctx.tell_customer(&row, UpdateKind::Message).await;
    Ok(json(200, &ctx.admin_detail(&row).await?))
}

/// The image type the bytes start with.
pub fn sniff_image(data: &[u8]) -> Option<&'static str> {
    if data.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else if data.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        Some("image/png")
    } else if data.len() >= 12 && &data[..4] == b"RIFF" && &data[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

/// Whether a 3D proof has the mesh header and at least the bytes its header promises (each
/// vertex 6 bytes, each triangle index at least 1). The viewer checks the rest as it reads.
pub fn mesh_looks_whole(data: &[u8]) -> bool {
    const HEADER: usize = 36;
    if data.len() < HEADER || &data[..4] != b"HHM1" {
        return false;
    }
    let u = |o: usize| u32::from_le_bytes([data[o], data[o + 1], data[o + 2], data[o + 3]]) as u64;
    let (nv, nt) = (u(4), u(8));
    nv >= 3 && nt >= 1 && HEADER as u64 + nv * 6 + nt * 3 <= data.len() as u64
}

pub(super) async fn admin_upload_proof(ctx: &Ctx<'_>, req: &ApiRequest, n: &str) -> R<ApiResponse> {
    use base64::Engine as _;
    if req.body.len() > MAX_PROOF_UPLOAD_BYTES {
        return Err(error(413, "The image is too large."));
    }
    // Not parse_json: its cap is for small forms, and this carries an image.
    let up: AdminProofUpload = serde_json::from_slice(&req.body)
        .map_err(|_| error(400, "We couldn't read the request."))?;
    let max = orders::MAX_PROOF_BYTES;
    let declared = up.content_type.trim().to_ascii_lowercase();
    let model = declared == orders::MODEL_PROOF_TYPE;
    let print = declared == orders::PRINT_PROOF_TYPE;
    if !model && !print && !matches!(declared.as_str(), "image/jpeg" | "image/png" | "image/webp") {
        return Err(error(
            415,
            "Proofs must be JPEG, PNG or WebP images, an STL model, or a sliced G-code file.",
        ));
    }
    let data = base64::engine::general_purpose::STANDARD
        .decode(up.data.trim())
        .map_err(|_| error(400, "We couldn't read the image."))?;
    // A print proof is only the slicer's numbers: stored in one fixed form.
    let data = if print {
        let p = serde_json::from_slice::<PrintProof>(&data)
            .ok()
            .filter(PrintProof::is_valid)
            .ok_or_else(|| {
                error(
                    400,
                    "The print details are damaged. Choose the G-code again.",
                )
            })?;
        serde_json::to_vec(&p).map_err(|e| internal("json", e))?
    } else {
        data
    };
    if data.len() > max {
        return Err(error(
            413,
            &format!(
                "The image is {:.1} MB; proofs can be at most {:.1} MB. Please shrink it (the admin page does this automatically) and try again.",
                data.len() as f64 / 1_000_000.0,
                max as f64 / 1_000_000.0
            ),
        ));
    }
    if data.is_empty() {
        return Err(error(400, "The image is empty."));
    }
    if print {
        // Checked above.
    } else if model {
        if !mesh_looks_whole(&data) {
            return Err(error(
                400,
                "The 3D proof is damaged. Please choose the STL again.",
            ));
        }
    } else if sniff_image(&data) != Some(declared.as_str()) {
        return Err(error(
            400,
            "The file isn't a valid image of the type it claims to be.",
        ));
    }
    let note = up.note.trim().to_string();
    if note.chars().count() > MAX_PROOF_NOTE_CHARS {
        return Err(one_field(
            "note",
            &format!("Please keep the note under {MAX_PROOF_NOTE_CHARS} characters."),
        ));
    }
    let row = ctx.reload(n).await?;
    if FeedbackWrite::CLOSED.contains(&row.order.status) {
        return Err(error(409, "This order is closed."));
    }
    // 3D print orders are checked as a model, then a sliced print; every other order as photos.
    match (
        row.order.kind == OrderKind::Print3d,
        ProofKind::of(&declared),
    ) {
        (true, ProofKind::Picture) => {
            return Err(error(
                400,
                "3D print orders take an STL model or a sliced .gcode or .bgcode file, not photos.",
            ));
        }
        (false, ProofKind::Model | ProofKind::Print) => {
            return Err(error(
                400,
                "STL and G-code proofs are only for 3D print orders. This order takes photos.",
            ));
        }
        _ => {}
    }
    // A proof moves the order to Awaiting feedback, which holds its day: one order a day.
    let takes_day = !DATE_HOLDING.contains(&row.order.status);
    if takes_day && let Some(taken) = ctx.day_taken(&row).await? {
        return Err(error(
            409,
            &format!(
                "{taken} Confirm this order first if you want it on that day anyway, then upload the proof."
            ),
        ));
    }
    let now = ctx.now();
    // The new proof replaces the earlier ones of its kind that weren't approved: one version
    // to look at, and less space used. A new model also replaces the print sliced from the old
    // one.
    let kind = ProofKind::of(&declared);
    let outdated = |p: &ProofMeta| {
        let other = ProofKind::of(&p.content_type);
        other == kind || (kind == ProofKind::Model && other == ProofKind::Print)
    };
    let replaced: Vec<i64> = ctx
        .store
        .proofs_for_order(row.id)
        .await
        .map_err(store_err)?
        .into_iter()
        .filter(|p| p.state != ProofState::Approved && outdated(p))
        .map(|p| p.id)
        .collect();
    let meta = ProofMeta {
        id: 0,
        order_id: row.id,
        created_at: now.clone(),
        note: ctx.enc(&note)?,
        state: ProofState::Pending,
        content_type: declared,
        size: data.len() as i64,
    };
    // Together with the move: the customer may cancel or answer the old proof while this one
    // uploads, and then nothing is added.
    let added = ctx
        .store
        .add_proof(
            &meta,
            &ctx.enc_bytes(&data)?,
            &replaced,
            &StatusMove {
                order_id: row.id,
                from: row.order.status,
                to: OrderStatus::AwaitingFeedback,
                needs_free_day: takes_day,
                clear_proof_type: None,
                now: &now,
            },
        )
        .await
        .map_err(store_err)?;
    if added.is_none() {
        return Err(order_moved(ctx.reload(n).await?.order.status));
    }
    ctx.tell_customer(&row, UpdateKind::Proof).await;
    Ok(json(200, &ctx.admin_detail(&ctx.reload(n).await?).await?))
}

/// Removes one of the order's proofs that the customer hasn't approved. Approved proofs are the
/// signed record and stay. With no other proof waiting for the customer, the order goes back to
/// Confirmed.
pub(super) async fn admin_remove_proof(ctx: &Ctx<'_>, n: &str, id: &str) -> R<ApiResponse> {
    let row = ctx.reload(n).await?;
    let id: i64 = id.parse().map_err(|_| error(404, "No such proof."))?;
    let proof = ctx
        .store
        .proofs_for_order(row.id)
        .await
        .map_err(store_err)?
        .into_iter()
        .find(|p| p.id == id)
        .ok_or_else(|| error(404, "No such proof."))?;
    // Approved before the admin asked, or while they did.
    let removed = proof.state != ProofState::Approved
        && ctx
            .store
            .remove_proof(row.id, id, &ctx.now())
            .await
            .map_err(store_err)?;
    if !removed {
        return Err(error(
            409,
            "The customer approved this proof, so it stays as the signed record.",
        ));
    }
    Ok(json(200, &ctx.admin_detail(&ctx.reload(n).await?).await?))
}
