//! The person's chats on this computer, on no project (docs/decisions/tasks.md, "Asides"; the renderer's
//! `features/home/useChats.ts`): the tasks on Scratch of the place the home keeps for them (`Machine.chats`), read from its
//! board. Those pinned come first, the one pinned last at the top, then the rest, the latest first; those archived, by
//! the person or after a quiet week, are apart. Pinning, unpinning, renaming and archiving show at once, the runtime
//! catching up behind, and one it refuses comes back with a line saying why. A chat started from the home's ask shows from
//! the press, in the list after the pinned and open in the middle with the person's words, while its task is made and its
//! words go to it; it is its own conversation once its thread has them. Made a task, a chat goes to the project's
//! coordinator as a message, with everything the person said in it, and the person with it. It shows among the archived at
//! once, and is put away only once the coordinator has taken it; where it hasn't, it is back as it was, with a line
//! saying why.
//!
//! Where the place is, and which project the chats' calls are listed under (`useChatPlace`), is the home's: this takes the
//! place it is given. Pins are read (`keys::pins`) where the workspace can be asked for them.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;
use std::sync::Arc;

use althar_client::reads::Watch;
use althar_client::reads::keys;
use althar_client::{Failed, Pressed, Presses, Workspace, command_id};
use althar_contract::{
    BoardTask, Lane, MarkTaskDonePayload, PinTaskPayload, PlanStep, RenameTaskPayload, SendPayload,
    StartTaskPayload, ThreadItem, ThreadSnapshot, calls,
};
use althar_store::screens::Board;
use althar_store::wire::CollectionKey;
use althar_words::{types::AppProjectsChats, words};
use jiff::Timestamp;

use super::hand_off::{said_in_chat, task_of_chat};
use crate::data::Holds;
use crate::data::boards::board_snapshot_of;
use crate::model::{Scope, State};
use crate::shared::composer::drafts::{Drafts, draft_key};
use crate::shared::composer::open_coordinator::{Coordinators, Said};
use crate::shared::items::model::{Message, Sendings, with_queued};
use crate::shared::tasks::aside_title;
use crate::shared::unsent::Unsent;
use crate::shared::words::ago;

/// How long an archive the runtime took waits for the board to say so, before the board is believed again, in ms.
pub const BELIEVED: u64 = 10_000;

/// The chats' own words.
pub fn chats_text() -> &'static AppProjectsChats {
    &words().app.projects.chats
}

/// A chat as its row is given it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChatRow {
    pub id: String,
    pub title: String,
    /// When it was last said to, already worded: just now, 9 Dec.
    pub when: String,
    pub pinned: bool,
    /// Its agent is at it.
    pub live: bool,
    /// It waits on the person.
    pub waiting: bool,
}

/// The chats as the list takes them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Listing {
    /// Not put away, in the order shown: pinned first, then those starting, then the latest.
    pub chats: Vec<ChatRow>,
    pub archived: Vec<ChatRow>,
}

/// The chat open in the home's middle: one starting, shown from the press, or a chat with its thread.
#[derive(Clone, Debug, PartialEq)]
pub enum OpenChat {
    Starting {
        task_id: String,
        title: String,
        items: Vec<ThreadItem>,
    },
    Chat {
        task_id: String,
        thread_id: String,
        title: String,
        pinned: bool,
        archived: bool,
    },
}

/// A project a chat is made a task in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectRef {
    pub id: String,
    pub name: String,
}

/// What the model asks of the home's route.
#[derive(Clone)]
pub struct Ways {
    /// Opens a chat in the middle, by its task.
    pub on_open: Rc<dyn Fn(&str)>,
    /// Back to the home, from a chat that went.
    pub on_back: Rc<dyn Fn()>,
}

/// A chat started here, while its task is made and its first words go.
#[derive(Clone)]
struct Starting {
    title: String,
    items: Vec<ThreadItem>,
    at: String,
    /// Its thread, once it has the words.
    thread_id: Option<String>,
}

#[derive(Clone, Copy)]
struct Pinning {
    pinned: bool,
    at: u64,
}

#[derive(Default)]
struct Core {
    open: Option<String>,
    pinning: Vec<(String, Pinning)>,
    archiving: BTreeSet<String>,
    handing: BTreeSet<String>,
    renamed: Vec<(String, String)>,
    starting: Vec<(String, Starting)>,
    failed: Option<String>,
    start_failed: Option<String>,
}

type Source = Rc<dyn Fn() -> Vec<Arc<BoardTask>>>;

struct Inner {
    workspace: Rc<Workspace>,
    scope: Scope,
    drafts: Drafts,
    coordinators: Coordinators,
    place: Option<String>,
    ways: Ways,
    presses: Presses,
    source: Source,
    pins: Option<Watch<Vec<String>>>,
    /// What the place's board holds of the store, for as long as the chats are listed.
    _holds: RefCell<Holds>,
    sendings: RefCell<Sendings>,
    core: State<Core>,
    /// Titles that didn't hold, by task.
    unsent: Unsent,
}

/// The chats of a place, and the chat open.
pub struct ChatsModel {
    inner: Rc<Inner>,
}

/// A chat's title as its row and its moves say it, in quotes, or the chat where it has none.
fn quoted(title: &str) -> String {
    chats_text().quoted(title)
}

/// When a chat was last said to, or made.
fn last_at(task: &BoardTask) -> &str {
    task.latest
        .as_ref()
        .map_or(task.created_at.as_str(), |latest| latest.at.as_str())
}

fn is_settled(task: &BoardTask) -> bool {
    task.phase == althar_contract::TaskPhase::Settled
}

impl ChatsModel {
    /// The chats of `place` (none where this home keeps none), read from the store's board of it.
    pub fn new(
        workspace: Rc<Workspace>,
        drafts: &Drafts,
        coordinators: &Coordinators,
        place: Option<String>,
        ways: Ways,
        scope: &Scope,
    ) -> ChatsModel {
        let store = workspace.clone();
        let id = place.clone();
        // The place's chats as last read, for as long as the store's board of it is the same: hundreds, asked for several
        // times each time the home is drawn.
        type Read = (Arc<Board>, Vec<Arc<BoardTask>>);
        let read: RefCell<Option<Read>> = RefCell::default();
        let source: Source = Rc::new(move || {
            let Some(id) = &id else {
                return Vec::new();
            };
            let synced = store.synced();
            let snapshot = synced.snapshot();
            let board = synced.store().screens().board(id).read(&snapshot);
            let mut read = read.borrow_mut();
            if let Some((was, chats)) = read.as_ref()
                && Arc::ptr_eq(was, &board)
            {
                return chats.clone();
            }
            let chats: Vec<_> = (board_snapshot_of(&board).into_iter())
                .flat_map(|board| board.tasks)
                .filter(|task| task.scratch == Some(true))
                .map(Arc::new)
                .collect();
            *read = Some((board, chats.clone()));
            chats
        });
        ChatsModel::from_source(workspace, drafts, coordinators, place, ways, scope, source)
    }

    /// The chats a source gives, in place of the store's board of the place.
    pub fn from_source(
        workspace: Rc<Workspace>,
        drafts: &Drafts,
        coordinators: &Coordinators,
        place: Option<String>,
        ways: Ways,
        scope: &Scope,
        source: Source,
    ) -> ChatsModel {
        let told = {
            let scope = scope.clone();
            move || scope.changed()
        };
        let pins = place
            .as_deref()
            .filter(|_| workspace.calls().can_call("GetPins"))
            .map(|place| workspace.reads().watch(&keys::pins(place), true, told));
        let mut holds = Holds::new(workspace.clone());
        if let Some(place) = &place {
            holds.set(vec![
                CollectionKey::Projects,
                CollectionKey::open(place.clone()),
                CollectionKey::settled(place.clone()),
            ]);
        }
        ChatsModel {
            inner: Rc::new(Inner {
                workspace,
                scope: scope.clone(),
                drafts: drafts.clone(),
                coordinators: coordinators.clone(),
                place,
                ways,
                presses: Presses::new(),
                source,
                pins,
                _holds: RefCell::new(holds),
                sendings: RefCell::new(Sendings::default()),
                core: State::new(Core::default(), scope),
                unsent: Unsent::new(scope),
            }),
        }
    }

    /// The chat open in the middle, by its task: the home route's `chat`.
    pub fn set_open(&self, open: Option<&str>) {
        self.inner.core.update_if(|core| {
            let next = open.map(str::to_owned);
            let changed = core.open != next;
            core.open = next;
            changed
        });
    }

    fn chats(&self) -> Vec<Arc<BoardTask>> {
        (self.inner.source)()
            .into_iter()
            .filter(|task| task.scratch == Some(true))
            .collect()
    }

    /// What the board says now of what was shown from a press: an archive, a rename and a start it agrees with are the
    /// board's from then on.
    pub fn refresh(&self) {
        let chats = self.chats();
        self.inner.core.update_if(|core| {
            let before = (
                core.archiving.len(),
                core.renamed.len(),
                core.starting.len(),
            );
            core.archiving.retain(|id| {
                chats
                    .iter()
                    .find(|task| &task.task_id == id)
                    .is_none_or(|task| !is_settled(task))
            });
            core.renamed.retain(|(id, title)| {
                chats
                    .iter()
                    .find(|task| &task.task_id == id)
                    .is_none_or(|task| &task.title != title)
            });
            core.starting.retain(|(id, one)| {
                one.thread_id.is_none()
                    || !chats
                        .iter()
                        .any(|task| &task.task_id == id && task.unsaid != Some(true))
            });
            before
                != (
                    core.archiving.len(),
                    core.renamed.len(),
                    core.starting.len(),
                )
        });
    }

    /// The pins as the person's presses left them, the one pinned last first.
    pub fn pins(&self) -> Vec<String> {
        let read: Vec<String> = self
            .inner
            .pins
            .as_ref()
            .and_then(Watch::data)
            .map(|pins| pins.as_ref().clone())
            .unwrap_or_default();
        self.inner.core.read(|core| {
            let mut ours: Vec<(&String, &Pinning)> = core
                .pinning
                .iter()
                .filter(|(_, one)| one.pinned)
                .map(|(id, one)| (id, one))
                .collect();
            ours.sort_by_key(|one| std::cmp::Reverse(one.1.at));
            let mut all: Vec<String> = ours.into_iter().map(|(id, _)| id.clone()).collect();
            all.extend(
                read.into_iter()
                    .filter(|id| !core.pinning.iter().any(|(one, _)| one == id)),
            );
            all
        })
    }

    /// A chat's title, as renamed here or as the board has it.
    fn titled(core: &Core, task: &BoardTask) -> String {
        core.renamed
            .iter()
            .find(|(id, _)| id == &task.task_id)
            .map_or_else(|| task.title.clone(), |(_, title)| title.clone())
    }

    /// The rows of the list, as of `now`: the chats, and those archived.
    pub fn listing(&self, now: Timestamp) -> Listing {
        self.refresh();
        let chats = self.chats();
        let pins = self.pins();
        self.inner.core.read(|core| {
            let settled = |task: &BoardTask| {
                is_settled(task)
                    || core.archiving.contains(&task.task_id)
                    || core.handing.contains(&task.task_id)
            };
            let row = |task: &BoardTask, pinned: bool| {
                let title = Self::titled(core, task);
                ChatRow {
                    id: task.task_id.clone(),
                    title: if title.is_empty() {
                        chats_text().untitled.to_owned()
                    } else {
                        title
                    },
                    when: ago(last_at(task), now),
                    pinned,
                    waiting: task.phase == althar_contract::TaskPhase::Waiting,
                    live: task.phase == althar_contract::TaskPhase::Running
                        && task.unsaid != Some(true)
                        && task.phase != althar_contract::TaskPhase::Waiting,
                }
            };
            let starting = |id: &str| core.starting.iter().any(|(one, _)| one == id);
            let shown: Vec<&Arc<BoardTask>> = chats
                .iter()
                .filter(|task| {
                    !starting(&task.task_id)
                        && !settled(task)
                        && (task.unsaid != Some(true)
                            || core.open.as_deref() == Some(task.task_id.as_str()))
                })
                .collect();
            let pinned: Vec<ChatRow> = pins
                .iter()
                .flat_map(|id| shown.iter().filter(move |task| &task.task_id == id))
                .map(|task| row(task, true))
                .collect();
            let mut rest: Vec<&&Arc<BoardTask>> = shown
                .iter()
                .filter(|task| !pins.contains(&task.task_id))
                .collect();
            rest.sort_by(|a, b| last_at(b).cmp(last_at(a)));
            let mut started: Vec<&(String, Starting)> = core.starting.iter().collect();
            started.sort_by(|a, b| b.1.at.cmp(&a.1.at));
            let started: Vec<ChatRow> = started
                .into_iter()
                .map(|(id, one)| ChatRow {
                    id: id.clone(),
                    title: one.title.clone(),
                    when: ago(&one.at, now),
                    live: true,
                    ..ChatRow::default()
                })
                .collect();
            let mut archived: Vec<&Arc<BoardTask>> =
                chats.iter().filter(|task| settled(task)).collect();
            archived.sort_by(|a, b| {
                let (a_now, b_now) = (
                    core.archiving.contains(&a.task_id),
                    core.archiving.contains(&b.task_id),
                );
                match (a_now, b_now) {
                    (true, _) => std::cmp::Ordering::Less,
                    (_, true) => std::cmp::Ordering::Greater,
                    _ => b
                        .settled_at
                        .as_deref()
                        .unwrap_or("")
                        .cmp(a.settled_at.as_deref().unwrap_or("")),
                }
            });
            Listing {
                chats: pinned
                    .into_iter()
                    .chain(started)
                    .chain(rest.into_iter().map(|task| row(task, false)))
                    .collect(),
                archived: archived.into_iter().map(|task| row(task, false)).collect(),
            }
        })
    }

    /// The chat open, by its task: one starting, as the board has it, or as a thread of it the window has read.
    pub fn opened(&self) -> Option<OpenChat> {
        self.refresh();
        let chats = self.chats();
        let pins = self.pins();
        let reads = self.inner.workspace.reads();
        self.inner.core.read(|core| {
            let open = core.open.clone()?;
            let own = core
                .starting
                .iter()
                .find(|(id, _)| id == &open)
                .map(|(_, one)| one);
            if let Some(own) = own
                && own.thread_id.is_none()
            {
                return Some(OpenChat::Starting {
                    task_id: open,
                    title: own.title.clone(),
                    items: own.items.clone(),
                });
            }
            let task = chats.iter().find(|one| one.task_id == open);
            let thread_id = own
                .and_then(|one| one.thread_id.clone())
                .or_else(|| task.map(|task| task.thread_id.clone()))
                .or_else(|| {
                    reads.keys("thread", None).into_iter().find_map(|key| {
                        let thread = reads.get::<ThreadSnapshot>(&key)?;
                        (thread.task.id == open).then(|| thread.thread_id.clone())
                    })
                })?;
            Some(OpenChat::Chat {
                task_id: open.clone(),
                thread_id,
                title: core
                    .renamed
                    .iter()
                    .find(|(id, _)| id == &open)
                    .map(|(_, title)| title.clone())
                    .or_else(|| own.map(|one| one.title.clone()))
                    .unwrap_or_else(|| {
                        task.map_or_else(String::new, |task| Self::titled(core, task))
                    }),
                pinned: pins.contains(&open),
                archived: task.is_some_and(|task| {
                    is_settled(task)
                        || core.archiving.contains(&open)
                        || core.handing.contains(&open)
                }),
            })
        })
    }

    fn title_of(&self, task_id: &str) -> String {
        let chats = self.chats();
        self.inner.core.read(|core| {
            quoted(
                &core
                    .renamed
                    .iter()
                    .find(|(id, _)| id == task_id)
                    .map(|(_, title)| title.clone())
                    .or_else(|| {
                        core.starting
                            .iter()
                            .find(|(id, _)| id == task_id)
                            .map(|(_, one)| one.title.clone())
                    })
                    .unwrap_or_else(|| {
                        chats
                            .iter()
                            .find(|one| one.task_id == task_id)
                            .map_or_else(String::new, |task| task.title.clone())
                    }),
            )
        })
    }

    /// Why the person's last move on a chat didn't go through.
    pub fn failed(&self) -> Option<String> {
        self.inner.core.read(|core| core.failed.clone())
    }

    pub fn dismiss(&self) {
        self.inner.core.update(|core| core.failed = None);
    }

    /// Why the last chat started here didn't start.
    pub fn start_failed(&self) -> Option<String> {
        self.inner.core.read(|core| core.start_failed.clone())
    }

    pub fn dismiss_start(&self) {
        self.inner.core.update(|core| core.start_failed = None);
    }

    /// Pins a chat, or takes its pin off: at once, taken back where the runtime refuses.
    pub fn pin(&self, task_id: &str, pinned: bool) {
        let Some(place) = self.inner.place.clone() else {
            return;
        };
        self.inner.core.update(|core| core.failed = None);
        let title = self.title_of(task_id);
        let inner = self.inner.clone();
        let (id, back_id, kept_id) = (task_id.to_owned(), task_id.to_owned(), task_id.to_owned());
        let drop_pin = |inner: &Rc<Inner>, id: &str, at: u64| {
            inner.core.update(|core| {
                if core
                    .pinning
                    .iter()
                    .any(|(one, pin)| one == id && pin.at == at)
                {
                    core.pinning.retain(|(one, _)| one != id);
                }
            });
        };
        let send = self
            .inner
            .workspace
            .calls()
            .call::<calls::PinTask>(PinTaskPayload {
                command_id: command_id(),
                pinned,
                task_id: task_id.to_owned(),
                extra: Default::default(),
            });
        let (shown, kept, back) = (inner.clone(), inner.clone(), inner);
        self.inner.presses.press(
            self.inner.workspace.runtime().spawn.as_ref(),
            Pressed::new(
                move |at| {
                    shown.core.update(|core| {
                        core.pinning.retain(|(one, _)| one != &id);
                        core.pinning.push((id.clone(), Pinning { pinned, at }));
                    });
                },
                send,
                move |failed, at| {
                    drop_pin(&back, &back_id, at);
                    let text = chats_text();
                    let said = if pinned {
                        text.pin_failed(&title, &failed.words())
                    } else {
                        text.unpin_failed(&title, &failed.words())
                    };
                    back.core.update(|core| core.failed = Some(said));
                },
            )
            .kept(move |(), at| {
                // The pins as the runtime has them now, then the press's own no more.
                let reads = kept.workspace.reads().clone();
                let read = keys::pins(&place);
                let fetched = reads.fetch(&read, Lane::Immediate);
                let again = kept.clone();
                kept.scope.detach(async move {
                    let _ = fetched.await;
                    again.core.update(|core| {
                        if core
                            .pinning
                            .iter()
                            .any(|(one, pin)| one == &kept_id && pin.at == at)
                        {
                            core.pinning.retain(|(one, _)| one != &kept_id);
                        }
                    });
                });
            }),
        );
    }

    /// Renames a chat: at once, in its row and its bar, taken back where the runtime refuses.
    pub fn rename(&self, task_id: &str, title: &str) {
        if self.inner.place.is_none() || !self.chats().iter().any(|task| task.task_id == task_id) {
            return;
        }
        self.inner.core.update(|core| core.failed = None);
        let was = self.title_of(task_id);
        let sending = self.inner.unsent.say(task_id, title);
        let send = self
            .inner
            .workspace
            .calls()
            .call::<calls::RenameTask>(RenameTaskPayload {
                command_id: command_id(),
                task_id: task_id.to_owned(),
                title: title.to_owned(),
                extra: Default::default(),
            });
        let (shown, back) = (self.inner.clone(), self.inner.clone());
        let (id, back_id, name, back_name) = (
            task_id.to_owned(),
            task_id.to_owned(),
            title.to_owned(),
            title.to_owned(),
        );
        self.inner.presses.press(
            self.inner.workspace.runtime().spawn.as_ref(),
            Pressed::new(
                move |_| {
                    shown.core.update(|core| {
                        core.renamed.retain(|(one, _)| one != &id);
                        core.renamed.push((id, name));
                    });
                },
                send,
                move |failed, _| {
                    back.core.update(|core| {
                        core.renamed
                            .retain(|(one, title)| !(one == &back_id && title == &back_name));
                        core.failed = Some(chats_text().rename_failed(&was, &failed.words()));
                    });
                    sending.went(false);
                },
            ),
        );
    }

    /// The title the person gave a chat that didn't go through, to rename it from.
    pub fn title_unsent(&self, task_id: &str) -> Option<String> {
        self.inner.unsent.of(task_id)
    }

    /// Archives a chat: at once, taken back where the runtime refuses; the one open goes back to the home, or `then`
    /// is done in its place.
    pub fn archive(&self, task_id: &str, then: Option<Box<dyn FnOnce()>>) {
        if !self.chats().iter().any(|task| task.task_id == task_id) {
            return;
        }
        self.inner.core.update(|core| core.failed = None);
        let title = self.title_of(task_id);
        let send = self
            .inner
            .workspace
            .calls()
            .call::<calls::MarkTaskDone>(MarkTaskDonePayload {
                command_id: command_id(),
                task_id: task_id.to_owned(),
                extra: Default::default(),
            });
        let (shown, kept, back) = (self.inner.clone(), self.inner.clone(), self.inner.clone());
        let (id, kept_id, back_id) = (task_id.to_owned(), task_id.to_owned(), task_id.to_owned());
        self.inner.presses.press(
            self.inner.workspace.runtime().spawn.as_ref(),
            Pressed::new(
                move |_| {
                    let open_now = shown.core.update(|core| {
                        core.archiving.insert(id.clone());
                        core.open.clone()
                    });
                    match then {
                        Some(then) => then(),
                        None if open_now.as_deref() == Some(id.as_str()) => (shown.ways.on_back)(),
                        None => {}
                    }
                },
                send,
                move |failed, _| {
                    back.core.update(|core| {
                        core.archiving.remove(&back_id);
                        core.failed = Some(chats_text().archive_failed(&title, &failed.words()));
                    });
                },
            )
            .kept(move |(), _| {
                // The board is believed again if it hasn't said so by then.
                let again = kept.clone();
                let wait = kept.scope.sleep(BELIEVED);
                kept.scope.detach(async move {
                    wait.await;
                    again.core.update(|core| {
                        core.archiving.remove(&kept_id);
                    });
                });
            }),
        );
    }

    /// Makes a chat a task in a project: the person goes to its conversation at once (`go`), and the coordinator is told,
    /// with all the person said in the chat, read from its thread; the chat is put away once the coordinator took it, and
    /// stays, with why, where it didn't.
    pub fn make_task(&self, task_id: &str, project: ProjectRef, go: Box<dyn FnOnce()>) {
        let chats = self.chats();
        let Some(chat) = chats.iter().find(|task| task.task_id == task_id) else {
            return;
        };
        let thread_id = chat.thread_id.clone();
        let title = self.inner.core.read(|core| Self::titled(core, chat));
        self.inner.core.update(|core| core.failed = None);
        let (calls, coordinators) = (
            self.inner.workspace.calls().clone(),
            self.inner.coordinators.clone(),
        );
        let project_id = project.id.clone();
        let said_title = title.clone();
        // What became of it: nothing to hand over, or not taken, or not reached, in words; or handed.
        let send = async move {
            let said = said_in_chat(&calls, &thread_id).await?;
            if said.is_empty() {
                return Ok(Err(chats_text().nothing_said.to_owned()));
            }
            let words = task_of_chat(&said_title, &said);
            Ok(
                match coordinators.say_to_coordinator(&project_id, &words).await {
                    Said::Taken => Ok(()),
                    Said::Refused => Err(chats_text().not_taken.to_owned()),
                    Said::Unclaimed => Err(chats_text().not_reached.to_owned()),
                },
            )
        };
        let (shown, kept, back) = (self.inner.clone(), self.inner.clone(), self.inner.clone());
        let (id, kept_id, back_id) = (task_id.to_owned(), task_id.to_owned(), task_id.to_owned());
        let (kept_title, back_title) = (title.clone(), title);
        let (kept_project, back_project) = (project.name.clone(), project.name);
        let model = ChatsModel {
            inner: self.inner.clone(),
        };
        let fail = move |inner: &Rc<Inner>, id: &str, title: &str, project: &str, why: &str| {
            inner.core.update(|core| {
                core.handing.remove(id);
                core.failed = Some(chats_text().hand_off_failed(&quoted(title), project, why));
            });
        };
        let failing = fail;
        self.inner.presses.press(
            self.inner.workspace.runtime().spawn.as_ref(),
            Pressed::new(
                move |_| {
                    shown.core.update(|core| {
                        core.handing.insert(id);
                    });
                    go();
                },
                Box::pin(send),
                move |failed: Failed, _| {
                    failing(&back, &back_id, &back_title, &back_project, &failed.words());
                },
            )
            .kept(move |outcome: Result<(), String>, _| match outcome {
                Ok(()) => {
                    model.archive(&kept_id, None);
                    kept.core.update(|core| {
                        core.handing.remove(&kept_id);
                    });
                }
                Err(why) => fail(&kept, &kept_id, &kept_title, &kept_project, &why),
            }),
        );
    }

    /// A chat on no project, from the home's ask: open at once with the person's words, while its task is made, on
    /// `lead`, and the words go to its thread. Where it didn't start, the home is back, the words in its composer, and a
    /// line says why.
    pub fn start(&self, body: &str, lead: PlanStep) {
        let words = body.trim().to_owned();
        let Some(place) = self.inner.place.clone() else {
            return;
        };
        if words.is_empty() {
            return;
        }
        let task_id = format!("task_{}", command_id().trim_start_matches("cmd_"));
        let title = aside_title(&words);
        let now = althar_words::clock::now().to_string();
        let (sending, items) = self.inner.sendings.borrow_mut().sending(
            &[],
            &Message {
                text: words.clone(),
                ..Message::default()
            },
            &now,
        );
        let calls = self.inner.workspace.calls().clone();
        let reads = self.inner.workspace.reads().clone();
        let (start_place, send_words, send_title, send_id) =
            (place, words.clone(), title.clone(), task_id.clone());
        let send = async move {
            let started = calls
                .call::<calls::StartTask>(StartTaskPayload {
                    project_id: start_place,
                    title: send_title,
                    steps: vec![lead],
                    chat: Some(true),
                    task_id: Some(send_id),
                    command_id: command_id(),
                    ..Default::default()
                })
                .await?;
            calls
                .call::<calls::Send>(SendPayload {
                    thread_id: started.thread_id.clone(),
                    body: send_words,
                    disposition: althar_contract::Disposition::AfterCurrent,
                    command_id: command_id(),
                    canvas_comments: None,
                    comments: None,
                    dictated: None,
                    files: None,
                    images: None,
                    extra: Default::default(),
                })
                .await?;
            // Its thread, read with the words: the chat opens on them, without a skeleton between.
            let _ = reads
                .fetch(&keys::thread(&started.thread_id), Lane::Immediate)
                .await;
            Ok(started.thread_id)
        };
        let (shown, kept, back) = (self.inner.clone(), self.inner.clone(), self.inner.clone());
        let (id, kept_id, back_id) = (task_id.clone(), task_id.clone(), task_id);
        let (kept_sending, back_sending) = (sending.clone(), sending);
        let back_words = words.clone();
        self.inner.presses.press(
            self.inner.workspace.runtime().spawn.as_ref(),
            Pressed::new(
                move |_| {
                    shown.core.update(|core| {
                        core.starting.push((
                            id.clone(),
                            Starting {
                                title,
                                items,
                                at: now,
                                thread_id: None,
                            },
                        ));
                        core.start_failed = None;
                    });
                    (shown.ways.on_open)(&id);
                    shown.drafts.sent(draft_key::HOME);
                },
                Box::pin(send),
                move |failed: Failed, _| {
                    back.sendings.borrow_mut().release_sending(&back_sending);
                    let open = back.core.update(|core| {
                        core.starting.retain(|(one, _)| one != &back_id);
                        core.start_failed = Some(chats_text().start_failed(&failed.words()));
                        core.open.clone()
                    });
                    // What the person wrote in it meanwhile comes back with the words it began with, after them: its own
                    // composer goes with it.
                    let meanwhile = draft_key::chat(&back_id);
                    let written = back.drafts.text(&meanwhile);
                    let words = match written.trim().is_empty() {
                        true => back_words,
                        false => with_queued(&back_words, &written),
                    };
                    back.drafts.sent(&meanwhile);
                    back.drafts
                        .set_text(draft_key::HOME, |now| with_queued(now, &words));
                    if open.as_deref() == Some(back_id.as_str()) {
                        (back.ways.on_back)();
                    }
                },
            )
            .kept(move |thread_id: String, _| {
                kept.sendings.borrow_mut().release_sending(&kept_sending);
                // What the person wrote meanwhile goes on in the thread's own composer.
                let written = kept.drafts.text(&draft_key::chat(&kept_id));
                if !written.is_empty() {
                    kept.drafts.set_text(&draft_key::task(&thread_id), |now| {
                        with_queued(now, &written)
                    });
                    kept.drafts.sent(&draft_key::chat(&kept_id));
                }
                kept.core.update(|core| {
                    if let Some((_, one)) = core.starting.iter_mut().find(|(id, _)| id == &kept_id)
                    {
                        one.thread_id = Some(thread_id);
                    }
                });
            }),
        );
    }
}
