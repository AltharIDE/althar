//! This computer's Althar account as the kit draws it: a sign-in's step at the door and in Settings, and the bar's line
//! once signed out without choosing to (the renderer's `shared/account/SignedOutLine.tsx`).

use std::rc::Rc;

use althar_contract::CloudEndedWhy;
use althar_kit::css::El;
use althar_kit_chrome::sign_in_ends::{SignInEnds, SignInEndsWords};
use althar_kit_screens::account_door as kit;
use althar_kit_screens::your_account::text;

use gpui_kit::ElementId;

use super::cloud_sign_in::{AccountDoorStep, CloudSignIn};
use super::signed_out::SignedOut;
use crate::host::Hosted;
use crate::views::{Goes, Going};

/// Where a sign-in stands, as the kit's door and code take it.
pub fn door_step(step: AccountDoorStep) -> kit::AccountDoorStep {
    use kit::AccountDoorStep as Kit;
    match step {
        AccountDoorStep::Door => Kit::Door,
        AccountDoorStep::Starting => Kit::Starting,
        AccountDoorStep::Code { code, left } => Kit::Code {
            code: code.into(),
            left: left.into(),
        },
        AccountDoorStep::RanOut { code } => Kit::RanOut { code: code.into() },
        AccountDoorStep::Stopped => Kit::Stopped,
        AccountDoorStep::SignedIn { name, email } => Kit::SignedIn {
            name: name.into(),
            email: email.into(),
        },
        AccountDoorStep::Failed { said } => Kit::Failed { said: said.into() },
    }
}

/// The code of a sign-in under way, in place of what started it; none where there is none. `again` asks for a new code.
pub fn sign_in_code(
    id: &'static str,
    sign_in: &Rc<CloudSignIn>,
    host: &Hosted,
    again: impl Fn() + 'static,
) -> Option<El> {
    let (opens, cancels, host) = (sign_in.clone(), sign_in.clone(), host.clone());
    kit::sign_in_code_compact(
        &ElementId::from(id),
        &door_step(sign_in.step()),
        move |_, _| open_code_page(&opens, &host),
        move |_, _| cancels.cancel(),
        move |_, _| again(),
    )
}

/// Opens the page the code is confirmed on, in the person's browser.
pub fn open_code_page(sign_in: &CloudSignIn, host: &Hosted) {
    if let Some(link) = sign_in.open_page() {
        host.open_page(&link);
    }
}

/// The bar's one line, as an agent's sign-in that ended has: Sign in again opens Settings › Your account with the sign-in
/// started.
pub fn signed_out_line(signed_out: &Rc<SignedOut>, goes: &Goes) -> Option<SignInEnds> {
    let (why, t) = (signed_out.why()?, text());
    let says = match why {
        CloudEndedWhy::Elsewhere => t.bar_why.elsewhere,
        CloudEndedWhy::RanOut => t.bar_why.ran_out,
        CloudEndedWhy::Unknown(_) => t.bar_short.clone(),
    };
    let (goes, aside) = (goes.clone(), signed_out.clone());
    Some(
        SignInEnds::new("signed-out-of-althar", "Althar")
            .text(SignInEndsWords {
                ended: Some(says.into()),
                ended_short: Some(t.bar_short.into()),
                sign_in: Some(t.sign_in_again.into()),
                dismiss: None,
            })
            .on_sign_in(move |_, cx| goes.tell(Going::SignInToAlthar, cx))
            .on_dismiss(move |_, _| aside.put_aside()),
    )
}
