//! The plan gauge and an ending sign-in as the bar draws them, on the kit (`features/usage/PlanBar.tsx`,
//! `SignInEnding.tsx`).

use std::rc::Rc;

use althar_kit_chrome::plan_gauge::{self as kit, PlanGauge, PlanGaugeProps};
use althar_kit_chrome::sign_in_ends::SignInEnds;
use gpui_kit::{App, Window};
use jiff::Timestamp;

use super::model::PlanModel;
use super::plan::{PlanAccount, PlanAgent, PlanWindow};
use super::sign_in_ending::{when_of, whose_of};
use crate::views::brands::model_mark;
use crate::views::live::Redraws;

/// Signs an agent in again: its page in Settings with its sign-in started, the account's where one is named.
pub type OnSignIn = Rc<dyn Fn(&str, Option<&str>, &mut Window, &mut App)>;

fn window_of(window: PlanWindow) -> kit::PlanWindow {
    kit::PlanWindow {
        id: window.id,
        label: window.label,
        left: window.left,
        until: window.until,
        resets: Some(window.resets),
        resets_title: Some(window.resets_title),
        note: window.note,
        elapsed: window.elapsed,
        unread: window.unread,
    }
}

fn account_of(account: PlanAccount) -> kit::PlanAccount {
    kit::PlanAccount {
        id: account.id,
        name: account.name,
        age: account.age,
        fault: account.fault,
        stale: account.stale,
        signed_out: account.signed_out,
        windows: account.windows.into_iter().map(window_of).collect(),
    }
}

fn agent_of(agent: PlanAgent) -> kit::PlanAgent {
    kit::PlanAgent {
        id: agent.id,
        name: agent.name,
        brand: agent.brand.map(model_mark),
        left: agent.left,
        limit: agent.limit,
        until: agent.until,
        elapsed: agent.elapsed,
        account: agent.account,
        accounts: agent.accounts.into_iter().map(account_of).collect(),
        fault: agent.fault,
        stopped: agent.stopped,
        unread: agent.unread,
        connected: agent.connected,
        sign_in: agent.sign_in,
    }
}

/// The gauge after CPU and memory, once any agent's plan has been read.
pub fn plan_bar(
    model: &Rc<PlanModel>,
    now: Timestamp,
    signs_in: &OnSignIn,
    redraws: &Redraws,
) -> Option<PlanGauge> {
    let (moves, leaves) = (redraws.clone(), redraws.clone());
    let agents = model.agents(now);
    if agents.is_empty() {
        return None;
    }
    let (opens, closes, signs_in) = (model.clone(), model.clone(), signs_in.clone());
    let props = PlanGaugeProps {
        agents: agents.into_iter().map(agent_of).collect(),
        open: Some(model.open(now)),
        ..PlanGaugeProps::default()
    };
    Some(
        PlanGauge::new("plan", props)
            .on_open_change(move |open, _, cx| {
                opens.set_open(open, althar_words::clock::now());
                moves(cx);
            })
            .on_sign_in(move |agent, account, window, cx| {
                closes.set_open(false, althar_words::clock::now());
                leaves(cx);
                signs_in(agent, account, window, cx);
            }),
    )
}

/// The sign-in that ends soonest, beside an update's line.
pub fn sign_in_ending(
    model: &Rc<PlanModel>,
    now: Timestamp,
    signs_in: &OnSignIn,
) -> Option<SignInEnds> {
    let ending = model.ending()?;
    let (model, signs_in) = (model.clone(), signs_in.clone());
    let (agent, account) = (ending.agent_id.clone(), ending.account_id.clone());
    let mut ends = SignInEnds::new("sign-in-ends", whose_of(&ending));
    if let Some(when) = when_of(&ending, now) {
        ends = ends.when(when);
    }
    Some(
        ends.on_sign_in(move |window, cx| signs_in(&agent, Some(&account), window, cx))
            .on_dismiss(move |_, _| model.put_aside(&ending)),
    )
}
