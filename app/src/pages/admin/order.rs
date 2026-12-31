//! One order on the admin page: its details, status, proofs, uploads and messages.

use super::*;

#[derive(Clone, PartialEq)]
#[cfg_attr(not(feature = "hydrate"), allow(dead_code))]
pub(super) enum DetailState {
    Loading,
    Loaded,
    Failed(String),
}

/// What one open order's parts share.
#[derive(Clone, Copy)]
#[cfg_attr(not(feature = "hydrate"), allow(dead_code))]
pub(super) struct DetailCtx {
    pub(super) page: Ctx,
    pub(super) number: StoredValue<String>,
    pub(super) state: RwSignal<DetailState>,
    pub(super) detail: RwSignal<Option<AdminOrderDetail>>,
    pub(super) busy: RwSignal<bool>,
    /// How many print proofs were uploaded since the order was opened: the invoice fills in the
    /// price after each.
    pub(super) prints_uploaded: RwSignal<u32>,
}

/// The file picked for a proof.
#[derive(Clone)]
#[cfg_attr(not(feature = "hydrate"), allow(dead_code))]
enum Pick {
    Empty,
    /// Being shrunk, converted or read; the text says which.
    Preparing(&'static str),
    Ready {
        bytes: Vec<u8>,
        content_type: &'static str,
        /// What will be uploaded, for the admin.
        summary: String,
    },
    /// It can't be uploaded, and why.
    Rejected(String),
}

/// The chosen file, and which choice it was: files are prepared one after another, and a slow one
/// can finish after the next was chosen.
#[derive(Clone)]
struct Choice {
    newest: Newest,
    pick: Pick,
}

#[cfg_attr(not(feature = "hydrate"), allow(dead_code))]
impl Choice {
    fn none() -> Self {
        Choice {
            newest: Newest::default(),
            pick: Pick::Empty,
        }
    }

    /// Another file was chosen, or none: whatever was being prepared is dropped.
    fn begin(&mut self, pick: Pick) -> u32 {
        self.pick = pick;
        self.newest.begin()
    }

    /// The file of `choice` is prepared, or can't be uploaded. Changes nothing when it isn't the
    /// newest choice any more.
    fn finish(&mut self, choice: u32, pick: Pick) {
        if self.newest.is(choice) {
            self.pick = pick;
        }
    }
}

impl Pick {
    fn text(&self) -> String {
        match self {
            Pick::Empty => String::new(),
            Pick::Preparing(what) => (*what).into(),
            Pick::Ready { summary: text, .. } | Pick::Rejected(text) => text.clone(),
        }
    }
}

#[component]
pub(super) fn Detail(ctx: Ctx, number: String) -> impl IntoView {
    let d = DetailCtx {
        page: ctx,
        number: StoredValue::new(number.clone()),
        state: RwSignal::new(DetailState::Loading),
        detail: RwSignal::new(None),
        busy: RwSignal::new(false),
        prints_uploaded: RwSignal::new(0),
    };
    let status_sel = RwSignal::new(String::new());
    let notes = RwSignal::new(String::new());
    let heading = NodeRef::<leptos::html::H2>::new();

    #[cfg(feature = "hydrate")]
    {
        net::load_detail(d, status_sel, notes);
        // An upload moves the order too: keep the status field on the order's own status.
        let order_status = Memo::new(move |_| {
            d.detail
                .with(|o| o.as_ref().map(|o| o.view.status.as_str()))
        });
        Effect::new(move |_| {
            if let Some(status) = order_status.get() {
                status_sel.set(status.to_string());
            }
        });
        Effect::new(move |_| {
            if let Some(h) = heading.get() {
                let _ = h.focus();
            }
        });
    }

    let back = move |_| {
        ctx.selected.set(None);
        ctx.reload.update(|n| *n += 1);
    };

    view! {
        <button type="button" class="order-button-outline" on:click=back>"← all orders"</button>
        <h2
            node_ref=heading
            tabindex="-1"
            class="mt-4 text-2xl font-black tracking-[0.04em] outline-none"
        >
            {format!("Order {number}")}
        </h2>
        {move || match d.state.get() {
            DetailState::Loading => view! {
                <p class="hoksi-card mt-4 p-5 text-center font-semibold" role="status">"Loading the order…"</p>
            }
            .into_any(),
            DetailState::Failed(msg) => view! {
                <p class="hoksi-card mt-4 p-5 text-center font-semibold" role="alert">{msg}</p>
            }
            .into_any(),
            DetailState::Loaded => view! {
                <div class="mt-4">
                    <Info d=d />
                </div>
                <Agreement d=d />
                <Proofs d=d />
                <Invoice d=d />
                <Messages d=d />
                <div class="mt-4">
                    <StatusForm d=d status_sel=status_sel notes=notes />
                </div>
                <Manage d=d />
            }
            .into_any(),
        }}
    }
}

/// Revoking the customer's links and deleting the order.
#[component]
pub(super) fn Manage(d: DetailCtx) -> impl IntoView {
    let message = RwSignal::new(String::new());
    let revoke = move |_| {
        #[cfg(feature = "hydrate")]
        if confirm(
            "Stop every status link for this order? The customer can still get a new one by \
             entering their email on the order status page.",
        ) {
            net::revoke(d, message);
        }
    };
    let delete = move |_| {
        #[cfg(feature = "hydrate")]
        if confirm(&format!(
            "Delete order {} for good, with its proofs and messages? This can't be undone.",
            d.number.get_value()
        )) {
            net::delete(d, message);
        }
    };
    view! {
        <section class="hoksi-card mt-6 p-4 md:p-5">
            <h3 class="text-lg font-black lowercase">"links and deletion"</h3>
            <p class="mt-1 text-sm">
                "Completed and cancelled orders are deleted automatically after "
                {orders::RETAIN_CLOSED_ORDER_DAYS} " days."
            </p>
            <div class="mt-3 flex flex-wrap gap-3">
                <button
                    type="button"
                    class="order-button-outline"
                    prop:disabled=move || d.busy.get()
                    on:click=revoke
                >
                    "revoke customer links"
                </button>
                <button
                    type="button"
                    class="order-button-outline"
                    prop:disabled=move || d.busy.get()
                    on:click=delete
                >
                    "delete order"
                </button>
            </div>
            <p class="mt-2 text-sm font-semibold" role="status">{move || message.get()}</p>
        </section>
    }
}

#[component]
pub(super) fn Info(d: DetailCtx) -> impl IntoView {
    move || {
        d.detail.get().map(|o| {
            let v = &o.view;
            let mut rows: Vec<(&'static str, String)> = vec![
                ("Status", status_name(v.status).to_string()),
                ("Name", o.name.clone()),
                ("Email", o.email.clone()),
                ("Phone", o.phone.clone()),
                ("Address", o.address.clone()),
            ];
            rows.extend(order_rows(v));
            rows.push(("Occasion", o.occasion.label().to_string()));
            if v.ball_type.is_some() {
                rows.push(("Buy the ball", if o.buy_ball { "Yes" } else { "No, customer brings it" }.to_string()));
            }
            if !o.print_size.is_empty() {
                rows.push(("Print size", o.print_size.clone()));
            }
            rows.push(("Delivery", o.delivery.label().to_string()));
            rows.push(("Payment", o.payment.label().to_string()));
            rows.push((
                "Photos for social media",
                match o.photo_permission {
                    Some(true) => "Yes",
                    Some(false) => "No",
                    None => "Not asked",
                }
                .to_string(),
            ));
            let taken = o.date_taken_by.clone();
            let email = o.email.clone();
            let contact = [
                format!("Order {} ({})", v.order_number, kind_short(v.kind)),
                o.name.clone(),
                o.email.clone(),
                o.phone.clone(),
                o.address.clone(),
            ]
            .into_iter()
            .filter(|l| !l.trim().is_empty())
            .collect::<Vec<_>>()
            .join("\n");
            view! {
                <div class="hoksi-card p-4 md:p-5">
                    {taken.map(|t| {
                        let msg = if t == "blocked" {
                            "This date is blocked in the calendar.".to_string()
                        } else {
                            format!("Order {t} already holds this date.")
                        };
                        view! { <p class="order-error mb-3" role="note">{msg}</p> }
                    })}
                    <h3 class="text-lg font-black lowercase">"details"</h3>
                    <dl class="mt-2 text-sm">
                        {rows
                            .into_iter()
                            .filter(|(_, v)| !v.is_empty())
                            .map(|(k, val)| {
                                let link = (k == "Email").then(|| format!("mailto:{email}"));
                                view! {
                                    <div class="flex justify-between gap-4 border-b border-[#3c1f08]/15 py-1.5 last:border-0">
                                        <dt class="font-bold">{k}</dt>
                                        <dd class="min-w-0 break-words text-right whitespace-pre-line">
                                            {match link {
                                                Some(href) => view! { <a href=href class="underline">{val}</a> }.into_any(),
                                                None => val.into_any(),
                                            }}
                                        </dd>
                                    </div>
                                }
                            })
                            .collect_view()}
                    </dl>
                    <CopyContact text=contact />
                    <h4 class="mt-4 font-black lowercase">"design"</h4>
                    <p class="mt-1 whitespace-pre-line break-words text-sm">{o.design.clone()}</p>
                </div>
            }
        })
    }
}

#[component]
pub(super) fn StatusForm(
    d: DetailCtx,
    status_sel: RwSignal<String>,
    notes: RwSignal<String>,
) -> impl IntoView {
    let message = RwSignal::new(String::new());
    let save = move |ev: leptos::ev::SubmitEvent| {
        ev.prevent_default();
        let Some(status) = OrderStatus::parse(&status_sel.get_untracked()) else {
            message.set("Choose a status.".into());
            return;
        };
        let Some((shown, signed)) = d.detail.with_untracked(|o| {
            o.as_ref()
                .map(|o| (o.view.status, o.view.signed_at.is_some()))
        }) else {
            return;
        };
        #[cfg(feature = "hydrate")]
        if crate::rules::starts_unsigned(status, shown, signed)
            && !confirm("The customer hasn't signed this order yet. Move it to In progress anyway?")
        {
            message.set("Not saved.".into());
            return;
        }
        #[cfg(not(feature = "hydrate"))]
        let _ = signed;
        let update =
            orders::api::AdminUpdate::status_and_notes(status, shown, notes.get_untracked());
        #[cfg(feature = "hydrate")]
        net::patch(d, update, status_sel, notes, message);
        #[cfg(not(feature = "hydrate"))]
        let _ = update;
    };
    view! {
        <form class="hoksi-card p-4 md:p-5" on:submit=save>
            <h3 class="text-lg font-black lowercase">"status & notes"</h3>
            <label for="admin-status" class="mt-2 block text-sm font-bold">"Status"</label>
            <select
                id="admin-status"
                class="order-input mt-1"
                prop:value=move || status_sel.get()
                on:change=move |ev| status_sel.set(event_target_value(&ev))
            >
                {OrderStatus::ALL
                    .into_iter()
                    .map(|s| view! { <option value=s.as_str()>{status_name(s)}</option> })
                    .collect_view()}
            </select>
            <p class="mt-1 text-xs">
                "The customer sees: "
                {move || OrderStatus::parse(&status_sel.get()).map(|s| s.label()).unwrap_or("")}
            </p>
            <label for="admin-notes" class="mt-3 block text-sm font-bold">"Notes (only you see these)"</label>
            <textarea
                id="admin-notes"
                rows="5"
                class="order-input mt-1"
                prop:value=move || notes.get()
                on:input=move |ev| notes.set(event_target_value(&ev))
            ></textarea>
            <button type="submit" class="hoksi-button compact mt-3" prop:disabled=move || d.busy.get()>
                "save"
            </button>
            <p class="mt-2 text-sm font-semibold" role="status" aria-live="polite">{move || message.get()}</p>
        </form>
    }
}

#[component]
pub(super) fn Proofs(d: DetailCtx) -> impl IntoView {
    let message = RwSignal::new(String::new());
    view! {
        <section aria-labelledby="admin-proofs-heading" class="hoksi-card mt-4 p-4 md:p-5">
            <h3 id="admin-proofs-heading" class="text-lg font-black lowercase">"proofs"</h3>
            {move || {
                d.detail.with(|o| {
                    let proofs = o.as_ref().map(|o| o.view.proofs.clone()).unwrap_or_default();
                    if proofs.is_empty() {
                        view! { <p class="mt-2 text-sm">"No proofs yet."</p> }.into_any()
                    } else {
                        view! {
                            <ul class="mt-3 grid grid-cols-2 gap-3 sm:grid-cols-3">
                                {proofs
                                    .into_iter()
                                    .enumerate()
                                    .map(|(i, p)| {
                                        let name = format!("Proof {}", i + 1);
                                        let remove_name = name.clone();
                                        view! {
                                            <li class="text-sm">
                                                <div class="overflow-hidden rounded-xl border-2 border-[#3c1f08]/25 bg-white">
                                                    {if let Some(print) = p.print {
                                                        view! {
                                                            <p class="p-3">
                                                                <span class="font-bold">"Sliced print: "</span>
                                                                {print.summary()}
                                                            </p>
                                                        }
                                                        .into_any()
                                                    } else if p.content_type == orders::MODEL_PROOF_TYPE {
                                                        view! {
                                                            <ModelViewer src=format!("/api/admin/proofs/{}", p.id) alt=name.clone() />
                                                        }
                                                        .into_any()
                                                    } else {
                                                        view! {
                                                            <ProofImage
                                                                src=format!("/api/admin/proofs/{}", p.id)
                                                                alt=name.clone()
                                                                class="block aspect-[4/3] w-full object-cover"
                                                            />
                                                        }
                                                        .into_any()
                                                    }}
                                                </div>
                                                <p class="mt-1 font-bold">{name}</p>
                                                <p>
                                                    <span class=format!("order-badge {}", proof_state_class(p.state))>
                                                        {proof_state_name(p.state)}
                                                    </span>
                                                </p>
                                                <p class="mt-1">{fmt_date_time(&p.created_at)}</p>
                                                {(!p.note.is_empty())
                                                    .then(|| view! { <p class="mt-1 whitespace-pre-line break-words">{p.note.clone()}</p> })}
                                                {(p.state != ProofState::Approved).then(|| {
                                                    view! { <RemoveProof d=d proof_id=p.id name=remove_name message=message /> }
                                                })}
                                            </li>
                                        }
                                    })
                                    .collect_view()}
                            </ul>
                        }
                        .into_any()
                    }
                })
            }}
            <p class="mt-2 text-sm font-semibold" role="status">{move || message.get()}</p>
            <Upload d=d />
        </section>
    }
}

/// The remove button under a proof the customer hasn't approved, with its confirmation.
#[component]
pub(super) fn RemoveProof(
    d: DetailCtx,
    proof_id: i64,
    name: String,
    message: RwSignal<String>,
) -> impl IntoView {
    let popover = format!("remove-proof-{proof_id}");
    let question = format!("Remove {name}?");
    let remove = move || {
        #[cfg(feature = "hydrate")]
        net::remove_proof(d, proof_id, message);
        #[cfg(not(feature = "hydrate"))]
        let _ = (d, proof_id, message);
    };
    view! {
        <button
            type="button"
            class="order-button-outline compact mt-2"
            popovertarget=popover.clone()
            prop:disabled=move || d.busy.get()
        >
            "remove"
        </button>
        <ConfirmPopover
            id=popover
            question=question
            detail="The customer won't see it any more, and its file is deleted. Their messages about it stay. If no other proof is waiting for the customer, the order goes back to Confirmed. This can't be undone."
            confirm="remove proof"
            on_confirm=remove
        />
    }
}

#[component]
pub(super) fn Upload(d: DetailCtx) -> impl IntoView {
    let choice = RwSignal::new(Choice::none());
    // How the last upload went; shown until another file is chosen.
    let result = RwSignal::new(String::new());
    let note = RwSignal::new(String::new());
    let input = NodeRef::<leptos::html::Input>::new();
    // 3D print orders take an STL model, then a sliced print; every other order takes photos.
    let three_d = move || {
        d.detail
            .with(|o| o.as_ref().map(|o| o.view.kind) == Some(OrderKind::Print3d))
    };

    let on_file = move |_ev: leptos::ev::Event| {
        let choose = move |pick| choice.try_update(|c| c.begin(pick));
        result.set(String::new());
        choose(Pick::Empty);
        #[cfg(feature = "hydrate")]
        {
            let Some(file) = input.get().and_then(|i| i.files()).and_then(|f| f.get(0)) else {
                return;
            };
            let lower = file.name().to_ascii_lowercase();
            let sliced = lower.ends_with(".gcode") || lower.ends_with(".bgcode");
            let model = lower.ends_with(".stl");
            let (three_d_order, tier) = d.detail.with_untracked(|o| {
                let o = o.as_ref();
                (
                    o.map(|o| o.view.kind) == Some(OrderKind::Print3d),
                    o.and_then(|o| orders::form::PrintTier::from_print_size(&o.print_size)),
                )
            });
            if (sliced || model) != three_d_order {
                choose(Pick::Rejected(
                    if three_d_order {
                        "3D print orders take an STL model or a sliced .gcode or .bgcode file, not photos."
                    } else {
                        "STL and G-code files are only for 3D print orders. This order takes photos."
                    }
                    .into(),
                ));
                return;
            }
            let Some(id) = choose(Pick::Preparing(if sliced {
                "Reading the sliced file…"
            } else if model {
                "Converting the STL…"
            } else {
                "Shrinking the image…"
            })) else {
                return;
            };
            leptos::task::spawn_local(async move {
                let prepared = if sliced {
                    prepare_print(file, tier).await
                } else if model {
                    model_proof(file)
                        .await
                        .map(|(bytes, summary)| (bytes, orders::MODEL_PROOF_TYPE, summary))
                } else {
                    prepare_photo(file).await
                };
                let pick = match prepared {
                    Ok((bytes, content_type, summary)) => Pick::Ready {
                        bytes,
                        content_type,
                        summary,
                    },
                    Err(e) => Pick::Rejected(e),
                };
                choice.try_update(|c| c.finish(id, pick));
            });
        }
        #[cfg(not(feature = "hydrate"))]
        let _ = (d, input);
    };

    let upload = move |ev: leptos::ev::SubmitEvent| {
        ev.prevent_default();
        let (bytes, content_type) = match choice.with_untracked(|c| c.pick.clone()) {
            Pick::Ready {
                bytes,
                content_type,
                ..
            } => (bytes, content_type),
            Pick::Empty => {
                result.set(
                    "Choose an image, STL or sliced G-code first: tap Choose file above.".into(),
                );
                return;
            }
            // The line above the button already says what's going on.
            Pick::Preparing(_) | Pick::Rejected(_) => return,
        };
        #[cfg(feature = "hydrate")]
        net::upload(
            d,
            bytes,
            content_type,
            note.get_untracked(),
            result,
            move || {
                if content_type == orders::PRINT_PROOF_TYPE {
                    d.prints_uploaded.update(|n| *n += 1);
                }
                choice.update(|c| {
                    c.begin(Pick::Empty);
                });
                note.set(String::new());
                if let Some(i) = input.get_untracked() {
                    i.set_value("");
                }
            },
        );
        #[cfg(not(feature = "hydrate"))]
        let _ = (bytes, content_type, &input);
    };

    view! {
        <form class="mt-5 border-t-2 border-[#3c1f08]/25 pt-4" on:submit=upload>
            <h4 class="font-black lowercase">"upload a proof"</h4>
            <p class="mt-1 text-sm">
                {move || if three_d() {
                    "An STL of the model first: the customer turns it in the browser, and it's deleted when the order is completed or cancelled. Once the customer approves the model, upload PrusaSlicer's .gcode or .bgcode as the final proof: only the filament weight and print time are read, the price is filled in below, and the customer signs when they approve it. A new proof replaces the earlier one of the same kind (model or print) unless that one was approved. A new model also removes a print the customer hasn't approved, because it was sliced from the old model."
                } else {
                    "A photo of the design. A new photo replaces the earlier one unless that one was approved."
                }}
            </p>
            // The native file field is easy to miss on a phone, so a button-styled label opens it.
            <input
                id="proof-file"
                node_ref=input
                type="file"
                accept=move || if three_d() { ".stl,.gcode,.bgcode" } else { "image/*" }
                class="peer sr-only"
                aria-describedby="proof-file-status"
                prop:disabled=move || d.busy.get()
                on:change=on_file
            />
            <label
                for="proof-file"
                class="hoksi-button compact mt-2 inline-block cursor-pointer peer-focus-visible:outline-2 peer-focus-visible:outline-offset-2"
            >
                {move || {
                    if choice.with(|c| matches!(c.pick, Pick::Empty)) { "choose file" } else { "choose another file" }
                }}
            </label>
            <p id="proof-file-status" class="mt-2 text-sm font-semibold" role="status" aria-live="polite">
                {move || {
                    let result = result.get();
                    if result.is_empty() { choice.with(|c| c.pick.text()) } else { result }
                }}
            </p>
            <label for="proof-note" class="mt-3 block text-sm font-bold">"Note for the customer (optional)"</label>
            <input
                id="proof-note"
                type="text"
                maxlength="500"
                class="order-input mt-1"
                prop:value=move || note.get()
                on:input=move |ev| note.set(event_target_value(&ev))
            />
            <button
                type="submit"
                class="hoksi-button compact mt-3"
                prop:disabled=move || d.busy.get() || choice.with(|c| matches!(c.pick, Pick::Preparing(_)))
            >
                "upload proof"
            </button>
        </form>
    }
}

/// A proof ready to send: its bytes, content type and a line for the admin.
#[cfg(feature = "hydrate")]
type Prepared = Result<(Vec<u8>, &'static str, String), String>;

/// Shrinks a photo.
#[cfg(feature = "hydrate")]
async fn prepare_photo(file: web_sys::File) -> Prepared {
    let out = shrink::shrink(file).await?;
    let mut summary = format!(
        "Ready to upload: {} × {} px, {} ({} quality {}%).",
        out.width,
        out.height,
        fmt_bytes(out.bytes.len()),
        out.format(),
        (out.quality * 100.0).round()
    );
    if out.bytes.len() > orders::MAX_PROOF_BYTES {
        summary.push_str(&format!(
            " That's still over the {} limit, so the upload will probably be refused.",
            fmt_bytes(orders::MAX_PROOF_BYTES)
        ));
    }
    Ok((out.bytes, out.content_type, summary))
}

/// Reads the numbers out of a sliced file.
#[cfg(feature = "hydrate")]
async fn prepare_print(file: web_sys::File, tier: Option<orders::form::PrintTier>) -> Prepared {
    let (proof, summary) = print_proof(file, tier).await?;
    let bytes = serde_json::to_vec(&proof)
        .map_err(|_| "That file's numbers couldn't be read. Slice it again.".to_string())?;
    Ok((bytes, orders::PRINT_PROOF_TYPE, summary))
}

/// Reads an STL and packs it into a 3D proof. Returns the bytes and a line for the admin.
#[cfg(feature = "hydrate")]
pub(super) async fn model_proof(file: web_sys::File) -> Result<(Vec<u8>, String), String> {
    let size = file.size() as usize;
    if size > crate::mesh::MAX_STL_BYTES {
        return Err(format!(
            "That STL is {}; the largest this page reads is {}.",
            fmt_bytes(size),
            fmt_bytes(crate::mesh::MAX_STL_BYTES)
        ));
    }
    let buf = wasm_bindgen_futures::JsFuture::from(file.array_buffer())
        .await
        .map_err(|_| "Couldn't read that file.".to_string())?;
    let stl = js_sys::Uint8Array::new(&buf).to_vec();
    let tris = crate::mesh::parse_stl(&stl)?;
    let packed = crate::mesh::encode(&tris)?;
    let mesh = crate::mesh::decode(&packed)?;
    let [w, dp, h] = mesh.size;
    if packed.len() > orders::MAX_PROOF_BYTES {
        return Err(format!(
            "That model packs to {}, over the {} limit for a proof. Please export it with fewer triangles and try again.",
            fmt_bytes(packed.len()),
            fmt_bytes(orders::MAX_PROOF_BYTES)
        ));
    }
    Ok((
        packed.clone(),
        format!(
            "Ready to upload: 3D model, {} triangles, {w:.0} × {dp:.0} × {h:.0} mm, {} (from a {} STL).",
            mesh.indices.len() / 3,
            fmt_bytes(packed.len()),
            fmt_bytes(stl.len())
        ),
    ))
}

/// Reads PrusaSlicer's filament weight and print time from a sliced file, without uploading
/// it: the start of a binary file or the end of a plain one. Returns them and a line for the
/// admin, with a warning past the order's print-time limit.
#[cfg(feature = "hydrate")]
pub(super) async fn print_proof(
    file: web_sys::File,
    tier: Option<orders::form::PrintTier>,
) -> Result<(orders::api::PrintProof, String), String> {
    use crate::gcode;
    async fn bytes(blob: &web_sys::Blob, start: f64, end: f64) -> Result<Vec<u8>, String> {
        let part = blob
            .slice_with_f64_and_f64(start, end)
            .map_err(|_| "Couldn't read that file.".to_string())?;
        let buf = wasm_bindgen_futures::JsFuture::from(part.array_buffer())
            .await
            .map_err(|_| "Couldn't read that file.".to_string())?;
        Ok(js_sys::Uint8Array::new(&buf).to_vec())
    }
    let size = file.size();
    let head = bytes(&file, 0.0, size.min(gcode::BINARY_HEAD_BYTES as f64)).await?;
    let info = if gcode::is_binary(&head) {
        gcode::read_binary(&head)?
    } else {
        let start = (size - gcode::TEXT_TAIL_BYTES as f64).max(0.0);
        gcode::read_text(&bytes(&file, start, size).await?)?
    };
    let proof = orders::api::PrintProof::new(info.grams, info.seconds)?;
    let mut msg = format!("Ready to upload: final print, {}.", proof.summary());
    if let Some(t) = tier
        && info.seconds > u64::from(t.max_hours()) * 3600
    {
        msg.push_str(&format!(
            " That's over the {} h limit for a {} piece.",
            t.max_hours(),
            t.size_word()
        ));
    }
    Ok((proof, msg))
}

#[component]
pub(super) fn Messages(d: DetailCtx) -> impl IntoView {
    let reply = RwSignal::new(String::new());
    let message = RwSignal::new(String::new());
    let send = move |ev: leptos::ev::SubmitEvent| {
        ev.prevent_default();
        let body = reply.get_untracked().trim().to_string();
        if body.is_empty() {
            message.set("Write a reply first.".into());
            return;
        }
        if body.chars().count() > orders::api::MAX_MESSAGE_CHARS {
            message.set(format!(
                "Keep it under {} characters.",
                orders::api::MAX_MESSAGE_CHARS
            ));
            return;
        }
        #[cfg(feature = "hydrate")]
        net::reply(d, body, message, move || reply.set(String::new()));
        #[cfg(not(feature = "hydrate"))]
        let _ = body;
    };
    view! {
        <section aria-labelledby="admin-messages-heading" class="hoksi-card mt-4 p-4 md:p-5">
            <h3 id="admin-messages-heading" class="text-lg font-black lowercase">"messages"</h3>
            {move || {
                d.detail.get().map(|o| {
                    if o.view.messages.is_empty() {
                        view! { <p class="mt-2 text-sm">"No messages yet."</p> }.into_any()
                    } else {
                        view! {
                            <MessageList messages=o.view.messages proofs=o.view.proofs customer_name=o.name />
                        }
                        .into_any()
                    }
                })
            }}
            <form class="mt-4" on:submit=send>
                <label for="admin-reply" class="block text-sm font-bold">"Reply to the customer"</label>
                <textarea
                    id="admin-reply"
                    rows="4"
                    maxlength=orders::api::MAX_MESSAGE_CHARS.to_string()
                    class="order-input mt-1"
                    prop:value=move || reply.get()
                    on:input=move |ev| reply.set(event_target_value(&ev))
                ></textarea>
                <button type="submit" class="hoksi-button compact mt-3" prop:disabled=move || d.busy.get()>
                    "send reply"
                </button>
                <p class="mt-2 text-sm font-semibold" role="status" aria-live="polite">{move || message.get()}</p>
            </form>
        </section>
    }
}

#[cfg(test)]
mod reviewer_file_choice {
    use super::{Choice, Pick};

    #[test]
    fn stale_success_and_failure_cannot_replace_newer_file() {
        let mut choice = Choice::none();
        let old = choice.begin(Pick::Preparing("old"));
        let new = choice.begin(Pick::Preparing("new"));
        choice.finish(old, Pick::Rejected("old failed".into()));
        assert!(matches!(choice.pick, Pick::Preparing("new")));
        choice.finish(
            new,
            Pick::Ready {
                bytes: vec![2],
                content_type: "image/png",
                summary: "new".into(),
            },
        );
        choice.finish(
            old,
            Pick::Ready {
                bytes: vec![1],
                content_type: "image/png",
                summary: "old".into(),
            },
        );
        match &choice.pick {
            Pick::Ready { bytes, summary, .. } => {
                assert_eq!(bytes, &[2]);
                assert_eq!(summary, "new");
            }
            _ => panic!("new file did not survive old completion"),
        }
    }

    #[test]
    fn clearing_file_invalidates_pending_preparation() {
        let mut choice = Choice::none();
        let old = choice.begin(Pick::Preparing("old"));
        choice.begin(Pick::Empty);
        choice.finish(
            old,
            Pick::Ready {
                bytes: vec![1],
                content_type: "image/png",
                summary: "old".into(),
            },
        );
        assert!(matches!(choice.pick, Pick::Empty));
    }
}
