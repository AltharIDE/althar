//! An agent's own sign-in, in the line it is for (`AgentSignIn` in the renderer's
//! `features/accounts/AgentAccounts.tsx`): the ways in the agent offers, then each step of the way chosen.
//!
//! The kit's `AccountSignIn` takes no folder's words of the window's yet, so a folder's button names this computer
//! whichever workspace the window is on.

use std::rc::Rc;

use althar_contract::{AgentStatus, AgentStatusWay};
use althar_kit::foundations::vocabulary::SignInWay;
use althar_kit_setup::{
    AccountSignIn as Sheet, AccountSignInProps, AccountSignInStep, AccountSignInWays, FoundFolder,
    SigningAccount,
};
use althar_words::words;
use gpui_kit::{App, ElementId, SharedString, Window};

use super::sign_in::{AccountSignIn, Step, Way};
use crate::shared::models::agents::{sign_in_caution_of, sign_in_words_of, ways_from};
use crate::shared::words::short_folder;

fn step_of(step: Step) -> AccountSignInStep {
    let said = |words: Option<String>| words.map(SharedString::from);
    match step {
        Step::Choose { enterprise, error } => AccountSignInStep::Choose {
            enterprise: said(enterprise),
            error: said(error),
        },
        Step::Browser {
            host,
            link,
            paste,
            paste_error,
        } => AccountSignInStep::Browser {
            host: host.into(),
            link: said(link),
            paste,
            paste_error: said(paste_error),
        },
        Step::Terminal {
            line,
            opened,
            not_yet,
            unclear,
            checking,
        } => AccountSignInStep::Terminal {
            line: line.into(),
            opened,
            not_yet,
            unclear,
            checking,
        },
        Step::Code {
            code,
            page,
            lasts,
            opened,
        } => AccountSignInStep::Code {
            code: code.into(),
            page: page.into(),
            lasts: lasts.into(),
            opened,
        },
        Step::Folders => AccountSignInStep::Folders,
        Step::Checking => AccountSignInStep::Checking { key: false },
        Step::Named {
            name,
            who,
            paid,
            saving,
        } => AccountSignInStep::Named {
            name: name.into(),
            who: said(who),
            paid: said(paid),
            placed: None,
            saving,
        },
        Step::Failed { said } => AccountSignInStep::Failed { said: said.into() },
    }
}

/// `copilot-direct` signs in inside Althar: what it does while it checks is connect to GitHub.
fn checking_of(agent_id: &str) -> Option<&'static str> {
    (agent_id == "copilot-direct").then(|| words().app.settings.agent_accounts.connecting_git_hub)
}

type Act = fn(&Rc<AccountSignIn>);
type Say = fn(&Rc<AccountSignIn>, &str);

/// The agent's sign-in under way; none while no sign-in of this agent is. `position` and `account` say which line it stands
/// in.
pub fn agent_sign_in(
    id: impl Into<ElementId>,
    agent: &AgentStatus,
    model: &Rc<AccountSignIn>,
    position: usize,
    account: Option<String>,
) -> Option<Sheet> {
    let flow = model
        .signing_in()
        .filter(|flow| flow.agent_id == agent.id)?;
    let remote = model.remote();
    let ways = ways_from(agent, remote);
    let copilot = agent.id == "copilot-direct" || agent.id == "copilot";
    let props = AccountSignInProps {
        agent: agent.name.clone().into(),
        position,
        account: account.map(|name| SigningAccount {
            name: name.into(),
            who: None,
        }),
        step: step_of(flow.step),
        ways: AccountSignInWays {
            enterprise: copilot,
            browser: ways
                .contains(&AgentStatusWay::Browser)
                .then(|| sign_in_words_of(&agent.id).0.into()),
            // An agent that signs in only inside Althar has no command for a terminal.
            terminal: !agent.login.is_empty(),
            code: ways.contains(&AgentStatusWay::Device),
            found: model
                .found()
                .into_iter()
                .map(|place| FoundFolder {
                    id: place.grant.into(),
                    name: place.name.into(),
                    folder: short_folder(&place.path).into(),
                    from: place.tool.into(),
                })
                .collect(),
            choose: agent.id != "copilot-direct" && !remote,
            ..AccountSignInWays::default()
        },
        holds: None,
        caution: sign_in_caution_of(&agent.id).map(Into::into),
    };
    let act = |act: Act| {
        let model = model.clone();
        move |_: &mut Window, _: &mut App| act(&model)
    };
    let say = |say: Say| {
        let model = model.clone();
        move |words: SharedString, _: &mut Window, _: &mut App| say(&model, &words)
    };
    let going = model.clone();
    let mut sheet = Sheet::new(id, props);
    if let Some(said) = checking_of(&agent.id) {
        sheet = sheet.checking_said(said);
    }
    Some(
        sheet
            .on_way(move |way, _, _| {
                going.way(match way {
                    SignInWay::Browser => Way::Browser,
                    SignInWay::Code => Way::Code,
                    SignInWay::Terminal => Way::Terminal,
                    SignInWay::Folder => Way::Folder,
                    // Keys and the provider's console aren't offered here yet.
                    _ => return,
                });
            })
            .on_enterprise(say(|model, host| model.enterprise(host)))
            .on_open(act(|model| model.reopen()))
            .on_check(act(|model| model.check()))
            .on_paste(say(|model, code| model.paste(code)))
            .on_adopt(say(|model, grant| model.adopt(grant)))
            .on_choose_folder(act(|model| model.choose_folder()))
            .on_back(act(|model| model.back()))
            .on_done(say(|model, name| model.done(name)))
            .on_cancel(act(|model| model.cancel())),
    )
}

#[cfg(test)]
mod tests {
    use super::checking_of;

    #[test]
    fn copilot_in_althar_says_it_is_connecting_to_github() {
        assert_eq!(checking_of("copilot-direct"), Some("Connecting to GitHub…"));
        assert_eq!(checking_of("copilot"), None);
        assert_eq!(checking_of("codex"), None);
    }
}
