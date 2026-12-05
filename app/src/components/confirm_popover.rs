//! A confirmation that opens as a popover over the page, for a step that can't be undone.

use leptos::prelude::*;

/// The popover itself. Open it with a button whose `popovertarget` is `id`. Its own buttons
/// close it: the dismiss button ("cancel" unless `dismiss` says otherwise) does nothing more, the confirm button also runs `on_confirm`. Esc or a click
/// outside closes it too.
#[component]
pub fn ConfirmPopover<F>(
    /// The id the opening button points to; unique on the page.
    id: String,
    /// What is about to happen, as a question.
    question: String,
    /// Optional extra line under the question.
    #[prop(optional, into)]
    detail: String,
    /// The confirm button's label, naming the act.
    confirm: &'static str,
    /// The dismiss button's label, when "cancel" would be confusing (cancelling an order).
    #[prop(optional)]
    dismiss: Option<&'static str>,
    on_confirm: F,
) -> impl IntoView
where
    F: Fn() + 'static,
{
    let heading_id = format!("{id}-question");
    let labelled_by = heading_id.clone();
    let (cancel_target, confirm_target) = (id.clone(), id.clone());
    view! {
        <div id=id popover="" class="confirm-popover" role="alertdialog" aria-labelledby=labelled_by>
            <p id=heading_id class="font-bold">{question}</p>
            {(!detail.is_empty()).then(|| view! { <p class="mt-2 text-sm">{detail}</p> })}
            <div class="mt-4 flex flex-wrap justify-end gap-3">
                <button
                    type="button"
                    class="order-button-outline compact"
                    popovertarget=cancel_target
                    popovertargetaction="hide"
                    autofocus
                >
                    {dismiss.unwrap_or("cancel")}
                </button>
                <button
                    type="button"
                    class="hoksi-button compact"
                    popovertarget=confirm_target
                    popovertargetaction="hide"
                    on:click=move |_| on_confirm()
                >
                    {confirm}
                </button>
            </div>
        </div>
    }
}
