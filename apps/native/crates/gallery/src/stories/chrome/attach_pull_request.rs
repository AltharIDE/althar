//! `chrome/AttachPullRequest`: `<AttachPullRequest start? defaultValue? busy? error? onAttach onBack? onClose>`.

use althar_kit_chrome::attach_pull_request::{AttachPullRequest, AttachPullRequestProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/chrome/AttachPullRequest/AttachPullRequest.tsx",
        "AttachPullRequest",
        attach_pull_request,
    );
}

fn attach_pull_request(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut sheet = AttachPullRequest::new(props.id(), props.de::<AttachPullRequestProps>());
    if let Some(on) = props.handler("onAttach") {
        sheet = sheet.on_attach(move |link, start, _, _| {
            on.call((link.to_owned(), start));
        });
    }
    if let Some(on) = props.handler("onBack") {
        sheet = sheet.on_back(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onClose") {
        sheet = sheet.on_close(move |_, _| on.call(()));
    }
    sheet.into_any_element()
}
