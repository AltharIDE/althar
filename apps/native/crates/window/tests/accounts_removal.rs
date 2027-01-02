//! Removing an account, with a moment to take it back (`features/accounts/useAccountRemoval.ts`).

mod support;

use std::rc::Rc;

use althar_window::features::accounts::removal::{AccountRemoval, Removing, UNDO_FOR};
use althar_window::features::start::model::StartModel;

use support::{Opened, opened};

fn removal() -> (Opened, Rc<AccountRemoval>) {
    let opened = opened();
    opened.calls.accept("RemoveAccount");
    let start = StartModel::new(opened.workspace.clone(), &opened.scope, true, false);
    let removal = AccountRemoval::new(start, &opened.scope);
    opened.runtime.run();
    (opened, removal)
}

fn removing(account: &str) -> Removing {
    Removing {
        account_id: account.into(),
        agent_id: "codex".into(),
        name: account.into(),
        at: 0,
    }
}

fn gone(opened: &Opened) -> Vec<String> {
    opened.runtime.run();
    opened
        .calls
        .made_of("RemoveAccount")
        .iter()
        .map(|asked| asked["accountId"].as_str().unwrap_or_default().to_owned())
        .collect()
}

#[test]
fn waits_a_moment_before_an_account_goes_and_takes_it_back() {
    let (opened, removal) = removal();
    removal.remove(removing("work"));
    assert_eq!(removal.removing(), Some(removing("work")), "at once");
    opened.runtime.adjust(UNDO_FOR - 1);
    assert!(gone(&opened).is_empty());
    removal.undo();
    assert_eq!(removal.removing(), None);
    opened.runtime.adjust(UNDO_FOR);
    assert!(gone(&opened).is_empty(), "taken back");

    removal.remove(removing("work"));
    opened.runtime.adjust(UNDO_FOR);
    assert_eq!(gone(&opened), ["work"]);
    assert_eq!(removal.removing(), None);
}

#[test]
fn another_removed_or_the_screen_going_sends_the_one_waiting() {
    let (opened, removal) = removal();
    removal.remove(removing("work"));
    removal.remove(removing("home"));
    assert_eq!(gone(&opened), ["work"]);
    drop(removal);
    assert_eq!(gone(&opened), ["work", "home"]);
}
