//! `setup/TaskPreviews`: what the settings of a task make, drawn as it will be seen: the plan as the thread shows it
//! ([`PlanPreview`]), a review's rounds ([`RoundsPreview`]), the pull request a task opens or the branch it pushes
//! ([`PullRequestPreview`], on [`PullRequestCard`]); the line under a setting that says which projects set it
//! otherwise ([`DiffersLine`]); and the row they stand in ([`SettingPreviews`]). Each a picture: nothing in one is
//! pressed.
//!
//! - A preview's buttons are a picture of buttons (`inert`, `aria-hidden` on the web). The kit's `Button` always says
//!   itself to assistive technology and nothing here can hide a part from it, so they are drawn on `Button`'s own
//!   module with no role.
//! - The seal's glyph (`ReviewSealGlyph`, `setup/ReviewSeal`) is the other half of the area's to port: [`seal_glyph`]
//!   stands in for it, the kit's seal drawn as the picture it is, until it lands.

use althar_kit::observe::ObservePart as _;
use althar_kit::{
    ActiveTheme as _, Appearance,
    css::{El, Module, el},
    foundations::{
        BrandMark, Icon, IconName, brands::Brand, picture::Picture, vocabulary::TaskEnd,
    },
    primitives::{
        CountdownRing, HoverCard, LinkButton, Model, ModelInfo, OpenWith, Problem, ProblemSize,
    },
    seal::{SealFacts, SealInk, SealStyle, seal_svg},
};
use althar_words::{Part, words};
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, InteractiveElement as _, IntoElement, ParentElement,
    RenderOnce, Role, SharedString, StatefulInteractiveElement as _, StyleRefinement, Styled,
    Window, div, prelude::FluentBuilder as _,
};
use serde::Deserialize;

static STYLES: Module = Module::new("setup/TaskPreviews/TaskPreviews.module.css");
static CARD: Module = Module::new("setup/TaskPreviews/PullRequestCard.module.css");
static SEAL: Module = Module::new("setup/ReviewSeal/ReviewSeal.module.css");
static BUTTON: Module = Module::new("primitives/Button/Button.module.css");

/// An id under `id`.
fn sub(id: &ElementId, part: impl Into<SharedString>) -> ElementId {
    ElementId::from((id.clone(), part.into()))
}

/// A picture of one of the kit's buttons: its look, with nothing to press and nothing said of it.
fn pictured_button(class: &'static str, label: &'static str) -> El {
    el(&BUTTON, class)
        .tag("button")
        .child(El::new().tag("span").text(label))
}

/// The seal small and round: `ReviewSealGlyph`, stood in for (the module's doc).
pub fn seal_glyph(facts: &SealFacts, size: f32, cx: &App) -> El {
    let ink = match cx.theme().appearance {
        Appearance::Light => SealInk::Light,
        Appearance::Dark => SealInk::Dark,
    };
    let glyph = el(&SEAL, "glyph")
        .tag("img")
        .style("width", format!("{size}px"))
        .style("height", format!("{size}px"));
    match seal_svg(SealStyle::Ring, facts, ink) {
        Ok(svg) => glyph.element(Picture::new(svg)),
        Err(_) => glyph,
    }
}

/// A screenshot the lead posted, in small: a page's head, two lines and a button. The web paints them as layers of
/// `.shot`'s background, each placed and sized, which the engine doesn't draw: the ground is its last layer, and each
/// of the others a bar of its colour placed over it.
fn shot() -> El {
    let bar = |ink: &str, left: &str, top: &str, width: &str, height: &str| {
        El::new()
            .tag("i")
            .style("position", "absolute")
            .style("left", left)
            .style("top", top)
            .style("width", width)
            .style("height", height)
            .style("background", ink)
    };
    el(&STYLES, "shot")
        .tag("span")
        .style("position", "relative")
        .style("background", "var(--n-1)")
        .child(bar("var(--n-4)", "8px", "8px", "38px", "5px"))
        .child(bar("var(--n-3)", "8px", "18px", "80px", "4px"))
        .child(bar("var(--n-3)", "8px", "26px", "64px", "4px"))
        .child(bar("var(--signal-dim)", "8px", "40px", "40px", "14px"))
}

/* ---- DiffersLine ---- */

/// A project that sets something otherwise, and what it sets.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct DifferingProject {
    pub id: SharedString,
    pub name: SharedString,
    pub value: SharedString,
}

/// How many projects are named on the line before it says how many more there are.
const NAMED: usize = 3;
const FIRST: usize = 2;

/// What a story's JSON gives the line beside its handler.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DiffersLineProps {
    pub projects: Vec<DifferingProject>,
    pub busy: bool,
    pub error: Option<SharedString>,
}

/// The line the projects that differ are said on: each named where there are few, the first with how many more
/// where there are many.
pub fn differs_line(projects: &[DifferingProject]) -> String {
    let t = &words().kit.setup.differs_line;
    if projects.len() <= NAMED {
        projects
            .iter()
            .map(|one| t.differs(&one.name, &one.value))
            .collect::<Vec<_>>()
            .join(" · ")
    } else {
        let names: Vec<&str> = projects[..FIRST]
            .iter()
            .map(|one| one.name.as_ref())
            .collect();
        t.many(&names, (projects.len() - FIRST) as f64)
    }
}

type Press = std::rc::Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// Under a setting of every project's: which projects set it otherwise, the whole list on hover, and a way to use
/// this one in all of them.
#[derive(IntoElement)]
pub struct DiffersLine {
    id: ElementId,
    props: DiffersLineProps,
    on_use_everywhere: Option<Press>,
}

impl DiffersLine {
    pub fn new(id: impl Into<ElementId>, props: DiffersLineProps) -> DiffersLine {
        DiffersLine {
            id: id.into(),
            props,
            on_use_everywhere: None,
        }
    }

    pub fn on_use_everywhere(
        mut self,
        on: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> DiffersLine {
        self.on_use_everywhere = Some(std::rc::Rc::new(on));
        self
    }

    /// All it says, as a control it is the note of is described by it (`aria-describedby` reads the note's text):
    /// the line, what went wrong, and its button's words.
    pub fn said(&self) -> String {
        let t = &words().kit.setup.differs_line;
        let DiffersLineProps {
            projects,
            busy,
            error,
        } = &self.props;
        if projects.is_empty() {
            return String::new();
        }
        let mut said = vec![differs_line(projects)];
        if let Some(error) = error.as_ref().filter(|_| !busy) {
            said.push(error.to_string());
        }
        if self.on_use_everywhere.is_some() {
            said.push(
                if *busy {
                    t.using
                } else if error.is_some() {
                    t.retry
                } else {
                    t.r#use
                }
                .to_string(),
            );
        }
        said.join(" ")
    }
}

impl RenderOnce for DiffersLine {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let t = &words().kit.setup.differs_line;
        let id = self.id;
        let DiffersLineProps {
            projects,
            busy,
            error,
        } = self.props;
        if projects.is_empty() {
            return div().into_any_element();
        }
        let line: SharedString = differs_line(&projects).into();
        // The card is named by all it holds, as the web's tooltip is by its content: each project's line, one after
        // another.
        let whole: SharedString = projects
            .iter()
            .map(|one| t.differs(&one.name, &one.value))
            .collect::<Vec<_>>()
            .join(" ")
            .into();
        let list_id = sub(&id, "list");
        let card = el(&STYLES, "list")
            .tag("ul")
            .on(div().id(list_id.clone()).role(Role::List))
            .observed()
            .children(projects.iter().enumerate().map(|(at, one)| {
                El::new()
                    .tag("li")
                    .on(div()
                        .id(ElementId::from((list_id.clone(), at.to_string())))
                        .role(Role::ListItem))
                    .observed()
                    .text(t.differs(&one.name, &one.value))
            }));
        let which_id = sub(&id, "which");
        let said = line.clone();
        // Focusable, so the whole list opens for the keyboard as for the pointer.
        let which = OpenWith(Box::new(move |opening| {
            (
                el(&STYLES, "which")
                    .tag("span")
                    .on(div()
                        .id(which_id)
                        .track_focus(&opening.focus.clone().tab_stop(true)))
                    .text(said)
                    .into_any_element(),
                true,
            )
        }));
        let failed = error.is_some();
        el(&STYLES, "differs")
            .tag("span")
            .element(HoverCard::new(sub(&id, "card"), which, card, whole).width(280.))
            // Its Try again stays the same button as Use this, so focus stays on it when a press fails.
            .when_some(error.filter(|_| !busy), |differs, error| {
                differs.element(Problem::new(sub(&id, "error"), error).size(ProblemSize::Default))
            })
            .when_some(self.on_use_everywhere, |differs, on| {
                let mut link = LinkButton::new(
                    sub(&id, "use"),
                    if busy {
                        t.using
                    } else if failed {
                        t.retry
                    } else {
                        t.r#use
                    },
                );
                link = link.busy(busy);
                if !busy {
                    link = link.on_click(move |event, window, cx| on(event, window, cx));
                }
                differs.child(el(&STYLES, "use").styling(link))
            })
            .into_any_element()
    }
}

/* ---- PlanPreview ---- */

/// The longest a plan waits before it starts, in seconds: the ring's whole turn.
const LONGEST: f32 = 60.;

/// A step of the plan shown, and who runs it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct PlanPreviewStep {
    pub id: SharedString,
    pub label: SharedString,
    #[serde(default)]
    pub who: Option<ModelInfo>,
}

/// The plan a preview shows.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct PlanPreviewSample {
    pub task: SharedString,
    pub title: SharedString,
    pub steps: Vec<PlanPreviewStep>,
}

/// What a story's JSON gives it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct PlanPreviewProps {
    /// How long a plan waits before it starts, in seconds; 0 where it starts at once.
    pub countdown: f32,
    pub sample: PlanPreviewSample,
}

/// A plan as the thread shows it, counting down to its start.
#[derive(IntoElement)]
pub struct PlanPreview {
    id: ElementId,
    props: PlanPreviewProps,
    style: StyleRefinement,
}

impl PlanPreview {
    pub fn new(id: impl Into<ElementId>, props: PlanPreviewProps) -> PlanPreview {
        PlanPreview {
            id: id.into(),
            props,
            style: StyleRefinement::default(),
        }
    }
}

impl Styled for PlanPreview {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for PlanPreview {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let t = &words().kit.setup.plan_preview;
        let id = self.id;
        let PlanPreviewProps { countdown, sample } = self.props;
        let started = countdown == 0.;
        let left = (countdown / LONGEST).min(1.);
        let gone =
            |class: &'static str, with_gone: &'static str| if started { with_gone } else { class };
        el(&STYLES, "card")
            .tag("figure")
            .on(div().id(id.clone()).role(Role::Figure).aria_label(t.label))
            .observed()
            .refine(&self.style)
            .child(
                el(&STYLES, "head")
                    .child(el(&STYLES, "kicker").tag("span").text(t.task(&sample.task)))
                    .child(el(&STYLES, "title").tag("span").text(sample.title)),
            )
            .child(
                el(&STYLES, "steps")
                    .tag("ol")
                    .on(div().id(sub(&id, "steps")).role(Role::List))
                    .observed()
                    .children(sample.steps.into_iter().enumerate().map(|(at, step)| {
                        el(&STYLES, "step")
                            .tag("li")
                            .on(div()
                                .id(sub(&id, format!("step-{}", step.id)))
                                .role(Role::ListItem))
                            .observed()
                            .child(el(&STYLES, "n").tag("span").text((at + 1).to_string()))
                            .child(el(&STYLES, "label").tag("span").text(step.label))
                            .child(el(&STYLES, "who").tag("span").when_some(
                                step.who,
                                |who, model| {
                                    who.element(Model::new(
                                        sub(&id, format!("who-{}", step.id)),
                                        model,
                                    ))
                                },
                            ))
                    })),
            )
            .child(
                el(&STYLES, "foot")
                    .child(el(&STYLES, "room").tag("span"))
                    .child(
                        el(&STYLES, if started { "gone" } else { "" })
                            .styling(CountdownRing::new(sub(&id, "ring"), left)),
                    )
                    .child(el(&STYLES, "when").tag("span").text(if started {
                        t.started.to_owned()
                    } else {
                        t.starts_in(countdown as f64)
                    }))
                    // A picture of the buttons: never pressed or focused, and there still once it has started,
                    // unseen, to hold the foot's shape.
                    .child(
                        el(&STYLES, gone("actions", "actions gone"))
                            .tag("span")
                            .child(pictured_button("button quiet", t.hold))
                            .child(pictured_button("button default", t.start_now)),
                    )
                    .child(
                        el(&STYLES, gone("bar", "bar gone"))
                            .tag("i")
                            .style("--left", left.to_string())
                            // `transform: scaleX(var(--left))` from its left: the engine scales no single axis,
                            // so the bar is as wide as it would be drawn, and its width eases as its scale does.
                            .style("transform", "none")
                            .style("width", format!("{}%", left * 100.))
                            .style("transition", "width var(--slow) var(--ease)")
                            // Named as the web's motion names it, by its class.
                            .on(div().id((id.clone(), "bar")))
                            .finish(|bar| bar.part("bar").into_any_element()),
                    ),
            )
    }
}

/* ---- RoundsPreview ---- */

/// What happens when a review's rounds run out with findings open.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RoundsOut {
    Ask,
    Settled,
}

/// What a story's JSON gives it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct RoundsPreviewProps {
    /// How many rounds a review may take.
    pub rounds: u32,
    pub out: RoundsOut,
    pub facts: SealFacts,
}

/// A review's rounds: a seal for each it may take, then what happens once they run out.
#[derive(IntoElement)]
pub struct RoundsPreview {
    id: ElementId,
    props: RoundsPreviewProps,
    style: StyleRefinement,
}

impl RoundsPreview {
    pub fn new(id: impl Into<ElementId>, props: RoundsPreviewProps) -> RoundsPreview {
        RoundsPreview {
            id: id.into(),
            props,
            style: StyleRefinement::default(),
        }
    }
}

impl Styled for RoundsPreview {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for RoundsPreview {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &words().kit.setup.rounds_preview;
        let RoundsPreviewProps { rounds, out, facts } = self.props;
        let asks = out == RoundsOut::Ask;
        el(&STYLES, "card")
            .tag("figure")
            .on(div().id(self.id).role(Role::Figure).aria_label(t.label))
            .observed()
            .refine(&self.style)
            .child(
                el(&STYLES, "reviewHead")
                    .child(el(&STYLES, "reviewTitle").tag("span").text(t.title))
                    .child(el(&STYLES, "upTo").tag("span").text(t.up_to(rounds as f64))),
            )
            .child(
                el(&STYLES, "rounds")
                    .child(
                        el(&STYLES, "seals")
                            .tag("span")
                            .children((0..rounds).map(|at| {
                                el(&STYLES, if at > 0 { "seal later" } else { "seal" })
                                    .tag("span")
                                    .child(seal_glyph(
                                        &SealFacts {
                                            passes: at + 1,
                                            ..facts.clone()
                                        },
                                        34.,
                                        cx,
                                    ))
                            })),
                    )
                    .child(
                        el(&STYLES, "then")
                            .tag("span")
                            .child(
                                El::new()
                                    .tag("svg")
                                    .styling(Icon::new(IconName::Arrow).size(12.)),
                            )
                            .child(
                                el(&STYLES, if asks { "asks" } else { "" })
                                    .tag("span")
                                    .text(match out {
                                        RoundsOut::Ask => t.out.ask,
                                        RoundsOut::Settled => t.out.settled,
                                    }),
                            ),
                    ),
            )
    }
}

/* ---- PullRequestCard ---- */

/// A pull request as its host shows one: how it stands, its title and number, and what it holds.
#[derive(IntoElement)]
pub struct PullRequestCard {
    id: ElementId,
    label: SharedString,
    title: SharedString,
    number: SharedString,
    state: Option<AnyElement>,
    children: Vec<AnyElement>,
    style: StyleRefinement,
}

impl PullRequestCard {
    pub fn new(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        title: impl Into<SharedString>,
        number: impl Into<SharedString>,
    ) -> PullRequestCard {
        PullRequestCard {
            id: id.into(),
            label: label.into(),
            title: title.into(),
            number: number.into(),
            state: None,
            children: Vec::new(),
            style: StyleRefinement::default(),
        }
    }

    pub fn state(mut self, state: impl IntoElement) -> PullRequestCard {
        self.state = Some(state.into_any_element());
        self
    }
}

impl ParentElement for PullRequestCard {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl Styled for PullRequestCard {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for PullRequestCard {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let mut card = el(&CARD, "pullRequest")
            .tag("figure")
            .on(div().id(self.id).role(Role::Figure).aria_label(self.label))
            .observed()
            .refine(&self.style)
            .child(
                el(&CARD, "head")
                    .when_some(self.state, |head, state| head.element(state))
                    .child(
                        el(&CARD, "name")
                            .tag("span")
                            .child(el(&CARD, "title").tag("span").text(self.title))
                            .text(" ")
                            .child(el(&CARD, "number").tag("span").text(self.number)),
                    ),
            );
        for child in self.children {
            card = card.element(child);
        }
        card
    }
}

/* ---- PullRequestPreview ---- */

/// Where an issue stands as its task goes, as the preview shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreviewIssueStatus {
    Todo,
    Progress,
    Review,
}

impl PreviewIssueStatus {
    /// How much of its mark is filled.
    fn filled(self) -> f32 {
        match self {
            PreviewIssueStatus::Todo => 0.,
            PreviewIssueStatus::Progress => 0.5,
            PreviewIssueStatus::Review => 0.75,
        }
    }
}

/// Where the issue stands once the task ends as `end`, where issues move along with their tasks.
pub fn status_of(end: TaskEnd, issues: bool) -> PreviewIssueStatus {
    match end {
        _ if !issues => PreviewIssueStatus::Todo,
        TaskEnd::ReadyPr => PreviewIssueStatus::Review,
        _ => PreviewIssueStatus::Progress,
    }
}

/// The issue a pull request closes, on its tracker.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct PreviewIssue {
    pub key: SharedString,
    pub tracker: Brand,
}

/// The pull request a preview shows, and the branch it pushes.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct PullRequestPreviewSample {
    pub title: SharedString,
    pub number: SharedString,
    pub author: SharedString,
    pub commits: u32,
    pub base: SharedString,
    pub branch: SharedString,
    pub body: SharedString,
    pub pushed: SharedString,
    #[serde(default)]
    pub issue: Option<PreviewIssue>,
    pub facts: SealFacts,
}

/// What a story's JSON gives it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct PullRequestPreviewProps {
    pub end: TaskEnd,
    pub screenshots: bool,
    pub issues: bool,
    pub seal: bool,
    pub sample: PullRequestPreviewSample,
}

/// How a task ends, drawn: the pull request it opens, the branch it pushes, or nothing where its work stays here.
#[derive(IntoElement)]
pub struct PullRequestPreview {
    id: ElementId,
    props: PullRequestPreviewProps,
    style: StyleRefinement,
}

impl PullRequestPreview {
    pub fn new(id: impl Into<ElementId>, props: PullRequestPreviewProps) -> PullRequestPreview {
        PullRequestPreview {
            id: id.into(),
            props,
            style: StyleRefinement::default(),
        }
    }
}

impl Styled for PullRequestPreview {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// A sentence's parts, in the order the words put them: its words, and each element where its place is.
fn in_order(line: El, parts: Vec<Part<El>>) -> El {
    parts.into_iter().fold(line, |line, part| match part {
        Part::Words(words) => line.text(words.into_owned()),
        Part::Item(item) => line.child(item),
    })
}

/// A branch or a commit, as code.
fn reference(name: SharedString) -> El {
    el(&STYLES, "ref").tag("code").text(name)
}

/// The issue's mark, as its tracker draws where it stands: a ring, filled as far as it has come.
fn status_mark(status: PreviewIssueStatus) -> El {
    let inner = 2.5_f32;
    let round = 2. * std::f32::consts::PI * inner;
    let svg = format!(
        concat!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="12" height="12" viewBox="0 0 12 12">"#,
            r#"<circle cx="6" cy="6" r="5" fill="none" stroke="currentColor" stroke-width="1.3"/>"#,
            r#"<circle cx="6" cy="6" r="{inner}" fill="none" stroke="currentColor" stroke-width="{width}" "#,
            r#"stroke-dasharray="{dash} {round}" transform="rotate(-90 6 6)"/></svg>"#
        ),
        inner = inner,
        width = inner * 2.,
        dash = round * status.filled(),
        round = round,
    );
    el(&STYLES, "statusMark")
        .tag("svg")
        .style("width", "12px")
        .style("height", "12px")
        .element(Picture::new(svg))
}

impl RenderOnce for PullRequestPreview {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &words().kit.setup.pull_request_preview;
        let id = self.id;
        let PullRequestPreviewProps {
            end,
            screenshots,
            issues,
            seal,
            sample,
        } = self.props;
        match end {
            TaskEnd::KeepHere => return div().into_any_element(),
            TaskEnd::PushOnly => {
                return el(&STYLES, "pushed")
                    .tag("figure")
                    .on(div().id(id).role(Role::Figure).aria_label(t.branch))
                    .observed()
                    .refine(&self.style)
                    .child(
                        El::new()
                            .tag("svg")
                            .styling(Icon::new(IconName::Branch).size(14.)),
                    )
                    .child(in_order(
                        el(&STYLES, "pushedWords").tag("span"),
                        t.pushed(reference(sample.branch), &sample.pushed),
                    ))
                    .child(
                        El::new()
                            .tag("span")
                            .child(pictured_button("button default small", t.compare)),
                    )
                    .into_any_element();
            }
            TaskEnd::DraftPr | TaskEnd::ReadyPr => {}
        }
        let draft = end == TaskEnd::DraftPr;
        let status = status_of(end, issues);
        let state = el(&STYLES, if draft { "state" } else { "state stateOpen" })
            .tag("span")
            .child(
                El::new()
                    .tag("svg")
                    .styling(Icon::new(IconName::Pr).size(11.)),
            )
            .text(if draft { t.draft } else { t.open });
        let body = el(&STYLES, "body")
            .child(in_order(
                el(&STYLES, "refs").tag("span"),
                t.wants(
                    &sample.author,
                    sample.commits as f64,
                    reference(sample.base),
                    reference(sample.branch),
                ),
            ))
            .child(
                el(&STYLES, "text")
                    .tag("p")
                    // `.sealIn` floats right, which the engine doesn't lay out: the seal is placed at the
                    // paragraph's top right corner instead, the words keep clear of it (its 58px and its 12px
                    // margin) and the paragraph holds it whole (its 58px and the 6px under it), as a flex item
                    // holds its float. That is the web's for as long as the words end beside the seal, in four
                    // lines or fewer; a longer body's later lines would run under it on the web, and don't here.
                    .when(seal, |text| {
                        text.style("position", "relative")
                            .style("padding-right", "70px")
                            .style("min-height", "64px")
                            .child(
                                seal_glyph(&sample.facts, 58., cx)
                                    .class(&STYLES, "sealIn")
                                    .style("position", "absolute")
                                    .style("top", "0")
                                    .style("right", "0"),
                            )
                    })
                    .text(sample.body),
            )
            .when(screenshots, |body| {
                body.child(
                    el(&STYLES, "shots")
                        .tag("span")
                        .on(div()
                            .id(sub(&id, "shots"))
                            .role(Role::Image)
                            .aria_label(t.screenshots))
                        .observed()
                        .child(shot())
                        .child(shot()),
                )
            })
            .when_some(sample.issue, |body, issue| {
                body.child(
                    el(&STYLES, "issue")
                        .tag("span")
                        .element(BrandMark::new(issue.tracker).size(13.))
                        .child(el(&STYLES, "issueKey").tag("span").text(issue.key))
                        .child(
                            el(&STYLES, "status")
                                .tag("span")
                                .child(status_mark(status))
                                .text(match status {
                                    PreviewIssueStatus::Todo => t.status.todo,
                                    PreviewIssueStatus::Progress => t.status.progress,
                                    PreviewIssueStatus::Review => t.status.review,
                                }),
                        ),
                )
            });
        let mut card =
            PullRequestCard::new(id, t.pull_request, sample.title, sample.number).state(state);
        card.style = self.style;
        card.child(body).into_any_element()
    }
}

/* ---- SettingPreviews ---- */

/// What settings make, drawn as it will be seen: side by side where there is room, one under another where not.
#[derive(IntoElement, Default)]
pub struct SettingPreviews {
    children: Vec<AnyElement>,
}

impl SettingPreviews {
    pub fn new() -> SettingPreviews {
        SettingPreviews::default()
    }
}

impl ParentElement for SettingPreviews {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for SettingPreviews {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        // `grid-template-columns: repeat(auto-fit, minmax(min(100%, 300px), 1fr))`, which the engine's grid doesn't
        // lay out: as many columns of 300px or more as fit, each as wide as the others. Said as a row that wraps,
        // each preview 300px at least and growing alike, which is the same for the two previews a page shows side by
        // side (a last row with fewer than the others would grow wider than the grid's columns).
        let mut previews = el(&STYLES, "previews")
            .style("display", "flex")
            .style("flex-wrap", "wrap");
        for child in self.children {
            previews = previews.element(
                div()
                    .flex_grow(1.)
                    .flex_shrink(1.)
                    .flex_basis(gpui_kit::px(300.))
                    .min_w_0()
                    .child(child),
            );
        }
        previews
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(name: &str, value: &str) -> DifferingProject {
        DifferingProject {
            id: name.to_owned().into(),
            name: name.to_owned().into(),
            value: value.to_owned().into(),
        }
    }

    #[test]
    fn a_few_projects_are_each_named_and_many_are_counted() {
        let few = [project("Kestrel", "a draft"), project("Halyard", "ready")];
        let line = differs_line(&few);
        assert!(line.contains("Kestrel") && line.contains("Halyard") && line.contains(" · "));
        let many: Vec<_> = ["A", "B", "C", "D", "E"]
            .iter()
            .map(|name| project(name, "ready"))
            .collect();
        let line = differs_line(&many);
        assert!(line.contains('A') && line.contains('B') && !line.contains('E'));
    }

    #[test]
    fn an_issue_moves_only_where_issues_move_along() {
        assert_eq!(status_of(TaskEnd::DraftPr, false), PreviewIssueStatus::Todo);
        assert_eq!(
            status_of(TaskEnd::DraftPr, true),
            PreviewIssueStatus::Progress
        );
        assert_eq!(
            status_of(TaskEnd::ReadyPr, true),
            PreviewIssueStatus::Review
        );
    }
}
