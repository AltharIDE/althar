//! What was sent while the agent worked, waiting for it over the field.

use althar_kit::{
    css::{El, el},
    foundations::{Icon, IconName},
    motion::message_motion::message,
    primitives::{IconButton, IconButtonSize, LinkButton},
};
use gpui_kit::{
    ElementId, InteractiveElement as _, IntoElement, Role, SharedString,
    StatefulInteractiveElement as _, div, prelude::FluentBuilder as _,
};
use serde::Deserialize;

use super::{ComposerHandlers, STYLES, text};

/// What was sent while the agent worked.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct QueuedMessage {
    pub id: SharedString,
    /// What it moves by, the same once it is in the thread.
    pub r#move: Option<SharedString>,
    pub text: SharedString,
    pub attached: Option<SharedString>,
}

/// The queue: each message with what is done with it there, to change it, send it now, or take it out.
pub(super) fn queue(id: &ElementId, queued: &[QueuedMessage], on: &ComposerHandlers) -> Option<El> {
    let t = text();
    (!queued.is_empty()).then(|| {
        let count = queued.len() as f64;
        el(&STYLES, "queue")
            .tag("section")
            .on(div()
                .id((id.clone(), "queue"))
                .role(Role::Region)
                .aria_label(SharedString::from(t.queued(count))))
            .observed()
            .child(
                el(&STYLES, "queueHead")
                    .tag("span")
                    .child(
                        El::new()
                            .tag("svg")
                            .styling(Icon::new(IconName::Clock).size(11.)),
                    )
                    .text(t.queued(count)),
            )
            .child(
                el(&STYLES, "queueList")
                    .tag("ol")
                    .on(div().id((id.clone(), "queue-list")).role(Role::List))
                    .observed()
                    .children(queued.iter().map(|q| {
                        let item: ElementId = (id.clone(), format!("queued-{}", q.id)).into();
                        let li = el(&STYLES, "queued")
                            .tag("li")
                            .attr("data-item", q.id.clone())
                            .on(div().id(item.clone()).role(Role::ListItem));
                        let li = match q.r#move.clone() {
                            Some(key) => {
                                let still = q.text.clone();
                                (li.attr("data-move", key.clone())).finish(move |li| {
                                    message(&key, li, |item| {
                                        item.copy(move |_, _| {
                                            el(&STYLES, "queued")
                                                .child(
                                                    el(&STYLES, "queuedText")
                                                        .tag("span")
                                                        .text(still.clone()),
                                                )
                                                .into_any_element()
                                        })
                                    })
                                })
                            }
                            None => li.observed(),
                        };
                        li.child(
                            el(&STYLES, "queuedText")
                                .tag("span")
                                .text(q.text.clone())
                                .when_some(q.attached.clone(), |words, attached| {
                                    words.child(el(&STYLES, "queuedAttached").tag("span").text(
                                        format!(
                                            "{}{attached}",
                                            if q.text.is_empty() { "" } else { " · " }
                                        ),
                                    ))
                                }),
                        )
                        .when_some(on.on_edit_queued.clone(), |li, edit| {
                            let qid = q.id.clone();
                            li.child(
                                el(&STYLES, "queuedEdit").element(
                                    LinkButton::new((item.clone(), "edit"), t.edit_queued.clone())
                                        .on_click(move |_, window, cx| {
                                            edit(qid.clone(), window, cx)
                                        }),
                                ),
                            )
                        })
                        .when_some(on.on_send_queued_now.clone(), |li, now| {
                            let qid = q.id.clone();
                            li.child(
                                el(&STYLES, "queuedEdit").element(
                                    LinkButton::new(
                                        (item.clone(), "now"),
                                        t.send_queued_now.clone(),
                                    )
                                    .on_click(move |_, window, cx| now(qid.clone(), window, cx)),
                                ),
                            )
                        })
                        .when_some(on.on_unqueue.clone(), |li, unqueue| {
                            let qid = q.id.clone();
                            li.element(
                                IconButton::new(
                                    (item.clone(), "unqueue"),
                                    IconName::Close,
                                    t.unqueue(&q.text),
                                )
                                .size(IconButtonSize::Small)
                                .on_click(move |_, window, cx| unqueue(qid.clone(), window, cx)),
                            )
                        })
                    })),
            )
    })
}
