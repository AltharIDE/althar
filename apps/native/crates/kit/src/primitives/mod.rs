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
mod filtered;
mod fold;
mod form_row;
mod handlers;
mod heading;
mod hover_card;
mod icon_button;
mod ink_swatches;
mod kbd;
mod kept_row;
mod key_values;
mod line_input;
mod link_button;
mod live_dot;
mod load;
pub mod load_peek;
mod looping;
mod menu;
mod merge_button;
mod merge_feel;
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
pub mod provide;
mod pull_grip;
mod resize_handle;
pub(crate) mod retheme;
mod reveal;
pub mod ring;
pub mod roving;
mod segmented;
mod select;
mod side_panel;
mod skeleton;
mod spinner;
mod split_button;
mod step_track;
mod switch;
mod tabbing;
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
pub use checks::{ChangeCheck, Checks, skipped_last};
pub use choices::{AppPicture, ChoiceOption, Choices, ChoicesLayout};
pub use code::Code;
pub use copy_button::{Copied, CopyButton, CopyButtonProps, CopyText, CopyTone};
pub use countdown_ring::CountdownRing;
pub use dialog::{Dialog, DialogProps, DialogWas, Form, submit_form};
pub use field::{Field, FieldError, FieldProps, FieldSize, FirstInvalid};
pub use file_changes::{ChangedFile, Delta, DiffStat, FileChanges, bar_of};
pub use file_chips::{FileChips, HandedFile};
pub use fold::{Caret, Disclosure, DisclosureTrigger, Fold, Unfold};
pub use form_row::{FormRow, RowName, STACKS_BELOW, control_name};
pub use heading::{Heading, HeadingLevel};
pub use hover_card::{
    HoverCard, HoverCardProps, HoverCardProvider, Tipped, Tooltip, press_brings_focus,
};
pub use icon_button::{IconButton, IconButtonProps, IconButtonSize, IconButtonTone, TooltipAt};
pub use ink_swatches::{InkSwatches, ink_name};
pub use kbd::Kbd;
pub use kept_row::KeptRow;
pub use key_values::KeyValues;
pub use line_input::LineInput;
pub use link_button::{LinkButton, LinkButtonProps};
pub use live_dot::{LiveDot, LiveDotProps};
pub use load::{
    AgentsWhy, LoadAgents, LoadGlance, LoadPoint, LoadRow, LoadSwap, LoadWorker, STEPS,
    WorkerAgents, WorkerState, fewer_of, fewer_words, frees_up_words, held_back_words, held_steps,
    percent, strained,
};
pub use load_peek::LoadReadings;
pub use menu::{
    Descriptions, ItemProps, Menu, MenuCheckboxItem, MenuGroup, MenuItem, MenuPick, MenuProps,
    MenuRadioGroup, MenuRadioItem, MenuSegment, MenuSegments, MenuSeparator, MenuSwitchItem,
    MenuTone,
};
pub use merge_button::{ANSWERS_WITHIN, MergeButton, MergeStanding, note_press, take_press};
pub use merge_feel::{Landing, Landings, MergeFeel, MergeFeelStage, MergeLook, MergeTarget};
pub use model::{Model, ModelInfo, ModelList, ModelListPart, WithModels, split_by_models};
pub use next_step::{NextStep, NextSteps};
pub use note_form::{NoteForm, NoteFormText};
pub use notice::{Notice, NoticeProps};
pub use overlay::{
    Align, EscapeKey, InLayer, Layer, OWN_ESCAPE, OnEscape, OpenWith, Opener, Opening, Outside,
    OverlayBoundary, Placement, Presses, WithOverlay, after_frame, current_layer, focus_first,
    give_focus_back, loop_tab, overlaid,
};
pub use panel::Panel;
pub use path::{Path, spoken_path};
pub use popover::{HOVER_CLOSE, HOVER_OPEN, InitialFocus, Popover, PopoverProps, PopoverRoom};
pub use pressable::{ClickHandler, Pressable};
pub use problem::{Problem, ProblemProps, ProblemSize, ProblemWords};
pub use provide::{Provide, provided, providing};
pub use resize_handle::{Edge, ResizeHandle, ResizeHandleProps};
pub use reveal::{Reveal, Revealed};
pub use segmented::{Dot, OptionTip, Segmented, SegmentedOption, SegmentedProps};
pub use select::{GivesWidthUp, Select, SelectOption, SelectProps, SelectVariant};
pub use side_panel::{SidePanel, SidePanelBody, SidePanelTitle};
pub use skeleton::{Skeleton, SkeletonShape, Width};
pub use spinner::{Spinner, SpinnerProps, SpinnerSize, SpinnerTone};
pub use split_button::{SplitButton, SplitButtonProps};
pub use step_track::{StepTrack, TrackItem, track_of};
pub use switch::{Switch, SwitchProps};
pub use tabbing::{Tabbing, bind as bind_tabs, leave_areas};
pub use task_glyph::TaskGlyph;
pub use visually_hidden::VisuallyHidden;
