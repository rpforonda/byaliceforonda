//! Admin endpoints for media inquiries.

use super::*;

pub(super) async fn reload_inquiry(ctx: &Ctx<'_>, r: &str) -> R<InquiryRow> {
    let not_found = || error(404, "No such inquiry.");
    let r = crypto::normalize_inquiry_reference(r).ok_or_else(not_found)?;
    ctx.store
        .inquiry_by_reference(&r)
        .await
        .map_err(store_err)?
        .ok_or_else(not_found)
}

pub(super) fn inquiry_detail(ctx: &Ctx<'_>, row: &InquiryRow) -> R<AdminInquiryDetail> {
    let q = &row.inquiry;
    Ok(AdminInquiryDetail {
        reference: q.reference.clone(),
        created_at: q.created_at.clone(),
        company: ctx.dec(&q.pii.company_enc)?,
        name: ctx.dec(&q.pii.name_enc)?,
        status: q.status,
        email: ctx.dec(&q.pii.email_enc)?,
        website: ctx.dec(&q.pii.website_enc)?,
        budget: ctx.dec(&q.pii.budget_enc)?,
        timeline: ctx.dec(&q.pii.timeline_enc)?,
        message: ctx.dec(&q.pii.message_enc)?,
        admin_notes: ctx.dec(&q.pii.admin_notes_enc)?,
    })
}

pub(super) async fn admin_list_inquiries(ctx: &Ctx<'_>, req: &ApiRequest) -> R<ApiResponse> {
    let status = match req.query_param("status").filter(|s| !s.is_empty()) {
        None => None,
        Some(s) => Some(InquiryStatus::parse(&s).ok_or_else(|| error(400, "Unknown status."))?),
    };
    let mut out = Vec::new();
    for row in ctx.store.list_inquiries(status).await.map_err(store_err)? {
        let q = &row.inquiry;
        out.push(AdminInquirySummary {
            reference: q.reference.clone(),
            created_at: q.created_at.clone(),
            company: ctx.dec(&q.pii.company_enc)?,
            name: ctx.dec(&q.pii.name_enc)?,
            status: q.status,
        });
    }
    Ok(json(200, &out))
}

pub(super) async fn admin_update_inquiry(
    ctx: &Ctx<'_>,
    req: &ApiRequest,
    r: &str,
) -> R<ApiResponse> {
    let u: AdminInquiryUpdate = parse_json(req)?;
    let row = reload_inquiry(ctx, r).await?;
    let now = ctx.now();
    if let Some(notes) = &u.admin_notes {
        if notes.chars().count() > MAX_ADMIN_NOTES_CHARS {
            return Err(one_field(
                "admin_notes",
                &format!("Please keep notes under {MAX_ADMIN_NOTES_CHARS} characters."),
            ));
        }
        ctx.store
            .set_inquiry_admin_notes(row.id, &ctx.enc(notes)?, &now)
            .await
            .map_err(store_err)?;
    }
    if let Some(s) = u.status {
        ctx.store
            .set_inquiry_status(row.id, s, &now)
            .await
            .map_err(store_err)?;
    }
    Ok(json(
        200,
        &inquiry_detail(ctx, &reload_inquiry(ctx, r).await?)?,
    ))
}
