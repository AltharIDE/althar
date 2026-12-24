//! `outputs/ChangeSet/MergeNeeds`: what merging a change needs, as its host says it stands: a line for each thing not
//! yet met (crossed first, then waited on, then not known), what to do about it or what does it, and the things met
//! folded into one ticked line that opens to them. Its checks' line opens to its checks, the required ones first.

use std::collections::HashMap;

use althar_kit::{
    css::{El, Module, el},
    forced::{self, Kind},
    foundations::{Icon, IconName, vocabulary::CheckState},
    primitives::{
        Caret, ChangeCheck, Checks, Disclosure, DisclosureTrigger, Fold, LiveDot, OpenWith,
        Opening, Pressable, VisuallyHidden, skipped_last,
    },
    slot::Slotted,
};
use althar_words::{
    args::{Need, NeedApart, Went},
    words,
};
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _,
    RenderOnce, Role, SharedString, StatefulInteractiveElement as _, Window, div,
    prelude::FluentBuilder as _,
};
use serde::Deserialize;

/// What a change set's lines share (`ChangeSet.module.css`).
pub(crate) static SET: Module = Module::new("outputs/ChangeSet/ChangeSet.module.css");
static STYLES: Module = Module::new("outputs/ChangeSet/MergeNeeds.module.css");

/// Where one thing merging needs stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MergeNeedState {
    Met,
    Unmet,
    Waiting,
    Unknown,
}

impl MergeNeedState {
    fn as_str(self) -> &'static str {
        match self {
            MergeNeedState::Met => "met",
            MergeNeedState::Unmet => "unmet",
            MergeNeedState::Waiting => "waiting",
            MergeNeedState::Unknown => "unknown",
        }
    }

    /// Crossed first, then waiting, then not known.
    fn urgency(self) -> u8 {
        match self {
            MergeNeedState::Unmet => 0,
            MergeNeedState::Waiting => 1,
            MergeNeedState::Unknown => 2,
            MergeNeedState::Met => 3,
        }
    }
}

/// Its optional checks, apart: how many passed, which failed, how many still run.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct MergeApart {
    pub passed: u32,
    pub failed: Vec<SharedString>,
    pub running: u32,
}

/// One thing merging needs, as it stands. Its numbers and names by its kind, as the web's `MergeNeed` says.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct MergeNeed {
    /// `checks`, `approvals`, `code_owners`, `changes_requested`, `conversations`, `up_to_date`, `conflicts`, `draft`,
    /// `pushed`, `signatures`, `linear_history`, `merge_queue` or `other`.
    pub kind: SharedString,
    pub state: MergeNeedState,
    #[serde(default)]
    pub have: Option<f64>,
    #[serde(default)]
    pub need: Option<f64>,
    #[serde(default)]
    pub who: Option<Vec<SharedString>>,
    #[serde(default)]
    pub said: Option<SharedString>,
    #[serde(default)]
    pub required: Option<Vec<SharedString>>,
    #[serde(default)]
    pub apart: Option<MergeApart>,
}

/// How its checks went, as Althar saw it: its pushes, and those after a head was sent back.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
pub struct ChecksWent {
    pub pushes: u32,
    pub fixes: u32,
}

/// What a story's JSON gives the needs beside their actions.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default)]
pub struct MergeNeedsProps {
    pub needs: Vec<MergeNeed>,
    /// Its host, by name: GitHub.
    pub host: SharedString,
    /// The branch it merges into: main.
    pub target: SharedString,
    /// Its checks, which its checks' line opens to; without them, the line doesn't open.
    pub checks: Vec<ChangeCheck>,
    /// How its checks went, said on their line once it is met.
    pub went: Option<ChecksWent>,
}

impl Default for MergeNeedsProps {
    fn default() -> MergeNeedsProps {
        MergeNeedsProps {
            needs: Vec::new(),
            host: SharedString::default(),
            target: "main".into(),
            checks: Vec::new(),
            went: None,
        }
    }
}

/// What merging a change needs.
#[derive(IntoElement)]
pub struct MergeNeeds {
    id: ElementId,
    props: MergeNeedsProps,
    actions: HashMap<SharedString, AnyElement>,
}

impl MergeNeeds {
    pub fn new(id: impl Into<ElementId>, props: MergeNeedsProps) -> MergeNeeds {
        MergeNeeds {
            id: id.into(),
            props,
            actions: HashMap::new(),
        }
    }

    /// What puts a crossed line of `kind` right, pressed on it, in place of its words of what to do.
    pub fn action(mut self, kind: impl Into<SharedString>, action: impl IntoElement) -> MergeNeeds {
        self.actions.insert(kind.into(), action.into_any_element());
        self
    }
}

/// The words of one need, as the words' arguments take it.
fn said_words(
    need: &MergeNeed,
    host: &str,
    target: &str,
) -> (String, Option<String>, Option<String>) {
    let text = &words().kit.outputs.merge_needs;
    let who: Option<Vec<&str>> = need
        .who
        .as_ref()
        .map(|who| who.iter().map(|one| one.as_ref()).collect());
    let required: Option<Vec<&str>> = need
        .required
        .as_ref()
        .map(|required| required.iter().map(|one| one.as_ref()).collect());
    let failed: Option<Vec<&str>> = need
        .apart
        .as_ref()
        .map(|apart| apart.failed.iter().map(|one| one.as_ref()).collect());
    let apart = need.apart.as_ref().map(|apart| NeedApart {
        passed: apart.passed as f64,
        failed: failed.as_deref().unwrap_or(&[]),
        running: apart.running as f64,
    });
    let args = Need {
        kind: &need.kind,
        state: need.state.as_str(),
        have: need.have,
        need: need.need,
        who: who.as_deref(),
        said: need.said.as_deref(),
        required: required.as_deref(),
        apart,
    };
    (
        text.said(&args, host, target),
        text.todo(&args, host),
        apart.and_then(|apart| text.apart(&apart)),
    )
}

/// How a line is marked: crossed, waited on (its checks running live), not known, or ticked.
fn mark(id: &ElementId, need: &MergeNeed) -> El {
    let mark = el(&SET, "mark").tag("span");
    match need.state {
        MergeNeedState::Unmet => mark.glyph(Icon::new(IconName::Close).size(12.)),
        MergeNeedState::Waiting if &*need.kind == "checks" => {
            mark.element(LiveDot::new((id.clone(), "live")).ping(true))
        }
        MergeNeedState::Waiting => mark.child(el(&STYLES, "ring").tag("span")),
        MergeNeedState::Unknown => mark.child(el(&STYLES, "unknown").tag("span").text("?")),
        MergeNeedState::Met => mark.glyph(Icon::new(IconName::Check).size(12.)),
    }
}

/// A line's tone, as its class in the set's module or the needs'.
fn tone(need: &MergeNeed) -> (&'static Module, &'static str) {
    match need.state {
        MergeNeedState::Unmet => (&SET, "bad"),
        MergeNeedState::Met => (&SET, "good"),
        MergeNeedState::Waiting if &*need.kind == "checks" => (&SET, "running"),
        _ => (&STYLES, "quiet"),
    }
}

/// A line's mark and words: what it says, how its checks went, its optional ones apart, and what to do or what does
/// it.
fn words_of(
    id: &ElementId,
    need: &MergeNeed,
    host: &str,
    target: &str,
    went: Option<ChecksWent>,
    action: Option<AnyElement>,
) -> [El; 2] {
    let text = &words().kit.outputs.merge_needs;
    let state = match need.state {
        MergeNeedState::Met => text.state.met,
        MergeNeedState::Unmet => text.state.unmet,
        MergeNeedState::Waiting => text.state.waiting,
        MergeNeedState::Unknown => text.state.unknown,
    };
    let (said, todo, apart) = said_words(need, host, target);
    let words = el(&STYLES, "words")
        .tag("span")
        .inline(VisuallyHidden::new(text.state_read(state)))
        .child(el(&STYLES, "said").tag("span").text(said))
        .when_some(went, |words, went| {
            words.child(el(&STYLES, "todo").tag("span").text(text.went(&Went {
                pushes: went.pushes as f64,
                fixes: went.fixes as f64,
            })))
        })
        .when_some(apart, |words, apart| {
            words.child(el(&STYLES, "todo").tag("span").text(apart))
        })
        .map(|words| match (action, todo) {
            (Some(action), _) => words.child(el(&STYLES, "act").tag("span").inline(action)),
            (None, Some(todo)) => words.child(el(&STYLES, "todo").tag("span").text(todo)),
            (None, None) => words,
        });
    [mark(id, need), words]
}

/// A line that opens what it folds: a button, taking what its trigger gives it.
#[derive(IntoElement)]
struct OpensLine {
    id: ElementId,
    name: SharedString,
    classes: Vec<(&'static Module, &'static str)>,
    parts: Vec<El>,
    open: bool,
    opening: Opening,
}

impl RenderOnce for OpensLine {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (root, pointer) = Pressable {
            slot: Slotted::from(&self.opening),
            ..Pressable::new(self.id, self.name, forced::take(Kind::new("button")))
        }
        .build(window, cx);
        let button = self.classes.into_iter().fold(
            el(&SET, "line opens").tag("button").attr("type", "button"),
            |button, (module, class)| button.maybe_class(module, class),
        );
        button
            .pointer(pointer)
            .on(root)
            .observed()
            .children(self.parts)
            .element(Caret::new().open(self.open))
    }
}

/// What a line that opens is named by: what it says, as a button's words are.
fn name_of(need: &MergeNeed, host: &str, target: &str, went: Option<ChecksWent>) -> SharedString {
    let text = &words().kit.outputs.merge_needs;
    let state = match need.state {
        MergeNeedState::Met => text.state.met,
        MergeNeedState::Unmet => text.state.unmet,
        MergeNeedState::Waiting => text.state.waiting,
        MergeNeedState::Unknown => text.state.unknown,
    };
    let (said, todo, apart) = said_words(need, host, target);
    // Its words as Chromium reads them out: each a flex item, apart by a space, each quieter one led by its
    // `::before` dot.
    let mut parts = vec![text.state_read(state), said];
    if let Some(went) = went {
        parts.push(format!(
            "·{}",
            text.went(&Went {
                pushes: went.pushes as f64,
                fixes: went.fixes as f64,
            })
        ));
    }
    parts.extend(apart.map(|apart| format!("·{apart}")));
    parts.extend(todo.map(|todo| format!("·{todo}")));
    parts.join(" ").into()
}

impl RenderOnce for MergeNeeds {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let text = &words().kit.outputs.merge_needs;
        let id = self.id;
        let MergeNeedsProps {
            needs,
            host,
            target,
            checks,
            went,
        } = self.props;
        let mut actions = self.actions;
        let mut open: Vec<(usize, &MergeNeed)> = needs
            .iter()
            .enumerate()
            .filter(|(_, need)| need.state != MergeNeedState::Met || &*need.kind == "checks")
            .collect();
        open.sort_by_key(|(at, need)| (need.state.urgency(), *at));
        let met: Vec<&MergeNeed> = needs
            .iter()
            .filter(|need| need.state == MergeNeedState::Met && &*need.kind != "checks")
            .collect();
        // How its checks went, on their line once it says they passed: never beside a failure, nor where none are required.
        let went_on = |need: &MergeNeed| {
            (&*need.kind == "checks"
                && need.state == MergeNeedState::Met
                && need.need.unwrap_or(1.) > 0.)
                .then_some(went)
                .flatten()
        };
        let item = |key: String, child: El| {
            El::new()
                .tag("li")
                .on(div()
                    .id((id.clone(), SharedString::from(key)))
                    .role(Role::ListItem))
                .observed()
                .child(child)
        };
        let mut lines: Vec<El> = Vec::new();
        for (at, need) in open {
            let key = format!("{}-{at}", need.kind);
            let line_id: ElementId = (id.clone(), SharedString::from(key.clone())).into();
            if &*need.kind == "checks" && !checks.is_empty() {
                // Its checks' line, opening to them: the required ones first, the optional ones apart under them.
                let required = need.required.clone();
                let counted: Vec<ChangeCheck> = match &required {
                    None => checks.clone(),
                    Some(required) => checks
                        .iter()
                        .filter(|check| required.contains(&check.name))
                        .cloned()
                        .collect(),
                };
                let missing: Vec<ChangeCheck> = required
                    .iter()
                    .flatten()
                    .filter(|name| !checks.iter().any(|check| &check.name == *name))
                    .map(|name| ChangeCheck {
                        id: format!("missing:{name}").into(),
                        name: name.clone(),
                        state: CheckState::Queued,
                        detail: None,
                        by: None,
                        added: false,
                    })
                    .collect();
                let optional: Vec<ChangeCheck> = match &required {
                    None => Vec::new(),
                    Some(required) => checks
                        .iter()
                        .filter(|check| !required.contains(&check.name))
                        .cloned()
                        .collect(),
                };
                let went = went_on(need);
                let (tone_module, tone_class) = tone(need);
                let (parts, name) = (
                    Vec::from(words_of(&line_id, need, &host, &target, went, None)),
                    name_of(need, &host, &target, went),
                );
                let trigger_id: ElementId = (line_id.clone(), "opens").into();
                let opener = OpenWith(Box::new(move |opening| {
                    let open = opening.expanded.unwrap_or(false);
                    let line = OpensLine {
                        id: trigger_id,
                        name,
                        classes: vec![(&STYLES, "line"), (tone_module, tone_class)],
                        parts,
                        open,
                        opening,
                    };
                    (line.into_any_element(), true)
                }));
                let all: Vec<ChangeCheck> = counted.into_iter().chain(missing).collect();
                let list = el(&SET, "list")
                    .when(!all.is_empty(), |list| {
                        list.element(Checks::new((line_id.clone(), "checks"), skipped_last(&all)))
                    })
                    .when(!optional.is_empty(), |list| {
                        list.child(el(&STYLES, "heading").tag("p").text(text.optional))
                            .element(Checks::new(
                                (line_id.clone(), "optional"),
                                skipped_last(&optional),
                            ))
                    });
                let fold = Disclosure::new((line_id.clone(), "fold"))
                    .child(DisclosureTrigger::new(opener))
                    .child(Fold::new().bleed(false).child(list));
                lines.push(item(key, El::new().element(fold)));
            } else {
                let action = (need.state == MergeNeedState::Unmet)
                    .then(|| actions.remove(&need.kind))
                    .flatten();
                let (tone_module, tone_class) = tone(need);
                let line = el(&SET, "line")
                    .class(&STYLES, "line")
                    .maybe_class(tone_module, tone_class)
                    .tag("p")
                    .children(words_of(
                        &line_id,
                        need,
                        &host,
                        &target,
                        went_on(need),
                        action,
                    ));
                lines.push(item(key, line));
            }
        }
        if !met.is_empty() {
            let everything =
                lines.is_empty() || needs.iter().all(|need| need.state == MergeNeedState::Met);
            let said: SharedString = match everything {
                true => text.all(&host).into(),
                false => text.more(met.len() as f64).into(),
            };
            let met_lines: Vec<El> = met
                .iter()
                .enumerate()
                .map(|(at, need)| {
                    let line_id: ElementId = (
                        id.clone(),
                        SharedString::from(format!("met-{}-{at}", need.kind)),
                    )
                        .into();
                    let (tone_module, tone_class) = tone(need);
                    item(
                        format!("met-{}-{at}", need.kind),
                        el(&SET, "line")
                            .class(&STYLES, "line")
                            .maybe_class(tone_module, tone_class)
                            .tag("p")
                            .children(words_of(&line_id, need, &host, &target, None, None)),
                    )
                })
                .collect();
            let trigger_id: ElementId = (id.clone(), "met").into();
            let label = said.clone();
            let opener = OpenWith(Box::new(move |opening| {
                let open = opening.expanded.unwrap_or(false);
                let line = OpensLine {
                    id: trigger_id,
                    name: label.clone(),
                    classes: vec![(&SET, "good")],
                    parts: vec![
                        el(&SET, "mark")
                            .tag("span")
                            .glyph(Icon::new(IconName::Check).size(12.)),
                        el(&SET, "said").tag("span").text(label),
                    ],
                    open,
                    opening,
                };
                (line.into_any_element(), true)
            }));
            let fold = Disclosure::new((id.clone(), "met-fold"))
                .child(DisclosureTrigger::new(opener))
                .child(
                    Fold::new().bleed(false).child(
                        el(&STYLES, "met")
                            .tag("ul")
                            .on(div().id((id.clone(), "met-list")).role(Role::List))
                            .observed()
                            .children(met_lines),
                    ),
                );
            lines.push(item("met".into(), El::new().element(fold)));
        }
        el(&SET, "lines")
            .class(&STYLES, "needs")
            .tag("ul")
            .on(div().id(id.clone()).role(Role::List).aria_label(text.label))
            .observed()
            .children(lines)
    }
}
