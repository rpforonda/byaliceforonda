//! Public endpoints: orders, status, lookup links, cancelling and media inquiries.

use super::*;

pub(super) async fn submit(ctx: &Ctx<'_>, req: &ApiRequest) -> R<ApiResponse> {
    let r: OrderRequest = parse_json(req)?;
    if !r.website.trim().is_empty() {
        // Honeypot: a bot filled the hidden field. Look successful, store nothing.
        let fake = OrderCreated {
            order_number: crypto::new_order_number().map_err(|e| internal("random", e))?,
            status_token: crypto::new_status_token().map_err(|e| internal("random", e))?,
        };
        return Ok(json(201, &fake));
    }
    let today = utc_date(ctx.clock.now_ms());
    r.validate(Some(&today)).map_err(field_error)?;
    let (_, hk) = ctx.keys()?;
    // Counted before the Turnstile check, so a flood never reaches Cloudflare's siteverify.
    ctx.rate_limit(req, "submit", LIMIT_SUBMIT).await?;
    ctx.turnstile(req, &r.turnstile_token, orders::turnstile_action::ORDER)
        .await?;
    if ctx
        .unavailable_days()
        .await?
        .iter()
        .any(|d| d == r.needed_by.trim())
    {
        return Err(one_field(
            "needed_by",
            "That day is already booked. Please choose another day.",
        ));
    }

    let kind = r
        .kind
        .ok_or_else(|| one_field("kind", "Please choose what you'd like to order."))?;
    let mut print_colors: Vec<String> = if kind == OrderKind::Print3d {
        r.print_colors
            .iter()
            .map(|c| c.trim().to_string())
            .filter(|c| !c.is_empty())
            .collect()
    } else {
        vec![]
    };
    // With filaments listed, a 3D print takes only a listed type and its colours in stock;
    // they're stored as the list spells them.
    let mut print_material = String::new();
    if kind == OrderKind::Print3d {
        let filaments = ctx.filaments().await?;
        let problems = filaments.check_choice(&r.print_material, &print_colors);
        if !problems.is_empty() {
            return Err(field_error(problems));
        }
        if let Some(t) = filaments
            .offered()
            .then(|| filaments.find(&r.print_material))
            .flatten()
        {
            print_material = t.name.clone();
            for c in &mut print_colors {
                if let Some(listed) = t.color(c) {
                    *c = listed.name.clone();
                }
            }
        }
    }
    let delivery = r
        .delivery
        .ok_or_else(|| one_field("delivery", "Please choose pick-up or delivery."))?;
    let prices = ctx.price_list().await?;
    let now = ctx.now();
    let address = if delivery == Delivery::Delivery {
        r.address.trim()
    } else {
        ""
    };
    let pii = OrderPii {
        name_enc: ctx.enc(r.name.trim())?,
        email_enc: ctx.enc(r.email.trim())?,
        phone_enc: ctx.enc(r.phone.trim())?,
        address_enc: ctx.enc(address)?,
        design_enc: ctx.enc(r.design.trim())?,
        admin_notes_enc: ctx.enc("")?,
        email_hmac: crypto::email_hmac(hk, &r.email),
        invoice_enc: String::new(),
        signature_enc: String::new(),
    };
    let mut order = NewOrder {
        order_number: String::new(),
        kind,
        status: OrderStatus::Received,
        created_at: now.clone(),
        needed_by: r.needed_by.trim().to_string(),
        occasion: r
            .occasion
            .ok_or_else(|| one_field("occasion", "Please choose what you're celebrating."))?,
        banner_size: if kind == OrderKind::Banner {
            r.banner_size
        } else {
            None
        },
        ball_type: if kind == OrderKind::PaintedBall {
            r.ball_type
        } else {
            None
        },
        buy_ball: kind == OrderKind::PaintedBall && r.buy_ball,
        print_material,
        print_colors,
        print_size: if kind == OrderKind::Print3d {
            match r.print_tier {
                Some(tier) => format!("{}: {}", tier.label(), tier.summary(&prices)),
                None => r.print_size.trim().to_string(),
            }
        } else {
            String::new()
        },
        rush: r.rush,
        delivery,
        payment: r
            .payment
            .ok_or_else(|| one_field("payment", "Please choose how you'd like to pay."))?,
        photo_permission: r.photo_permission,
        pii,
    };
    let mut id = None;
    for _ in 0..5 {
        order.order_number = crypto::new_order_number().map_err(|e| internal("random", e))?;
        match ctx.store.insert_order(&order).await {
            Ok(i) => {
                id = Some(i);
                break;
            }
            Err(StoreError::Conflict) => continue,
            Err(e) => return Err(store_err(e)),
        }
    }
    let id = id.ok_or_else(|| internal("order number", "five collisions in a row"))?;
    let token = ctx.issue_token(id).await?;
    ctx.notifier.notify(Notice::NewOrder {
        order_number: order.order_number.clone(),
        kind,
    });
    if let Some(to) = crate::confirm::safe_recipient(&r.email) {
        ctx.mailer.confirm(
            to,
            Confirmation::Order {
                order_number: order.order_number.clone(),
                kind,
                token: token.clone(),
            },
        );
    }
    Ok(json(
        201,
        &OrderCreated {
            order_number: order.order_number,
            status_token: token,
        },
    ))
}

pub(super) async fn status(ctx: &Ctx<'_>, req: &ApiRequest) -> R<ApiResponse> {
    let r: StatusRequest = parse_json(req)?;
    ctx.keys()?;
    ctx.rate_limit(req, "status", LIMIT_STATUS).await?;
    let row = ctx.order_by_token(&r.token).await?;
    Ok(json(200, &ctx.status_view(&row).await?))
}

/// Checks the request and answers at once. The answer is the same whether or not anything
/// matched, and the search and any email happen after it has gone out (see [`Job`]), so neither
/// the answer nor its timing tells the caller whether the email has orders here.
pub(super) async fn lookup(ctx: &Ctx<'_>, req: &ApiRequest) -> R<(ApiResponse, Option<Job>)> {
    let r: LookupRequest = parse_json(req)?;
    let (_, hk) = ctx.keys()?;
    ctx.rate_limit(req, "lookup", LIMIT_LOOKUP).await?;
    ctx.turnstile(
        req,
        &r.turnstile_token,
        orders::turnstile_action::ORDER_STATUS,
    )
    .await?;
    let answer = json(200, &LookupResponse { emailed: true });
    let order_number = if r.order_number.trim().is_empty() {
        None
    } else {
        match crypto::normalize_order_number(&r.order_number) {
            Some(n) => Some(n),
            // No order can match a malformed number.
            None => return Ok((answer, None)),
        }
    };
    let job = Job::StatusLinks(LinkRequest {
        email_hmac: crypto::email_hmac(hk, &r.email),
        order_number,
    });
    Ok((answer, Some(job)))
}

/// Fresh status links go only to the email on the orders, so whoever asked gets nothing.
pub(super) async fn send_status_links(ctx: &Ctx<'_>, r: LinkRequest) -> R<()> {
    let given = r.email_hmac;
    let rows: Vec<OrderRow> = match &r.order_number {
        None => ctx
            .store
            .orders_by_email_hmac(&given)
            .await
            .map_err(store_err)?
            .into_iter()
            .filter(|row| !FeedbackWrite::CLOSED.contains(&row.order.status))
            .take(MAX_LOOKUP_ORDERS)
            .collect(),
        Some(n) => ctx
            .store
            .order_by_number(n)
            .await
            .map_err(store_err)?
            .into_iter()
            .collect(),
    };
    let rows: Vec<OrderRow> = rows
        .into_iter()
        .filter(|row| crypto::ct_eq(row.order.pii.email_hmac.as_bytes(), given.as_bytes()))
        .collect();
    let Some(first) = rows.first() else {
        return Ok(());
    };
    // Per address, so nobody can flood a customer's inbox.
    if ctx
        .rate_limit_key(
            &format!("email:{given}:lookup-mail"),
            LIMIT_LOOKUP_MAIL_PER_ORDER,
        )
        .await
        .is_err()
    {
        return Ok(());
    }
    let on_file = ctx.dec(&first.order.pii.email_enc)?;
    let Some(to) = crate::confirm::safe_recipient(&on_file) else {
        return Ok(());
    };
    let mut links = Vec::new();
    for row in &rows {
        // A new link replaces the old ones, so a link that went astray stops working.
        ctx.store.revoke_tokens(row.id).await.map_err(store_err)?;
        links.push((
            row.order.order_number.clone(),
            ctx.issue_token(row.id).await?,
        ));
    }
    ctx.mailer.confirm(to, Confirmation::StatusLinks { links });
    Ok(())
}

/// The customer's cancellation period runs [`orders::agreement::CANCELLATION_DAYS`] from
/// signing the sales agreement (approving a proof); before that they may cancel at any time.
/// Returns (may cancel now, when the period ends once signed). A closed order can't be
/// cancelled, and neither can one whose signing time isn't RFC 3339 (only by email then).
pub(super) fn cancel_window(row: &OrderRow, now: &str) -> (bool, Option<String>) {
    if FeedbackWrite::CLOSED.contains(&row.order.status) {
        return (false, None);
    }
    match &row.signed_at {
        None => (true, None),
        Some(signed) => {
            let until = add_days(signed, orders::agreement::CANCELLATION_DAYS);
            (until.as_deref().is_some_and(|u| now < u), until)
        }
    }
}

/// The customer cancels their order within the cancellation period.
pub(super) async fn cancel(ctx: &Ctx<'_>, req: &ApiRequest) -> R<ApiResponse> {
    let r: CancelRequest = parse_json(req)?;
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
            "This order is already closed, so it can't be cancelled.",
        ));
    }
    let now = ctx.now();
    match cancel_window(&row, &now) {
        (true, _) => {}
        (false, Some(until)) => {
            return Err(error(
                409,
                &format!(
                    "The cancellation period for this order ended on {}. Please send us a message instead.",
                    orders::agreement::long_date(&until[..10])
                ),
            ));
        }
        (false, None) => {
            return Err(error(
                409,
                "This order can't be cancelled here. Please send us a message instead.",
            ));
        }
    }
    let write = FeedbackWrite {
        order_id: row.id,
        message: None,
        proof: None,
        status: Some((status, OrderStatus::Cancelled)),
        signature_enc: None,
        invoice_enc: None,
        // 3D proofs are the customer's design files: they go as soon as the order closes, in the
        // same write, so a cancelled order never keeps them.
        clear_proof_type: Some(orders::MODEL_PROOF_TYPE),
        now: &now,
    };
    if !ctx.store.apply_feedback(&write).await.map_err(store_err)? {
        return Err(error(
            409,
            "Your order changed in the meantime. Please reload the page and try again.",
        ));
    }
    ctx.notifier.notify(Notice::Cancelled {
        order_number: row.order.order_number.clone(),
    });
    let row = ctx.reload(&row.order.order_number).await?;
    Ok(json(200, &ctx.status_view(&row).await?))
}

pub(super) async fn customer_proof(ctx: &Ctx<'_>, req: &ApiRequest, id: &str) -> R<ApiResponse> {
    ctx.keys()?;
    ctx.rate_limit(req, "proof", LIMIT_PROOF_FETCH).await?;
    let not_found = || error(404, "We couldn't find that proof.");
    let id: i64 = id.parse().map_err(|_| not_found())?;
    let row = ctx
        .order_by_token(req.get_header("x-order-token").unwrap_or(""))
        .await
        .map_err(|_| not_found())?;
    let meta = match ctx.store.proof_meta(id).await.map_err(store_err)? {
        Some(m) if m.order_id == row.id => m,
        _ => return Err(not_found()),
    };
    ctx.proof_image(&meta).await
}

pub(super) async fn submit_inquiry(ctx: &Ctx<'_>, req: &ApiRequest) -> R<ApiResponse> {
    let r: InquiryRequest = parse_json(req)?;
    if !r.honeypot.trim().is_empty() {
        let reference = crypto::new_inquiry_reference().map_err(|e| internal("random", e))?;
        return Ok(json(201, &InquiryCreated { reference }));
    }
    let problems = r.validate();
    if !problems.is_empty() {
        return Err(field_error(problems));
    }
    ctx.keys()?;
    ctx.rate_limit(req, "inquiry", LIMIT_INQUIRY).await?;
    ctx.turnstile(req, &r.turnstile_token, orders::turnstile_action::INQUIRY)
        .await?;
    let now = ctx.now();
    let mut q = NewInquiry {
        reference: String::new(),
        created_at: now,
        status: InquiryStatus::New,
        pii: InquiryPii {
            name_enc: ctx.enc(r.name.trim())?,
            email_enc: ctx.enc(r.email.trim())?,
            company_enc: ctx.enc(r.company.trim())?,
            website_enc: ctx.enc(r.website.trim())?,
            budget_enc: ctx.enc(r.budget.trim())?,
            timeline_enc: ctx.enc(r.timeline.trim())?,
            message_enc: ctx.enc(r.message.trim())?,
            admin_notes_enc: ctx.enc("")?,
        },
    };
    for _ in 0..5 {
        q.reference = crypto::new_inquiry_reference().map_err(|e| internal("random", e))?;
        match ctx.store.insert_inquiry(&q).await {
            Ok(_) => {
                ctx.notifier.notify(Notice::NewInquiry {
                    reference: q.reference.clone(),
                });
                if let Some(to) = crate::confirm::safe_recipient(&r.email) {
                    ctx.mailer.confirm(
                        to,
                        Confirmation::Inquiry {
                            reference: q.reference.clone(),
                        },
                    );
                }
                return Ok(json(
                    201,
                    &InquiryCreated {
                        reference: q.reference,
                    },
                ));
            }
            Err(StoreError::Conflict) => continue,
            Err(e) => return Err(store_err(e)),
        }
    }
    Err(internal("inquiry reference", "five collisions in a row"))
}
