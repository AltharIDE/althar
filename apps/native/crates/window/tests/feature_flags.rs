//! The Feature flags menu (`features/featureFlags`, tests/renderer/features/featureFlags/featureFlags.test.tsx). Which flags
//! are kept on, and that a packaged app has them all off, is the shell's (`preferences/flags.rs`).

mod support;

use std::cell::Cell;
use std::rc::Rc;

use althar_window::features::feature_flags::FlagsModel;
use althar_window::host::Host;
use futures_lite::future::{BoxedLocal, FutureExt};
use support::opened;

/// This app: a build from source or not, which keeps a flag or can't.
struct App {
    dev: bool,
    keeps: bool,
    accounts: Rc<Cell<bool>>,
}

impl Host for App {
    fn accounts(&self) -> bool {
        self.accounts.get()
    }

    fn changes_flags(&self) -> bool {
        self.dev
    }

    fn set_flag(&self, flag: &str, on: bool) -> BoxedLocal<bool> {
        assert_eq!(flag, "accounts");
        let (keeps, accounts) = (self.keeps, self.accounts.clone());
        async move {
            if keeps {
                accounts.set(on);
            }
            keeps
        }
        .boxed_local()
    }
}

fn app(dev: bool, keeps: bool) -> (Rc<App>, Rc<Cell<bool>>) {
    let accounts = Rc::new(Cell::new(false));
    let app = App {
        dev,
        keeps,
        accounts: accounts.clone(),
    };
    (Rc::new(app), accounts)
}

#[test]
fn opens_by_its_shortcut_in_a_build_from_source_where_accounts_turns_on_at_once_and_everywhere() {
    let on = opened();
    let (host, accounts) = app(true, true);
    let menu = FlagsModel::new(host, &on.scope);
    assert!(!menu.open());
    assert!(menu.toggle() && menu.open());
    assert!(!menu.accounts());
    menu.set_accounts(true);
    assert!(menu.accounts());
    on.runtime.run();
    assert!(accounts.get() && menu.accounts() && !menu.failed());
    // The same shortcut closes it.
    assert!(menu.toggle() && !menu.open());
}

#[test]
fn takes_a_switch_back_saying_so_where_the_app_couldnt_keep_it() {
    let on = opened();
    let (host, _) = app(true, false);
    let menu = FlagsModel::new(host, &on.scope);
    menu.toggle();
    menu.set_accounts(true);
    assert!(menu.accounts());
    on.runtime.run();
    assert!(menu.failed() && !menu.accounts());
}

#[test]
fn has_no_menu_and_no_way_to_turn_a_flag_on_in_a_packaged_app() {
    let on = opened();
    let (host, _) = app(false, true);
    let menu = FlagsModel::new(host, &on.scope);
    assert!(!menu.toggle() && !menu.open());
    assert!(!menu.accounts());
}
