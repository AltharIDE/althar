//! `board/BoardCard/Chips`: `<PullChip host? repo? number add? del? by? text? />`, `<BranchChip name add? del? />`,
//! `<FileChips files />`, `<Thumbs pictures making? />`, `<Fact icon? tone? role?>…</Fact>`,
//! `<FactLine stacked?>…</FactLine>` and `<Findings count detail? />`.

use althar_kit::foundations::IconName;
use althar_kit_board::{
    BranchChip, BranchChipProps, Fact, FactLine, FactTone, FileChips, Findings, FindingsProps,
    HandedFile, PullChip, PullChipProps, Thumbs, ThumbsProps,
};
use gpui_kit::{AnyElement, App, IntoElement, Role, Window};

use crate::tree::{Props, Registry};

const MODULE: &str = "src/board/BoardCard/Chips.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(MODULE, "PullChip", pull_chip);
    registry.component(MODULE, "BranchChip", branch_chip);
    registry.component(MODULE, "FileChips", file_chips);
    registry.component(MODULE, "Thumbs", thumbs);
    registry.component(MODULE, "Fact", fact);
    registry.component(MODULE, "FactLine", fact_line);
    registry.component(MODULE, "Findings", findings);
}

fn pull_chip(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut chip = props.placed(PullChip::new(props.de::<PullChipProps>()));
    // A story's own `text.number` is a function, which the export carries only by its name: the one story that gives
    // one writes GitLab's prefix.
    if props
        .at("text")
        .and_then(|text| text.function("number"))
        .is_some()
    {
        chip = chip.number_words(|n| format!("!{n}"));
    }
    chip.into_any_element()
}

fn branch_chip(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    props
        .placed(BranchChip::new(props.de::<BranchChipProps>()))
        .into_any_element()
}

fn file_chips(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let files: Vec<HandedFile> = props.get("files").unwrap_or_default();
    props
        .placed(FileChips::new(props.id(), files))
        .into_any_element()
}

fn thumbs(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    props
        .placed(Thumbs::new(props.id(), props.de::<ThumbsProps>()))
        .into_any_element()
}

fn fact(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut fact = props.placed(Fact::new(props.id(), props.text("children")));
    if let Some(icon) = props.get::<IconName>("icon") {
        fact = fact.icon(icon);
    }
    if let Some(tone) = props.get::<FactTone>("tone") {
        fact = fact.tone(tone);
    }
    if props.str("role") == Some("alert") {
        fact = fact.role(Role::Alert);
    }
    fact.into_any_element()
}

fn fact_line(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut line = props.placed(FactLine::new(
        props.id(),
        props
            .nodes("children")
            .into_iter()
            .map(IntoElement::into_any_element),
    ));
    if let Some(stacked) = props.get::<bool>("stacked") {
        line = line.stacked(stacked);
    }
    line.into_any_element()
}

fn findings(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    props
        .placed(Findings::new(props.de::<FindingsProps>()))
        .into_any_element()
}
