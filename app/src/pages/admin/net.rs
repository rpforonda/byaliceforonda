//! The admin page's calls to the admin API.

use super::Ctx;
use super::{DENIED, DetailCtx, DetailState, ListState};
use crate::requests::Newest;
use gloo_net::http::{Request, Response};
use leptos::prelude::*;
use leptos::task::spawn_local;
use orders::api::{
    AdminMessage, AdminOrderDetail, AdminOrderSummary, AdminUpdate, ApiError, InvoiceItem,
};

const GENERIC: &str = "Something went wrong. Please try again.";
const NETWORK: &str = "Couldn't reach the server. Check the connection and try again.";

pub(crate) enum Fail {
    Denied,
    Message(String),
    /// 409: the Worker's message (e.g. the day is taken: confirm anyway?).
    Conflict(String),
}

pub(crate) fn encode(s: &str) -> String {
    js_sys::encode_uri_component(s)
        .as_string()
        .unwrap_or_default()
}

async fn error_text(r: &Response) -> String {
    match r.json::<ApiError>().await {
        Ok(e) if !e.error.is_empty() => e.error,
        _ => format!("{GENERIC} (error {})", r.status()),
    }
}

pub(crate) async fn run<T: serde::de::DeserializeOwned>(
    request: Result<Request, gloo_net::Error>,
) -> Result<T, Fail> {
    let request = request.map_err(|_| Fail::Message(GENERIC.into()))?;
    let r = request
        .send()
        .await
        .map_err(|_| Fail::Message(NETWORK.into()))?;
    match r.status() {
        401 | 403 => Err(Fail::Denied),
        409 => Err(Fail::Conflict(error_text(&r).await)),
        413 => Err(Fail::Message(format!(
            "That image is still too big (the limit is {}). Try a smaller or cropped photo.",
            super::fmt_bytes(orders::MAX_PROOF_BYTES)
        ))),
        _ if r.ok() => r
            .json::<T>()
            .await
            .map_err(|_| Fail::Message(GENERIC.into())),
        _ => Err(Fail::Message(error_text(&r).await)),
    }
}

pub(crate) fn get(url: &str) -> Result<Request, gloo_net::Error> {
    Request::get(url).build()
}

/// Shows the sign-in note for 401/403; returns other messages.
pub(crate) fn handle(ctx: Ctx, fail: Fail) -> Option<String> {
    match fail {
        Fail::Denied => {
            ctx.denied.set(true);
            ctx.notice.set(DENIED.into());
            None
        }
        Fail::Message(m) | Fail::Conflict(m) => Some(m),
    }
}

pub(super) fn load_list(ctx: Ctx, filter: String) {
    ctx.list.set(ListState::Loading);
    let Some(request) = ctx.list_request.try_update_value(Newest::begin) else {
        return;
    };
    spawn_local(async move {
        let url = if filter.is_empty() {
            "/api/admin/orders".to_string()
        } else {
            format!("/api/admin/orders?status={}", encode(&filter))
        };
        let result = run::<Vec<AdminOrderSummary>>(get(&url)).await;
        if !ctx
            .list_request
            .try_get_value()
            .is_some_and(|n| n.is(request))
        {
            return;
        }
        match result {
            Ok(mut orders) => {
                orders.sort_by(|a, b| b.created_at.cmp(&a.created_at));
                ctx.notice.set(format!("{} orders loaded.", orders.len()));
                ctx.list.set(ListState::Loaded(orders));
            }
            Err(f) => {
                if let Some(m) = handle(ctx, f) {
                    ctx.list.set(ListState::Failed(m));
                }
            }
        }
    });
}

fn order_url(d: DetailCtx, rest: &str) -> String {
    format!("/api/admin/orders/{}{rest}", encode(&d.number.get_value()))
}

fn set_form(detail: &AdminOrderDetail, status_sel: RwSignal<String>, notes: RwSignal<String>) {
    status_sel.try_set(detail.view.status.as_str().to_string());
    notes.try_set(detail.admin_notes.clone());
}

pub(super) fn load_detail(d: DetailCtx, status_sel: RwSignal<String>, notes: RwSignal<String>) {
    spawn_local(async move {
        match run::<AdminOrderDetail>(get(&order_url(d, ""))).await {
            Ok(detail) => {
                set_form(&detail, status_sel, notes);
                d.detail.try_set(Some(detail));
                d.state.try_set(DetailState::Loaded);
                d.page
                    .notice
                    .set(format!("Order {} loaded.", d.number.get_value()));
            }
            Err(f) => {
                if let Some(m) = handle(d.page, f) {
                    d.state.try_set(DetailState::Failed(m));
                }
            }
        }
    });
}

/// Runs a call that returns the updated order, keeping `busy` and messages up to date.
fn update(
    d: DetailCtx,
    request: Result<Request, gloo_net::Error>,
    message: RwSignal<String>,
    working: &'static str,
    done: String,
    on_success: impl FnOnce(&AdminOrderDetail) + 'static,
) {
    if d.busy.get_untracked() {
        return;
    }
    d.busy.set(true);
    message.set(working.into());
    spawn_local(async move {
        let result = run::<AdminOrderDetail>(request).await;
        d.busy.try_set(false);
        match result {
            Ok(detail) => {
                on_success(&detail);
                d.detail.try_set(Some(detail));
                message.try_set(done);
            }
            Err(f) => {
                let m = handle(d.page, f);
                message.try_set(m.unwrap_or_default());
            }
        }
    });
}

/// Saves the status and notes. When the day is taken or blocked, asks whether to confirm
/// anyway and, on yes, saves again with `allow_double_booking`.
pub(super) fn patch(
    d: DetailCtx,
    body: AdminUpdate,
    status_sel: RwSignal<String>,
    notes: RwSignal<String>,
    message: RwSignal<String>,
) {
    if d.busy.get_untracked() {
        return;
    }
    d.busy.set(true);
    message.set("Saving…".into());
    spawn_local(async move {
        let mut body = body;
        loop {
            let result =
                run::<AdminOrderDetail>(Request::patch(&order_url(d, "")).json(&body)).await;
            match result {
                Ok(detail) => {
                    set_form(&detail, status_sel, notes);
                    d.detail.try_set(Some(detail));
                    message.try_set("Saved.".into());
                }
                Err(Fail::Conflict(m)) if !body.allow_double_booking && super::confirm(&m) => {
                    body.allow_double_booking = true;
                    continue;
                }
                Err(Fail::Conflict(_)) => {
                    message.try_set("Not saved.".into());
                }
                Err(f) => {
                    let m = handle(d.page, f);
                    message.try_set(m.unwrap_or_default());
                }
            }
            break;
        }
        d.busy.try_set(false);
    });
}

/// `based_on` is the agreement that the form's prices were edited from.
pub(super) fn save_prices(
    d: DetailCtx,
    items: Vec<InvoiceItem>,
    based_on: StoredValue<String>,
    message: RwSignal<String>,
) {
    let request = Request::patch(&order_url(d, "")).json(&AdminUpdate {
        invoice_items: Some(items),
        agreement_was: Some(based_on.get_value()),
        status_was: d
            .detail
            .with_untracked(|o| o.as_ref().map(|o| o.view.status)),
        ..Default::default()
    });
    update(
        d,
        request,
        message,
        "Saving…",
        "Prices saved.".into(),
        move |o| based_on.set_value(o.agreement.clone()),
    );
}

pub(super) fn send_invoice(d: DetailCtx, message: RwSignal<String>) {
    let request = Request::post(&order_url(d, "/invoice")).build();
    update(
        d,
        request,
        message,
        "Sending…",
        "The invoice is on its way. You get an email if it fails.".into(),
        |_| {},
    );
}

pub(super) fn load_calendar(
    ctx: Ctx,
    orders: RwSignal<Vec<AdminOrderSummary>>,
    blocked: RwSignal<Vec<String>>,
    message: RwSignal<String>,
) {
    spawn_local(async move {
        match run::<Vec<AdminOrderSummary>>(get("/api/admin/orders")).await {
            Ok(list) => {
                orders.try_set(list);
            }
            Err(f) => {
                message.try_set(handle(ctx, f).unwrap_or_default());
                return;
            }
        }
        match run::<Vec<String>>(get("/api/admin/blocked-days")).await {
            Ok(days) => {
                blocked.try_set(days);
            }
            Err(f) => {
                message.try_set(handle(ctx, f).unwrap_or_default());
            }
        }
    });
}

pub(super) fn load_prices(
    ctx: Ctx,
    fill: impl Fn(&orders::api::PriceList) + 'static,
    state: RwSignal<super::FormLoad>,
    message: RwSignal<String>,
) {
    message.set("Loading…".into());
    spawn_local(async move {
        match run::<orders::api::PriceList>(Request::get("/api/admin/prices").build()).await {
            Ok(p) => {
                fill(&p);
                message.try_set(String::new());
                state.try_set(super::FormLoad::Ready);
            }
            Err(f) => {
                message.try_set(handle(ctx, f).unwrap_or_default());
                state.try_set(super::FormLoad::Failed);
            }
        }
    });
}

pub(super) fn load_filaments(
    ctx: Ctx,
    fill: impl Fn(&orders::filament::FilamentList) + 'static,
    state: RwSignal<super::FormLoad>,
    message: RwSignal<String>,
) {
    message.set("Loading…".into());
    spawn_local(async move {
        match run::<orders::filament::FilamentList>(Request::get("/api/admin/filaments").build())
            .await
        {
            Ok(list) => {
                fill(&list);
                message.try_set(String::new());
                state.try_set(super::FormLoad::Ready);
            }
            Err(f) => {
                message.try_set(handle(ctx, f).unwrap_or_default());
                state.try_set(super::FormLoad::Failed);
            }
        }
    });
}

pub(super) fn save_filaments(
    ctx: Ctx,
    list: orders::filament::FilamentList,
    fill: impl Fn(&orders::filament::FilamentList) + 'static,
    busy: RwSignal<bool>,
    message: RwSignal<String>,
) {
    if busy.get_untracked() {
        return;
    }
    busy.set(true);
    message.set("Saving…".into());
    spawn_local(async move {
        match run::<orders::filament::FilamentList>(
            Request::put("/api/admin/filaments").json(&list),
        )
        .await
        {
            Ok(saved) => {
                fill(&saved);
                message.try_set("Filaments saved. The order form shows them now.".into());
                ctx.notice.set("Filaments saved.".into());
            }
            Err(f) => {
                message.try_set(handle(ctx, f).unwrap_or_default());
            }
        }
        busy.try_set(false);
    });
}

/// The saved gallery, or the built-in photos if none has been saved.
pub(super) fn load_gallery(
    ctx: Ctx,
    fill: impl Fn(Vec<orders::api::GalleryPhoto>) + 'static,
    state: RwSignal<super::FormLoad>,
    message: RwSignal<String>,
) {
    message.set("Loading…".into());
    spawn_local(async move {
        match run::<Option<Vec<orders::api::GalleryPhoto>>>(get("/api/gallery")).await {
            Ok(list) => {
                fill(list.unwrap_or_else(crate::hoksi::default_gallery));
                message.try_set(String::new());
                state.try_set(super::FormLoad::Ready);
            }
            Err(f) => {
                message.try_set(handle(ctx, f).unwrap_or_default());
                state.try_set(super::FormLoad::Failed);
            }
        }
    });
}

/// Shrinks and uploads each photo in turn; each is added to the form (unsaved) once stored.
pub(super) fn upload_gallery_photos(
    ctx: Ctx,
    files: Vec<web_sys::File>,
    add: impl Fn(orders::api::GalleryPhoto) + 'static,
    busy: RwSignal<bool>,
    message: RwSignal<String>,
) {
    use base64::Engine as _;
    busy.set(true);
    spawn_local(async move {
        let total = files.len();
        let mut added = 0;
        for (i, file) in files.into_iter().enumerate() {
            message.try_set(format!("Uploading photo {} of {total}…", i + 1));
            let name = file.name();
            let shrunk = match super::shrink::shrink(file).await {
                Ok(s) => s,
                Err(e) => {
                    message.try_set(format!("{name}: {e}"));
                    break;
                }
            };
            let request =
                Request::post("/api/admin/gallery/images").json(&orders::api::GalleryUpload {
                    content_type: shrunk.content_type.into(),
                    data: base64::engine::general_purpose::STANDARD.encode(&shrunk.bytes),
                });
            match run::<orders::api::GalleryImageCreated>(request).await {
                Ok(created) => {
                    added += 1;
                    add(orders::api::GalleryPhoto {
                        src: created.src,
                        title: String::new(),
                        alt: String::new(),
                        width: shrunk.width,
                        height: shrunk.height,
                    });
                }
                Err(f) => {
                    message.try_set(format!("{name}: {}", handle(ctx, f).unwrap_or_default()));
                    break;
                }
            }
        }
        if added == total {
            message.try_set(format!(
                "Added {added}. Give each a title and description, then save the gallery."
            ));
        }
        busy.try_set(false);
    });
}

pub(super) fn save_gallery(
    ctx: Ctx,
    list: Vec<orders::api::GalleryPhoto>,
    fill: impl Fn(Vec<orders::api::GalleryPhoto>) + 'static,
    busy: RwSignal<bool>,
    message: RwSignal<String>,
) {
    if busy.get_untracked() {
        return;
    }
    busy.set(true);
    message.set("Saving…".into());
    spawn_local(async move {
        match run::<Vec<orders::api::GalleryPhoto>>(Request::put("/api/admin/gallery").json(&list))
            .await
        {
            Ok(saved) => {
                fill(saved);
                message.try_set("Gallery saved. The site shows it now.".into());
                ctx.notice.set("Gallery saved.".into());
            }
            Err(f) => {
                message.try_set(handle(ctx, f).unwrap_or_default());
            }
        }
        busy.try_set(false);
    });
}

pub(super) fn save_price_list(
    ctx: Ctx,
    list: orders::api::PriceList,
    fill: impl Fn(&orders::api::PriceList) + 'static,
    busy: RwSignal<bool>,
    message: RwSignal<String>,
) {
    if busy.get_untracked() {
        return;
    }
    busy.set(true);
    message.set("Saving…".into());
    spawn_local(async move {
        match run::<orders::api::PriceList>(Request::put("/api/admin/prices").json(&list)).await {
            Ok(p) => {
                fill(&p);
                message.try_set("Prices saved. The site shows them now.".into());
                ctx.notice.set("Prices saved.".into());
            }
            Err(f) => {
                message.try_set(handle(ctx, f).unwrap_or_default());
            }
        }
        busy.try_set(false);
    });
}

pub(super) fn block_day(
    ctx: Ctx,
    day: String,
    block: bool,
    blocked: RwSignal<Vec<String>>,
    busy: RwSignal<bool>,
    message: RwSignal<String>,
) {
    if busy.get_untracked() {
        return;
    }
    busy.set(true);
    spawn_local(async move {
        let url = format!("/api/admin/blocked-days/{}", encode(&day));
        let request = if block {
            Request::put(&url).build()
        } else {
            Request::delete(&url).build()
        };
        match run::<Vec<String>>(request).await {
            Ok(days) => {
                blocked.try_set(days);
                let msg = format!(
                    "{} {}.",
                    crate::components::calendar::day_label(&day),
                    if block { "blocked" } else { "unblocked" }
                );
                ctx.notice.set(msg.clone());
                message.try_set(msg);
            }
            Err(f) => {
                message.try_set(handle(ctx, f).unwrap_or_default());
            }
        }
        busy.try_set(false);
    });
}

pub(super) fn reply(
    d: DetailCtx,
    body: String,
    message: RwSignal<String>,
    on_success: impl FnOnce() + 'static,
) {
    let request = Request::post(&order_url(d, "/messages")).json(&AdminMessage { body });
    update(
        d,
        request,
        message,
        "Sending…",
        "Reply sent.".into(),
        move |_| on_success(),
    );
}

pub(super) fn revoke(d: DetailCtx, message: RwSignal<String>) {
    let request = Request::post(&order_url(d, "/revoke-links")).build();
    update(
        d,
        request,
        message,
        "Revoking…",
        "Done. Every link the customer had stopped working.".into(),
        |_| {},
    );
}

pub(super) fn remove_proof(d: DetailCtx, proof_id: i64, message: RwSignal<String>) {
    let request = Request::delete(&order_url(d, &format!("/proofs/{proof_id}"))).build();
    update(
        d,
        request,
        message,
        "Removing…",
        "Proof removed.".into(),
        |_| {},
    );
}

/// Sends a DELETE and expects 204.
pub(crate) async fn delete_request(url: &str) -> Result<(), Fail> {
    let r = Request::delete(url)
        .send()
        .await
        .map_err(|_| Fail::Message(NETWORK.into()))?;
    match r.status() {
        204 => Ok(()),
        401 | 403 => Err(Fail::Denied),
        _ => Err(Fail::Message(error_text(&r).await)),
    }
}

pub(super) fn delete(d: DetailCtx, message: RwSignal<String>) {
    if d.busy.get_untracked() {
        return;
    }
    d.busy.set(true);
    message.set("Deleting…".into());
    spawn_local(async move {
        let result = delete_request(&order_url(d, "")).await;
        d.busy.try_set(false);
        match result {
            Ok(()) => {
                d.page
                    .notice
                    .set(format!("Order {} deleted.", d.number.get_value()));
                d.page.selected.set(None);
                d.page.reload.update(|n| *n += 1);
            }
            Err(f) => {
                message.try_set(handle(d.page, f).unwrap_or_default());
            }
        }
    });
}

pub(super) fn upload(
    d: DetailCtx,
    bytes: Vec<u8>,
    content_type: &str,
    note: String,
    message: RwSignal<String>,
    on_success: impl FnOnce() + 'static,
) {
    use base64::Engine as _;
    let size = super::fmt_bytes(bytes.len());
    let request = Request::post(&order_url(d, "/proofs")).json(&orders::api::AdminProofUpload {
        note: note.trim().to_string(),
        content_type: content_type.into(),
        data: base64::engine::general_purpose::STANDARD.encode(&bytes),
    });
    update(
        d,
        request,
        message,
        "Uploading…",
        format!("Proof uploaded ({size})."),
        move |_| on_success(),
    );
}
