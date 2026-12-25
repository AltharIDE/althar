//! `thread/Review`: a review step has a fixed result: a verdict and a list of findings. Each finding says where, what,
//! and who raised it. The lead settles findings by default: it fixes what holds and sets aside what does not, with a
//! reason. A finding reaches you only when the lead cannot settle it, or when the project says every finding should
//! wait for you. You can still step in on any, and every answer can be taken back until the lead acts on it.
//!
//! The findings are the consumer's data. Each answer comes back as the whole list and as the one change that made it,
//! so the consumer can send the change to the lead without comparing lists. What an answer can be undone to is
//! remembered here, for the session, not written into the data ([`Findings`]).
//!
//! Its line is a step's (`thread/Step`'s `StepRow` and `StepMore`), which isn't in this tree yet: `step_row` and
//! `step_more` here stand in for them, on Step's own module, until thread-flow's `Step` lands.

use std::{collections::HashMap, rc::Rc, sync::Arc};

use althar_kit::{
    control::focus_handle,
    css::{El, Module, State, el},
    dom::rhythm::Rhythm,
    forced::{self, Kind},
    foundations::{
        Icon, IconName, findings_reach_text,
        vocabulary::{FindingState, FindingsReach, Severity, StepState, ToolState, Verdict},
    },
    observe::ObservePart as _,
    primitives::{
        ActionButton, ActionSize, ActionTone, Align, Button, ButtonVariant, Caret, Disclosure,
        DisclosureTrigger, Flush, Fold, LinkButton, Menu, MenuRadioGroup, MenuRadioItem, Model,
        ModelInfo, ModelList, NoteForm, NoteFormText, OpenWith, Opening, Placement, Spinner,
        SpinnerSize, after_frame,
    },
};
use althar_kit_reads::shell::{DocRef, StepRef, thread_shell};
use althar_words::{Part, types::ReviewText, words};
use gpui_kit::{
    AnyElement, App, ElementId, Entity, FocusHandle, FontWeight, InteractiveElement as _,
    IntoElement, ParentElement as _, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, StyleRefinement, Styled, Window, div,
    prelude::FluentBuilder as _,
};
use serde::{Deserialize, Serialize};

static STYLES: Module = Module::new("thread/Review/Review.module.css");
/// Step's module, which the review's line is drawn on.
static STEP: Module = Module::new("thread/Step/Step.module.css");

/// A reviewer that disagrees with a finding, and why.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Against {
    pub model: ModelInfo,
    pub text: SharedString,
}

/// One finding of a review.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewFinding {
    pub id: SharedString,
    pub severity: Severity,
    /// Where: a path and line.
    pub at: SharedString,
    /// The reviewers that raised it.
    #[serde(default)]
    pub by: Vec<ModelInfo>,
    pub state: FindingState,
    pub claim: SharedString,
    /// A reviewer that disagrees, and why.
    #[serde(default)]
    pub against: Option<Against>,
    /// The lead's question, for a finding that waits on you.
    #[serde(default)]
    pub ask: Option<SharedString>,
    /// Why it was set aside or dismissed.
    #[serde(default)]
    pub reason: Option<SharedString>,
    /// What you told the lead to do instead.
    #[serde(default)]
    pub told: Option<SharedString>,
    /// The round the lead fixed it in.
    #[serde(default)]
    pub round: Option<u32>,
}

/// One answer to a finding: what it was, what it is now, and what you said with it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct FindingChange {
    pub id: SharedString,
    pub from: FindingState,
    pub to: FindingState,
    /// What you told the lead, or why you dismissed it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<SharedString>,
}

/// One of the review's reviewers.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct ReviewerInfo {
    pub model: ModelInfo,
    /// While the review runs: this reviewer's progress.
    pub state: Option<ToolState>,
    /// While the review runs: what it is doing, how far along.
    pub meta: Option<SharedString>,
}

/// A finding you can still act on: nothing has been decided about it.
fn live(finding: &ReviewFinding) -> bool {
    matches!(finding.state, FindingState::Open | FindingState::Yours)
}

/// The review's line, in a few words, and the counts behind it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tally {
    pub text: String,
    /// What waits on you.
    pub mine: usize,
    pub unsettled: usize,
    pub to_lead: usize,
}

/// The review's line, in a few words: what is for you, what went back, or how they were settled.
pub fn tally(items: &[ReviewFinding], pass: bool, t: &ReviewText) -> Tally {
    let count = |state: FindingState| items.iter().filter(|f| f.state == state).count();
    let n = |count: usize| count as f64;
    let unsettled = count(FindingState::Open) + count(FindingState::Yours);
    let mine = count(FindingState::Yours) + if pass { count(FindingState::Open) } else { 0 };
    let to_lead =
        count(FindingState::ToFix) + count(FindingState::Told) + count(FindingState::Lead);
    let aside = count(FindingState::Aside) + count(FindingState::Dismissed);
    let fixed = count(FindingState::Fixed);
    let text = if mine > 0 {
        t.tally.yours(n(mine))
    } else if to_lead > 0 && unsettled == 0 {
        t.tally.to_lead(n(to_lead))
    } else if unsettled == items.len() {
        t.tally.all(n(items.len()))
    } else if unsettled > 0 {
        t.tally.open(n(unsettled), n(items.len()))
    } else {
        t.tally.settled(n(fixed), n(aside))
    };
    Tally {
        text,
        mine,
        unsettled,
        to_lead,
    }
}

/// Whether something waits on you, so the review opens by itself.
pub fn needs_you(items: &[ReviewFinding], reach: FindingsReach) -> bool {
    items.iter().any(|f| f.state == FindingState::Yours)
        || (reach != FindingsReach::Stuck && items.iter().any(|f| f.state == FindingState::Open))
}

/// What the row says after the reviewers, once the review is done: the verdict, while something is unsettled or
/// nothing was found, and the tally, in whose words the lead settled them all.
pub fn said(
    items: &[ReviewFinding],
    verdict: Option<Verdict>,
    pass: bool,
    t: &ReviewText,
) -> (Option<&'static str>, Option<String>) {
    let tally = tally(items, pass, t);
    let verdict = verdict
        .filter(|_| tally.unsettled > 0 || items.is_empty())
        .map(|verdict| match verdict {
            Verdict::Pass => t.verdict.pass,
            Verdict::Changes => t.verdict.changes,
            Verdict::Blocked => t.verdict.blocked,
        });
    let line = (!items.is_empty()).then(|| match tally.unsettled == 0 && tally.to_lead == 0 {
        true => t.by_lead(&tally.text),
        false => tally.text.clone(),
    });
    (verdict, line)
}

/// The findings as they stand, and what each answer can be undone to, for this session.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Findings {
    pub items: Vec<ReviewFinding>,
    before: HashMap<SharedString, FindingState>,
}

impl Findings {
    pub fn new(items: Vec<ReviewFinding>) -> Findings {
        Findings {
            items,
            before: HashMap::new(),
        }
    }

    /// Whether the finding's answer can still be taken back.
    pub fn can_undo(&self, id: &str) -> bool {
        self.before.contains_key(id)
    }

    fn state(&self, id: &str) -> Option<FindingState> {
        self.items.iter().find(|f| f.id == id).map(|f| f.state)
    }

    fn patch(&mut self, id: &str, patch: impl Fn(&mut ReviewFinding)) {
        for finding in self.items.iter_mut().filter(|f| f.id == id) {
            patch(finding);
        }
    }

    /// Answers a finding: have it fixed, tell the lead what to do instead, dismiss it, or open it again.
    pub fn answer(
        &mut self,
        id: &str,
        to: FindingState,
        note: Option<SharedString>,
    ) -> Option<FindingChange> {
        let from = self.state(id)?;
        self.before.insert(id.to_owned().into(), from);
        self.patch(id, |f| {
            f.state = to;
            f.told = note.clone().filter(|_| to == FindingState::Told);
            if to == FindingState::Dismissed {
                f.reason = note.clone();
            }
        });
        Some(FindingChange {
            id: id.to_owned().into(),
            from,
            to,
            note,
        })
    }

    /// Takes an answer back, to what the finding was before it.
    pub fn undo(&mut self, id: &str) -> Option<FindingChange> {
        let from = self.state(id)?;
        let was = self.before.remove(id)?;
        self.patch(id, |f| {
            f.state = was;
            f.told = None;
            f.reason = None;
        });
        Some(FindingChange {
            id: id.to_owned().into(),
            from,
            to: was,
            note: None,
        })
    }

    /// Says why a finding was dismissed.
    pub fn reason(&mut self, id: &str, note: SharedString) -> Option<FindingChange> {
        let state = self.state(id)?;
        self.patch(id, |f| f.reason = Some(note.clone()));
        Some(FindingChange {
            id: id.to_owned().into(),
            from: state,
            to: state,
            note: Some(note),
        })
    }

    /// Leaves every open finding to the lead at once.
    pub fn leave_rest(&mut self) -> Vec<FindingChange> {
        let open: Vec<SharedString> = self
            .items
            .iter()
            .filter(|f| f.state == FindingState::Open)
            .map(|f| f.id.clone())
            .collect();
        for id in &open {
            self.before.insert(id.clone(), FindingState::Open);
        }
        for finding in &mut self.items {
            if open.contains(&finding.id) {
                finding.state = FindingState::Lead;
            }
        }
        open.into_iter()
            .map(|id| FindingChange {
                id,
                from: FindingState::Open,
                to: FindingState::Lead,
                note: None,
            })
            .collect()
    }
}

/// What a story's JSON gives a review, beside its foot and its handlers.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReviewProps {
    /// Where in the task's graph: step n of `of`.
    pub n: u32,
    pub of: u32,
    pub reviewers: Vec<ReviewerInfo>,
    /// Running while the reviewers work; Done once combined.
    pub state: StepState,
    pub verdict: Option<Verdict>,
    pub findings: Option<Vec<ReviewFinding>>,
    pub default_findings: Vec<ReviewFinding>,
    pub took: Option<SharedString>,
    /// From the second round on.
    pub round: Option<u32>,
    /// Its own thread, which opens beside this one.
    pub thread: Option<StepRef>,
    /// How findings reach you: the project's setting. It decides whether open findings wait on you.
    pub reach: FindingsReach,
    /// The team's instructions for reviews, opened beside the thread when the host can open documents.
    pub instructions: Option<DocRef>,
    pub open: Option<bool>,
    pub default_open: Option<bool>,
}

impl Default for ReviewProps {
    fn default() -> ReviewProps {
        ReviewProps {
            n: 0,
            of: 0,
            reviewers: Vec::new(),
            state: StepState::Done,
            verdict: None,
            findings: None,
            default_findings: Vec::new(),
            took: None,
            round: None,
            thread: None,
            reach: FindingsReach::Stuck,
            instructions: None,
            open: None,
            default_open: None,
        }
    }
}

/// The note open under a finding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Editing {
    /// What the lead should do instead.
    Tell,
    /// Why it was dismissed.
    Reason,
}

/// The notes open under the findings, and where focus goes as one is put away.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Notes {
    /// The note open under each finding.
    editing: HashMap<SharedString, Editing>,
    /// The finding whose note was put away: its Say what to do is given focus once it is drawn again.
    refocus: Option<SharedString>,
}

impl Notes {
    fn open(&mut self, id: &SharedString, editing: Editing) {
        self.editing.insert(id.clone(), editing);
        self.refocus = None;
    }

    /// Sent: the note goes, and what it said is the finding's.
    fn sent(&mut self, id: &SharedString) {
        self.editing.remove(id);
        self.refocus = None;
    }

    /// Put away, by Escape or Cancel: focus went with it, so where it was telling the lead, Say what to do takes
    /// focus again (`useRefocus`).
    fn put_away(&mut self, id: &SharedString) {
        let told = self.editing.remove(id) == Some(Editing::Tell);
        self.refocus = told.then(|| id.clone());
    }
}

/// What a review keeps across frames.
struct Kept {
    findings: Findings,
    notes: Notes,
}

type OnChange = Rc<dyn Fn(&[ReviewFinding], &FindingChange, &mut Window, &mut App)>;
type OnOpenChange = Rc<dyn Fn(bool, &mut Window, &mut App)>;
type OnReach = Rc<dyn Fn(FindingsReach, &mut Window, &mut App)>;

/// What a finding's controls reach: the review's findings and whoever hears of each answer.
#[derive(Clone)]
struct Answers {
    kept: Entity<Kept>,
    on_change: Option<OnChange>,
}

impl Answers {
    /// Makes `change` to the findings, and tells the consumer of each change with the list after them all.
    fn apply(
        &self,
        change: impl FnOnce(&mut Findings) -> Vec<FindingChange>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let (next, changes) = self.kept.update(cx, |kept, _| {
            let changes = change(&mut kept.findings);
            (kept.findings.items.clone(), changes)
        });
        if let Some(on) = &self.on_change {
            for change in &changes {
                on(&next, change, window, cx);
            }
        }
        window.refresh();
    }

    fn answer(
        &self,
        id: &SharedString,
        to: FindingState,
        note: Option<SharedString>,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.apply(
            |findings| findings.answer(id, to, note).into_iter().collect(),
            window,
            cx,
        );
    }

    /// Opens a finding's note, sends it or puts it away.
    fn note(&self, change: impl FnOnce(&mut Notes), window: &mut Window, cx: &mut App) {
        self.kept.update(cx, |kept, _| change(&mut kept.notes));
        window.refresh();
    }
}

/// A review step: a line with the verdict and a tally, which opens to its findings. It opens by itself when something
/// waits on you.
#[derive(IntoElement)]
pub struct Review {
    id: ElementId,
    props: ReviewProps,
    foot: Option<AnyElement>,
    on_findings_change: Option<OnChange>,
    on_open_change: Option<OnOpenChange>,
    text: ReviewText,
    style: StyleRefinement,
}

impl Review {
    pub fn new(id: impl Into<ElementId>, props: ReviewProps) -> Review {
        Review {
            id: id.into(),
            props,
            foot: None,
            on_findings_change: None,
            on_open_change: None,
            text: words().kit.thread.review,
            style: StyleRefinement::default(),
        }
    }

    /// The right of the findings' foot: usually a [`FindingsReachMenu`], so the setting can be changed where its
    /// effect shows.
    pub fn foot(mut self, foot: impl IntoElement) -> Review {
        self.foot = Some(foot.into_any_element());
        self
    }

    /// Every answer you give a finding: the whole list after it, and the change itself.
    pub fn on_findings_change(
        mut self,
        on: impl Fn(&[ReviewFinding], &FindingChange, &mut Window, &mut App) + 'static,
    ) -> Review {
        self.on_findings_change = Some(Rc::new(on));
        self
    }

    pub fn on_open_change(mut self, on: impl Fn(bool, &mut Window, &mut App) + 'static) -> Review {
        self.on_open_change = Some(Rc::new(on));
        self
    }
}

impl Styled for Review {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

fn named(id: &ElementId, what: impl Into<SharedString>) -> ElementId {
    ElementId::NamedChild(Arc::new(id.clone()), what.into())
}

/// An icon as an element of the tree, so `> svg` reaches it.
fn glyph(icon: IconName, size: f32) -> El {
    El::new().tag("svg").styling(Icon::new(icon).size(size))
}

impl RenderOnce for Review {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Review {
            id,
            props,
            foot,
            on_findings_change,
            on_open_change,
            text: t,
            style,
        } = self;
        let kept = window.use_keyed_state(named(&id, "kept"), cx, |_, _| Kept {
            findings: Findings::new(props.default_findings.clone()),
            notes: Notes::default(),
        });
        // the consumer's list, where it holds one
        if let Some(given) = &props.findings
            && kept.read(cx).findings.items != *given
        {
            kept.update(cx, |kept, _| kept.findings.items = given.clone());
        }
        let refocus = kept.update(cx, |kept, _| kept.notes.refocus.take());
        let (findings, editing) = {
            let kept = kept.read(cx);
            (kept.findings.clone(), kept.notes.editing.clone())
        };
        let items = &findings.items;
        let answers = Answers {
            kept: kept.clone(),
            on_change: on_findings_change,
        };

        let pass = props.reach == FindingsReach::All;
        let running = props.state == StepState::Running;
        let counted = tally(items, pass, &t);
        let opens = !running && !items.is_empty();
        let open_count = items
            .iter()
            .filter(|f| f.state == FindingState::Open)
            .count();
        let label = match props.round.filter(|round| *round > 1) {
            Some(round) => format!("{} · {}", t.label, t.round(f64::from(round))),
            None => t.label.to_owned(),
        };
        let shell = thread_shell();

        // The row: who reviewed, and what came of it.
        let mut mid = vec![
            el(&STYLES, "label").tag("b").text(label),
            el(&STYLES, "who")
                .tag("span")
                .children(props.reviewers.iter().enumerate().map(|(index, reviewer)| {
                    El::new()
                        .tag("span")
                        .when(index > 0, |one| {
                            one.child(el(&STYLES, "plus").tag("span").text("+"))
                        })
                        .inline(
                            Model::new(
                                named(&id, format!("reviewer-{index}")),
                                reviewer.model.clone(),
                            )
                            .short(true),
                        )
                })),
        ];
        if running {
            mid.push(
                el(&STYLES, "note")
                    .tag("span")
                    .text(format!("· {}", t.reviewing(props.reviewers.len() as f64))),
            );
        } else {
            let (verdict, line) = said(items, props.verdict, pass, &t);
            // once every finding is settled, how they were settled says more than the verdict did
            if let Some(verdict) = verdict {
                mid.push(el(&STYLES, "said").tag("span").text(format!("· {verdict}")));
            }
            // settled by the lead, it says so in the same words, so a narrow row cuts one phrase rather than two
            if let Some(line) = line {
                let class = match (counted.mine > 0, counted.unsettled > 0) {
                    (true, _) => "forYou",
                    (false, true) => "note",
                    (false, false) => "said",
                };
                mid.push(el(&STYLES, class).tag("span").text(format!("· {line}")));
            }
            if let Some(took) = props.took.as_ref().filter(|took| !took.is_empty()) {
                mid.push(el(&STYLES, "took").tag("span").text(format!("· {took}")));
            }
        }
        let spinner = named(&id, "spinner");
        let mine = counted.mine > 0;
        let row = step_row(
            StepRow {
                id: named(&id, "row"),
                n: props.n,
                of: props.of,
                label: t.label.into(),
                state: if running {
                    StepState::Started
                } else {
                    StepState::Done
                },
                more: opens.then(|| step_more(named(&id, "more"), t.detail.into())),
                thread: props.thread.clone(),
            },
            move |row| {
                if running {
                    row.element(Spinner::new(spinner).size(SpinnerSize::Small))
                } else if mine {
                    row.child(el(&STYLES, "you").tag("span").attr("aria-hidden", "true"))
                } else {
                    row.child(glyph(IconName::Check, 11.))
                }
            },
            mid,
        );

        let mut disclosure = Disclosure::new(named(&id, "disclosure"))
            .default_open(
                props
                    .default_open
                    .unwrap_or_else(|| needs_you(items, props.reach)),
            )
            .child(row);
        if let Some(open) = props.open {
            disclosure = disclosure.open(open);
        }
        if let Some(on) = on_open_change {
            disclosure = disclosure.on_open_change(move |open, window, cx| on(open, window, cx));
        }

        // While it runs: each reviewer, then the combining.
        if running {
            let mut live = el(&STYLES, "live");
            for (index, reviewer) in props.reviewers.iter().enumerate() {
                let at_work = reviewer.state == Some(ToolState::Running);
                let line = el(
                    &STYLES,
                    if at_work {
                        "reviewer running"
                    } else {
                        "reviewer"
                    },
                );
                let line = match at_work {
                    true => line.element(
                        Spinner::new(named(&id, format!("live-{index}"))).size(SpinnerSize::Small),
                    ),
                    false => line.child(glyph(IconName::Check, 10.)),
                };
                live = live.child(
                    line
                        // `.reviewer > .model`: the model's name is weighted
                        .element(
                            Model::new(
                                named(&id, format!("live-model-{index}")),
                                reviewer.model.clone(),
                            )
                            .font_weight(FontWeight::MEDIUM),
                        )
                        .child(
                            el(&STYLES, "meta")
                                .tag("span")
                                .text(reviewer.meta.clone().unwrap_or_default()),
                        ),
                );
            }
            live = live.child(
                el(&STYLES, "reviewer queued")
                    .child(glyph(IconName::Branch, 10.))
                    .child(El::new().tag("span").text(t.combine)),
            );
            disclosure = disclosure.child(live);
        }

        if opens {
            let list_id = named(&id, "findings");
            let mut list = el(&STYLES, "findings")
                .tag("ol")
                .id(list_id.clone())
                .on(div().id(list_id).role(Role::List))
                .observed();
            let many = props.reviewers.len() > 1;
            for finding in items {
                list = list.child(finding_row(
                    &id,
                    Row {
                        finding,
                        many,
                        pass,
                        can_undo: findings.can_undo(&finding.id),
                        editing: editing.get(&finding.id).copied(),
                        refocus: refocus.as_ref() == Some(&finding.id),
                    },
                    &answers,
                    &t,
                    window,
                    cx,
                ));
            }
            let mut body = el(&STYLES, "body").child(list);
            if pass && open_count > 0 {
                let leave = answers.clone();
                body = body.child(
                    el(&STYLES, "rest").element(
                        Button::new(named(&id, "rest"), t.leave_rest(open_count == items.len()))
                            .on_click(move |_, window, cx| {
                                leave.apply(Findings::leave_rest, window, cx)
                            }),
                    ),
                );
            }
            let docs = props.instructions.clone().zip(shell.open_doc.clone());
            if docs.is_some() || foot.is_some() {
                let first = match docs {
                    Some((instructions, open_doc)) => {
                        let name = instructions
                            .path
                            .as_ref()
                            .and_then(|path| path.split('/').next_back().map(str::to_owned))
                            .or_else(|| instructions.title.as_ref().map(|title| title.to_string()))
                            .unwrap_or_default();
                        El::new().element(
                            LinkButton::new(named(&id, "instructions"), t.instructions(&name))
                                .on_click(move |_, window, cx| {
                                    open_doc(instructions.clone(), window, cx)
                                }),
                        )
                    }
                    None => El::new().tag("span"),
                };
                body = body.child(
                    el(&STYLES, "foot")
                        .child(first)
                        .when_some(foot, |row, foot| row.element(foot)),
                );
            }
            disclosure = disclosure.child(Fold::new().child(body));
        }

        El::new()
            .attr("data-rhythm", Rhythm::Step.name())
            .refine(&style)
            .element(disclosure)
    }
}

/// One finding's row, as the review draws it.
struct Row<'a> {
    finding: &'a ReviewFinding,
    /// More than one reviewer: each finding says who raised it.
    many: bool,
    pass: bool,
    can_undo: bool,
    editing: Option<Editing>,
    /// Its note was just put away.
    refocus: bool,
}

/// A finding, and its own actions. For one that waits on you: have it fixed, say what to do instead, or dismiss it.
fn finding_row(
    review: &ElementId,
    row: Row<'_>,
    answers: &Answers,
    t: &ReviewText,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let Row {
        finding: f,
        many,
        pass,
        can_undo,
        editing,
        refocus,
    } = row;
    let id = named(review, format!("finding-{}", f.id));
    let passing = pass && f.state == FindingState::Open;
    // Say what to do, which the note stands in for and gives focus back to (`useRefocus`).
    let tell = focus_handle(&named(&id, "tell"), window, cx);
    if refocus {
        let tell = tell.clone();
        after_frame(window, cx, move |window, cx| tell.focus(window, cx));
    }
    let hovered = forced::take(Kind::new("li")).hover;

    let mut li = el(&STYLES, "finding")
        .tag("li")
        .id(id.clone())
        .on(div().id(id.clone()).role(Role::ListItem))
        .observed()
        .when(hovered, |li| li.state(State::Hover, true));
    // the states and severities the module has a look for
    li = match f.state {
        FindingState::Yours => li.class(&STYLES, "yours"),
        FindingState::Dismissed => li.class(&STYLES, "dismissed"),
        FindingState::Fixed => li.class(&STYLES, "fixed"),
        FindingState::Aside => li.class(&STYLES, "aside"),
        FindingState::Open | FindingState::ToFix | FindingState::Told | FindingState::Lead => li,
    };
    li = match f.severity {
        Severity::High => li.class(&STYLES, "high"),
        Severity::Medium => li.class(&STYLES, "medium"),
        Severity::Low => li,
    };
    if passing {
        li = li.class(&STYLES, "pass");
    }

    let mut top = el(&STYLES, "top").child(el(&STYLES, "at").tag("span").text(f.at.clone()));
    if many {
        top = top.child(
            el(&STYLES, "by")
                .tag("span")
                .element(ModelList::new(named(&id, "by"), f.by.clone()).short(true)),
        );
    }
    let mut main = El::new()
        .child(top)
        .child(el(&STYLES, "claim").tag("p").text(f.claim.clone()));
    if let Some(against) = f.against.as_ref().filter(|_| live(f)) {
        /// What the sentence holds: the reviewer, and what it said.
        enum Slot {
            Reviewer,
            Said,
        }
        let mut line = el(&STYLES, "against").tag("p");
        for part in t.disagrees(Slot::Reviewer, Slot::Said) {
            line = match part {
                Part::Words(words) => line.text(words.into_owned()),
                Part::Item(Slot::Reviewer) => line
                    .inline(Model::new(named(&id, "against"), against.model.clone()).short(true)),
                Part::Item(Slot::Said) => line.text(against.text.clone()),
            };
        }
        main = main.child(line);
    }
    main = main.children(settled(&id, f, editing, can_undo, answers, t));

    let to = |state: FindingState| {
        let (answers, finding) = (answers.clone(), f.id.clone());
        move |_: &gpui_kit::ClickEvent, window: &mut Window, cx: &mut App| {
            answers.answer(&finding, state, None, window, cx)
        }
    };
    let telling = || {
        let (answers, finding) = (answers.clone(), f.id.clone());
        move |_: &gpui_kit::ClickEvent, window: &mut Window, cx: &mut App| {
            answers.note(|notes| notes.open(&finding, Editing::Tell), window, cx)
        }
    };
    let acts = |pass: bool, tell: &FocusHandle| {
        // a part of its own, as it fades in under the pointer with what it holds
        let part = named(&id, "acts");
        el(&STYLES, if pass { "acts actsPass" } else { "acts" })
            .tag("span")
            .id(part.clone())
            .on(div().id(part))
            .finish(|acts| acts.part("acts").into_any_element())
            .when(pass, |acts| {
                acts.element(
                    ActionButton::new(named(&id, "fix"), t.have_fixed)
                        .tone(ActionTone::Strong)
                        .on_click(to(FindingState::ToFix)),
                )
            })
            .element(
                ActionButton::new(named(&id, "say"), t.say_what)
                    .track_focus(tell)
                    .on_click(telling()),
            )
            .element(
                ActionButton::new(named(&id, "dismiss"), t.dismiss)
                    .on_click(to(FindingState::Dismissed)),
            )
    };

    if f.state == FindingState::Yours {
        let mut card = el(&STYLES, "yoursCard").child(
            el(&STYLES, "call")
                .tag("span")
                .child(glyph(IconName::Answer, 12.))
                .text(t.needs_call),
        );
        if let Some(ask) = f.ask.as_ref().filter(|ask| !ask.is_empty()) {
            card = card.child(el(&STYLES, "ask").tag("p").text(ask.clone()));
        }
        if editing != Some(Editing::Tell) {
            card = card.child(
                el(&STYLES, "yoursActs")
                    .element(
                        Button::new(named(&id, "fix"), t.have_fixed)
                            .variant(ButtonVariant::Signal)
                            .on_click(to(FindingState::ToFix)),
                    )
                    .element(
                        Button::new(named(&id, "say"), t.say_what)
                            .track_focus(&tell)
                            .on_click(telling()),
                    )
                    .element(
                        Button::new(named(&id, "dismiss"), t.dismiss)
                            .variant(ButtonVariant::Quiet)
                            .on_click(to(FindingState::Dismissed)),
                    ),
            );
        }
        main = main.child(card);
    }
    if passing && editing.is_none() {
        main = main.child(acts(true, &tell));
    }
    if let Some(editing) = editing {
        let (sent, away, finding, gone) =
            (answers.clone(), answers.clone(), f.id.clone(), f.id.clone());
        let form = NoteForm::new(
            named(
                &id,
                match editing {
                    Editing::Tell => "tell-note",
                    Editing::Reason => "reason-note",
                },
            ),
            move |note, window, cx| {
                match editing {
                    Editing::Tell => {
                        sent.answer(&finding, FindingState::Told, Some(note), window, cx)
                    }
                    Editing::Reason => sent.apply(
                        |findings| findings.reason(&finding, note).into_iter().collect(),
                        window,
                        cx,
                    ),
                }
                sent.note(|notes| notes.sent(&finding), window, cx);
            },
            // put away, focus went with it: back to Say what to do
            move |window, cx| away.note(|notes| notes.put_away(&gone), window, cx),
        )
        .text(match editing {
            Editing::Tell => NoteFormText {
                placeholder: Some(t.tell_placeholder.into()),
                submit: Some(t.send.into()),
                cancel: Some(t.cancel.into()),
                empty: Some(t.empty_tell.into()),
            },
            Editing::Reason => NoteFormText {
                placeholder: Some(t.reason_placeholder.into()),
                submit: Some(t.save.into()),
                cancel: Some(t.skip.into()),
                empty: Some(t.empty_reason.into()),
            },
        });
        main = main.child(el(&STYLES, "form").holding().styling(form));
    }

    li = li
        .child(el(&STYLES, "severity").tag("span").text(match f.severity {
            Severity::High => t.severity.high,
            Severity::Medium => t.severity.medium,
            Severity::Low => t.severity.low,
        }))
        .child(main);
    if !pass && f.state == FindingState::Open && editing.is_none() {
        li = li.child(acts(false, &tell));
    }
    li
}

/// What has become of a finding, once something has: a line, and the words behind it.
fn settled(
    id: &ElementId,
    f: &ReviewFinding,
    editing: Option<Editing>,
    can_undo: bool,
    answers: &Answers,
    t: &ReviewText,
) -> Vec<El> {
    let line = |class: &'static str, words: &'static str| el(&STYLES, class).tag("p").text(words);
    let undo = |line: El| match can_undo {
        true => {
            let (answers, finding) = (answers.clone(), f.id.clone());
            line.element(LinkButton::new(named(id, "undo"), t.undo).on_click(
                move |_, window, cx| {
                    answers.apply(
                        |findings| findings.undo(&finding).into_iter().collect(),
                        window,
                        cx,
                    )
                },
            ))
        }
        false => line,
    };
    let reason = |words: &Option<SharedString>| {
        words
            .as_ref()
            .filter(|words| !words.is_empty())
            .map(|words| el(&STYLES, "reason").tag("p").text(words.clone()))
    };
    match f.state {
        FindingState::Open | FindingState::Yours => Vec::new(),
        FindingState::Lead => vec![undo(line("line in", t.left_to_lead))],
        FindingState::Fixed => vec![
            el(&STYLES, "line")
                .tag("p")
                .child(glyph(IconName::Check, 10.))
                .text(t.fixed_in(f.round.map(f64::from))),
        ],
        FindingState::ToFix => vec![undo(line("line in", t.asked_fix))],
        FindingState::Told => vec![
            undo(line("line in", t.told_lead)),
            el(&STYLES, "reason")
                .tag("p")
                .text(f.told.clone().unwrap_or_default()),
        ],
        FindingState::Aside => {
            let (answers, finding) = (answers.clone(), f.id.clone());
            let reopen = line("line", t.set_aside).element(
                LinkButton::new(named(id, "reopen"), t.reopen).on_click(move |_, window, cx| {
                    answers.answer(&finding, FindingState::Open, None, window, cx)
                }),
            );
            std::iter::once(reopen).chain(reason(&f.reason)).collect()
        }
        FindingState::Dismissed => {
            let said = reason(&f.reason);
            let mut dismissed = line("line", t.dismissed);
            if said.is_none() && editing.is_none() {
                let (answers, finding) = (answers.clone(), f.id.clone());
                dismissed = dismissed.element(
                    LinkButton::new(named(id, "add-reason"), t.add_reason).on_click(
                        move |_, window, cx| {
                            answers.note(|notes| notes.open(&finding, Editing::Reason), window, cx)
                        },
                    ),
                );
            }
            std::iter::once(undo(dismissed)).chain(said).collect()
        }
    }
}

/// What [`step_row`] takes of `StepRow`'s props; its `glyph` and its `children` are the function's own.
struct StepRow {
    id: ElementId,
    n: u32,
    of: u32,
    /// The step's name, for the Thread button's accessible name.
    label: SharedString,
    state: StepState,
    /// A control before the rule, like the caret that opens the step.
    more: Option<DisclosureTrigger>,
    /// Its own thread, which opens beside this one.
    thread: Option<StepRef>,
}

/// The line every step is drawn as: track, glyph, what, a rule across, and its thread. It stands in for
/// `thread/Step`'s `StepRow` until thread-flow's `Step` lands, with Step's element tree on Step's module, for what
/// Review uses of it: `glyph` adds what sits after the track (Review always gives its own), and `children` is the
/// middle of the line.
fn step_row(row: StepRow, glyph: impl FnOnce(El) -> El, children: Vec<El>) -> El {
    let t = words().kit.thread.step;
    let StepRow {
        id,
        n,
        of,
        label,
        state,
        more,
        thread,
    } = row;
    let mut step = el(&STEP, "step").id(id.clone());
    // `s[state]`: the states the module names
    step = match state {
        StepState::Done => step.class(&STEP, "done"),
        StepState::Stopped => step.class(&STEP, "stopped"),
        StepState::Started | StepState::Running => step,
    };
    if state == StepState::Running {
        step = step.attr("aria-busy", "true");
    }

    // `StepPosition`: where the step is in the task, as pips: done, now, stopped, still to come.
    let track = named(&id, "track");
    let mut position = el(&STEP, "track")
        .tag("span")
        .id(track.clone())
        .on(div()
            .id(track)
            .role(Role::Image)
            .aria_label(SharedString::from(t.track(f64::from(n), f64::from(of)))))
        .observed();
    for k in 1..=of {
        let pip = El::new().tag("i");
        position = position.child(match (k.cmp(&n), state) {
            (std::cmp::Ordering::Less, _) | (std::cmp::Ordering::Equal, StepState::Done) => {
                pip.class(&STEP, "done")
            }
            (std::cmp::Ordering::Greater, _) => pip,
            (std::cmp::Ordering::Equal, StepState::Stopped) => pip.class(&STEP, "halted"),
            (std::cmp::Ordering::Equal, StepState::Started | StepState::Running) => {
                pip.class(&STEP, "now")
            }
        });
    }

    let mut step = glyph(step.child(position))
        .child(el(&STEP, "mid").tag("span").children(children))
        .when_some(more, |step, more| step.element(more))
        .child(el(&STEP, "line").tag("span").attr("aria-hidden", "true"));
    if let Some((thread, open_step)) = thread.zip(thread_shell().open_step.clone()) {
        step = step.element(
            ActionButton::new(named(&id, "thread"), t.thread)
                .size(ActionSize::Small)
                .flush(Flush::End)
                .class(&STEP, "go")
                .aria_label(t.open_thread(&label))
                .on_click(move |_, window, cx| open_step(thread.clone(), window, cx)),
        );
    }
    step
}

/// The caret that opens a step, as the row's `more`, inside a `Disclosure`. It stands in for `thread/Step`'s
/// `StepMore` until thread-flow's `Step` lands: `<button class="more" aria-label>` around a `Caret`.
fn step_more(id: ElementId, label: SharedString) -> DisclosureTrigger {
    let forced = forced::take(Kind::new("button").attr("class", "more"));
    DisclosureTrigger::new(OpenWith(Box::new(move |opening: Opening| {
        let mut host = div()
            .id(id.clone())
            .role(Role::Button)
            .aria_label(label)
            .track_focus(&opening.focus.clone().tab_stop(true));
        if let Some(expanded) = opening.expanded {
            host = host.aria_expanded(expanded);
        }
        let more = el(&STEP, "more")
            .tag("button")
            .id(id)
            .when(forced.hover, |more| more.state(State::Hover, true))
            .when(forced.pressed, |more| more.state(State::Active, true))
            .when(forced.focus_visible, |more| {
                more.state(State::FocusVisible, true)
            })
            .on(host)
            .observed()
            .element(Caret::new());
        (more.into_any_element(), true)
    })))
}

/// What a story's JSON gives the reach's menu.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FindingsReachMenuProps {
    pub value: FindingsReach,
    pub project: SharedString,
    /// How far Learn has come, after its note: 6 of 10 so far.
    #[serde(default)]
    pub learned: Option<SharedString>,
}

/// The project's setting for how review findings reach you, as a quiet menu: for a Review's foot.
#[derive(IntoElement)]
pub struct FindingsReachMenu {
    id: ElementId,
    props: FindingsReachMenuProps,
    on_change: Option<OnReach>,
}

impl FindingsReachMenu {
    pub fn new(id: impl Into<ElementId>, props: FindingsReachMenuProps) -> FindingsReachMenu {
        FindingsReachMenu {
            id: id.into(),
            props,
            on_change: None,
        }
    }

    pub fn on_change(
        mut self,
        on: impl Fn(FindingsReach, &mut Window, &mut App) + 'static,
    ) -> FindingsReachMenu {
        self.on_change = Some(Rc::new(on));
        self
    }
}

/// A reach's note in the menu: Learn's says how far it has come, where the consumer says.
pub fn reach_note(reach: FindingsReach, learned: Option<&str>) -> String {
    let note = findings_reach_text(reach).note;
    match learned.filter(|learned| reach == FindingsReach::Learn && !learned.is_empty()) {
        Some(learned) => format!("{note} · {learned}"),
        None => note.to_owned(),
    }
}

impl RenderOnce for FindingsReachMenu {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let FindingsReachMenu {
            id,
            props,
            on_change,
        } = self;
        let t = words().kit.thread.findings_reach_menu;
        let button =
            ActionButton::new(named(&id, "button"), findings_reach_text(props.value).short)
                .size(ActionSize::Small)
                .flush(Flush::End)
                .trailing_icon(IconName::ChevronD);
        let trigger = OpenWith(Box::new(move |opening: Opening| {
            let mut button = button.track_focus(&opening.focus);
            if let Some(popup) = opening.popup {
                button = button.has_popup(popup);
            }
            if let Some(expanded) = opening.expanded {
                button = button.expanded(expanded);
            }
            (button.into_any_element(), true)
        }));
        let mut group = MenuRadioGroup::new(t.menu, props.value.as_str()).on_change(
            move |value, window, cx| {
                let reach = FindingsReach::ALL
                    .into_iter()
                    .find(|reach| reach.as_str() == value.as_ref())
                    .unwrap_or(props.value);
                if let Some(on) = &on_change {
                    on(reach, window, cx);
                }
            },
        );
        for reach in FindingsReach::ALL {
            group = group.child(
                MenuRadioItem::new(reach.as_str(), findings_reach_text(reach).title)
                    .description(reach_note(reach, props.learned.as_deref())),
            );
        }
        el(&STYLES, "reach")
            .tag("span")
            .child(El::new().tag("span").text(t.label))
            .element(
                Menu::new(named(&id, "menu"), trigger, t.menu)
                    .note(t.note(&props.project))
                    .placement(Placement::Above)
                    .align(Align::End)
                    .width(340.)
                    .child(group),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The fixture's findings (`FINDINGS`), each in `states`' state.
    fn findings(states: [&str; 3]) -> Vec<ReviewFinding> {
        let [first, second, third] = states;
        serde_json::from_str(&format!(
            r#"[
              {{ "id": "f1", "severity": "high", "at": "src/refunds/router.ts:21", "state": "{first}",
                 "claim": "The limiter runs after the idempotency lookup." }},
              {{ "id": "f2", "severity": "medium", "at": "src/charges/limit.ts:42", "state": "{second}",
                 "claim": "Refunds share the charges bucket.",
                 "ask": "One budget, or a bucket for refunds?" }},
              {{ "id": "f3", "severity": "low", "at": "src/refunds/limit.test.ts:52", "state": "{third}",
                 "claim": "The reset test waits on the wall clock." }}
            ]"#
        ))
        .unwrap()
    }

    fn in_state(findings: &Findings, state: FindingState) -> Vec<&ReviewFinding> {
        findings.items.iter().filter(|f| f.state == state).collect()
    }

    #[test]
    fn tells_the_lead_what_to_do_instead_of_a_finding_that_waits_on_you() {
        let mut review = Findings::new(findings(["open", "yours", "open"]));
        let change = review.answer(
            "f2",
            FindingState::Told,
            Some("Keep one bucket; note it in the docs".into()),
        );
        let told = in_state(&review, FindingState::Told);
        assert_eq!(
            told[0].told.as_deref(),
            Some("Keep one bucket; note it in the docs")
        );
        assert_eq!(
            serde_json::to_string(&change.unwrap()).unwrap(),
            r#"{"id":"f2","from":"yours","to":"told","note":"Keep one bucket; note it in the docs"}"#
        );
    }

    /// Escape or Cancel puts the note away and changes nothing: the findings hear of an answer only, and Say what to
    /// do takes focus again.
    #[test]
    fn closes_the_form_with_escape_or_cancel_without_changing_anything() {
        let given = findings(["open", "yours", "open"]);
        let review = Findings::new(given.clone());
        let (mut notes, finding) = (Notes::default(), SharedString::from("f2"));
        notes.open(&finding, Editing::Tell);
        assert_eq!(notes.editing.get(&finding), Some(&Editing::Tell));
        notes.put_away(&finding);
        assert_eq!(notes.editing.get(&finding), None);
        assert_eq!(notes.refocus, Some(finding.clone()));
        // a reason skipped has no Say what to do to go back to, and a note sent goes with its finding
        notes.open(&finding, Editing::Reason);
        notes.put_away(&finding);
        assert_eq!(notes, Notes::default());
        notes.open(&finding, Editing::Tell);
        notes.sent(&finding);
        assert_eq!(notes, Notes::default());
        assert_eq!(review.items, given);
        assert!(!review.can_undo("f2"));
    }

    #[test]
    fn dismisses_a_finding_that_waits_on_you_and_takes_it_back() {
        let mut review = Findings::new(findings(["open", "yours", "open"]));
        let change = review.answer("f2", FindingState::Dismissed, None).unwrap();
        assert_eq!(
            (change.from, change.to),
            (FindingState::Yours, FindingState::Dismissed)
        );
        assert!(review.can_undo("f2"));
        let back = review.undo("f2").unwrap();
        assert_eq!(
            (back.from, back.to),
            (FindingState::Dismissed, FindingState::Yours)
        );
        assert!(!review.can_undo("f2"));
        assert_eq!(review.undo("f2"), None);
    }

    #[test]
    fn in_a_pass_over_every_finding_each_can_be_told_or_fixed() {
        let mut review = Findings::new(findings(["open", "open", "open"]));
        review.answer("f1", FindingState::Told, Some("Do it the other way".into()));
        assert_eq!(in_state(&review, FindingState::Told).len(), 1);
        review.answer("f2", FindingState::ToFix, None);
        assert_eq!(in_state(&review, FindingState::ToFix).len(), 1);
        // what was told stays with the finding it was told of
        assert_eq!(review.items[0].told.as_deref(), Some("Do it the other way"));
        assert_eq!(review.items[1].told, None);
    }

    #[test]
    fn skips_a_dismissal_reason_or_asks_for_one_before_saving() {
        let mut review = Findings::new(findings(["open", "open", "open"]));
        review.answer("f1", FindingState::Dismissed, None);
        // skipped, or sent blank (which the form doesn't send): no reason
        assert_eq!(in_state(&review, FindingState::Dismissed)[0].reason, None);
        let change = review
            .reason("f1", "Replays are rare enough".into())
            .unwrap();
        assert_eq!(
            (change.from, change.to, change.note.as_deref()),
            (
                FindingState::Dismissed,
                FindingState::Dismissed,
                Some("Replays are rare enough")
            )
        );
        assert_eq!(
            review.items[0].reason.as_deref(),
            Some("Replays are rare enough")
        );
    }

    /// The stories' plays: having one fixed and taking it back; settling one of several; leaving them to the lead.
    #[test]
    fn answers_as_the_stories_play_them() {
        let t = words().kit.thread.review;
        let mut one = Findings::new(findings(["open", "yours", "open"]));
        assert!(needs_you(&one.items, FindingsReach::Stuck));
        one.answer("f2", FindingState::ToFix, None);
        assert!(!needs_you(&one.items, FindingsReach::Stuck));
        one.undo("f2");
        assert_eq!(in_state(&one, FindingState::Yours).len(), 1);

        let mut several = Findings::new(findings(["yours", "yours", "open"]));
        assert_eq!(tally(&several.items, false, &t).mine, 2);
        several.answer("f1", FindingState::ToFix, None);
        assert_eq!(tally(&several.items, false, &t).mine, 1);

        let mut every = Findings::new(findings(["open", "open", "fixed"]));
        assert!(needs_you(&every.items, FindingsReach::All));
        let changes = every.leave_rest();
        assert_eq!(changes.len(), 2);
        assert!(changes.iter().all(|change| {
            (change.from, change.to) == (FindingState::Open, FindingState::Lead)
        }));
        assert_eq!(in_state(&every, FindingState::Lead).len(), 2);
        assert!(every.can_undo("f1") && every.can_undo("f2") && !every.can_undo("f3"));
    }

    #[test]
    fn the_line_says_what_is_for_you_what_went_back_or_how_they_were_settled() {
        let t = words().kit.thread.review;
        let line = |states: [&str; 3], pass: bool| {
            said(&findings(states), Some(Verdict::Changes), pass, &t)
        };
        // settled by the lead: how they were settled, in place of the verdict
        assert_eq!(
            line(["fixed", "aside", "fixed"], false),
            (None, Some(t.by_lead(&t.tally.settled(2., 1.))))
        );
        assert_eq!(
            line(["open", "yours", "open"], false),
            (Some(t.verdict.changes), Some(t.tally.yours(1.)))
        );
        assert_eq!(
            line(["open", "open", "open"], false),
            (Some(t.verdict.changes), Some(t.tally.all(3.)))
        );
        assert_eq!(
            line(["open", "open", "open"], true),
            (Some(t.verdict.changes), Some(t.tally.yours(3.)))
        );
        assert_eq!(
            line(["open", "fixed", "fixed"], false),
            (Some(t.verdict.changes), Some(t.tally.open(1., 3.)))
        );
        assert_eq!(
            line(["tofix", "told", "lead"], false),
            (None, Some(t.tally.to_lead(3.)))
        );
        // nothing found: the verdict alone
        assert_eq!(
            said(&[], Some(Verdict::Pass), false, &t),
            (Some(t.verdict.pass), None)
        );
    }

    #[test]
    fn learn_says_how_far_it_has_come() {
        let note = findings_reach_text(FindingsReach::Learn).note;
        assert_eq!(
            reach_note(FindingsReach::Learn, Some("6 of 10 so far")),
            format!("{note} · 6 of 10 so far")
        );
        assert_eq!(reach_note(FindingsReach::Learn, None), note);
        assert_eq!(
            reach_note(FindingsReach::All, Some("6 of 10 so far")),
            findings_reach_text(FindingsReach::All).note
        );
    }

    #[test]
    fn reads_story_props() {
        let props: ReviewProps = serde_json::from_str(
            r#"{ "n": 3, "of": 6, "reviewers": [{ "model": { "id": "sonnet", "name": "Claude Sonnet 5" } }],
                 "verdict": "changes", "took": "4m 20s", "reach": "all", "defaultOpen": true,
                 "thread": { "id": "review", "label": "Review" },
                 "instructions": { "path": ".althar/review.md", "title": "review.md", "body": "" } }"#,
        )
        .unwrap();
        assert_eq!((props.n, props.of), (3, 6));
        assert_eq!(props.state, StepState::Done);
        assert_eq!(props.reach, FindingsReach::All);
        assert_eq!(props.default_open, Some(true));
        assert_eq!(ReviewProps::default().reach, FindingsReach::Stuck);
    }

    /// What the engine couldn't read of `classes` of `module` on one `tag` under the kit's root.
    fn unread(module: &Module, tag: &'static str, classes: &[&'static str]) -> Vec<String> {
        use althar_kit::css::{
            resolve::{Media, Vars, resolve, root},
            tree::{Node, Tree},
        };
        let media = Media::desktop(althar_tokens::Theme::light(), (900., 700.));
        let mut tree = Tree::default();
        let top = tree.add(None, root());
        let (_, vars) = resolve(&tree, top, None, &Vars::default(), &media, false);
        let mut node = Node::new(tag);
        for class in classes {
            node.class(module.sheet(), class);
        }
        let node = tree.add(Some(top), node);
        resolve(&tree, node, None, &vars, &media, false)
            .0
            .unread
            .clone()
    }

    #[test]
    fn its_classes_are_read_whole() {
        for class in [
            "label",
            "who",
            "plus",
            "said",
            "note",
            "forYou",
            "took",
            "you",
            "live",
            "reviewer",
            "meta",
            "queued",
            "body",
            "findings",
            "finding",
            "severity",
            "top",
            "at",
            "by",
            "claim",
            "against",
            "line",
            "in",
            "reason",
            "acts",
            "actsPass",
            "rest",
            "yoursCard",
            "call",
            "ask",
            "yoursActs",
            "form",
            "foot",
            "reach",
        ] {
            assert_eq!(
                unread(&STYLES, "div", &[class]),
                Vec::<String>::new(),
                "{class}"
            );
        }
        assert_eq!(
            unread(&STYLES, "li", &["finding", "yours"]),
            Vec::<String>::new()
        );
        for class in ["step", "track", "mid", "more", "line"] {
            assert_eq!(
                unread(&STEP, "div", &[class]),
                Vec::<String>::new(),
                "{class}"
            );
        }
    }

    /// The web's cases, pressed and typed as a person does, in GPUI's test window.
    mod window {
        use std::cell::RefCell;

        use gpui_kit::px;

        use super::*;
        use crate::harness::{all, app, find, key, open, press, press_on, says, type_words};

        type Log = Rc<RefCell<Vec<(Vec<ReviewFinding>, FindingChange)>>>;

        /// A review of `findings`, open, each answer written in `log`.
        fn shown(
            findings: Vec<ReviewFinding>,
            reach: FindingsReach,
            log: &Log,
        ) -> impl Fn(&mut Window, &mut App) -> AnyElement + 'static {
            let log = log.clone();
            move |_, _| {
                let log = log.clone();
                let props = ReviewProps {
                    n: 3,
                    of: 6,
                    verdict: Some(Verdict::Changes),
                    default_findings: findings.clone(),
                    default_open: Some(true),
                    reach,
                    ..ReviewProps::default()
                };
                Review::new("review", props)
                    .on_findings_change(move |findings, change, _, _| {
                        log.borrow_mut().push((findings.to_vec(), change.clone()))
                    })
                    .w(px(700.))
                    .into_any_element()
            }
        }

        fn last_change(log: &Log) -> (FindingState, FindingState, Option<SharedString>) {
            let log = log.borrow();
            let (_, change) = log.last().expect("no answer was heard");
            (change.from, change.to, change.note.clone())
        }

        fn count(log: &Log, state: FindingState) -> usize {
            let log = log.borrow();
            let (findings, _) = log.last().expect("no answer was heard");
            findings.iter().filter(|f| f.state == state).count()
        }

        #[test]
        fn tells_the_lead_what_to_do_instead_of_a_finding_that_waits_on_you() {
            let t = words().kit.thread.review;
            let log = Log::default();
            let mut app = app();
            let cx = open(
                &mut app,
                shown(
                    findings(["fixed", "yours", "fixed"]),
                    FindingsReach::Stuck,
                    &log,
                ),
            );
            press(Role::Button, t.say_what, cx);
            assert!(find(Role::TextInput, t.tell_placeholder, cx).is_some());
            // an empty answer is not sent, and says why
            press(Role::Button, t.send, cx);
            assert!(log.borrow().is_empty());
            assert!(says(t.empty_tell, cx));
            // the field has focus: what is typed goes to it
            type_words("keep one bucket", cx);
            press(Role::Button, t.send, cx);
            let told = log.borrow().last().and_then(|(findings, _)| {
                findings
                    .iter()
                    .find(|f| f.state == FindingState::Told)
                    .and_then(|f| f.told.clone())
            });
            assert_eq!(told.as_deref(), Some("keep one bucket"));
            assert_eq!(
                last_change(&log),
                (
                    FindingState::Yours,
                    FindingState::Told,
                    Some("keep one bucket".into())
                )
            );
            assert!(says(t.told_lead, cx));
        }

        #[test]
        fn closes_the_form_with_escape_or_cancel_without_changing_anything() {
            let t = words().kit.thread.review;
            let log = Log::default();
            let mut app = app();
            let cx = open(
                &mut app,
                shown(
                    findings(["fixed", "yours", "fixed"]),
                    FindingsReach::Stuck,
                    &log,
                ),
            );
            press(Role::Button, t.say_what, cx);
            assert!(find(Role::TextInput, t.tell_placeholder, cx).is_some());
            key("escape", cx);
            assert!(find(Role::TextInput, t.tell_placeholder, cx).is_none());
            press(Role::Button, t.say_what, cx);
            press(Role::Button, t.cancel, cx);
            assert!(find(Role::TextInput, t.tell_placeholder, cx).is_none());
            assert!(find(Role::Button, t.say_what, cx).is_some());
            assert!(log.borrow().is_empty());
        }

        #[test]
        fn dismisses_a_finding_that_waits_on_you_and_takes_it_back() {
            let t = words().kit.thread.review;
            let log = Log::default();
            let mut app = app();
            let cx = open(
                &mut app,
                shown(
                    findings(["fixed", "yours", "fixed"]),
                    FindingsReach::Stuck,
                    &log,
                ),
            );
            press(Role::Button, t.dismiss, cx);
            assert_eq!(
                last_change(&log),
                (FindingState::Yours, FindingState::Dismissed, None)
            );
            press(Role::Button, t.undo, cx);
            assert_eq!(
                last_change(&log),
                (FindingState::Dismissed, FindingState::Yours, None)
            );
            assert!(says(t.needs_call, cx));
        }

        #[test]
        fn in_a_pass_over_every_finding_each_can_be_told_or_fixed() {
            let t = words().kit.thread.review;
            let log = Log::default();
            let mut app = app();
            let cx = open(
                &mut app,
                shown(findings(["open", "open", "open"]), FindingsReach::All, &log),
            );
            let tell = all(Role::Button, t.say_what, cx);
            assert_eq!(tell.len(), 3);
            press_on(&tell[0], cx);
            type_words("do it the other way", cx);
            press(Role::Button, t.send, cx);
            assert_eq!(count(&log, FindingState::Told), 1);
            press(Role::Button, t.have_fixed, cx);
            assert_eq!(count(&log, FindingState::ToFix), 1);
        }

        #[test]
        fn skips_a_dismissal_reason_or_asks_for_one_before_saving() {
            let t = words().kit.thread.review;
            let log = Log::default();
            let mut app = app();
            let cx = open(
                &mut app,
                shown(
                    findings(["open", "open", "open"]),
                    FindingsReach::Stuck,
                    &log,
                ),
            );
            press(Role::Button, t.dismiss, cx);
            press(Role::Button, t.add_reason, cx);
            press(Role::Button, t.skip, cx);
            assert!(find(Role::TextInput, t.reason_placeholder, cx).is_none());
            press(Role::Button, t.add_reason, cx);
            type_words("   ", cx);
            press(Role::Button, t.save, cx);
            assert!(says(t.empty_reason, cx));
            assert_eq!(log.borrow().len(), 1);
            let reason = log.borrow().last().and_then(|(findings, _)| {
                findings
                    .iter()
                    .find(|f| f.state == FindingState::Dismissed)
                    .and_then(|f| f.reason.clone())
            });
            assert_eq!(reason, None);
        }
    }
}
