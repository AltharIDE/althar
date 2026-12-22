//! AccessKit's roles as the ARIA names `case.json` uses (conformance/README.md, "Roles"), and which of them are kept.
//! The web side's capture maps Chromium's the same way, so a node reads the same from either engine.

/// The ARIA name of an AccessKit role, as `debug_a11y_tree_json` writes it (its `Debug` name), where the README keeps
/// it; `None` for what is left out: generic containers, text, and roles the web kit doesn't use.
pub fn aria(role: &str) -> Option<&'static str> {
    Some(match role {
        "Alert" => "alert",
        "AlertDialog" => "alertdialog",
        "Article" => "article",
        "Banner" | "Header" => "banner",
        "Button" | "DefaultButton" => "button",
        // `aria-pressed` makes a button a toggle button; ARIA still calls it a button, pressed.
        "ToggleButton" => "button",
        "CheckBox" => "checkbox",
        "ColumnHeader" => "columnheader",
        "ComboBox" | "EditableComboBox" => "combobox",
        "Complementary" => "complementary",
        "ContentInfo" | "Footer" => "contentinfo",
        "Dialog" => "dialog",
        "Figure" => "figure",
        "Form" => "form",
        "Grid" | "ListGrid" => "grid",
        // A table's own cells (`cell`) are left out, as the web's capture leaves them out.
        "GridCell" => "gridcell",
        "Group" => "group",
        "Heading" => "heading",
        "Image" => "img",
        "Link" => "link",
        "List" => "list",
        "ListBox" => "listbox",
        "ListItem" => "listitem",
        "Log" => "log",
        "Main" => "main",
        "Menu" => "menu",
        "MenuBar" => "menubar",
        "MenuItem" => "menuitem",
        "MenuItemCheckBox" => "menuitemcheckbox",
        "MenuItemRadio" => "menuitemradio",
        "Meter" => "meter",
        "Navigation" => "navigation",
        "Note" => "note",
        "ListBoxOption" | "MenuListOption" => "option",
        "ProgressIndicator" => "progressbar",
        "RadioButton" => "radio",
        "RadioGroup" => "radiogroup",
        "Region" => "region",
        "Row" => "row",
        "RowHeader" => "rowheader",
        "ScrollBar" => "scrollbar",
        "Search" => "search",
        "SearchInput" => "searchbox",
        "Splitter" => "separator",
        "Slider" => "slider",
        "SpinButton" => "spinbutton",
        "Status" => "status",
        "Switch" => "switch",
        "Tab" => "tab",
        "Table" => "table",
        "TabList" => "tablist",
        "TabPanel" => "tabpanel",
        "TextInput" | "MultilineTextInput" | "DateInput" | "DateTimeInput" | "WeekInput"
        | "MonthInput" | "TimeInput" | "EmailInput" | "NumberInput" | "PasswordInput"
        | "PhoneNumberInput" | "UrlInput" => "textbox",
        "Timer" => "timer",
        "Toolbar" => "toolbar",
        "Tooltip" => "tooltip",
        "Tree" => "tree",
        "TreeGrid" => "treegrid",
        "TreeItem" => "treeitem",
        _ => return None,
    })
}

/// Whether a node with this ARIA role is kept: every role above, but those that mean something only with a name, and a
/// separator only when it can take focus.
pub fn kept(role: &str, named: bool, focusable: bool) -> bool {
    match role {
        "group" | "region" | "img" | "figure" | "form" => named,
        "separator" => focusable,
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::{aria, kept};

    #[test]
    fn maps_accesskit_roles_to_aria() {
        assert_eq!(aria("Heading"), Some("heading"));
        assert_eq!(aria("MenuItemCheckBox"), Some("menuitemcheckbox"));
        assert_eq!(aria("GenericContainer"), None);
        assert_eq!(aria("TextRun"), None);
        assert!(!kept("group", false, false));
        assert!(kept("group", true, false));
        assert!(kept("heading", false, false));
    }
}
