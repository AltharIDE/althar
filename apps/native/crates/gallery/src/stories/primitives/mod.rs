//! `packages/ui/src/primitives`' stories, whose components are `althar_kit::primitives`': how each component is made
//! from a story's props, in a module of its own beside this one (`<component>.rs`, its `register` called here), and
//! the CSS-module classes, local components and stories drawn by hand they need (crates/kit/PORTING.md, "How the
//! gallery draws a story").

pub mod action_button;
pub mod branch_select;
pub mod button;
pub mod check_list;
pub mod checks;
pub mod choices;
pub mod code;
pub mod copy_button;
pub mod countdown_ring;
pub mod dialog;
pub mod field;
pub mod file_changes;
pub mod fold;
pub mod form_row;
pub mod heading;
pub mod hover_card;
pub mod icon_button;
pub mod ink_swatches;
pub mod kbd;
pub mod key_values;
pub mod link_button;
pub mod live_dot;
pub mod load_peek;
pub mod menu;
pub mod merge_button;
#[cfg(all(
    feature = "board",
    feature = "composer",
    feature = "outputs",
    feature = "thread"
))]
pub mod merge_feel;
pub mod model;
pub mod next_step;
pub mod note_form;
pub mod notice;
pub mod panel;
pub mod path;
pub mod popover;
pub mod problem;
pub mod resize_handle;
pub mod segmented;
pub mod select;
pub mod side_panel;
pub mod skeleton;
pub mod spinner;
pub mod split_button;
pub mod step_track;
pub mod switch;
pub mod task_glyph;
pub mod visually_hidden;

use crate::tree::Registry;

pub fn register(registry: &mut Registry) {
    heading::register(registry);
    check_list::register(registry);
    ink_swatches::register(registry);
    code::register(registry);
    checks::register(registry);
    step_track::register(registry);
    countdown_ring::register(registry);
    path::register(registry);
    panel::register(registry);
    form_row::register(registry);
    field::register(registry);
    file_changes::register(registry);
    key_values::register(registry);
    task_glyph::register(registry);
    skeleton::register(registry);
    live_dot::register(registry);
    problem::register(registry);
    notice::register(registry);
    visually_hidden::register(registry);
    switch::register(registry);
    spinner::register(registry);
    link_button::register(registry);
    merge_button::register(registry);
    #[cfg(all(
        feature = "board",
        feature = "composer",
        feature = "outputs",
        feature = "thread"
    ))]
    merge_feel::register(registry);
    next_step::register(registry);
    load_peek::register(registry);
    icon_button::register(registry);
    copy_button::register(registry);
    button::register(registry);
    action_button::register(registry);
    kbd::register(registry);
    popover::register(registry);
    hover_card::register(registry);
    menu::register(registry);
    dialog::register(registry);
    select::register(registry);
    side_panel::register(registry);
    split_button::register(registry);
    model::register(registry);
    segmented::register(registry);
    resize_handle::register(registry);
    fold::register(registry);
    choices::register(registry);
    branch_select::register(registry);
    note_form::register(registry);
}
