//! `setup/Accounts`: `<Accounts agent accounts onSignIn? onRename? onMove? onRemove? removed? onSignOut? onAdd?
//! signIn? />`.

use std::{rc::Rc, time::Duration};

use althar_kit_setup::{
    AccountEntry, AccountSignIn, AccountSignInProps, AccountSignInStep, Accounts, AccountsSignIn,
    Removed,
};
use gpui_kit::{AnyElement, App, IntoElement, SharedString, Task, Window, div};

use super::setting_parts::heading_level;
use crate::{
    data::Data,
    tree::{Props, Registry},
};

const STORIES: &str = "src/setup/Accounts/Accounts.stories.tsx";
const SIGN_IN_STORIES: &str = "src/setup/Accounts/AccountSignIn.stories.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/setup/Accounts/Accounts.tsx",
        "Accounts",
        |props, _, _| accounts(props).into_any_element(),
    );
    registry.component(
        "src/setup/Accounts/AccountSignIn.tsx",
        "AccountSignIn",
        account_sign_in,
    );
    registry.local(SIGN_IN_STORIES, "Walking", walking);
    registry.local(STORIES, "Editable", editable);
}

/// The accounts as a story's props give them.
pub(super) fn accounts(props: &Props) -> Accounts {
    let list = props.get::<Vec<AccountEntry>>("accounts");
    with_list(props, list.unwrap_or_default())
}

/// The accounts a story's props give, `list` standing for theirs.
fn with_list(props: &Props, list: Vec<AccountEntry>) -> Accounts {
    let mut accounts = Accounts::new(props.id(), props.text("agent"), list);
    if let Some(level) = props.get::<u8>("headingLevel") {
        accounts = accounts.heading_level(heading_level(level));
    }
    if let Some(sign_in) = props.at("signIn") {
        accounts = accounts.sign_in(AccountsSignIn {
            account: sign_in.get::<Option<SharedString>>("account").flatten(),
            at: sign_in.get::<usize>("at"),
            node: sign_in
                .node("node")
                .unwrap_or_else(|| div().into_any_element()),
        });
    }
    if let Some(removed) = props.at("removed") {
        let undo = removed.handler("onUndo");
        accounts = accounts.removed(Removed {
            name: removed.text("name"),
            at: removed.get::<usize>("at").unwrap_or_default(),
            on_undo: Rc::new(move |_: &mut Window, _: &mut App| {
                if let Some(undo) = &undo {
                    undo.call(())
                }
            }),
        });
    }
    if let Some(heard) = props.handler("onSignIn") {
        accounts = accounts.on_sign_in(move |id, _, _| heard.call(id.to_string()));
    }
    if let Some(heard) = props.handler("onRename") {
        accounts = accounts
            .on_rename(move |id, name, _, _| heard.call((id.to_string(), name.to_string())));
    }
    if let Some(heard) = props.handler("onMove") {
        accounts = accounts.on_move(move |id, up, _, _| {
            heard.call((id.to_string(), if up { "up" } else { "down" }))
        });
    }
    if let Some(heard) = props.handler("onRemove") {
        accounts = accounts.on_remove(move |id, _, _| heard.call(id.to_string()));
    }
    if let Some(heard) = props.handler("onSignOut") {
        accounts = accounts.on_sign_out(move |id, _, _| heard.call(id.to_string()));
    }
    if let Some(heard) = props.handler("onAdd") {
        accounts = accounts.on_add(move |_, _| heard.call(()));
    }
    accounts
}

/// The stories' `Editable`: what is renamed, moved and removed is kept, as its `useState` does.
fn editable(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let kept = window.use_keyed_state((props.id(), "accounts"), cx, {
        let list = props.get::<Vec<AccountEntry>>("accounts");
        move |_, _| list.unwrap_or_default()
    });
    let list = kept.read(cx).clone();
    let (renaming, moving, removing) = (kept.clone(), kept.clone(), kept);
    let (renamed, moved, removed) = (
        props.handler("onRename"),
        props.handler("onMove"),
        props.handler("onRemove"),
    );
    with_list(props, list)
        .on_rename(move |id, name, _, cx| {
            if let Some(heard) = &renamed {
                heard.call((id.to_string(), name.to_string()));
            }
            renaming.update(cx, |list, cx| {
                for account in list.iter_mut().filter(|account| account.id == *id) {
                    account.name = name.clone();
                }
                cx.notify();
            });
        })
        .on_move(move |id, up, _, cx| {
            if let Some(heard) = &moved {
                heard.call((id.to_string(), if up { "up" } else { "down" }));
            }
            moving.update(cx, |list, cx| {
                if let Some(at) = list.iter().position(|account| account.id == *id) {
                    let account = list.remove(at);
                    let to = if up { at.saturating_sub(1) } else { at + 1 };
                    list.insert(to.min(list.len()), account);
                }
                cx.notify();
            });
        })
        .on_remove(move |id, _, cx| {
            if let Some(heard) = &removed {
                heard.call(id.to_string());
            }
            removing.update(cx, |list, cx| {
                list.retain(|account| account.id != *id);
                cx.notify();
            });
        })
        .into_any_element()
}

/// `<AccountSignIn agent position account? step ways … />`: the sheet a sign-in gives its line of the list.
pub(super) fn account_sign_in(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    sheet(props, props.de::<AccountSignInProps>(), true).into_any_element()
}

/// The sheet of `given`, telling the story's handlers what it hears; its `onWay` too where `way` is set.
fn sheet(props: &Props, given: AccountSignInProps, way: bool) -> AccountSignIn {
    let mut sheet = AccountSignIn::new(props.id(), given);
    if way && let Some(heard) = props.handler("onWay") {
        sheet = sheet.on_way(move |way, _, _| heard.call(way));
    }
    macro_rules! says {
        ($prop:literal, $method:ident) => {
            if let Some(heard) = props.handler($prop) {
                sheet = sheet.$method(move |said, _, _| heard.call(said.to_string()));
            }
        };
    }
    macro_rules! does {
        ($prop:literal, $method:ident) => {
            if let Some(heard) = props.handler($prop) {
                sheet = sheet.$method(move |_, _| heard.call(()));
            }
        };
    }
    says!("onEnterprise", on_enterprise);
    does!("onOpen", on_open);
    does!("onCheck", on_check);
    says!("onPaste", on_paste);
    says!("onKey", on_key);
    says!("onAdopt", on_adopt);
    does!("onChooseFolder", on_choose_folder);
    does!("onBack", on_back);
    says!("onDone", on_done);
    does!("onCancel", on_cancel);
    sheet
}

thread_local! {
    static DATA: Data = Data::new();
}

/// What `Walking` keeps: the step its sign-in is at, and the timers that walk it on.
struct Walk {
    step: AccountSignInStep,
    timers: Option<Task<()>>,
}

/// The stories' own `Walking`: a sign-in from the browser to a name, as a consumer drives it, in the list as
/// `InTheList` draws it (a new account, after Codex's plans and before its key). A way chosen is told to the story's
/// `onWay` and opens the browser's step; 150 ms on it is checking, and 300 ms on it is named.
fn walking(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let id = props.id();
    let mut given = props.de::<AccountSignInProps>();
    let first = given.step.clone();
    let walk = window.use_keyed_state((id.clone(), "walk"), cx, |_, _| Walk {
        step: first,
        timers: None,
    });
    given.step = walk.read(cx).step.clone();
    let heard = props.handler("onWay");
    let node = sheet(props, given, false)
        .on_way(move |way, window, cx| {
            if let Some(heard) = &heard {
                heard.call(way);
            }
            let weak = walk.downgrade();
            let task = window.spawn(cx, async move |cx| {
                for step in [
                    AccountSignInStep::Checking { key: false },
                    AccountSignInStep::Named {
                        name: "weekend".into(),
                        who: Some("you@weekend.dev".into()),
                        paid: Some("ChatGPT Plus".into()),
                        placed: None,
                        saving: false,
                    },
                ] {
                    cx.background_executor()
                        .timer(Duration::from_millis(150))
                        .await;
                    let Some(walk) = weak.upgrade() else { return };
                    let going = cx.update(|window, cx| {
                        walk.update(cx, |walk, _| walk.step = step);
                        window.refresh();
                    });
                    if going.is_err() {
                        return;
                    }
                }
            });
            walk.update(cx, |walk, cx| {
                walk.step = AccountSignInStep::Browser {
                    host: "chatgpt.com".into(),
                    link: None,
                    paste: false,
                    paste_error: None,
                };
                walk.timers = Some(task);
                cx.notify();
            });
        })
        .into_any_element();
    let accounts = DATA
        .with(|data| data.fixture("setup/setup#/ACCOUNTS"))
        .expect("the accounts' fixture is exported");
    Accounts::new(
        (id, "accounts"),
        "Codex",
        Props::new(&accounts, props.scope().clone()).de::<Vec<AccountEntry>>(),
    )
    .sign_in(AccountsSignIn {
        account: None,
        at: Some(4),
        node,
    })
    .into_any_element()
}
