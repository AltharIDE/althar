//! General parts (`packages/ui/src/primitives`): one module per component folder, exported here as its area's
//! `index.ts` exports them.

mod action_button;
mod ask;
mod back_button;
mod branch_select;
mod button;
mod check_list;
mod checks;
mod choices;
mod code;
mod copy_button;
mod countdown_ring;
mod dialog;
mod field;
mod file_changes;
mod file_chips;
mod fold;
mod form_row;
mod handlers;
// The primitives' test harness, for the areas' tests too (`--features test-support`).
#[cfg(any(test, feature = "test-support"))]
pub mod harness;
mod heading;
mod hover_card;
mod icon_button;
mod ink_swatches;
mod kbd;
mod key_values;
mod link_button;
mod live_dot;
#[cfg(feature = "wip-controls")]
mod load;
mod looping;
mod menu;
mod merge_button;
mod model;
mod next_step;
mod note_form;
mod notice;
pub(crate) mod overlay;
mod panel;
mod path;
mod popover;
mod pressable;
mod problem;
mod provide;
mod resize_handle;
mod retheme;
mod ring;
mod roving;
mod segmented;
mod select;
mod side_panel;
mod skeleton;
mod spinner;
mod split_button;
mod step_track;
mod switch;
mod task_glyph;
mod visually_hidden;

pub use action_button::{ActionButton, ActionButtonProps, ActionSize, ActionTone, Flush};
pub use ask::{AskAnswered, AskCard, AskFoot, AskNote};
pub use branch_select::{
    BranchSelect, BranchSelectProps, BranchVariant, Row as BranchRow, branch_nameable,
    rows as branch_rows,
};
pub use button::{Button, ButtonProps, ButtonSize, ButtonVariant};
pub use check_list::{CheckItem, CheckList};
pub use checks::{ChangeCheck, Checks, passed_of, skipped_last};
pub use choices::{ChoiceOption, Choices, ChoicesLayout};
pub use code::Code;
pub use copy_button::{Copied, CopyButton, CopyButtonProps, CopyText, CopyTone};
pub use countdown_ring::CountdownRing;
pub use dialog::{Dialog, DialogProps, Form, submit_form};
pub use field::{AutoFocus, Field, FieldError, FieldProps, FieldSize};
pub use file_changes::{ChangedFile, Delta, DiffStat, FileChanges, bar_of};
pub use file_chips::{FileChips, HandedFile};
pub use fold::{Caret, Disclosure, DisclosureTrigger, Fold, Unfold};
pub use form_row::{FormRow, RowName, STACKS_BELOW, control_name};
pub use heading::{Heading, HeadingLevel};
pub use hover_card::{HoverCard, HoverCardProps, HoverCardProvider, Tipped, Tooltip};
pub use icon_button::{IconButton, IconButtonProps, IconButtonSize, IconButtonTone, TooltipAt};
pub use ink_swatches::{InkSwatches, ink_name};
pub use kbd::Kbd;
pub use key_values::KeyValues;
pub use link_button::{LinkButton, LinkButtonProps};
pub use live_dot::{LiveDot, LiveDotProps};
#[cfg(feature = "wip-controls")]
pub use load::{
    AgentsWhy, LoadAgents, LoadGlance, LoadPoint, LoadRow, LoadSwap, STEPS, fewer_of, fewer_words,
    frees_up_words, held_back_words, held_steps, percent, strained,
};
pub use menu::{
    Descriptions, ItemProps, Menu, MenuCheckboxItem, MenuGroup, MenuItem, MenuPick, MenuProps,
    MenuRadioGroup, MenuRadioItem, MenuSegment, MenuSegments, MenuSeparator, MenuSwitchItem,
    MenuTone,
};
pub use merge_button::{ANSWERS_WITHIN, MergeButton, MergeStanding, note_press, take_press};
pub use model::{Model, ModelInfo, ModelList, WithModels, split_by_models};
pub use next_step::{NextStep, NextSteps};
pub use note_form::{NoteForm, NoteFormText};
pub use notice::{Notice, NoticeProps};
pub use overlay::{
    Align, EscapeKey, OWN_ESCAPE, OpenWith, Opener, Opening, Outside, Placement, overlaid,
};
pub use panel::Panel;
pub use path::{Path, visible_path};
pub use popover::{HOVER_CLOSE, HOVER_OPEN, InitialFocus, Popover, PopoverClose, PopoverProps};
// A button's behaviour beneath its look, for the areas' parts that are buttons with looks of their own.
pub use pressable::{ClickHandler, Pressable};
pub use problem::{Problem, ProblemProps, ProblemSize};
// What a part gives the parts inside it, as a React context does: the areas' parts give theirs too (setup's rows).
pub use provide::{Provide, provided, providing};
pub use resize_handle::{Edge, ResizeHandle, ResizeHandleProps};
pub use segmented::{Dot, OptionTip, Segmented, SegmentedOption, SegmentedProps};
pub use select::{Select, SelectOption, SelectProps, SelectVariant};
pub use side_panel::{SidePanel, SidePanelBody, SidePanelTitle};
pub use skeleton::{Skeleton, SkeletonShape, Width};
pub use spinner::{Spinner, SpinnerProps, SpinnerSize, SpinnerTone};
pub use split_button::{SplitButton, SplitButtonProps};
pub use step_track::{StepTrack, TrackItem, track_of};
pub use switch::{Switch, SwitchProps};
pub use task_glyph::TaskGlyph;
pub use visually_hidden::VisuallyHidden;
