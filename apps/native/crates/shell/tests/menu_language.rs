//! A Mac's menu in a second language, in a process of its own, as the language is the whole app's: `cargo test -p
//! althar-shell --features test-hooks --test menu_language`.

#![cfg(feature = "test-hooks")]

use althar_shell::windows::menu::{Item, MenuFor, app_menu};

#[test]
fn only_althars_own_items_follow_the_language_on_a_mac_as_its_menus_are_electrons_roles() {
    althar_words::set_locale("pseudo");
    let menus = app_menu(MenuFor {
        platform: "darwin",
        name: "Althar",
        dev: true,
        updates: false,
        workspaces: true,
    });
    let names: Vec<_> = menus.iter().map(|menu| menu.label.as_str()).collect();
    assert_eq!(names, ["Althar", "File", "Edit", "View", "Window", "Help"]);
    let marked = (menus.iter().flat_map(|menu| &menu.items))
        .filter(|item| matches!(item, Item::Command { label, .. } if label.contains('⟦')))
        .count();
    assert_eq!(marked, 2, "Computers and Report a Problem");
}
