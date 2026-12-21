//! `setup/Accounts`: `<Accounts agent accounts onSignIn? onRename? onMove? onRemove? removed? onSignOut? onAdd?
//! signIn? />`.

use std::rc::Rc;

use althar_kit_setup::{AccountEntry, Accounts, AccountsSignIn, Removed};
use gpui_kit::{App, IntoElement, SharedString, Window, div};

use super::setting_parts::heading_level;
use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/setup/Accounts/Accounts.tsx",
        "Accounts",
        |props, _, _| accounts(props).into_any_element(),
    );
}

/// The accounts as a story's props give them.
pub(super) fn accounts(props: &Props) -> Accounts {
    let mut accounts = Accounts::new(
        props.id(),
        props.text("agent"),
        props
            .get::<Vec<AccountEntry>>("accounts")
            .unwrap_or_default(),
    );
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
