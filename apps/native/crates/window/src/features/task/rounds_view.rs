//! A task's thread in rounds, as the kit draws them (the renderer's `features/task/thread/TaskThread.tsx`): each ask,
//! then its lead's acknowledgement, the line of its work and its result, with what its report showed; what the
//! coordinator passed on; a reviewer in its own voice; what Althar says. What the person said, what came from outside,
//! questions, runs and the rest are drawn as every thread draws them (`shared::thread::view`).

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use althar_contract::{
    HomeEventStepResult, HomeEventStepResultVerdict, NoticeItemContentSeverity,
    NoticeItemContentStep, NoticeItemContentStepBy, NoticeItemContentStepKind,
};
use althar_kit::css::{El, Module, el};
use althar_kit::dom::Rhythm;
use althar_kit::foundations::{IconName, Verdict as KitVerdict};
use althar_kit::primitives::{LinkButton, ModelInfo as KitModel, Provide};
use althar_kit_reads::checked::{Checked, CheckedProps};
use althar_kit_reads::markdown::Markdown;
use althar_kit_thread::althar_line::AltharLine;
use althar_kit_thread::furniture::ThreadDivider;
use althar_kit_thread::gallery::shot_name;
use althar_kit_thread::part::{Held, IntoEl, Landing, has_opened, lazy};
use althar_kit_thread::relayed::Relayed;
use althar_kit_thread::review_line::{ReviewLine, ReviewLineProps};
use althar_kit_thread::reviewer::{Reviewer, ReviewerFinding, ReviewerProps};
use althar_kit_thread::round::Round as KitRound;
use althar_kit_thread::started_task::StartedTask;
use althar_kit_thread::virtual_blocks::{Block as KitBlock, Ending};
use althar_kit_thread::work_line::{WorkLine, WorkNote, WorkSaid, WorkShots};
use althar_kit_thread::work_step::{Tone, WorkStep as StepRow};
use althar_words::{Part as WordPart, words};
use gpui_kit::{App, IntoElement, Role, SharedString, Window, div, prelude::*};

use super::helper_work::{HelperWork, LineKind, Shows};
use super::outcome::Outcome;
use super::review_outcomes::ReviewOutcomes;
use crate::shared::cards::issue_view::change_card;
use crate::shared::code::view::NamedIn;
use crate::shared::items::handed::{Handed, PartHanded, handed_by};
use crate::shared::thread::blocks::Block;
use crate::shared::thread::cards_view;
use crate::shared::thread::evidence::{EvidencePiece, Form, GalleryShot, pieces_of, shots_of};
use crate::shared::thread::kit;
use crate::shared::thread::lines::fold_lines::Foldable;
use crate::shared::thread::parts::Part;
use crate::shared::thread::rounds::{
    AltharLine as Said1, Report, Round, RoundBlock, Said, Verdict, WorkStep, with_at_work,
    without_shot_list,
};
use crate::shared::thread::rows::Times;
use crate::shared::thread::turn_time::{duration, line_of};
use crate::shared::thread::view::{
    Draws, OnAct, ThreadAct, UNDER_ARTIFACT, ending_of, id_of, said_words,
};
use crate::shared::thread::r#virtual::{preview_of, said_in, stop_in};
use crate::styles;

static STYLES: Module = styles::module("renderer/features/task/thread/TaskThread.module.css");
static HELPER: Module = styles::module("renderer/features/task/thread/HelperWork.module.css");
/// The margins under a failed turn (ThreadBlocks.module.css, `.failed`) and a helper's work (HelperWork.module.css,
/// `.work`), in px.
const UNDER_FAILED: f32 = 4.;
const UNDER_HELPER: f32 = 8.;

/// A review running now, by who and for how long.
#[derive(Clone)]
pub struct Reviewing {
    pub model: KitModel,
    pub took: String,
}

/// The review the person was taken to from elsewhere on the task's screen, by its block, and how many times: its line opens.
pub type Revealed = Rc<RefCell<Option<(String, usize)>>>;

/// A task's rounds, and what is read once through all of them, drawn or not.
#[derive(Clone)]
pub struct Rounds {
    /// Each held by all that were made with it, so a word that comes in makes one again.
    pub blocks: Vec<Rc<RoundBlock>>,
    pub draws: Rc<Draws>,
    /// Steps of the work kept together or dropped since, and changes with a pull request: neither offers its way.
    pub settled_steps: Rc<HashSet<String>>,
    pub shipped: Rc<HashSet<String>>,
    /// The task is settled: no step of its work offers anything.
    pub over: bool,
    /// The helpers whose work is open under their rows.
    helpers: HelperWork,
    /// What became of each review's findings.
    outcomes: ReviewOutcomes,
    revealed: Revealed,
    /// The names of its pictures an earlier round showed already, by round: a later report's retakes are shown small.
    retakes: Rc<HashMap<String, HashSet<String>>>,
    /// The thread's last round, turn or wait.
    last: Option<Rc<str>>,
    /// What the person said that the failed last round took and holds for them.
    on_failed: Rc<HashSet<String>>,
    /// A task its lead started, by its thread and title, as the board stands; none before the board is read.
    started: Option<Started>,
    /// The latest handoff's report, by its id, and every picture as it stands now, which its round shows in place of its
    /// own; the rounds before keep theirs.
    gallery: Option<Rc<(String, Vec<GalleryShot>)>>,
}

/// A block of a task's rounds, to be told from another it may be drawn as, all else that they are drawn from being the same.
pub struct DrawnBlock {
    block: Rc<RoundBlock>,
    last: Option<Rc<str>>,
    on_failed: Rc<HashSet<String>>,
    retakes: Rc<HashMap<String, HashSet<String>>>,
    settled_steps: Rc<HashSet<String>>,
    shipped: Rc<HashSet<String>>,
    over: bool,
}

impl PartialEq for DrawnBlock {
    fn eq(&self, other: &DrawnBlock) -> bool {
        (Rc::ptr_eq(&self.block, &other.block) || self.block == other.block)
            && self.last == other.last
            && self.on_failed == other.on_failed
            && self.retakes == other.retakes
            && self.settled_steps == other.settled_steps
            && self.shipped == other.shipped
            && self.over == other.over
    }
}

/// Draws a task the lead started, by its thread and title.
pub type Started = Rc<dyn Fn(&str, &str) -> StartedTask>;

/// What a report showed, as pictures to see large, and runs and notes as what it checked.
struct ShownBy {
    shots: Vec<GalleryShot>,
    pieces: Vec<EvidencePiece>,
    unverified: Vec<String>,
}

fn shown_by(report: &Report) -> ShownBy {
    let pieces = pieces_of(&report.id, &report.result.evidence);
    let shots = pieces
        .iter()
        .filter_map(|piece| match &piece.form {
            Form::Picture { shot } => Some(GalleryShot {
                shot: shot.clone(),
                id: piece.id.clone(),
                caption: piece.caption.clone(),
            }),
            _ => None,
        })
        .collect();
    ShownBy {
        shots,
        pieces,
        unverified: report.result.unverified.clone().unwrap_or_default(),
    }
}

/// What a picture of a report goes by: one taken again later is the same view.
fn name_of(shot: &GalleryShot) -> String {
    shot_name(&shot.caption).unwrap_or_else(|| shot.id.clone())
}

impl Rounds {
    pub fn new(
        blocks: Vec<RoundBlock>,
        draws: Rc<Draws>,
        settled_steps: HashSet<String>,
        shipped: HashSet<String>,
        over: bool,
        helpers: HelperWork,
        outcomes: ReviewOutcomes,
    ) -> Rounds {
        let last_at = blocks.iter().rposition(|block| {
            matches!(
                block,
                RoundBlock::Round(_) | RoundBlock::Block(Block::Waiting(_))
            )
        });
        let mut on_failed = HashSet::new();
        if let Some(at) = last_at
            && blocks[at]
                .as_round()
                .is_some_and(|round| round.failed.is_some())
            && draws.retryable
            && draws.ways_out
        {
            for block in blocks[..at].iter().rev() {
                match block {
                    RoundBlock::Round(_) => break,
                    RoundBlock::Block(Block::You(you)) => {
                        on_failed.insert(you.id.clone());
                    }
                    _ => {}
                }
            }
        }
        let mut seen: HashSet<String> = HashSet::new();
        let mut retakes = HashMap::new();
        let mut note = |round: &Round| {
            let names: Vec<String> = round
                .report
                .iter()
                .flat_map(|report| shown_by(report).shots)
                .map(|shot| name_of(&shot))
                .collect();
            let again: HashSet<String> = names
                .iter()
                .filter(|name| seen.contains(*name))
                .cloned()
                .collect();
            if !again.is_empty() {
                retakes.insert(round.id.clone(), again);
            }
            seen.extend(names);
        };
        for block in &blocks {
            match block {
                RoundBlock::Round(round) => note(round),
                RoundBlock::Verdict(verdict) => {
                    if let Some(settle) = &verdict.settle {
                        note(settle);
                    }
                }
                _ => {}
            }
        }
        Rounds {
            last: last_at.map(|at| blocks[at].id().into()),
            blocks: blocks.into_iter().map(Rc::new).collect(),
            draws,
            settled_steps: Rc::new(settled_steps),
            shipped: Rc::new(shipped),
            over,
            started: None,
            gallery: None,
            helpers,
            outcomes,
            revealed: Revealed::default(),
            retakes: Rc::new(retakes),
            on_failed: Rc::new(on_failed),
        }
    }

    /// The same with the round at work as it is now, which only its words tell from how it was, and where it stands; none
    /// where it isn't one of them. What is read once through them all reads no words.
    pub fn with(&self, round: Box<Round>) -> Option<(usize, Rounds)> {
        let (at, blocks) = with_at_work(&self.blocks, round)?;
        let next = Rounds {
            blocks,
            ..self.clone()
        };
        Some((at, next))
    }

    /// The review whose line opens, as the person is taken to it.
    pub fn revealing(mut self, revealed: Revealed) -> Rounds {
        self.revealed = revealed;
        self
    }

    /// Each block to the rest of the window: its key, the navigator's stop where the person said it, and its items.
    pub fn keys(&self) -> Vec<KitBlock> {
        (0..self.blocks.len()).map(|at| self.key(at)).collect()
    }

    /// The block at `at` to the rest of the window.
    pub fn key(&self, at: usize) -> KitBlock {
        let block = &self.blocks[at];
        KitBlock {
            key: block.id().to_owned().into(),
            stop: match &**block {
                RoundBlock::Block(block) => stop_in(block, || self.reply_at(at + 1))
                    .map(|stop| (stop.prompt.into(), stop.reply.into())),
                _ => None,
            },
            items: items_in(block).into_iter().map(Into::into).collect(),
        }
    }

    /// The start of what the block at `at` answered a message with: a turn's words, or a round's result or acknowledgement.
    fn reply_at(&self, at: usize) -> String {
        match self.blocks.get(at).map(Rc::as_ref) {
            Some(RoundBlock::Block(block)) => said_in(block),
            Some(other) => (other.as_round())
                .and_then(|round| {
                    (round.result.as_ref())
                        .or(round.ack.as_ref())
                        .or(round.writing.as_ref())
                })
                .map(|said| preview_of(&said.text))
                .unwrap_or_default(),
            None => String::new(),
        }
    }

    /// The block at `at` and what it is drawn from of what is read once through them all, without the others.
    pub fn block(&self, at: usize) -> Option<DrawnBlock> {
        Some(DrawnBlock {
            block: self.blocks.get(at)?.clone(),
            last: self.last.clone(),
            on_failed: self.on_failed.clone(),
            retakes: self.retakes.clone(),
            settled_steps: self.settled_steps.clone(),
            shipped: self.shipped.clone(),
            over: self.over,
        })
    }

    /// What the block at `at` says of the time as it is drawn at `tick`.
    pub fn times(&self, at: usize, tick: i64) -> Times {
        let of = |round: &Round| self.draws.times_of(round.parts.iter().chain(&round.drawn));
        match self.blocks.get(at).map(Rc::as_ref) {
            Some(RoundBlock::Block(block)) => self.draws.times(block, tick),
            Some(RoundBlock::Round(round)) => of(round),
            Some(RoundBlock::Verdict(verdict)) => {
                (verdict.settle.as_deref()).map_or_else(Times::default, of)
            }
            // A task its lead started counts down.
            Some(RoundBlock::Althar(line)) if line.task.is_some() => Times::each(tick),
            _ => Times::default(),
        }
    }

    /// How the block at `at` ends, which the next is spaced against.
    pub fn ending(&self, at: usize) -> Ending {
        match self.blocks.get(at).map(Rc::as_ref) {
            Some(RoundBlock::Block(block)) => ending_of(block),
            Some(RoundBlock::Round(round)) => {
                let actions = !round.live && round.result.as_ref().or(round.ack.as_ref()).is_some();
                Ending {
                    rhythm: (is_line_alone(round)).then_some(Rhythm::Fold),
                    actions,
                    // Its failure, or else what it drew, is its last part where no actions follow it.
                    under: match (&round.failed, round.drawn.last()) {
                        _ if actions => 0.,
                        (Some(_), _) => UNDER_FAILED,
                        (None, Some(Part::Artifact { .. })) => UNDER_ARTIFACT,
                        (None, _) => 0.,
                    },
                }
            }
            Some(RoundBlock::Verdict(_)) => Ending {
                rhythm: Some(Rhythm::Line),
                ..Ending::default()
            },
            Some(RoundBlock::WorkStep { step, .. }) => Ending {
                rhythm: Some(Rhythm::Fold),
                under: match self.helper_shown(step) {
                    Some(_) => UNDER_HELPER,
                    None => 0.,
                },
                ..Ending::default()
            },
            _ => Ending::default(),
        }
    }

    /// What is under a helper's row while it is open.
    fn helper_shown(&self, step: &NoticeItemContentStep) -> Option<Shows> {
        let helper = step.thread.as_deref().filter(|_| is_helper(step));
        helper.and_then(|thread| self.helpers.shows(thread))
    }

    /// Draws the block at `at`.
    pub fn draw(self: &Rc<Self>, at: usize, window: &mut Window, cx: &mut App) -> Vec<Held> {
        let Some(block) = self.blocks.get(at) else {
            return Vec::new();
        };
        let draws = &self.draws;
        match &**block {
            RoundBlock::Block(Block::Waiting(waiting)) => {
                let agent = draws
                    .session
                    .as_ref()
                    .map(|session| session.agent_id.clone());
                let round = self
                    .round_of(&waiting.id, agent.as_deref(), None)
                    .held([Held::El(draws.waiting(waiting))]);
                vec![Held::part(round, window, cx)]
            }
            RoundBlock::Block(block) => {
                let on_failed =
                    matches!(block, Block::You(you) if self.on_failed.contains(&you.id));
                draws.block(block, false, on_failed, window, cx)
            }
            RoundBlock::Round(round) => self.round(round, window, cx),
            RoundBlock::Relayed { id, title, body } => vec![Held::part(
                Relayed::new(id_of("relayed", id), body.clone()).title(title.clone()),
                window,
                cx,
            )],
            RoundBlock::Althar(line) => vec![self.althar(line, window, cx)],
            RoundBlock::Folder { id, text } => vec![Held::part(
                ThreadDivider::said(id_of("folder", id), IconName::Folder, text.clone()),
                window,
                cx,
            )],
            RoundBlock::WorkStep { id, step } => {
                let work = self.helper_shown(step);
                let mut held = vec![self.work_step(id, step, window, cx)];
                held.extend(work.map(|work| Held::El(helper_work(id, &work))));
                held
            }
            RoundBlock::Verdict(verdict) => vec![self.verdict(verdict, window, cx)],
            RoundBlock::Published { result, id, .. } => {
                vec![Held::El(published(id, result, window, cx))]
            }
        }
    }

    fn round_of(&self, id: &str, agent_id: Option<&str>, model: Option<&str>) -> KitRound {
        let round = KitRound::new(
            id_of("round", id),
            kit::model(&self.draws.model_of(agent_id, model)),
        );
        match &self.draws.signed {
            Some(voice) => round.signed(
                voice.clone(),
                crate::shared::thread::view::althar_mark("signed"),
            ),
            None => round,
        }
    }

    /// The latest handoff shows all of the task's pictures as they stand.
    pub fn collected(mut self, made: Outcome) -> Rounds {
        let shots = made.shots.into_iter().map(|shot| GalleryShot {
            shot: shot.shot,
            id: shot.id,
            caption: shot.caption,
        });
        self.gallery = (made.latest).map(|report| Rc::new((report, shots.collect())));
        self
    }

    /// Shows the tasks its lead started as the board stands.
    pub fn starting(mut self, started: Option<Started>) -> Rounds {
        self.started = started;
        self
    }

    /// Something Althar says; a task its lead started, as it stands, or by its title until that is read, which opens it.
    fn althar(&self, line: &Said1, window: &mut Window, cx: &mut App) -> Held {
        let Some((thread_id, title)) = &line.task else {
            return self.draws.notice_line(
                &line.id,
                &line.text,
                line.tone,
                line.links.as_deref(),
                line.details.as_deref(),
                line.logs.as_deref(),
                window,
                cx,
            );
        };
        if let Some(started) = &self.started {
            return Held::part(started(thread_id, title), window, cx);
        }
        let press = self.draws.act(ThreadAct::OpenTask(thread_id.clone()));
        let open = LinkButton::new(id_of("started", &line.id), title.clone())
            .on_click(move |_, window, cx| press(window, cx));
        let parts = words().app.task.task_thread.started(open);
        Held::part(
            AltharLine::new(id_of("line", &line.id), move |line| {
                parts.into_iter().fold(line, |line, part| match part {
                    WordPart::Words(words) => line.text(words.into_owned()),
                    WordPart::Item(open) => line.inline(open),
                })
            }),
            window,
            cx,
        )
    }

    /// One step of a round's work, as its header opens to it.
    fn step(&self, step: &WorkStep, window: &mut Window, cx: &mut App) -> Vec<Held> {
        match step {
            WorkStep::Aside { id: _, text } => {
                vec![Held::part(WorkNote::new(text.clone()), window, cx)]
            }
            WorkStep::Part(Part::Message(message)) => vec![Held::part(
                WorkSaid::new(id_of("work-said", &message.id), message.text.clone()),
                window,
                cx,
            )],
            WorkStep::Part(part) => {
                let mut held = self.draws.part(part, window, cx);
                // What it looked at as it worked: small, under the step that read it, never with what it says.
                if let Part::Tool(tool) = part
                    && !tool.pictures.is_empty()
                {
                    let looked = handed_by(
                        &[PartHanded {
                            id: tool.id.clone(),
                            pictures: tool.pictures.clone(),
                            files: Vec::new(),
                            undone: false,
                            target: None,
                        }],
                        self.draws.worktree.as_deref(),
                    );
                    held.push(Held::part(
                        WorkShots::new(
                            id_of("work-shots", &tool.id),
                            looked
                                .pictures
                                .iter()
                                .map(|shot| althar_kit_thread::work_line::WorkShot {
                                    id: shot.id.clone().into(),
                                    image: kit::image(shot),
                                })
                                .collect(),
                        ),
                        window,
                        cx,
                    ));
                }
                held
            }
        }
    }

    /// What it says, then what it shows and hands back, each a part of the round: its own pictures large.
    fn said(&self, one: &Said, text: String, showing: Vec<Held>) -> Vec<Held> {
        let draws = &self.draws;
        let mut held = vec![said_words(&one.id, text, one.live)];
        held.extend(self.pictures_of(&one.id, &one.handed));
        held.extend(showing);
        held.extend(draws.handed_back(
            &one.id,
            &Handed {
                pictures: Vec::new(),
                ..one.handed.clone()
            },
        ));
        held
    }

    /// The pictures something handed back, large.
    fn pictures_of(&self, id: &str, handed: &Handed) -> Option<Held> {
        let shots: Vec<GalleryShot> = handed
            .pictures
            .iter()
            .map(|shot| GalleryShot {
                id: shot.id.clone(),
                caption: shot.name.clone(),
                shot: crate::shared::thread::evidence::EvidenceShot {
                    name: shot.name.clone(),
                    alt: shot.name.clone(),
                    animated: false,
                    shot: shot.clone(),
                },
            })
            .collect();
        (!shots.is_empty()).then(|| self.draws.gallery(id, &shots, Vec::new()))
    }

    /// One round: its ask's acknowledgement, the line of its work, and its result, with what its report showed.
    fn round(&self, block: &Round, window: &mut Window, cx: &mut App) -> Vec<Held> {
        let draws = &self.draws;
        let work = block.work.as_ref();
        let took_of = |work: &crate::shared::thread::rounds::Work| {
            work.spent
                .as_ref()
                .map_or_else(|| work.took.clone(), |spent| duration(spent.total))
        };
        // A round that said nothing is its line alone, with who worked.
        if let Some(work) = work.filter(|_| is_line_alone(block)) {
            let summary = [
                Some(work.counts.clone()),
                work.spent.as_ref().and_then(line_of),
            ]
            .into_iter()
            .flatten()
            .filter(|words| !words.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
            let id = id_of("work", &block.id);
            let mut steps = (work.steps.iter()).map(|step| self.step(step, window, cx));
            let opens = steps.any(|step| !step.is_empty());
            drop(steps);
            let steps: Vec<Held> = match *has_opened(&id.clone().into(), window, cx).read(cx) {
                true => (work.steps.iter())
                    .flat_map(|step| self.step(step, window, cx))
                    .collect(),
                false => Vec::new(),
            };
            let line = WorkLine::new(id, took_of(work))
                .who(kit::model(
                    &draws.model_of(block.agent_id.as_deref(), block.model.as_deref()),
                ))
                .summary(summary)
                .opens(opens)
                .held(steps);
            let mut held = vec![Held::part(line, window, cx)];
            held.extend(draws.mcp_acts(&block.parts, window, cx));
            for part in &block.drawn {
                held.extend(draws.part(part, window, cx));
            }
            return held;
        }
        let shown = block.report.as_ref().map(shown_by);
        let nothing = HashSet::new();
        let before = self.retakes.get(&block.id).unwrap_or(&nothing);
        let collected = (self.gallery.as_ref())
            .filter(|made| (block.report.as_ref()).is_some_and(|own| own.id == made.0));
        let (retaken, fresh): (Vec<GalleryShot>, Vec<GalleryShot>) = match collected {
            Some(made) => (Vec::new(), made.1.clone()),
            None => (shown.iter())
                .flat_map(|shown| shown.shots.iter().cloned())
                .partition(|shot| before.contains(&name_of(shot))),
        };
        let names: HashSet<String> = fresh
            .iter()
            .filter_map(|shot| shot_name(&shot.caption))
            .collect();
        let showing = || -> Vec<Held> {
            let Some(shown) = &shown else {
                return Vec::new();
            };
            let mut held = Vec::new();
            if !fresh.is_empty() || !retaken.is_empty() {
                held.push(draws.gallery(&block.id, &fresh, retaken.clone()));
            }
            held.push(Held::any(Checked::new(
                id_of("checked", &block.id),
                CheckedProps {
                    pieces: shown.pieces.iter().map(kit::checked).collect(),
                    unverified: shown.unverified.clone(),
                },
            )));
            held
        };
        let mut held = Landing::default();
        if let Some(work) = work {
            // Its work: what it said first, then each step, thought and word of it on the way.
            let mut trail = Vec::new();
            let mut steps = (work.steps.iter()).map(|step| self.step(step, window, cx));
            let opens = block.ack.is_some() || steps.any(|step| !step.is_empty());
            drop(steps);
            let worked = id_of("worked", &block.id);
            if *has_opened(&worked.into(), window, cx).read(cx) {
                if let Some(ack) = &block.ack {
                    trail.push(Held::part(
                        WorkSaid::new(id_of("work-said", &ack.id), ack.text.clone()),
                        window,
                        cx,
                    ));
                    trail.extend(draws.handed_back(&ack.id, &ack.handed));
                }
                for step in &work.steps {
                    trail.extend(self.step(step, window, cx));
                }
            }
            // At work, what it has said on the way so far; what it writes now stands where its answer will, under it.
            let mut way: Vec<(String, String)> = block
                .ack
                .iter()
                .map(|ack| (ack.id.clone(), ack.text.clone()))
                .collect();
            way.extend(work.steps.iter().filter_map(|step| match step {
                WorkStep::Part(Part::Message(message)) if !message.text.trim().is_empty() => {
                    Some((message.id.clone(), message.text.clone()))
                }
                _ => None,
            }));
            let worked = draws.worked_for(
                &block.id,
                &took_of(work),
                work.spent.as_ref(),
                work.live && !block.answered,
                way,
                work.doing.as_ref(),
                (opens, trail),
                window,
                cx,
            );
            held.add("worked", [worked]);
        }
        held.add("acts", draws.mcp_acts(&block.parts, window, cx));
        held.add(
            "receipt",
            draws.rule_receipt(&block.id, &block.parts, window, cx),
        );
        let pictures = |sets: &[Part]| -> Vec<Held> {
            sets.iter()
                .filter_map(|part| match part {
                    Part::Pictures { id, pictures } => {
                        Some(draws.gallery(id, &shots_of(id, pictures), Vec::new()))
                    }
                    _ => None,
                })
                .collect()
        };
        held.add("before", pictures(&block.shown.before));
        // What it writes now, and then the same words as its result, stand in one place.
        match (&block.result, &block.writing) {
            (Some(result), _) => {
                let said = without_shot_list(&result.text, &names);
                held.add("said", self.said(result, said, showing()))
            }
            (None, Some(writing)) => {
                held.add("said", self.said(writing, writing.text.clone(), Vec::new()))
            }
            (None, None) => {}
        }
        // What it handed over along the way, with no result yet to stand with.
        if block.result.is_none() {
            held.add(
                "handed-pictures",
                self.pictures_of(&block.id, &block.handed),
            );
            held.add(
                "handed",
                draws.handed_back(
                    &block.id,
                    &Handed {
                        pictures: Vec::new(),
                        ..block.handed.clone()
                    },
                ),
            );
        }
        // Its report's words stand for its answer where it gave none, once its turn is over.
        if block.result.is_none()
            && block.writing.is_none()
            && !block.live
            && let Some(report) = &block.report
        {
            let said = report
                .result
                .built
                .clone()
                .unwrap_or_else(|| report.result.summary.clone());
            held.add(
                "report",
                [Held::any(Provide::new(
                    Rc::new(NamedIn(report.id.clone())),
                    Markdown::new(id_of("report", &report.id), said),
                ))],
            );
            held.add("shown", showing());
        }
        held.add("after", pictures(&block.shown.after));
        for part in &block.drawn {
            held.add(part.id(), draws.part(part, window, cx));
        }
        if let Some(failed) = &block.failed {
            let last = self.last.as_deref() == Some(block.id.as_str());
            held.add(
                "failed",
                [draws.failed_turn(failed, block.agent_id.as_deref(), last)],
            );
        }
        let mut round = self
            .round_of(&block.id, block.agent_id.as_deref(), block.model.as_deref())
            .at(block.at.clone())
            .landing(held);
        if !block.live
            && let Some(said) = block.result.as_ref().or(block.ack.as_ref())
        {
            round = round.copy(said.text.clone());
        }
        vec![Held::part(round, window, cx)]
    }

    /// A step of the work: a change started, its name in ink, its branch as code; shipped or merged; kept together with
    /// another, or dropped; a helper its lead started.
    fn work_step(
        &self,
        id: &str,
        step: &NoticeItemContentStep,
        window: &mut Window,
        cx: &mut App,
    ) -> Held {
        let text = &words().app.task.work_step;
        let (name, branch) = (step.name.as_str(), step.branch.as_str());
        let stamp = match &step.kind {
            NoticeItemContentStepKind::Shipped => text.shipped,
            NoticeItemContentStepKind::Merged => text.merged,
            NoticeItemContentStepKind::Joined => text.joined,
            NoticeItemContentStepKind::Dropped => text.dropped,
            NoticeItemContentStepKind::Helper => text.helper,
            _ => text.new_change,
        };
        let strong = |words: &str| El::new().tag("strong").text(words.to_owned());
        let code = |words: &str| El::new().tag("code").text(words.to_owned());
        let started = step.kind == NoticeItemContentStepKind::NewChange;
        let row: Vec<WordPart<El>> = match &step.kind {
            NoticeItemContentStepKind::Helper => text.helper_row(strong(name), branch),
            NoticeItemContentStepKind::Joined => text.joined_row(strong(name), code(branch)),
            NoticeItemContentStepKind::Dropped => text.dropped_row(strong(name), code(branch)),
            NoticeItemContentStepKind::Shipped | NoticeItemContentStepKind::Merged => {
                text.change_row(strong(name), code(branch))
            }
            _ => text.new_row(
                strong(name),
                code(branch),
                step.toward.as_deref().map(code),
                step.waits
                    .as_deref()
                    .map(|waits| text.waits(waits))
                    .as_deref(),
            ),
        };
        let title = if started {
            format!(
                "{}{}",
                text.whole(name, branch, step.toward.as_deref()),
                step.waits
                    .as_deref()
                    .map(|waits| text.waits(waits))
                    .unwrap_or_default()
            )
        } else {
            text.titled(stamp, name, branch)
        };
        let done = matches!(
            step.kind,
            NoticeItemContentStepKind::Shipped | NoticeItemContentStepKind::Merged
        );
        let mut drawn = StepRow::new(id_of("step", id), stamp)
            .tone(if done { Tone::Done } else { Tone::New })
            .title(title)
            .said_with(move |line| {
                row.into_iter().fold(line, |line, part| match part {
                    WordPart::Words(words) => line.text(words.into_owned()),
                    WordPart::Item(item) => line.child(item),
                })
            });
        // A change its lead or the coordinator split, before it ships: Keep them together; one its lead's git made: Drop
        // it. Never once it was kept together, dropped, or opened its pull request.
        let offers = started && !self.over && !self.settled_steps.contains(name);
        let act = match &step.by {
            Some(NoticeItemContentStepBy::Git) if offers => {
                Some((text.drop_it, ThreadAct::DropChange(step.name.clone())))
            }
            Some(NoticeItemContentStepBy::Person) | None => None,
            Some(_) if offers && !self.shipped.contains(name) => {
                Some((text.keep_together, ThreadAct::JoinChange(step.name.clone())))
            }
            _ => None,
        };
        if let Some((label, act)) = act {
            drawn = drawn.action(label, false, self.draws.act(act));
        }
        if let Some(thread) = step.thread.clone().filter(|_| is_helper(step)) {
            let label = if self.helpers.shows(&thread).is_some() {
                text.hide_work
            } else {
                text.see_work
            };
            let helpers = self.helpers.clone();
            drawn = drawn.action(label, false, move |_, _| helpers.toggle(&thread));
        }
        Held::part(drawn, window, cx)
    }

    /// One line: who reviewed, what it found, what became of it; opened, its findings and words, and the lead settling
    /// them.
    fn verdict(&self, block: &Verdict, window: &mut Window, cx: &mut App) -> Held {
        let result = &block.result;
        let settled = result
            .after_merge
            .as_ref()
            .filter(|after| after.kept == Some(true))
            .map(|_| words().app.task.reports.kept.into());
        let settled = self.outcomes.of(&block.id).map(Into::into).or(settled);
        let props = ReviewLineProps {
            model: kit::model(&self.draws.names.model(
                result.agent_id.as_deref(),
                block.model.as_deref(),
                None,
            )),
            verdict: Some(
                if result.verdict == Some(HomeEventStepResultVerdict::Pass) {
                    KitVerdict::Pass
                } else {
                    KitVerdict::Changes
                },
            ),
            findings: result.findings.len() as u32,
            settled,
            live: false,
            took: SharedString::default(),
            default_open: false,
        };
        // Its report is made as the line opens, like its settling.
        let (id, result, on) = (block.id.clone(), result.clone(), self.draws.on.clone());
        let times = match &*self.revealed.borrow() {
            Some((shown, times)) if *shown == block.id => *times,
            _ => 0,
        };
        let mut within = vec![
            lazy(move |window, cx| apart(review_report(&id, &result, false, &on, window, cx)))
                .into_any_element(),
        ];
        if let Some(settle) = &block.settle {
            let me = Rounds {
                blocks: Vec::new(),
                draws: self.draws.clone(),
                settled_steps: Rc::default(),
                shipped: Rc::default(),
                over: true,
                helpers: self.helpers.clone(),
                outcomes: self.outcomes.clone(),
                revealed: self.revealed.clone(),
                retakes: self
                    .retakes
                    .get(&settle.id)
                    .map(|again| HashMap::from([(settle.id.clone(), again.clone())]))
                    .unwrap_or_default()
                    .into(),
                last: self.last.clone(),
                started: self.started.clone(),
                gallery: self.gallery.clone(),
                on_failed: Rc::default(),
            };
            let settle = settle.clone();
            within.push(
                lazy(move |window, cx| apart(me.round(&settle, window, cx))).into_any_element(),
            );
        }
        // As a part of the thread's flow, so the space round it is a line's.
        let line = ReviewLine::new(id_of("review", &block.id), props)
            .revealed(times)
            .children(within);
        Held::part(line, window, cx)
    }
}

/// Parts under a review's line, as far apart as its body sets them (`ReviewLine.module.css`' `.body`), whose own they are
/// on the web.
fn apart(held: Vec<Held>) -> El {
    let column = El::new()
        .style("display", "flex")
        .style("flex-direction", "column")
        .style("gap", "14px");
    held.into_iter().fold(column, |all, held| held.into(all))
}

fn is_helper(step: &NoticeItemContentStep) -> bool {
    step.kind == NoticeItemContentStepKind::Helper
}

/// A helper's work, under its row: quiet lines, set in.
fn helper_work(id: &str, work: &Shows) -> El {
    let quiet = el(&HELPER, "work").id(id_of("helper-work", id));
    match work {
        Shows::Line(words) => quiet.tag("p").text(*words),
        Shows::Work(lines) => lines.iter().fold(
            quiet
                .tag("ol")
                .on(div()
                    .id(id_of("helper-work-list", id))
                    .role(Role::List)
                    .aria_label(words().app.task.helper_work.label))
                .observed(),
            |list, line| {
                let class = match line.kind {
                    LineKind::Spoke => "spoke",
                    LineKind::Ran => "ran",
                    LineKind::Said => "said",
                };
                list.child(
                    el(&HELPER, class)
                        .tag("li")
                        .on(div()
                            .id(id_of("helper-line", &line.id))
                            .role(Role::ListItem))
                        .observed()
                        .text(line.words.clone()),
                )
            },
        ),
    }
}

/// Althar's own words for what it published, and the pull request under them.
pub(super) fn published(
    id: &str,
    result: &HomeEventStepResult,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let text = &words().app.task.reports;
    let said = result.summary.trim();
    let line = if !said.is_empty() {
        said.to_owned()
    } else {
        match &result.change {
            None => text.pushed.to_owned(),
            Some(change) => text.opened(&format!(
                "{} {}{}",
                change.short,
                change.prefix,
                change.number.get()
            )),
        }
    };
    let mut published = el(&STYLES, "published").child(
        AltharLine::new(id_of("published", id), move |all| all.text(line)).into_el(window, cx),
    );
    let card = (result.change.as_ref())
        .and_then(|change| change_card(id_of("published-change", id), change));
    if let Some(card) = card {
        published = published.element(card);
    }
    published
}

/// A review's report: its verdict in words where `said`, as under its own line it isn't, each finding in a line, then what
/// the reviewer said.
pub(super) fn review_report(
    id: &str,
    result: &HomeEventStepResult,
    said: bool,
    on: &OnAct,
    window: &mut Window,
    cx: &mut App,
) -> Vec<Held> {
    let mut held = Vec::new();
    // A review after a merge says which merge it read: the task's other changes carried on meanwhile.
    if let Some(after) = &result.after_merge {
        let said = words().app.task.reports.after_merge(&after.words);
        held.push(Held::part(
            AltharLine::new(id_of("after-merge", id), move |line| line.text(said)),
            window,
            cx,
        ));
    }
    // What the repository asks of its reviewers, as its brief gave it: why the reviewer looked where it did.
    if let Some(given) = result.instructions.as_ref().filter(|all| !all.is_empty()) {
        held.push(cards_view::instructed(id, given, window, cx));
    }
    let findings = result
        .findings
        .iter()
        .enumerate()
        .filter_map(|(at, finding)| {
            Some(ReviewerFinding {
                id: SharedString::from(format!("{id}-{at}")),
                weight: kit::named(finding.severity.as_str())?,
                at: finding.file.as_ref().map(|file| match finding.line {
                    None => file.clone(),
                    Some(line) => format!("{file}:{}", line.get()),
                }),
                title: finding.title.clone(),
                claim: finding.claim.clone(),
            })
        })
        .collect();
    let (opens, review) = (on.clone(), id.to_owned());
    let reviewer = Reviewer::new(
        id_of("reviewer", id),
        ReviewerProps {
            verdict: if result.verdict == Some(HomeEventStepResultVerdict::Pass) {
                KitVerdict::Pass
            } else {
                KitVerdict::Changes
            },
            findings,
            said,
        },
    )
    .on_open(move |index, window, cx| {
        let review = review.clone();
        let index = Some(index);
        opens(ThreadAct::OpenFindings { review, index }, window, cx)
    });
    held.push(Held::any(reviewer));
    if !result.summary.is_empty() {
        held.push(Held::any(Provide::new(
            Rc::new(NamedIn(id.to_owned())),
            Markdown::new(id_of("review-said", id), result.summary.clone()),
        )));
    }
    held
}

/// Whether a round is the line of its work alone: over, with nothing said, reported, failed or shown.
fn is_line_alone(round: &Round) -> bool {
    round.ack.is_none()
        && round.result.is_none()
        && round.report.is_none()
        && round.failed.is_none()
        && round.shown.before.is_empty()
        && round.work.is_some()
        && !round.live
}

/// The items a block draws, so a search or a link brings the person to the one it found.
pub(super) fn items_in(block: &RoundBlock) -> Vec<String> {
    fn of_round(round: &Round, items: &mut Vec<String>) {
        items.extend(round.parts.iter().map(|part| part.id().to_owned()));
        for said in [&round.ack, &round.result, &round.writing]
            .into_iter()
            .flatten()
        {
            items.push(said.id.clone());
        }
        items.extend(round.report.iter().map(|report| report.id.clone()));
    }
    let mut items = vec![block.id().to_owned()];
    match block {
        RoundBlock::Round(round) => of_round(round, &mut items),
        RoundBlock::Verdict(verdict) => {
            if let Some(settle) = &verdict.settle {
                of_round(settle, &mut items);
            }
        }
        RoundBlock::Block(Block::Lines(lines)) => {
            items.extend(lines.lines.iter().map(|line| line.id.clone()));
        }
        _ => {}
    }
    items.dedup();
    items
}

/// The line of a review running now, at the thread's end.
pub fn reviewing_line(reviewing: &Reviewing) -> ReviewLine {
    ReviewLine::new(
        "reviewing",
        ReviewLineProps {
            model: reviewing.model.clone(),
            verdict: None,
            findings: 0,
            settled: None,
            live: true,
            took: reviewing.took.clone().into(),
            default_open: false,
        },
    )
}

/// How loud a notice is, for a line Althar says of its own.
pub const QUIET: NoticeItemContentSeverity = NoticeItemContentSeverity::Info;
