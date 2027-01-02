//! A page's parts as nodes of the window's own over it, for assistive technology: each where it shows, with what
//! Chromium says of it ([`althar_web::accessible`]). They draw nothing and take no pointer. A press asked of one by a
//! screen reader is a press at its middle, as GPUI makes one, which the page view passes to the page.

use althar_kit::aria::{Aria, AriaExt as _};
use althar_kit::observe::Observe as _;
use althar_web::accessible::{Checked, Part};
use gpui_kit::{
    AnyElement, ElementId, InteractiveElement as _, IntoElement as _, ParentElement as _, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, Toggled, div,
    prelude::FluentBuilder as _, px,
};

/// A role as the system's accessibility has it, from Chromium's name for it (`ax::mojom::Role`); a group for one the
/// system has no word for.
fn role_of(name: &str) -> Role {
    match name {
        "rootWebArea" => Role::RootWebArea,
        "alert" => Role::Alert,
        "alertDialog" => Role::AlertDialog,
        "application" => Role::Application,
        "article" => Role::Article,
        "audio" => Role::Audio,
        "banner" | "header" => Role::Banner,
        "blockquote" => Role::Blockquote,
        "button" | "popUpButton" | "toggleButton" => Role::Button,
        "canvas" => Role::Canvas,
        "caption" => Role::Caption,
        "cell" | "gridCell" => Role::Cell,
        "checkBox" => Role::CheckBox,
        "code" => Role::Code,
        "columnHeader" => Role::ColumnHeader,
        "comboBoxGrouping" | "comboBoxMenuButton" | "comboBoxSelect" => Role::ComboBox,
        "textFieldWithComboBox" => Role::EditableComboBox,
        "complementary" => Role::Complementary,
        "contentInfo" | "footer" => Role::ContentInfo,
        "details" => Role::Details,
        "dialog" => Role::Dialog,
        "disclosureTriangle" | "disclosureTriangleGrouped" => Role::DisclosureTriangle,
        "document" => Role::Document,
        "figure" => Role::Figure,
        "form" => Role::Form,
        "grid" => Role::Grid,
        "heading" => Role::Heading,
        "iframe" => Role::Iframe,
        "image" | "svgRoot" => Role::Image,
        "link" => Role::Link,
        "list" => Role::List,
        "listBox" => Role::ListBox,
        "listBoxOption" => Role::ListBoxOption,
        "listItem" => Role::ListItem,
        "listMarker" => Role::ListMarker,
        "log" => Role::Log,
        "main" => Role::Main,
        "mark" => Role::Mark,
        "math" => Role::Math,
        "menu" => Role::Menu,
        "menuBar" => Role::MenuBar,
        "menuItem" => Role::MenuItem,
        "menuItemCheckBox" => Role::MenuItemCheckBox,
        "menuItemRadio" => Role::MenuItemRadio,
        "menuListOption" => Role::MenuListOption,
        "menuListPopup" => Role::MenuListPopup,
        "meter" => Role::Meter,
        "navigation" => Role::Navigation,
        "note" => Role::Note,
        "paragraph" => Role::Paragraph,
        "progressIndicator" => Role::ProgressIndicator,
        "radioButton" => Role::RadioButton,
        "radioGroup" => Role::RadioGroup,
        "region" => Role::Region,
        "row" => Role::Row,
        "rowGroup" => Role::RowGroup,
        "rowHeader" => Role::RowHeader,
        "search" => Role::Search,
        "searchBox" => Role::SearchInput,
        "section" => Role::Section,
        "slider" => Role::Slider,
        "spinButton" => Role::SpinButton,
        "splitter" => Role::Splitter,
        "staticText" | "labelText" => Role::Label,
        "status" => Role::Status,
        "switch" => Role::Switch,
        "tab" => Role::Tab,
        "tabList" => Role::TabList,
        "tabPanel" => Role::TabPanel,
        "table" => Role::Table,
        "term" => Role::Term,
        "textField" => Role::TextInput,
        "time" => Role::Time,
        "timer" => Role::Timer,
        "toolbar" => Role::Toolbar,
        "tooltip" => Role::Tooltip,
        "tree" => Role::Tree,
        "treeGrid" => Role::TreeGrid,
        "treeItem" => Role::TreeItem,
        "video" => Role::Video,
        _ => Role::Group,
    }
}

/// A part and what it holds, laid from `within`'s corner in the page.
pub fn node(part: &Part, within: (f64, f64)) -> AnyElement {
    let said = |words: &str| SharedString::from(words.to_owned());
    let element = div()
        .id(ElementId::Integer(part.id as u64))
        .absolute()
        .left(px((part.place.x - within.0) as f32))
        .top(px((part.place.y - within.1) as f32))
        .w(px(part.place.width as f32))
        .h(px(part.place.height as f32))
        .role(role_of(&part.role))
        .when(!part.name.is_empty(), |el| el.aria_label(said(&part.name)))
        .when(!part.value.is_empty(), |el| {
            el.aria_value(said(&part.value))
        })
        .when(!part.description.is_empty(), |el| {
            el.aria_description(said(&part.description))
        })
        .when(!part.placeholder.is_empty(), |el| {
            el.aria_placeholder(said(&part.placeholder))
        })
        .when(part.role == "link" && !part.url.is_empty(), |el| {
            el.aria_url(said(&part.url))
        })
        .when_some(part.level, |el, level| el.aria_level(level))
        .when_some(part.checked, |el, checked| {
            el.aria_toggled(match checked {
                Checked::On => Toggled::True,
                Checked::Off => Toggled::False,
                Checked::Mixed => Toggled::Mixed,
            })
        })
        .when_some(part.selected, |el, selected| el.aria_selected(selected))
        .when_some(part.expanded, |el, expanded| el.aria_expanded(expanded))
        // The page has the window's keyboard; within it, this part does.
        .when(part.focused, |el| el.aria_active_descendant())
        .children((part.children.iter()).map(|child| node(child, (part.place.x, part.place.y))));
    element
        .aria(Aria {
            disabled: part.disabled,
            read_only: part.read_only,
            ..Aria::default()
        })
        .observe()
        .into_any_element()
}
