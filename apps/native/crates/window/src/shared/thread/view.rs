//! A thread's blocks as the kit draws them, the same in a task and in the coordinator's thread (the renderer's
//! `shared/thread/ThreadBlocks.tsx`, with `lines/Lines.tsx`, `WayOut.tsx`, `HandedBack.tsx`, `RuleReceipt.tsx` and
//! `CommandOutput.tsx`): what the person said, what came from outside, a turn's parts, questions, runs, and Althar's own
//! lines. A task's rounds are drawn over these by `features::task::rounds_view`.
//!
//! One [`Draws`] holds what every block is drawn with, and hears what is pressed in them as a [`ThreadAct`]: the screen
//! that owns the thread does it.

use std::collections::{BTreeMap, HashSet};
use std::rc::Rc;

use althar_client::reads::{Read, Watch};
use althar_client::{Workspace, reads::keys};
use althar_contract::{
    ArrivalItemContentKind, ArrivalItemContentVerdict, BoardTask, CanvasItemContentAction,
    CanvasSummary, CheckLogShown, ClientIdentity, CountTableRowsSuccess, DocumentText, FieldAnswer,
    NoticeItemContentOffer, NoticeItemContentSeverity, OutputText, Product, QuestionItemContent,
    QuestionItemContentState, SessionSummary, TablePage, TaskCard, ToolCallItemContentWeb,
};
use althar_kit::css::{self, El, Module, el};
use althar_kit::dom::Rhythm;
use althar_kit::foundations::{
    AllowedBy as KitAllowedBy, HalftoneMark, HalftoneMarkProps, IconName,
};
use althar_kit::primitives::{LinkButton, Problem, ProblemWords, Provide};
use althar_kit_coordinator::{IssueRef, IssueRefProps};
use althar_kit_outputs::{CommentExcerpt, ShownComment};
use althar_kit_reads::markdown::Markdown;
use althar_kit_reads::shell::{CanvasKind, CanvasRef, ShownFile, TableRef};
use althar_kit_thread::althar_line::{AltharLine, Tone};
use althar_kit_thread::arrived::Arrived;
use althar_kit_thread::canvas_line::{CanvasAction, CanvasLine, CanvasLineProps};
use althar_kit_thread::code_block::CodeBlock;
use althar_kit_thread::external::{WebFetch, WebFetchProps, WebSearch, WebSearchProps};
use althar_kit_thread::failed_logs::{FailedLog, FailedLogs, log_lines};
use althar_kit_thread::file_artifact::{FileArtifact, FileArtifactProps};
use althar_kit_thread::furniture::{Interrupted, ThreadDivider};
use althar_kit_thread::gallery::{Gallery, GalleryProps, GalleryShot};
use althar_kit_thread::mcp_act::McpAct;
use althar_kit_thread::merge_line::{MergeLine, MergeLineProps, MergeLineRow};
use althar_kit_thread::note_details::NoteDetails;
use althar_kit_thread::part::{Held, Landing, has_opened, lazy};
use althar_kit_thread::permission::{Allowed, AllowedItem, AllowedProps};
use althar_kit_thread::plan::{Plan, PlanStep};
use althar_kit_thread::question::{
    Question, QuestionAnswer as KitAnswer, QuestionOption, QuestionPart, QuestionPick,
    QuestionProps,
};
use althar_kit_thread::reasoning::{Reasoning, thinking};
use althar_kit_thread::shots::{Shot as KitShot, Shots};
use althar_kit_thread::sub_agents::{SubAgent, SubAgents};
use althar_kit_thread::system_line::{SystemLine, SystemLineDetail, SystemLineRow, SystemLineRows};
use althar_kit_thread::terminal::Terminal;
use althar_kit_thread::tool::{Tool, glyph_of};
use althar_kit_thread::turn::{Speaker, Turn};
use althar_kit_thread::virtual_blocks::Ending;
use althar_kit_thread::worked_for::{WorkedFor, work_now};
use althar_kit_thread::you::You;
use althar_words::args::{
    AppConversationThreadBlocksSetupFailedSetup, SetupShown, WorkerCantFetchItem,
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, FocusHandle, InteractiveElement as _, IntoElement, Role, SharedString,
    StatefulInteractiveElement as _, Window, div,
};
use indexmap::IndexMap;

use super::blocks::{ArrivalBlock, Block, Delivery, TurnBlock, YouBlock};
use super::cards::Cards;
use super::cards_view;
use super::evidence::shots_of;
use super::kit;
use super::lines::fold_lines::{Line, LineMore, LinesBlock, Link, summary_of, words_of};
use super::model::{ToolKind, ToolState};
use super::parts::{MessagePart, NoticePart, Part, SetupStanding, ToolPart, setup_standing};
use super::pasted::{Pasted, key_of, pasted_in, product_of};
use super::rows::Times;
use super::turn_time::{Spent, duration, line_of, spent_words};
use crate::data::boards::task_of;
use crate::model::Scope;
use crate::shared::calls::answered_elsewhere;
use crate::shared::calls::rule_words_of;
use crate::shared::calls::server_brand;
use crate::shared::calls::{
    QuestionAnswer, QuestionPick as Pick, answers_of, parts_of, picked_of, question_text,
};
use crate::shared::cards::issue_view::unfurled;
use crate::shared::cards::run_of::{RanAt, RunOpen, ref_of, run_failed};
use crate::shared::code::view::SaidIn;
use crate::shared::composer::kit::commented_lines;
use crate::shared::files::own_app::OwnApp;
use crate::shared::files::shown::shows_file;
use crate::shared::items::files::file_attachments;
use crate::shared::items::handed::{Handed, HandedFile, Ran, bytes_text, is_table, lines_of};
use crate::shared::items::images::Previews;
use crate::shared::items::model::is_sending;
use crate::shared::models::catalog::ModelInfo;
use crate::shared::models::model_names::ModelNames;
use crate::shared::tasks::run_address::address_of;
use crate::shared::words::clock;
use crate::shared::words::product_brand;
use crate::styles;

static STYLES: Module = styles::module("renderer/shared/thread/ThreadBlocks.module.css");
static LINES: Module = styles::module("renderer/shared/thread/lines/Lines.module.css");

/// How long a command can be before its row, at the thread's width, clips it.
const LONG_COMMAND: usize = 72;

/// What is pressed in a thread, for the screen that owns it to do.
#[derive(Clone, Debug, PartialEq)]
pub enum ThreadAct {
    /// Tries the agent's last turn again.
    TryAgain,
    Compact,
    /// Opens Settings at an agent's sign-in.
    SignIn(String),
    /// Opens the project's rules.
    Rules,
    OpenTask(String),
    /// Says something to the agent in the person's name.
    PassOn(String),
    /// Trusts a review or triage bot in the task's project, from the item it spoke in.
    TrustBot {
        item: String,
        login: String,
    },
    UndoFrom(String),
    /// Answers an agent's question.
    Answer {
        attention_id: String,
        answers: BTreeMap<String, FieldAnswer>,
        picked: QuestionAnswer,
    },
    StopRun(String),
    /// Help with a run that failed: a prompt in the composer, unsent.
    HelpRun(Box<althar_contract::RunItemContent>),
    /// Runs what a run's card ran again, where it ran.
    RunAgain(RanAt),
    Push {
        head: String,
        url: String,
    },
    JoinChange(String),
    DropChange(String),
    /// Opens a file of the task's in the person's editor.
    OpenFile(String),
    OpenUrl(String),
    /// Opens what the task changed at one of the person's comments.
    OpenComment {
        id: String,
        path: String,
    },
    /// Opens what the task changed on a review's findings, by its report: its worst first, or with `index`, that one.
    OpenFindings {
        review: String,
        index: Option<usize>,
    },
    /// Opens an artifact in its project's room, by its canvas, or by its chat's task while it has none.
    OpenArtifact {
        project_id: String,
        artifact: String,
    },
    /// A run's address, and the run it is of: beside the conversation wherever links open.
    OpenRun(String, RunOpen),
}

/// Who hears what is pressed.
pub type OnAct = Rc<dyn Fn(ThreadAct, &mut Window, &mut App)>;

/// An answer on its way to an agent's question, or why it didn't go.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Answering {
    /// What was answered here, shown until the runtime says so.
    pub sent: Option<QuestionAnswer>,
    pub answering: bool,
    pub error: Option<String>,
}

impl Answering {
    pub fn on_its_way(picked: QuestionAnswer) -> Answering {
        Answering {
            sent: Some(picked),
            answering: true,
            error: None,
        }
    }

    /// It went, and stays as it was said; or it didn't, and why.
    pub fn came(&mut self, failed: Option<String>) {
        self.answering = false;
        if failed.is_some() {
            self.sent = None;
        }
        self.error = failed;
    }
}

/// What became of trusting a bot from where it spoke.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Trusting {
    Sent,
    Trusted,
    /// Why it didn't go: it can be pressed again.
    Failed(String),
}

/// What a thread's parts read as they are opened, each once while the screen stays: what a command printed, and the
/// documents an agent wrote.
#[derive(Clone)]
pub struct PartReads(Rc<Reading>);

struct Reading {
    workspace: Rc<Workspace>,
    scope: Scope,
    outputs: std::cell::RefCell<IndexMap<String, Rc<Watch<OutputText>>>>,
    documents: std::cell::RefCell<IndexMap<String, Rc<Watch<DocumentText>>>>,
    tables: std::cell::RefCell<IndexMap<String, Rc<Watch<TablePage>>>>,
    table_rows: std::cell::RefCell<IndexMap<String, Rc<Watch<CountTableRowsSuccess>>>>,
    canvases: std::cell::RefCell<IndexMap<String, Rc<Watch<Vec<CanvasSummary>>>>>,
}

/// How many of a table's rows its card is given: more than it shows, and enough for its panel to open on.
const TABLE_FIRST: usize = 40;

/// How many of each are kept read.
const PARTS_READ: usize = 60;

impl PartReads {
    pub fn new(workspace: Rc<Workspace>, scope: &Scope) -> PartReads {
        PartReads(Rc::new(Reading {
            workspace,
            scope: scope.clone(),
            outputs: Default::default(),
            documents: Default::default(),
            tables: Default::default(),
            table_rows: Default::default(),
            canvases: Default::default(),
        }))
    }

    fn watch<T: 'static>(
        &self,
        held: &std::cell::RefCell<IndexMap<String, Rc<Watch<T>>>>,
        key: String,
        read: impl FnOnce() -> Read<T>,
    ) -> Rc<Watch<T>> {
        if let Some(watch) = held.borrow().get(&key) {
            return watch.clone();
        }
        let scope = self.0.scope.clone();
        let watch = Rc::new(self.0.workspace.reads().watch(&read(), true, move || {
            scope.changed();
        }));
        let mut held = held.borrow_mut();
        if held.len() >= PARTS_READ {
            held.shift_remove_index(0);
        }
        held.insert(key, watch.clone());
        watch
    }

    fn output(&self, thread_id: &str, item_id: &str) -> Rc<Watch<OutputText>> {
        self.watch(&self.0.outputs, item_id.to_owned(), || {
            keys::output(thread_id, item_id)
        })
    }

    /// A project's canvases, as an artifact its thread started reads them.
    pub(super) fn canvases(&self, project_id: &str) -> Rc<Watch<Vec<CanvasSummary>>> {
        self.watch(&self.0.canvases, project_id.to_owned(), || {
            keys::canvases(project_id)
        })
    }

    /// A task as its project's board has it, where the store holds that.
    pub(super) fn on_board(&self, task_id: &str) -> Option<BoardTask> {
        let synced = self.0.workspace.synced();
        let cards = synced
            .store()
            .screens()
            .cards_by_id(&[task_id.to_owned()])
            .read(&synced.snapshot());
        cards.first()?.as_ref().and_then(task_of)
    }

    pub(super) fn document(
        &self,
        thread_id: &str,
        path: &str,
        version: &str,
    ) -> Rc<Watch<DocumentText>> {
        self.watch(&self.0.documents, format!("{path}\n{version}"), || {
            keys::document(thread_id, path, version)
        })
    }

    /// A table's first page.
    fn table(&self, thread_id: &str, path: &str, version: &str) -> Rc<Watch<TablePage>> {
        self.watch(&self.0.tables, format!("{path}\n{version}"), || {
            keys::table(thread_id, path, version, None)
        })
    }

    /// How many rows a table has.
    fn table_rows(
        &self,
        thread_id: &str,
        path: &str,
        version: &str,
    ) -> Rc<Watch<CountTableRowsSuccess>> {
        self.watch(&self.0.table_rows, format!("{path}\n{version}"), || {
            keys::table_rows(thread_id, path, version)
        })
    }
}

/// Draws a task's card, by its item's id.
pub type DrawCard = Rc<dyn Fn(&str, &TaskCard, &mut Window, &mut App) -> Option<Held>>;

/// Draws a small change's card.
pub type DrawSmall = Rc<dyn Fn(&althar_contract::SmallChangeItemContent) -> Held>;

/// Draws an automation's card, by its item's id.
pub type DrawAutomation = Rc<dyn Fn(&str, &althar_contract::HeardAutomationCard) -> Vec<Held>>;

/// What every block of a thread is drawn with.
pub struct Draws {
    /// Opens a file handed back in the app its kind has, where it is on this computer.
    pub own_app: Option<Rc<OwnApp>>,
    pub thread_id: String,
    /// The task whose thread it is: its own run there doesn't say where it runs.
    pub task_id: Option<String>,
    /// The project whose rules let requests through, for the line that says so.
    pub project: String,
    pub worktree: Option<String>,
    /// The thread's session, whose model and account name its turns.
    pub session: Option<SessionSummary>,
    pub names: Rc<ModelNames>,
    /// Who signs its turns in place of their model: the coordinator, in its conversation and in its asides.
    pub signed: Option<SharedString>,
    /// Draws a task's card where the coordinator planned it: the coordinator's conversation alone has them.
    pub card: Option<DrawCard>,
    /// Draws a small change's card, in its task's own thread.
    pub small: Option<DrawSmall>,
    /// Draws an automation's card: the coordinator's conversation alone has them.
    pub automation: Option<DrawAutomation>,
    /// The cards its agent leaves for the person to press.
    pub cards: Cards,
    /// Its agent's last turn failed, and can be tried again now.
    pub retryable: bool,
    /// The ways out of a failed turn are offered: no step of the task waits on the person, whose call has them.
    pub ways_out: bool,
    /// Messages the person may take the thread back to.
    pub undoable: HashSet<String>,
    /// The person's own answers to questions, on their way, by call.
    pub answers: BTreeMap<String, Answering>,
    /// Bots trusted from here, by the item each spoke in.
    pub trusting: BTreeMap<String, Trusting>,
    /// The question the person was brought here to answer.
    pub asking: Option<String>,
    /// Files open in the person's editor here.
    pub editor: bool,
    /// The agents the person turned off: none is ever offered a sign-in, though what failed did for want of one.
    pub agents_off: std::collections::BTreeSet<String>,
    pub reads: PartReads,
    pub previews: Rc<std::cell::RefCell<Previews>>,
    /// The person's own connection, where this window's workspace is on another computer.
    pub here: Option<ClientIdentity>,
    pub now: jiff::Timestamp,
    /// Each artifact's newest item in the thread, which shows it; its earlier ones fold to a line.
    pub newest_artifacts: super::artifact_view::Newest,
    /// What each document was last changed by, so it is read again after an edit.
    pub versions: Rc<dyn Fn(&str) -> String>,
    /// Commits are on their way to a pull request.
    pub pushing: HashSet<String>,
    /// The person's comments on lines open what the task changed there: it changed something.
    pub opens_comments: bool,
    /// The block a search found, by its id, and the focus it takes.
    pub found: Option<(String, FocusHandle)>,
    pub on: OnAct,
}

/// What opens a thread, over its blocks: its earlier turns as they are read, or why they couldn't be, to `retry`.
pub fn earlier_turns(
    earlier: &(bool, Option<String>),
    retry: impl Fn(&mut App) + 'static,
) -> Vec<Held> {
    let text = &words().app.conversation.earlier_turns;
    let line =
        |id: &str, said: String| ThreadDivider::said(id_of("earlier", id), IconName::Up, said);
    match earlier {
        (_, Some(failed)) => vec![Held::any(
            line("failed", failed.clone()).action(text.retry, move |_, cx| retry(cx)),
        )],
        (true, None) => vec![Held::any(line("reading", text.loading.to_owned()))],
        (false, None) => Vec::new(),
    }
}

/// What an agent said, a part of its own: as its newest words come in dim and brighten they are drawn again, and nothing else of
/// the turn they end, which may be hours long.
pub(crate) fn said_words(id: &str, text: String, live: bool) -> Held {
    let (id, text) = (id.to_owned(), SharedString::from(text));
    let (kept_as, key) = (id_of("words", &id), (text.clone(), live));
    let words = css::kept(kept_as, key, move |_, _| {
        let said = Markdown::new(id_of("said", &id), text.clone()).streaming(live);
        Provide::new(Rc::new(SaidIn(id.clone())), said)
    });
    Held::Words(words.travels(true).into_any_element())
}

/// An id of a part of the thread's.
pub fn id_of(kind: &str, id: &str) -> SharedString {
    SharedString::from(format!("{kind}:{id}"))
}

/// What the person said, each link that unfurled read as its key where they pasted it; its card, under the words, says the
/// rest.
fn said_with_links(text: &str, links: &[althar_contract::Unfurl]) -> impl FnOnce(El) -> El + use<> {
    enum Said {
        Words(String),
        Link(IssueRefProps),
    }
    let pieces: Vec<Said> = (pasted_in(text, links).into_iter())
        .map(|piece| match piece {
            Pasted::Words(words) => Said::Words(words.to_owned()),
            Pasted::Link(link) => Said::Link(IssueRefProps {
                mark: kit::brand(&format!("{:?}", product_brand(product_of(link)))),
                id: key_of(link).to_owned().into(),
                linear: Some(product_of(link) == Product::Linear),
                also: Vec::new(),
            }),
        })
        .collect();
    move |said| {
        pieces.into_iter().fold(said, |said, piece| match piece {
            Said::Words(words) => said.text(words),
            Said::Link(issue) => said.child(IssueRef::new(issue).el()),
        })
    }
}

/// A link that opens in the person's browser, among words: an `<a>`, as the line it is in draws its links.
fn external(id: SharedString, label: &str, url: &str, on: &OnAct) -> El {
    let (on, url) = (on.clone(), url.to_owned());
    let host = div()
        .id(id)
        .role(Role::Link)
        .aria_label(label.to_owned())
        .tab_index(0)
        .on_click(move |_, window, cx| on(ThreadAct::OpenUrl(url.clone()), window, cx));
    (El::new().tag("a").on(host).observed()).text(label.to_owned())
}

/// One piece of a line: its words, or a link among them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkedPiece {
    Words(String),
    Link { label: String, url: String },
}

/// A line's words with each label that is a link apart (`noteLinks.tsx`): one that says where its label starts is there,
/// so "test" links the check named test, not the "test" in "test / linux" before it; one that doesn't is the label's next
/// appearance after the link before it.
pub fn linked_words(text: &str, links: &[Link]) -> Vec<LinkedPiece> {
    let units: Vec<u16> = text.encode_utf16().collect();
    let slice = |from: usize, to: usize| String::from_utf16_lossy(&units[from..to]);
    let find = |label: &[u16], from: usize| {
        if label.is_empty() {
            return None;
        }
        (from..=units.len().checked_sub(label.len())?).find(|at| units[*at..].starts_with(label))
    };
    // One that doesn't say where it starts goes after what it was given after.
    let mut after = 0.;
    let mut placed: Vec<(f64, &Link)> = (links.iter())
        .map(|link| {
            after = link.at.unwrap_or(after);
            (after, link)
        })
        .collect();
    placed.sort_by(|(a, _), (b, _)| a.total_cmp(b));
    let mut pieces = Vec::new();
    let mut from = 0;
    for (_, link) in placed {
        let label: Vec<u16> = link.label.encode_utf16().collect();
        let said = link.at.map(|at| at as usize).filter(|at| {
            *at >= from
                && units
                    .get(*at..)
                    .is_some_and(|rest| rest.starts_with(&label))
        });
        let Some(at) = said.or_else(|| find(&label, from)) else {
            continue;
        };
        if at > from {
            pieces.push(LinkedPiece::Words(slice(from, at)));
        }
        pieces.push(LinkedPiece::Link {
            label: link.label.clone(),
            url: link.url.clone(),
        });
        from = at + label.len();
    }
    if from < units.len() {
        pieces.push(LinkedPiece::Words(slice(from, units.len())));
    }
    pieces
}

/// What an agent says when it is only signed out: Althar's line already says so.
fn only_signed_out(said: &str) -> bool {
    static SAID: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"(?i)signed out|auth(entication|orization)? (is )?required|not (authenticated|signed in|logged in)|unauthori[sz]ed|(log|sign) ?in (is )?required")
            .expect("a pattern")
    });
    SAID.is_match(said)
}

/// The agent's own words, where they say more than Althar's plain line for the failure (`saysMore`).
pub fn says_more<'a>(failure: Option<&str>, said: Option<&'a str>, line: &str) -> Option<&'a str> {
    let said = said.filter(|said| !said.trim().is_empty())?;
    let bare = |one: &str| -> String {
        one.to_lowercase()
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .collect()
    };
    if bare(said) == bare(line) {
        return None;
    }
    let signed_out = matches!(failure, Some("auth_required" | "signed_out"));
    (!(signed_out && only_signed_out(said))).then_some(said)
}

fn logs_of(logs: &[CheckLogShown]) -> Vec<FailedLog> {
    logs.iter()
        .map(|log| FailedLog {
            name: log.name.clone(),
            url: log.url.clone(),
            lines: log.log.as_deref().map(log_lines),
            missing: log.missing.clone(),
        })
        .collect()
}

/// What happened, in the words between who and where: commented on, Checks passed on (`heardVerb`).
pub fn heard_verb(arrival: &althar_contract::ArrivalItemContent) -> String {
    let heard = &words().app.conversation.thread_blocks.heard;
    match arrival.kind {
        ArrivalItemContentKind::Comment => heard.comment.to_owned(),
        ArrivalItemContentKind::Review => match arrival.verdict {
            Some(ArrivalItemContentVerdict::Approved) => heard.approved,
            Some(ArrivalItemContentVerdict::ChangesRequested) => heard.changes_requested,
            _ => heard.commented,
        }
        .to_owned(),
        ArrivalItemContentKind::Checks => {
            let failed = arrival.failed.map_or(0.0, |failed| failed.get());
            if failed == 0.0 {
                heard.checks_passed.to_owned()
            } else {
                heard.checks_failed(failed, failed + arrival.passed.map_or(0.0, |n| n.get()))
            }
        }
        ArrivalItemContentKind::Merged => heard.merged.to_owned(),
        ArrivalItemContentKind::Closed => heard.closed.to_owned(),
        ArrivalItemContentKind::Ready => heard.ready.to_owned(),
    }
}

/// An agent's name, as a line about its server says it.
fn agent_name(id: Option<&str>) -> &'static str {
    match id {
        Some("claude-code") => "Claude Code",
        Some("codex") => "Codex",
        Some("opencode") => "OpenCode",
        _ => words().app.conversation.thread_blocks.the_agent,
    }
}

/// A server's name as a person says it: the first letter capital, "linear-server" as "Linear".
fn server_name(name: &str) -> String {
    let lowered = name.to_lowercase();
    let mut word = name;
    for end in ["-server", "_server", "-mcp", "_mcp"] {
        if lowered.ends_with(end) {
            word = &name[..name.len() - end.len()];
            break;
        }
    }
    for start in ["mcp-", "mcp_"] {
        if word.to_lowercase().starts_with(start) {
            word = &word[start.len()..];
            break;
        }
    }
    let mut chars = word.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

fn kit_answer(answer: &QuestionAnswer) -> KitAnswer {
    answer
        .iter()
        .map(|(id, pick)| {
            (
                id.clone().into(),
                QuestionPick {
                    option_ids: pick.option_ids.iter().cloned().map(Into::into).collect(),
                    words: pick.words.clone().map(Into::into),
                },
            )
        })
        .collect()
}

fn from_kit(answer: &KitAnswer) -> QuestionAnswer {
    answer
        .iter()
        .map(|(id, pick)| {
            (
                id.to_string(),
                Pick {
                    option_ids: pick.option_ids.iter().map(ToString::to_string).collect(),
                    words: pick.words.as_ref().map(ToString::to_string),
                },
            )
        })
        .collect()
}

/// The kinds of canvas the kit draws a line for (`artifactKind`).
pub(crate) fn canvas_kind(kind: &str, entry: Option<&str>) -> CanvasKind {
    match kind {
        "markdown" => CanvasKind::Markdown,
        "mermaid" => CanvasKind::Mermaid,
        "svg" => CanvasKind::Svg,
        "picture" => CanvasKind::Picture,
        "file" => CanvasKind::File,
        "boards" => CanvasKind::Boards,
        "html" if entry.is_some_and(|entry| entry.ends_with(".canvas")) => CanvasKind::Boards,
        _ => CanvasKind::Html,
    }
}

use super::table_document::{no_table, table_of};

/// A file sent with a message, as the thread's host opens it: by its copy, which its chip's id names.
fn sent_file(chip: &althar_kit_thread::you::MessageAttachment) -> ShownFile {
    ShownFile {
        path: chip.name.clone(),
        source: (chip.id.rsplit_once(':')).map(|(copy, _)| copy.to_owned().into()),
        sent: true,
    }
}

impl Draws {
    /// A handler that says `act`.
    pub fn act(&self, act: ThreadAct) -> impl Fn(&mut Window, &mut App) + 'static + use<> {
        let on = self.on.clone();
        move |window, cx| on(act.clone(), window, cx)
    }

    /// A turn on the model it ran on, where the runtime recorded it; an older one, on the thread's current session;
    /// another agent's, on its own model.
    pub fn model_of(&self, agent_id: Option<&str>, model: Option<&str>) -> ModelInfo {
        if agent_id.is_some() && model.is_some() {
            return self.names.model(agent_id, model, None);
        }
        match &self.session {
            Some(session) if agent_id == Some(session.agent_id.as_str()) => self.names.model(
                agent_id,
                session.model.as_deref(),
                session.account.as_deref(),
            ),
            _ => self.names.model(agent_id, None, None),
        }
    }

    fn speaker(&self, agent_id: Option<&str>, model: Option<&str>) -> Speaker {
        match &self.signed {
            Some(voice) => Speaker::Voice {
                voice: voice.clone(),
                // Althar's mark.
                mark: Some(althar_mark("signed")),
            },
            None => Speaker::Model(kit::model(&self.model_of(agent_id, model))),
        }
    }

    /// A line's words, its links among them, into what holds them.
    fn linked(
        &self,
        id: &str,
        text: &str,
        links: &[Link],
    ) -> impl FnOnce(El) -> El + 'static + use<> {
        let pieces = linked_words(text, links);
        let (id, on) = (id.to_owned(), self.on.clone());
        move |line| {
            pieces
                .into_iter()
                .enumerate()
                .fold(line, |line, (at, piece)| match piece {
                    LinkedPiece::Words(words) => line.text(words),
                    LinkedPiece::Link { label, url } => line.child(external(
                        SharedString::from(format!("{id}:link:{at}")),
                        &label,
                        &url,
                        &on,
                    )),
                })
        }
    }

    pub fn markdown(&self, message: &MessagePart) -> Held {
        said_words(&message.id, message.text.clone(), message.live)
    }

    /// A failed turn: the problem, its way out beside it, and the agent's words under it where they say more. The ways
    /// out are the thread's last turn's alone.
    pub fn failed_turn(&self, failed: &NoticePart, agent_id: Option<&str>, last: bool) -> Held {
        let way = &words().app.conversation.way_out;
        let failure = failed.failure.as_deref();
        let mut ways: Vec<LinkButton> = Vec::new();
        let mut offer = |name: &str, label: &'static str, act: ThreadAct| {
            let press = self.act(act);
            ways.push(
                LinkButton::new(id_of(name, &failed.id), label)
                    .on_click(move |_, window, cx| press(window, cx)),
            );
        };
        if last && self.ways_out {
            let who = agent_id.map(str::to_owned).or_else(|| {
                self.session
                    .as_ref()
                    .map(|session| session.agent_id.clone())
            });
            if let Some(who) =
                who.filter(|who| failure == Some("auth_required") && !self.agents_off.contains(who))
            {
                offer("sign-in", way.sign_in, ThreadAct::SignIn(who));
            }
            if failure == Some("context_full") {
                offer("compact", way.compact, ThreadAct::Compact);
            }
            if self.retryable {
                offer("again", way.try_again, ThreadAct::TryAgain);
            }
        }
        let mut said = El::new().text(failed.text.clone());
        if let Some(more) = says_more(failure, failed.detail.as_deref(), &failed.text) {
            said = said.child(el(&STYLES, "detail").tag("span").text(more.to_owned()));
        }
        let mut problem = Problem::new(
            id_of("failed", &failed.id),
            ProblemWords::Held(Box::new(said)),
        );
        if !ways.is_empty() {
            problem = problem.action(
                ways.into_iter()
                    .fold(el(&STYLES, "ways").tag("span"), |row, way| row.element(way)),
            );
        }
        Held::El(el(&STYLES, "failed").element(problem))
    }

    /// What a command printed: as far as it has come while it runs, and once it ended read from what was kept.
    fn command_output(&self, part: &ToolPart, ran: &Ran, named: bool) -> Terminal {
        let id = id_of("output", &part.id);
        let dress = |mut terminal: Terminal| {
            if let Some(command) = &part.command {
                terminal = terminal.printed_by(command.clone());
                if named {
                    terminal = terminal.command(command.clone());
                }
            }
            terminal
        };
        let lines = |text: &str| {
            let (last, earlier) = lines_of(text);
            let own = |lines: Vec<&str>| lines.into_iter().map(str::to_owned).collect::<Vec<_>>();
            (own(last), own(earlier))
        };
        match ran {
            Ran::Running { text, dropped } => {
                // What follows the last newline is the line still being written.
                let (whole, live) = text.rsplit_once('\n').unwrap_or(("", text));
                let (last, earlier) = if whole.is_empty() {
                    (Vec::new(), Vec::new())
                } else {
                    lines(whole)
                };
                dress(Terminal::new(id, last).earlier(earlier))
                    .omitted(*dropped)
                    .live(live.to_owned())
            }
            Ran::Ended { output } => {
                let ended = |mut terminal: Terminal| {
                    if let Some(exit) = part.exit {
                        terminal = terminal.exit(exit);
                    }
                    if let Some(error) = &output.error {
                        terminal = terminal.failure(error.clone());
                    }
                    terminal
                };
                if !output.kept {
                    let terminal = ended(dress(Terminal::new(id, Vec::new())));
                    return if output.lines.get() > 0.0 {
                        terminal.error(words().app.conversation.command_output.not_kept)
                    } else {
                        terminal
                    };
                }
                let read = self.reads.output(&self.thread_id, &part.id);
                if let Some(kept) = read.data() {
                    let (last, earlier) = lines(&kept.text);
                    let omitted = if kept.dropped.get() > 0.0 {
                        kept.dropped.get()
                    } else {
                        output.dropped.get()
                    };
                    return ended(dress(Terminal::new(id, last).earlier(earlier))).omitted(omitted);
                }
                match read.failed() {
                    Some(failed) => {
                        ended(dress(Terminal::new(id, Vec::new()))).error(failed.words())
                    }
                    None => dress(Terminal::new(id, Vec::new())).loading(true),
                }
            }
        }
    }

    /// A tool call, with what Althar has to say under it.
    fn tool(self: &Rc<Self>, part: &ToolPart, window: &mut Window, cx: &mut App) -> Vec<Held> {
        let text = &words().app.conversation.thread_blocks;
        let elsewhere = answered_elsewhere(part.answered_from.as_ref(), self.here.as_ref());
        // One Althar has something to say under, or answered elsewhere, stays the call it is, saying it.
        let plain = part.refused.is_none()
            && part.server.is_none()
            && part.why.is_none()
            && elsewhere.is_none();
        if plain && let Some(agent) = &part.sub_agent {
            let mut calls: Vec<Held> = agent
                .calls
                .iter()
                .flat_map(|call| self.tool(call, window, cx))
                .collect();
            if let Some(said) = &agent.said {
                calls.push(Held::El(
                    el(&STYLES, "reported")
                        .element(Markdown::new(id_of("reported", &part.id), said.clone())),
                ));
            }
            let agents = SubAgents::new(
                id_of("agent", &part.id),
                vec![SubAgent {
                    id: part.id.clone().into(),
                    label: agent.label.clone().into(),
                    model: None,
                    state: kit::tool_state(part.state),
                    meta: text
                        .sub_agent(agent.r#type.as_deref(), agent.calls.len() as f64)
                        .into(),
                    calls,
                }],
            );
            return vec![Held::part(agents, window, cx)];
        }
        if plain
            && part.state == ToolState::Done
            && let Some(web) = &part.web
        {
            let id = id_of("web", &part.id);
            return vec![match web {
                ToolCallItemContentWeb::Search(search) => Held::any(WebSearch::new(
                    id,
                    WebSearchProps {
                        query: search.query.clone().into(),
                        results: None,
                        default_open: false,
                    },
                )),
                ToolCallItemContentWeb::Fetch(fetch) => Held::any(WebFetch::new(
                    id,
                    WebFetchProps {
                        title: None,
                        url: fetch.url.clone().into(),
                        excerpt: None,
                        default_open: false,
                    },
                )),
            }];
        }
        // The row names something other than the command, so the command is said under it.
        let named = part
            .command
            .as_ref()
            .is_some_and(|command| part.target != *command);
        let long = part.command.as_ref().is_some_and(|command| {
            command.contains('\n') || command.encode_utf16().count() > LONG_COMMAND
        });
        let mut tool = Tool::new(
            id_of("tool", &part.id),
            kit::tool_kind(part.tool_kind),
            part.verb.clone(),
            part.target.clone(),
        )
        .state(kit::tool_state(part.state))
        .default_open(
            part.state == ToolState::Running && matches!(part.ran, Some(Ran::Running { .. })),
        );
        if let Some(skills) = part
            .skills
            .as_ref()
            .filter(|_| part.tool_kind == ToolKind::Run)
        {
            let names: Vec<&str> = skills.names.iter().map(String::as_str).collect();
            tool = tool.meta(text.read_skill(&names));
        }
        if let Some(mcp) = &part.mcp {
            let mut server = althar_kit_thread::mcp_act::McpServer::new(mcp.server.clone());
            if let Some(brand) =
                server_brand(&mcp.server).and_then(|brand| kit::brand(&format!("{brand:?}")))
            {
                server = server.brand(brand);
            }
            tool = tool.meta_element(server, mcp.server.clone());
        }
        if let Some(why) = &part.why {
            tool = tool.why(why.clone());
        }
        if let Some(elsewhere) = elsewhere {
            tool = tool.answered_from(elsewhere);
        }
        if let Some(command) = &part.command {
            tool = tool.copy(command.clone());
        }
        if let Some(exit) = part.exit.filter(|_| part.state == ToolState::Failed) {
            tool = tool.exit(exit);
        }
        if part.ran.is_some() {
            // Made as it is drawn: what a command printed is read only once its row opens.
            let (me, part) = (self.clone(), part.clone());
            tool = tool.output(lazy(move |_, _| {
                let ran = part.ran.as_ref().expect("a call that ran");
                me.command_output(&part, ran, named)
            }));
        } else if let Some(command) = part.command.as_ref().filter(|_| named) {
            tool = tool.output(CodeBlock::new(
                id_of("command", &part.id),
                command.clone(),
                text.shell,
            ));
        } else if long {
            tool = tool.output(gpui_kit::div());
        }
        let mut held = vec![Held::part(tool, window, cx)];
        if let Some(refused) = &part.refused {
            let words_said = text.refused(refused);
            let rules = LinkButton::new(id_of("rules", &part.id), text.rules).on_click({
                let press = self.act(ThreadAct::Rules);
                move |_, window, cx| press(window, cx)
            });
            held.push(Held::part(
                AltharLine::new(id_of("refused", &part.id), move |line| {
                    line.text(format!("{words_said} ")).inline(rules)
                }),
                window,
                cx,
            ));
        }
        if let Some(server) = &part.server {
            let agent = agent_name(server.agent_id.as_deref());
            let name = server_name(&server.name);
            let needs = server.down.as_str() == "needs-auth";
            let said = if needs {
                text.server.needs_auth(agent, &name)
            } else {
                text.server.failed(agent, &name)
            };
            let sign_in = server.agent_id.clone();
            let sign_in = sign_in.filter(|agent| needs && !self.agents_off.contains(agent));
            let sign_in = sign_in.map(|agent| {
                let press = self.act(ThreadAct::SignIn(agent));
                LinkButton::new(id_of("server-sign-in", &part.id), text.server.sign_in)
                    .on_click(move |_, window, cx| press(window, cx))
            });
            held.push(Held::part(
                AltharLine::new(id_of("server", &part.id), move |line| {
                    let line = line.text(format!("{said} "));
                    match sign_in {
                        Some(sign_in) => line.inline(sign_in),
                        None => line,
                    }
                })
                .tone(Tone::Warning),
                window,
                cx,
            ));
        }
        held
    }

    /// A part of a turn as the thread draws it: what it said, a thought, a tool call, its plan, a notice.
    pub fn part(self: &Rc<Self>, part: &Part, window: &mut Window, cx: &mut App) -> Vec<Held> {
        match part {
            Part::Message(message) => vec![self.markdown(message)],
            Part::Thought(thought) => {
                let mut reasoning = Reasoning::new(id_of("thought", &thought.id))
                    .source(thought.text.clone())
                    .live(thought.live);
                if let Some(took) = &thought.took {
                    reasoning = reasoning.took(took.clone());
                }
                vec![Held::part(reasoning, window, cx)]
            }
            Part::Tool(tool) => self.tool(tool, window, cx),
            Part::Plan { id, steps } => vec![Held::part(
                Plan::new(
                    id_of("plan", id),
                    steps
                        .iter()
                        .map(|step| PlanStep {
                            id: step.id.clone(),
                            label: step.label.clone(),
                            state: kit::plan_state(step.state),
                        })
                        .collect(),
                ),
                window,
                cx,
            )],
            Part::Notice(notice) => {
                // A review a lead offered asks with its buttons, and what didn't come in from other tools has Try again,
                // as each does standing on its own.
                match &notice.offer {
                    Some(NoticeItemContentOffer::Review(offer)) => {
                        let (id, ask) = (&notice.id, &notice.text);
                        return cards_view::review_offer(id, ask, offer, &self.cards, &self.names)
                            .into_iter()
                            .collect();
                    }
                    Some(NoticeItemContentOffer::BringIn(offer)) => {
                        return vec![cards_view::missed(
                            &notice.id,
                            &notice.text,
                            offer,
                            &self.cards,
                        )];
                    }
                    None => {}
                }
                if notice.tone == NoticeItemContentSeverity::Error {
                    return vec![self.failed_turn(notice, None, false)];
                }
                let class = if notice.tone == NoticeItemContentSeverity::Warning {
                    "warning"
                } else {
                    "info"
                };
                let mut held = vec![Held::El(
                    el(&STYLES, class).tag("p").text(notice.text.clone()),
                )];
                if let Some(detail) = &notice.detail {
                    held.push(Held::El(
                        el(&STYLES, "detail").tag("p").text(detail.clone()),
                    ));
                }
                held
            }
            Part::Pictures { id, pictures } => {
                vec![self.gallery(id, &shots_of(id, pictures), Vec::new())]
            }
            Part::Canvas { id, canvas } => vec![Held::any(CanvasLine::new(
                id_of("canvas", id),
                CanvasLineProps {
                    canvas: CanvasRef {
                        canvas_id: canvas.canvas_id.clone().into(),
                        name: canvas.name.clone().into(),
                        title: canvas.title.clone().into(),
                        kind: canvas_kind(canvas.canvas_kind.as_str(), canvas.entry.as_deref()),
                        version: Some(canvas.version.get() as u32),
                    },
                    action: match canvas.action {
                        CanvasItemContentAction::Opened => CanvasAction::Opened,
                        _ => CanvasAction::Published,
                    },
                    note: canvas.note.clone().map(Into::into),
                },
            ))],
            Part::Artifact { id, artifact } => vec![Held::any(self.artifact(id, artifact))],
        }
    }

    /// Pictures shown to the person, large, with those shown before small beside them.
    pub fn gallery(
        &self,
        id: &str,
        shots: &[super::evidence::GalleryShot],
        retaken: Vec<super::evidence::GalleryShot>,
    ) -> Held {
        let shown = |shot: &super::evidence::GalleryShot| GalleryShot {
            id: shot.id.clone().into(),
            caption: shot.caption.clone().into(),
            note: None,
            image: kit::evidence_image(&shot.shot),
        };
        Held::any(Gallery::new(
            id_of("gallery", id),
            GalleryProps {
                shots: shots.iter().map(shown).collect(),
                retaken: retaken.iter().map(shown).collect(),
            },
        ))
    }

    /// What a round's calls to the person's MCP servers did outside, each a card under its work.
    pub fn mcp_acts(&self, parts: &[Part], window: &mut Window, cx: &mut App) -> Vec<Held> {
        parts
            .iter()
            .filter_map(Part::as_tool)
            .filter(|part| part.state == ToolState::Done)
            .filter_map(|part| Some((part, part.mcp.as_ref().filter(|mcp| mcp.acts)?)))
            .map(|(part, mcp)| {
                let mut act =
                    McpAct::new(id_of("act", &part.id), mcp.server.clone(), mcp.did.clone());
                if let Some(brand) =
                    server_brand(&mcp.server).and_then(|brand| kit::brand(&format!("{brand:?}")))
                {
                    act = act.brand(brand);
                }
                if let Some(words) = &mcp.words {
                    act = act.words(words.clone());
                }
                if let Some(link) = &mcp.link {
                    act = act.link(link.clone());
                }
                Held::part(act, window, cx)
            })
            .collect()
    }

    /// What the project's allow rules let through, one quiet line which opens to each.
    pub fn rule_receipt(
        &self,
        id: &str,
        parts: &[Part],
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Held> {
        let items: Vec<AllowedItem> = parts
            .iter()
            .filter_map(Part::as_tool)
            .filter_map(|part| {
                let rule = part.allowed_by.as_ref()?;
                Some(AllowedItem {
                    id: part.id.clone().into(),
                    step: None,
                    cmd: part
                        .command
                        .clone()
                        .unwrap_or_else(|| part.target.clone())
                        .into(),
                    by: KitAllowedBy::Rule,
                    rule: Some(rule_words_of(rule).into()),
                    lead: None,
                    why: None,
                })
            })
            .collect();
        let says = &words().app.conversation.rule_receipt;
        (!items.is_empty()).then(|| {
            let (count, who) = (says.count(items.len() as f64), says.who(&self.project));
            let props = AllowedProps {
                items,
                project: self.project.clone().into(),
                open: None,
                default_open: false,
            };
            let line = Allowed::new(id_of("allowed", id), props).says(count, who);
            Held::part(line, window, cx)
        })
    }

    /// How a file opens in the person's editor, where one does.
    fn opens(&self, artifact: FileArtifact, file: &HandedFile) -> FileArtifact {
        match file.local.as_ref().filter(|_| self.editor) {
            Some(local) => artifact.on_open(self.act(ThreadAct::OpenFile(local.clone()))),
            None => artifact,
        }
    }

    /// What a turn handed back, standing under its words: its pictures as one set, each document it wrote as a card of
    /// how it starts, and any other file it pointed at, as a card.
    pub fn handed_back(&self, id: &str, handed: &Handed) -> Vec<Held> {
        let mut held = Vec::new();
        if !handed.pictures.is_empty() {
            held.push(Held::any(Shots::new(
                id_of("shots", id),
                handed
                    .pictures
                    .iter()
                    .map(|shot| KitShot {
                        id: shot.id.clone().into(),
                        image: kit::image(shot),
                    })
                    .collect(),
            )));
        }
        for file in &handed.documents {
            let version = (self.versions)(&file.whole);
            let read = self.reads.document(&self.thread_id, &file.whole, &version);
            let mut props = FileArtifactProps {
                path: file.shown.clone().into(),
                kind: file.kind.clone().into(),
                ..FileArtifactProps::default()
            };
            // One that can't be read is a plain file line, never a card with an error; only a too large one says so.
            let failed = read.failed();
            let too_large = failed.as_ref().is_some_and(|failed| {
                matches!(
                    &failed.error().code,
                    Some(althar_contract::ErrorCode::DocumentRefused(refused))
                        if refused.why.as_str() == "too_large"
                )
            });
            if failed.is_none() || too_large {
                props.source = Some(file.whole.clone().into());
                props.loading = read.data().is_none() && failed.is_none();
                props.error = failed.map(|failed| failed.words().into());
                if let Some(document) = read.data() {
                    props.body = Some(document.body.clone().into());
                    props.size = Some(bytes_text(document.bytes.get()).into());
                    props.lines = Some(document.lines.get());
                }
            }
            held.push(Held::any(self.opens(
                FileArtifact::new(id_of("document", &file.id), props),
                file,
            )));
        }
        for file in &handed.files {
            if file.local.is_some() && is_table(&file.shown) {
                held.push(Held::any(self.table(file)));
                continue;
            }
            // One Althar shows, a PDF, a workbook, a film, opens beside the thread as what it is.
            let shows = file.local.is_some() && shows_file(&file.shown);
            let own_app = (self.own_app.as_ref()).filter(|app| shows && app.opens(&file.whole));
            let text = &words().kit.files.file_viewer;
            let props = FileArtifactProps {
                path: file.shown.clone().into(),
                source: shows.then(|| file.whole.clone().into()),
                kind: file.kind.clone().into(),
                size: file.size.clone().map(Into::into),
                error: own_app
                    .filter(|app| app.unopened(&file.whole))
                    .map(|_| text.unopened.into()),
                shows,
                ..FileArtifactProps::default()
            };
            let artifact = FileArtifact::new(id_of("file", &file.id), props);
            held.push(Held::any(match own_app {
                Some(app) => {
                    let (app, whole) = (app.clone(), file.whole.clone());
                    (artifact.opens_in(text.open_app)).on_open(move |_, _| app.open(&whole))
                }
                None => self.opens(artifact, file),
            }));
        }
        held
    }

    /// A CSV or TSV the agent pointed at, read from where it is now: its first page's first rows as a small table, and how
    /// many there are, from that page where it is the whole file, otherwise counted to its end apart, so the rows show
    /// first.
    fn table(&self, file: &HandedFile) -> FileArtifact {
        let id = id_of("table", &file.id);
        let version = (self.versions)(&file.whole);
        let first = self.reads.table(&self.thread_id, &file.whole, &version);
        let (page, unread) = (first.data(), first.failed());
        let size = file.size.clone().map(SharedString::from);
        let mut props = FileArtifactProps {
            path: file.shown.clone().into(),
            kind: file.kind.clone().into(),
            size,
            ..FileArtifactProps::default()
        };
        // One that can't be read (gone, or not in a worktree) is a plain file line; one that doesn't read as a table, or
        // is too large to, says so.
        if unread
            .as_ref()
            .is_some_and(|unread| !no_table(unread, true))
        {
            return self.opens(FileArtifact::new(id, props), file);
        }
        let counted = page.as_ref().filter(|page| page.next.is_some()).map(|_| {
            self.reads
                .table_rows(&self.thread_id, &file.whole, &version)
        });
        let uncounted = counted.as_ref().and_then(|counted| counted.failed());
        let total = page.as_ref().and_then(|page| match page.next {
            None => Some(page.rows.len()),
            Some(_) => Some(counted.as_ref()?.data()?.rows.get() as usize),
        });
        props.source = Some(file.whole.clone().into());
        props.loading = page.is_none() && unread.is_none();
        // Rows that couldn't be counted (gone since, or grown too large) never will be: their line keeps no place for them.
        props.counting = Some(total.is_none() && uncounted.is_none());
        if let Some(page) = &page {
            props.size = Some(bytes_text(page.bytes.get()).into());
        }
        // Its first rows may read while a later one doesn't, which counting them finds.
        if let Some(refused) =
            unread.or_else(|| uncounted.filter(|uncounted| no_table(uncounted, false)))
        {
            // One that doesn't read as a table opens all the same, to its source under what is wrong.
            props.error = Some(refused.words().into());
            props.table = Some(TableRef::default());
        } else if let Some(page) = &page {
            props.table = Some(table_of(
                &page.head,
                std::iter::once(&**page),
                TABLE_FIRST,
                total,
            ));
        }
        self.opens(FileArtifact::new(id, props), file)
    }

    /// Its work's header: how long it worked, what it said on the way, what it does now, and whether it opens and to what, which
    /// needn't be made before it has been ([`has_opened`]).
    #[allow(clippy::too_many_arguments)]
    pub fn worked_for(
        self: &Rc<Self>,
        id: &str,
        took: &str,
        spent: Option<&Spent>,
        live: bool,
        on_the_way: Vec<(String, String)>,
        doing: Option<&super::parts::Doing>,
        (opens, trail): (bool, Vec<Held>),
        window: &mut Window,
        cx: &mut App,
    ) -> Held {
        let mut worked = WorkedFor::new(id_of("worked", id), took.to_owned())
            .live(live)
            .on_the_way(
                (on_the_way.into_iter())
                    .map(|(id, text)| (id.into(), text.into()))
                    .collect(),
                |id, text| Markdown::new(id_of("way", id), text.clone()).into_any_element(),
            );
        if let Some(spent) = spent {
            worked = worked.spent(spent_words(spent).into_iter().map(Into::into).collect());
            if let Some(most) = line_of(spent) {
                worked = worked.most(most);
            }
        }
        if let Some(doing) = doing {
            worked = worked.now([Held::El(work_now(
                doing.tool.map(|tool| glyph_of(kit::tool_kind(tool))),
                doing.text.clone(),
            ))]);
        }
        worked = worked.opens(opens);
        if !trail.is_empty() {
            worked = worked.held(trail);
        }
        Held::part(worked, window, cx)
    }

    fn turn(
        self: &Rc<Self>,
        block: &TurnBlock,
        last: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> Held {
        let said: Vec<&MessagePart> = block
            .said
            .iter()
            .filter_map(Part::as_message)
            .filter(|message| !message.text.trim().is_empty())
            .collect();
        let copy = said
            .iter()
            .map(|message| message.text.as_str())
            .collect::<Vec<_>>()
            .join("\n\n");
        // At work, what it said on the way so far; once it answers, that folds with the rest of its work.
        let working = block.live && !block.answering;
        let mut held = Landing::default();
        if !block.work.is_empty() {
            let on_the_way = if working {
                block
                    .work
                    .iter()
                    .filter_map(Part::as_message)
                    .filter(|message| !message.text.trim().is_empty())
                    .map(|message| (message.id.clone(), message.text.clone()))
                    .collect()
            } else {
                Vec::new()
            };
            let mut steps = (block.work.iter()).map(|part| self.part(part, window, cx));
            let opens = steps.any(|step| !step.is_empty());
            drop(steps);
            let worked = id_of("worked", &block.id);
            let trail = match *has_opened(&worked.into(), window, cx).read(cx) {
                true => (block.work.iter())
                    .flat_map(|part| self.part(part, window, cx))
                    .collect(),
                false => Vec::new(),
            };
            let time = block.spent.clone().map(|spent| Spent {
                total: spent.work,
                place: 0.0,
                session: 0.0,
                ..spent
            });
            let took = time
                .as_ref()
                .map_or_else(|| block.took.clone(), |time| duration(time.work));
            let worked = self.worked_for(
                &block.id,
                &took,
                time.as_ref(),
                working,
                on_the_way,
                block.doing.as_ref(),
                (opens, trail),
                window,
                cx,
            );
            held.add("worked", [worked]);
        }
        held.add(
            "receipt",
            self.rule_receipt(&block.id, &block.parts, window, cx),
        );
        for (at, part) in block.said.iter().enumerate() {
            let ends = last && !block.live && at + 1 == block.said.len();
            match part {
                // The thread's last turn, where it failed: the problem with its ways out beside it.
                Part::Notice(notice) if ends && notice.tone == NoticeItemContentSeverity::Error => {
                    let failed = self.failed_turn(notice, block.agent_id.as_deref(), true);
                    held.add(&notice.id, [failed]);
                }
                part => held.add(part.id(), self.part(part, window, cx)),
            }
        }
        held.add("handed", self.handed_back(&block.id, &block.handed));
        let mut turn = Turn::new(
            id_of("turn", &block.id),
            self.speaker(block.agent_id.as_deref(), block.model.as_deref()),
        )
        .at(block.at.clone())
        .landing(held);
        if !copy.is_empty() && !block.live {
            turn = turn.copy(copy);
        }
        if let Some(focus) = self.found(&block.id) {
            turn = turn.focus(focus);
        }
        Held::part(turn, window, cx)
    }

    /// The focus a block takes, where a search found it.
    fn found(&self, id: &str) -> Option<FocusHandle> {
        let found = self.found.as_ref().filter(|(found, _)| found == id);
        found.map(|(_, focus)| focus.clone())
    }

    /// What the person said, with what was sent with it. `on_failed`: the failed last turn's Try again is the one for it.
    fn you(&self, block: &YouBlock, on_failed: bool, window: &mut Window, cx: &mut App) -> Held {
        let mut you = You::new(id_of("you", &block.id))
            .moves(block.r#move.clone())
            .at(block.at.clone())
            .delivery(kit::delivery(block.delivery));
        if let Some(focus) = self.found(&block.id) {
            you = you.focus(focus);
        }
        if !block.text.is_empty() {
            you = match block.links.is_empty() {
                true => you.said(block.text.clone()),
                false => you.said_with(said_with_links(&block.text, &block.links)),
            };
        }
        if self.undoable.contains(&block.id) {
            you = you.on_undo(self.act(ThreadAct::UndoFrom(block.id.clone())));
        }
        // Not sent: trying the thread again starts its agent to read it. Held for the person: their Try again sends it.
        if matches!(block.delivery, Delivery::NotSent | Delivery::Held)
            && self.ways_out
            && !on_failed
        {
            you = you.on_send_again(self.act(ThreadAct::TryAgain));
        }
        let mut attached = self.previews.borrow().sent_attachments(&block.pictures);
        attached.extend(file_attachments(
            &block.files,
            !is_sending(&block.id),
            shows_file,
        ));
        if !attached.is_empty() {
            you = you
                .attach(attached.into_iter().map(kit::attachment).collect())
                .file_of(sent_file);
        }
        if !block.links.is_empty() {
            let links = (block.links.iter().enumerate()).filter_map(|(at, link)| {
                unfurled(id_of("link", &format!("{}:{at}", block.id)), link)
            });
            you = you.unfurl(links);
        }
        if let Some(comments) = &block.comments {
            let said = comments.iter().fold(El::new(), |all, comment| {
                let excerpt = CommentExcerpt::new(
                    id_of("comment", &comment.id),
                    ShownComment {
                        id: comment.id.clone().into(),
                        lines: commented_lines(
                            comment.side,
                            comment.start,
                            comment.end,
                            comment.under,
                            &comment.code,
                        ),
                        path: comment.path.clone().into(),
                        note: comment.note.clone().into(),
                    },
                );
                all.element(if self.opens_comments {
                    excerpt.on_open(self.act(ThreadAct::OpenComment {
                        id: comment.id.clone(),
                        path: comment.path.clone(),
                    }))
                } else {
                    excerpt
                })
            });
            you = you.comments(said.into_any_element());
        }
        Held::part(you, window, cx)
    }

    /// Something heard from outside, as a quoted note: who, what they did, where, and what they said.
    fn arrival(&self, block: &ArrivalBlock, window: &mut Window, cx: &mut App) -> Held {
        let text = &words().app.conversation.thread_blocks;
        let arrival = &block.arrival;
        let place = match (&arrival.path, arrival.line) {
            (None, _) => arrival.r#where.clone(),
            (Some(path), None) => format!("{} · {path}", arrival.r#where),
            (Some(path), Some(line)) => format!("{} · {path}:{}", arrival.r#where, line.get()),
        };
        let verb = heard_verb(arrival);
        let checks = arrival.kind == ArrivalItemContentKind::Checks;
        let names = |names: &[String]| names.to_vec();
        let body = if checks {
            let failing = names(&arrival.failing);
            let optional = names(arrival.optional.as_deref().unwrap_or_default());
            let refs = |names: &[String]| -> Vec<String> { names.to_vec() };
            let mut said = Vec::new();
            for (all, words_for) in [(refs(&failing), true), (refs(&optional), false)] {
                if all.is_empty() {
                    continue;
                }
                let all: Vec<&str> = all.iter().map(String::as_str).collect();
                said.push(if words_for {
                    text.failing(&all)
                } else {
                    text.optional(&all)
                });
            }
            let said: Vec<&str> = said.iter().map(String::as_str).collect();
            Some(text.checks_said(&said)).filter(|said| !said.is_empty())
        } else {
            arrival.text.clone().filter(|text| !text.is_empty())
        };
        let from = arrival.from.clone().unwrap_or_default();
        let mut arrived = Arrived::new(id_of("arrived", &block.id), place.clone())
            .from(arrival.from.clone())
            .verb(Some(verb.clone()))
            .at(Some(block.at.clone()))
            .count(Some(block.count as u32))
            .mark(kit::brand(&format!("{:?}", product_brand(arrival.source))))
            .item(block.id.clone());
        let logs = logs_of(&arrival.logs);
        if body.is_some() || !logs.is_empty() {
            let (said, id) = (body.clone(), block.id.clone());
            arrived = arrived.body(move |mut within| {
                if let Some(said) = said {
                    within = within.element(Markdown::new(id_of("arrived-said", &id), said));
                }
                if !logs.is_empty() {
                    within = within.element(FailedLogs::new(id_of("arrived-logs", &id), logs));
                }
                within
            });
        }
        let link = |name: &str, label: String, act: ThreadAct| {
            let press = self.act(act);
            LinkButton::new(id_of(name, &block.id), label)
                .on_click(move |_, window, cx| press(window, cx))
        };
        if arrival.outsider {
            let said = text.outsider(&from);
            let pass = body.map(|body| {
                link(
                    "pass-on",
                    text.pass_on.to_owned(),
                    ThreadAct::PassOn(text.passed(&from, &verb, &place, &body)),
                )
            });
            arrived = arrived.foot(move |foot| {
                let foot = foot.child(El::new().tag("span").text(said));
                match pass {
                    Some(pass) => foot.element(pass),
                    None => foot,
                }
            });
        } else if let Some(bot) = &arrival.bot {
            let trusting = self.trusting.get(&block.id);
            let said = match trusting {
                _ if bot.trusted => text.bot.heard(&bot.name),
                Some(Trusting::Trusted) => text.bot.trusted(&bot.name),
                Some(Trusting::Failed(why)) => why.clone(),
                Some(Trusting::Sent) | None => text.bot.quiet(&bot.name),
            };
            let offered = !bot.trusted && trusting != Some(&Trusting::Trusted);
            let trust = offered.then(|| {
                let sent = trusting == Some(&Trusting::Sent);
                let label = match sent {
                    true => text.bot.trusting.to_owned(),
                    false => text.bot.trust(&bot.name),
                };
                let (item, login) = (block.id.clone(), bot.login.clone());
                link("trust-bot", label, ThreadAct::TrustBot { item, login }).disabled(sent)
            });
            arrived = arrived.foot(move |foot| {
                let foot = foot.child(El::new().tag("span").text(said));
                match trust {
                    Some(trust) => foot.element(trust),
                    None => foot,
                }
            });
        }
        Held::part(arrived, window, cx)
    }

    /// A line of Althar's that stands on its own.
    #[allow(clippy::too_many_arguments)]
    pub fn notice_line(
        &self,
        id: &str,
        text: &str,
        tone: NoticeItemContentSeverity,
        links: Option<&[althar_contract::NoticeItemContentLink]>,
        details: Option<&str>,
        logs: Option<&[CheckLogShown]>,
        window: &mut Window,
        cx: &mut App,
    ) -> Held {
        let links: Vec<Link> = links
            .unwrap_or_default()
            .iter()
            .map(|link| Link {
                label: link.label.clone(),
                url: link.url.clone(),
                at: link.at.map(|at| at.get()),
            })
            .collect();
        let mut line = AltharLine::new(id_of("line", id), self.linked(id, text, &links)).tone(
            if tone == NoticeItemContentSeverity::Info {
                Tone::Info
            } else {
                Tone::Warning
            },
        );
        if let Some(details) = details {
            line = line.details(details.to_owned());
        }
        if let Some(logs) = logs {
            line = line.logs(logs_of(logs));
        }
        Held::part(line, window, cx)
    }

    /// The whole of one thing Althar did: its sentence, logs and raw answer, or the summary a compaction kept.
    fn more(&self, id: &str, more: &LineMore) -> impl FnOnce(El) -> El + 'static + use<> {
        let drawn = match more {
            LineMore::Summary { text } => el(&LINES, "summary")
                .id(id_of("summary-scroll", id))
                .element(Markdown::new(id_of("summary", id), text.clone())),
            LineMore::Setting { change } => match cards_view::setting(id, change, &self.cards) {
                Held::El(drawn) => drawn,
                Held::Any(drawn) | Held::Words(drawn) => El::new().element(drawn),
            },
            LineMore::Said {
                text,
                links,
                details,
                logs,
            } => {
                let mut said = el(&LINES, "said");
                if !text.is_empty() {
                    said = said.child(self.linked(id, text, links)(El::new().tag("p")));
                }
                if let Some(logs) = logs {
                    said = said.element(FailedLogs::new(id_of("more-logs", id), logs_of(logs)));
                }
                if let Some(details) = details {
                    said =
                        said.element(NoteDetails::new(id_of("more-details", id), details.clone()));
                }
                said
            }
        };
        move |within| within.child(drawn)
    }

    /// What `block` says of the time as it is drawn at `tick`, for its row to be drawn again as that is another.
    pub fn times(&self, block: &Block, tick: i64) -> Times {
        Times::of(block, tick, self.now, |artifact| {
            self.artifact_when(artifact)
        })
    }

    /// The same of an agent's parts.
    pub fn times_of<'a>(&self, parts: impl IntoIterator<Item = &'a Part>) -> Times {
        Times::of_parts(parts, |artifact| self.artifact_when(artifact))
    }

    fn line_row(&self, line: &Line) -> SystemLineRow {
        let said = words_of(line);
        let mut row =
            SystemLineRow::new(id_of("row", &line.id), said.clone()).item(Some(line.id.clone()));
        if let Some(at) = &line.at {
            row = row.when(clock(at, self.now), at.clone());
        }
        if let Some(more) = &line.more {
            row = row.children(self.more(&line.id, more));
        }
        row
    }

    /// What Althar did between two messages, as the kit's quiet line: one thing alone opens to the whole of it, several to
    /// a row each.
    fn lines(&self, block: &LinesBlock, window: &mut Window, cx: &mut App) -> Held {
        let summary = summary_of(&block.lines, block.now.as_deref());
        let id = id_of("lines", &block.id);
        let line = match block.lines.as_slice() {
            [only] => {
                let said = if summary.is_empty() {
                    String::new()
                } else {
                    words_of(only)
                };
                let line = SystemLine::new(id, said.clone()).now(block.now.clone());
                match &only.more {
                    None => line.said(self.linked(&only.id, &said, &only.links)),
                    Some(more) => {
                        let more = SystemLineDetail::new(self.more(&only.id, more));
                        line.held([Held::part(more, window, cx)])
                    }
                }
            }
            lines => {
                let rows = SystemLineRows::new(
                    id_of("rows", &block.id),
                    lines
                        .iter()
                        .map(|line| self.line_row(line))
                        .collect::<Vec<_>>(),
                );
                SystemLine::new(id, summary)
                    .now(block.now.clone())
                    .held([Held::part(rows, window, cx)])
            }
        };
        Held::part(line, window, cx)
    }

    /// Althar setting up the task's worktree before its lead starts: a line across the thread, and where it failed the
    /// end of what it printed.
    fn setup(
        &self,
        id: &str,
        setup: &althar_contract::SetupItemContent,
        window: &mut Window,
        cx: &mut App,
    ) -> Vec<Held> {
        let text = &words().app.conversation.thread_blocks.setup;
        let standing = setup_standing(setup);
        let own = |all: &Option<Vec<String>>| all.clone();
        let (cloned, copied) = (own(&setup.cloned), own(&setup.copied));
        let refs = |all: &'_ Option<Vec<String>>| -> Option<Vec<String>> { all.clone() };
        let (cloned, copied) = (refs(&cloned), refs(&copied));
        let cloned: Option<Vec<&str>> = cloned
            .as_ref()
            .map(|all| all.iter().map(String::as_str).collect());
        let copied: Option<Vec<&str>> = copied
            .as_ref()
            .map(|all| all.iter().map(String::as_str).collect());
        let shown = SetupShown {
            kept: setup.kept,
            repository: &setup.repository,
            cloned: cloned.as_deref(),
            copied: copied.as_deref(),
        };
        let named = WorkerCantFetchItem {
            repository: &setup.repository,
        };
        let missing: Vec<&str> = setup
            .ended
            .as_ref()
            .and_then(|ended| ended.missing.as_ref())
            .map(|missing| missing.iter().map(String::as_str).collect())
            .unwrap_or_default();
        let line = match standing {
            SetupStanding::Running => text.running(&shown),
            SetupStanding::Done => text.done(&shown),
            SetupStanding::Failed => text.failed(&AppConversationThreadBlocksSetupFailedSetup {
                kept: setup.kept,
                repository: &setup.repository,
            }),
            SetupStanding::Stopped => text.stopped(&named),
            SetupStanding::Missing => text.missing(&named, &missing),
        };
        let mut held = vec![Held::part(
            ThreadDivider::said(id_of("setup", id), IconName::Terminal, line),
            window,
            cx,
        )];
        if matches!(standing, SetupStanding::Failed | SetupStanding::Missing)
            && let Some(ended) = &setup.ended
        {
            let lines = ended
                .last
                .as_deref()
                .map(|last| last.split('\n').map(str::to_owned).collect())
                .unwrap_or_default();
            let mut terminal =
                Terminal::new(id_of("setup-output", id), lines).command(setup.command.clone());
            if let Some(code) = ended.code {
                terminal = terminal.exit(code.get());
            }
            if ended.timed_out {
                terminal = terminal.failure(text.timed_out);
            }
            held.push(Held::part(terminal, window, cx));
        }
        held
    }

    /// An agent's question, where it asked it: answered here, it says what was said at once, and so it stays once the
    /// runtime says so.
    fn question(&self, question: &QuestionItemContent) -> Held {
        let asked: Vec<QuestionPart> = parts_of(&question.fields)
            .into_iter()
            .map(|part| QuestionPart {
                id: part.id.into(),
                question: part.question.into(),
                header: part.header.map(Into::into),
                options: part
                    .options
                    .into_iter()
                    .map(|option| QuestionOption {
                        id: option.id.into(),
                        label: option.label.into(),
                        note: option.note.map(Into::into),
                    })
                    .collect(),
                multiple: part.multiple,
                words: Some(part.words),
            })
            .collect();
        let mut props = QuestionProps {
            title: (question.fields.len() > 1).then(|| question.message.clone().into()),
            parts: asked,
            memory: Some(format!("question:{}", question.attention_id).into()),
            ..QuestionProps::default()
        };
        let id = id_of("question", &question.attention_id);
        if question.state == QuestionItemContentState::Withdrawn {
            let withdrawn = question_text().withdrawn;
            props.withdrawn = Some(
                match question.withdrawn {
                    Some(althar_contract::QuestionItemContentWithdrawn::Task) => withdrawn.task,
                    _ => withdrawn.turn,
                }
                .into(),
            );
            return Held::any(Question::new(id, props));
        }
        let mine = self
            .answers
            .get(&question.attention_id)
            .cloned()
            .unwrap_or_default();
        let kept = question.answers.as_ref().map(|answers| {
            picked_of(
                &answers
                    .iter()
                    .map(|(id, said)| (id.clone(), said.clone()))
                    .collect(),
            )
        });
        let answered = question.state == QuestionItemContentState::Answered;
        let answer = if answered {
            kept.or(mine.sent)
        } else {
            mine.sent
        };
        if answered {
            props.answered_from =
                answered_elsewhere(question.answered_from.as_ref(), self.here.as_ref())
                    .map(Into::into);
        }
        props.answer = Some(answer.as_ref().map(kit_answer));
        props.answering = mine.answering;
        props.error = mine.error.map(Into::into);
        props.focus_on_mount = self.asking.as_deref() == Some(question.attention_id.as_str());
        let (on, attention_id) = (self.on.clone(), question.attention_id.clone());
        Held::any(
            Question::new(id, props).on_answer(move |answer, window, cx| {
                let picked = from_kit(answer);
                on(
                    ThreadAct::Answer {
                        attention_id: attention_id.clone(),
                        answers: answers_of(&picked).into_iter().collect(),
                        picked,
                    },
                    window,
                    cx,
                )
            }),
        )
    }

    /// The agent about to say something: its turn, thinking, where its words will take its place.
    pub fn waiting(&self, block: &super::blocks::WaitingBlock) -> El {
        thinking(
            id_of("thinking", &block.id),
            None,
            block.took.clone().map(Into::into),
            block.slow,
        )
    }

    /// A block as every thread draws it. `last` is the thread's last turn or wait, whose failure has its ways out;
    /// `on_failed`, a message that turn took and holds.
    pub fn block(
        self: &Rc<Self>,
        block: &Block,
        last: bool,
        on_failed: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> Vec<Held> {
        let text = &words().app.conversation.thread_blocks;
        match block {
            Block::You(you) => vec![self.you(you, on_failed, window, cx)],
            Block::Turn(turn) => vec![self.turn(turn, last, window, cx)],
            Block::Arrival(arrival) => vec![self.arrival(arrival, window, cx)],
            Block::Divider(line) => vec![self.notice_line(
                &line.id,
                &line.text,
                line.tone,
                line.links.as_deref(),
                line.details.as_deref(),
                line.logs.as_deref(),
                window,
                cx,
            )],
            Block::Lines(lines) => vec![self.lines(lines, window, cx)],
            // Gone as it should, it is among the lines between messages; one that failed stands.
            Block::Compacted(compacted) => {
                let status = compacted.status.as_str();
                let said = text.compaction.line(
                    status,
                    compacted.span.as_deref(),
                    compacted.error.as_deref(),
                );
                let tone = if status == "failed" {
                    NoticeItemContentSeverity::Warning
                } else {
                    NoticeItemContentSeverity::Info
                };
                vec![self.notice_line(&compacted.id, &said, tone, None, None, None, window, cx)]
            }
            Block::Interrupted { .. } => vec![Held::part(Interrupted, window, cx)],
            Block::Question { question, .. } => vec![self.question(question)],
            Block::Setup { id, setup } => self.setup(id, setup, window, cx),
            Block::MergeLine { id, line } => vec![Held::any(MergeLine::new(
                id_of("merge-line", id),
                MergeLineProps {
                    rows: line
                        .rows
                        .iter()
                        .filter_map(|row| {
                            Some(MergeLineRow {
                                number: row.number.get() as u64,
                                title: row.title.clone().into(),
                                url: row.url.clone().into(),
                                state: kit::named(row.state.as_str())?,
                                reason: row.reason.clone().map(Into::into),
                            })
                        })
                        .collect(),
                    branch: line.branch.clone().map(Into::into),
                    label: None,
                },
            ))],
            Block::Run { id, run } => vec![self.run(id, run)],
            Block::Push { id, at, request } => vec![self.push(id, at, request)],
            Block::Waiting(waiting) => {
                let agent = self
                    .session
                    .as_ref()
                    .map(|session| session.agent_id.as_str());
                let turn = Turn::new(id_of("turn", &waiting.id), self.speaker(agent, None))
                    .held([Held::El(self.waiting(waiting))]);
                vec![Held::part(turn, window, cx)]
            }
            Block::Offer(super::blocks::OfferBlock {
                id,
                text,
                offer: NoticeItemContentOffer::Review(offer),
                ..
            }) => cards_view::review_offer(id, text, offer, &self.cards, &self.names)
                .into_iter()
                .collect(),
            Block::Offer(super::blocks::OfferBlock {
                id,
                text,
                offer: NoticeItemContentOffer::BringIn(offer),
                ..
            }) => vec![cards_view::missed(id, text, offer, &self.cards)],
            Block::Card { id, card } => self
                .card
                .as_ref()
                .and_then(|draw| draw(id, card, window, cx))
                .into_iter()
                .collect(),
            Block::Draft { id, draft } => {
                vec![cards_view::draft(id, draft, &self.cards, self.now)]
            }
            Block::Changes { id, changes } => vec![cards_view::changes(id, changes, &self.cards)],
            Block::TaskAsk { id, ask } => {
                vec![cards_view::task_ask(id, ask, &self.cards, &self.on)]
            }
            Block::Review { id, review } => cards_view::reviewed_with(id, review, window, cx)
                .into_iter()
                .chain([cards_view::review(id, review, &self.cards)])
                .collect(),
            Block::SmallChange { card, .. } => self
                .small
                .as_ref()
                .map(|draw| draw(card))
                .into_iter()
                .collect(),
            Block::ModelMove { id, r#move } => {
                vec![cards_view::model_move(id, r#move, &self.cards, &self.names)]
            }
            Block::Setting { id, change } => vec![cards_view::setting(id, change, &self.cards)],
            Block::Automation { id, automation } => {
                (self.automation.as_ref()).map_or_else(Vec::new, |draw| draw(id, automation))
            }
            // A step's report is a task's, and its thread draws it in its rounds.
            Block::Step(_) => Vec::new(),
            Block::Artifact { id, artifact } => vec![Held::any(self.artifact(id, artifact))],
        }
    }

    /// A run of the project Althar started, where it was asked for.
    fn run(&self, id: &str, run: &althar_contract::RunItemContent) -> Held {
        use althar_kit_thread::run_card::{RunCard, RunCardProps, RunEnded, RunOutput};

        use crate::shared::cards::run_of::{RunOutput as Printed, name_of};

        let (console, running) = (self.cards.console(&run.launch_id), run.ended.is_none());
        let props = RunCardProps {
            r#where: run.r#where.clone().into(),
            own_thread: run.task_id.is_some() && run.task_id == self.task_id,
            name: name_of(run).map(Into::into),
            command: run.command.clone().into(),
            url: (run.url.as_deref()).map(|url| address_of(url, run.shown.as_deref()).into()),
            ended: run.ended.as_ref().map(|ended| RunEnded {
                code: ended.code.map(|code| code.get()),
                stopped: ended.stopped,
                last: ended.last.clone().map(Into::into),
            }),
            output: Some(match console.output(running) {
                Printed::Pending => RunOutput::default(),
                Printed::Text(text) => RunOutput {
                    text: Some(text.into()),
                    error: None,
                },
                Printed::Error(why) => RunOutput {
                    text: None,
                    error: Some(why.into()),
                },
            }),
            output_open: Some(console.is_open()),
            default_output_open: false,
        };
        let mut card = RunCard::new(id_of("run", id), props)
            .on_output_open_change(move |open, _, _| console.set_open(open, running));
        if let Some(url) = &run.url {
            card = card.on_open(self.act(ThreadAct::OpenRun(
                url.clone(),
                RunOpen {
                    id: run.launch_id.clone(),
                    shown: run.shown.clone(),
                    task_id: run.task_id.clone(),
                    runnable_id: run.runnable_id.clone(),
                },
            )));
        }
        card = if run.ended.is_none() {
            card.on_stop(self.act(ThreadAct::StopRun(run.launch_id.clone())))
        } else {
            card.on_run_again(self.act(ThreadAct::RunAgain(RanAt {
                task_id: run.task_id.clone(),
                runnable_id: run.runnable_id.clone(),
                at: ref_of(run),
            })))
        };
        if run_failed(run) {
            card = card.on_help(self.act(ThreadAct::HelpRun(Box::new(run.clone()))));
        }
        Held::any(card)
    }

    /// The lead asking the person to push its new commits, up to the head it shows.
    fn push(&self, id: &str, at: &str, request: &althar_contract::PushRequestItemContent) -> Held {
        use althar_kit_thread::push_request::{
            PushBlocked, PushRequest, PushRequestCommit, PushRequestProps, PushState,
        };
        let by = self
            .session
            .as_ref()
            .map(|session| self.model_of(Some(&session.agent_id), None).name);
        let props = PushRequestProps {
            r#where: request.r#where.clone().into(),
            by: by.map(Into::into),
            commits: request
                .commits
                .iter()
                .map(|commit| PushRequestCommit {
                    sha: commit.sha.clone().into(),
                    subject: commit.subject.clone().into(),
                })
                .collect(),
            count: Some(request.count.get() as usize),
            state: match request.state.as_str() {
                "pushed" => PushState::Pushed,
                "replaced" => PushState::Replaced,
                "closed" => PushState::Closed,
                _ => PushState::Open,
            },
            moved: request.moved,
            blocked: request
                .blocked
                .as_ref()
                .map(|blocked| match blocked.as_str() {
                    "rewritten" => PushBlocked::Rewritten,
                    "behind" => PushBlocked::Behind,
                    _ => PushBlocked::Unknown,
                }),
            at: Some(at.to_owned().into()),
            pushing: self.pushing.contains(&request.url),
        };
        Held::any(
            PushRequest::new(id_of("push", id), props)
                .on_push(self.act(ThreadAct::Push {
                    head: request.head.clone(),
                    url: request.url.clone(),
                }))
                .on_open(self.act(ThreadAct::OpenUrl(request.url.clone()))),
        )
    }
}

/// The margin under an artifact's picture (ArtifactPicture.module.css, `.picture`), in px.
pub const UNDER_ARTIFACT: f32 = 6.;

/// How a block ends, which the block after it is spaced against.
pub fn ending_of(block: &Block) -> Ending {
    match block {
        Block::You(_) => Ending {
            rhythm: Some(Rhythm::You),
            ..Ending::default()
        },
        // A turn that said something and is over ends in its actions.
        Block::Turn(turn) => Ending {
            rhythm: None,
            actions: !turn.live
                && turn.said.iter().any(|part| {
                    part.as_message()
                        .is_some_and(|message| !message.text.trim().is_empty())
                }),
            ..Ending::default()
        },
        Block::Artifact { .. } => Ending {
            under: UNDER_ARTIFACT,
            ..Ending::default()
        },
        _ => Ending::default(),
    }
}

/// Althar's mark, as what the coordinator says is signed with.
pub fn althar_mark(id: &'static str) -> AnyElement {
    let props = HalftoneMarkProps {
        size: 15.,
        rise: false,
    };
    HalftoneMark::from_props(id, props).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(label: &str, url: &str, at: Option<f64>) -> Link {
        Link {
            label: label.into(),
            url: url.into(),
            at,
        }
    }

    #[test]
    fn links_each_label_where_it_says_it_starts_or_at_its_next_appearance() {
        let pieces = linked_words(
            "test / linux and test failed on #12",
            &[
                link("#12", "u12", None),
                link("test", "utest", Some(17.0)),
                link("gone", "nowhere", None),
            ],
        );
        assert_eq!(
            pieces,
            vec![
                LinkedPiece::Words("test / linux and test failed on ".into()),
                LinkedPiece::Link {
                    label: "#12".into(),
                    url: "u12".into()
                },
            ]
        );
        let placed = linked_words(
            "test / linux and test failed",
            &[link("test", "utest", Some(17.0))],
        );
        assert_eq!(
            placed[1],
            LinkedPiece::Link {
                label: "test".into(),
                url: "utest".into()
            }
        );
        assert_eq!(placed[0], LinkedPiece::Words("test / linux and ".into()));
    }

    /// Sorted by an order that holds for any three of them, or the sort itself panics.
    #[test]
    fn links_many_labels_where_only_some_say_where_they_start() {
        let text: String = (0..64).map(|n| format!("l{n:02} ")).collect();
        let links: Vec<Link> = (0..64)
            .map(|n| {
                let at = (n % 3 != 0).then(|| f64::from((n * 37) % 64 * 4));
                link(&format!("l{:02}", (n * 37) % 64), "u", at)
            })
            .collect();
        let pieces = linked_words(&text, &links);
        assert!(
            pieces
                .iter()
                .any(|piece| matches!(piece, LinkedPiece::Link { .. }))
        );
    }

    #[test]
    fn says_the_agents_own_words_only_where_they_say_more() {
        assert_eq!(
            says_more(
                Some("auth_required"),
                Some("Authentication required"),
                "Signed out."
            ),
            None
        );
        assert_eq!(says_more(None, Some("It failed."), "It failed"), None);
        assert_eq!(says_more(None, Some("  "), "It failed"), None);
        assert_eq!(
            says_more(None, Some("connection reset by peer"), "It failed"),
            Some("connection reset by peer")
        );
    }

    #[test]
    fn names_a_server_as_a_person_says_it() {
        assert_eq!(server_name("linear-server"), "Linear");
        assert_eq!(server_name("mcp_github"), "Github");
        assert_eq!(server_name("Sentry"), "Sentry");
    }
}
