//! `chrome/SignInEnds`: `<SignInEnds whose when? onSignIn onDismiss text? />`.

use althar_kit_chrome::sign_in_ends::{SignInEnds, SignInEndsProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.inline("src/chrome/SignInEnds/SignInEnds.tsx", "SignInEnds");
    registry.component(
        "src/chrome/SignInEnds/SignInEnds.tsx",
        "SignInEnds",
        sign_in_ends,
    );
}

fn sign_in_ends(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut line = SignInEnds::new(props.id(), "").props(props.de::<SignInEndsProps>());
    if let Some(on_sign_in) = props.handler("onSignIn") {
        line = line.on_sign_in(move |_, _| on_sign_in.call(()));
    }
    if let Some(on_dismiss) = props.handler("onDismiss") {
        line = line.on_dismiss(move |_, _| on_dismiss.call(()));
    }
    line.into_any_element()
}
