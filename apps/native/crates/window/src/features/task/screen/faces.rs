//! The three faces of a task: its conversation, its graph and its outputs.

use althar_contract::{
    AttentionRequestKind, HeardAttentionRequest, Service, TaskKind, TaskPhase, ThreadItem,
    ThreadSnapshot,
};
use althar_kit::css::el;
use althar_kit::text::selectable;
use althar_kit_chrome::task_waits::{WaitedByTask, WaitsForTask};
use althar_kit_outputs::{NoOutputs, NoOutputsProps};
use althar_kit_reads::shell::{CanvasRef, ThreadShellProvider};
use althar_kit_thread::part::Held;
use althar_kit_thread::task_face::{TaskFace, clear};
use althar_kit_thread::virtual_blocks::{DrawnOf, Ending, VirtualBlocks};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, Context, IntoElement as _, ParentElement as _, Styled as _, Window, div,
};
use jiff::Timestamp;
use std::rc::Rc;

use super::{Row, STYLES, TaskScreen, end_walk};
use crate::features::browser::host::{hide, links};
use crate::features::canvases::model::OpenCanvas;
use crate::features::connections::panel_view::connect_panel;
use crate::features::connections::walk::{Connect, Opens as Walks};
use crate::features::task::calls_view::{OnCall, calls};
use crate::features::task::changes::ran_last;
use crate::features::task::computer_view::ComputerHere;
use crate::features::task::graph::task_graph_of;
use crate::features::task::graph_view;
use crate::features::task::issues::waiting_issues;
use crate::features::task::model::presses;
use crate::features::task::no_outputs::{looked_of, nothing_of};
use crate::features::task::opening_view::{file_all, issues};
use crate::features::task::outcome::outcome_of;
use crate::features::task::outputs::has_outputs;
use crate::features::task::outputs_view::{PutOn, Shown, outputs};
use crate::features::task::rounds_view::{Reviewing, reviewing_line};
use crate::features::task::standing::{Face, took_of};
use crate::model::moved;
use crate::navigation::Place;
use crate::shared::cards::put_on_host::{HostConnection, PutOnHost, host_choices, thing_on};
use crate::shared::code::view::Steps;
use crate::shared::conversation::moving::{messages_of, moving, stands_on};
use crate::shared::conversation::quote_selected::quote_selected;
use crate::shared::tasks::{Waiting, open_blockers};
use crate::shared::thread::blocks::Block;
use crate::shared::thread::kit;
use crate::shared::thread::rounds::RoundBlock;
use crate::shared::thread::rows::RowsOf;
use crate::shared::thread::view::earlier_turns;
use crate::shared::words::service_of_product;
use crate::views::parts;

impl TaskScreen {
    /// What is open beside the thread, on its workbench: as wide as the person drew it.
    pub(super) fn conversation_face(
        &mut self,
        head: &Rc<ThreadSnapshot>,
        items: &Rc<Vec<ThreadItem>>,
        now: Timestamp,
        window: &mut Window,
        cx: &mut Context<TaskScreen>,
    ) -> AnyElement {
        let rounds = self.made(head, items, now, cx);
        let rounds_drawn = rounds.draws.clone();
        let rows_drawn = rounds.clone();
        let rows = RowsOf::new(head, items, self.heard, self.conversation().pending());
        let tick = self.tick(head, now);
        let revealed = self.revealed.borrow().clone();
        let count = rounds.blocks.len();
        let moves = messages_of(rounds.blocks.iter().filter_map(|block| match &**block {
            RoundBlock::Block(block) => Some(block),
            _ => None,
        }));
        let queued = self.model.queued(head, items);
        let stood = stands_on(items, self.heard, self.conversation().pending());
        let me = cx.entity().downgrade();
        let me_too = me.clone();
        let on_call: OnCall = {
            let me = me.clone();
            Rc::new(move |act, _, cx| {
                let _ = me.update(cx, |this, cx| this.call(act, cx));
            })
        };
        let earlier = (
            self.earlier.reading(),
            self.earlier.failed().map(str::to_owned),
        );
        let (permitting, refused) = (self.permitting, Rc::new(self.refused.clone()));
        let (closing_head, drawn) = (head.clone(), rounds.clone());
        let reviewing = self.reviewing(head, now);
        let (files, filing) = (
            self.model.clone(),
            self.conversation().busy().contains(presses::FILE_ISSUES),
        );
        let waiting = waiting_issues(items).len();
        let opening_head = head.clone();
        let opening_model = (!self.model.earlier()).then(|| self.model.clone());
        let by = self.stuck_by();
        if self
            .computer
            .as_ref()
            .is_none_or(|here| here.task_id() != head.task.id)
        {
            self.computer = ComputerHere::new(&head.task.id, cx);
        }
        let screen = cx.entity().downgrade();
        // Nothing under what was said but the room at its end.
        let roomed = reviewing.is_none()
            && waiting <= 1
            && calls(&closing_head, permitting, &refused, &by, now, &on_call).is_empty()
            && (self.computer.as_ref()).is_none_or(|here| here.drawn(&screen).is_none());
        let opens = (earlier.clone(), opening_model.is_some());
        let render = move |at: usize, window: &mut Window, cx: &mut App| -> Vec<Held> {
            if at == 0 {
                let me = me.clone();
                let earlier = earlier_turns(&earlier, move |cx| {
                    let _ = me.update(cx, |this, cx| this.read_earlier(cx).detach());
                });
                // The issues it came from head the whole thread.
                let heads = opening_model
                    .as_ref()
                    .and_then(|model| issues(&opening_head, model));
                return heads.map(Held::El).into_iter().chain(earlier).collect();
            }
            if at <= count {
                #[cfg(feature = "test-hooks")]
                crate::views::breaking::draw();
                return drawn.draw(at - 1, window, cx);
            }
            let mut held: Vec<Held> = reviewing
                .iter()
                .map(|reviewing| Held::any(reviewing_line(reviewing)))
                .collect();
            if waiting > 1 {
                held.push(Held::El(file_all(waiting, filing, &files)));
            }
            held.extend(calls(
                &closing_head,
                permitting,
                &refused,
                &by,
                now,
                &on_call,
            ));
            // What the turn at work uses on this computer, under it, where the person is reading.
            let using = screen
                .upgrade()
                .and_then(|this| this.read(cx).computer.as_ref()?.drawn(&screen));
            held.extend(using.map(|card| Held::part(card, window, cx)));
            held.push(Held::El(clear()));
            held
        };
        let ending = move |at: usize| {
            if at == 0 || at > count {
                Ending::default()
            } else {
                rounds.ending(at - 1)
            }
        };
        self.opened.code().set_task(Some(&head.task.id));
        self.opened.set_worktree(head.task.worktree.as_deref());
        let list = VirtualBlocks::new(&self.blocks, render)
            // Its rounds; what opens the thread and what closes it are drawn with it.
            .drawn_from(move |at| {
                if at == 0 {
                    return Some(DrawnOf::new(opens.clone()).every_frame());
                }
                // What the person said moves between the thread and the queue, by the frame.
                let moves = |at: usize| {
                    let block = rows_drawn.blocks.get(at).map(Rc::as_ref);
                    matches!(block, Some(RoundBlock::Block(Block::You(_))))
                };
                if !(1..=count).contains(&at) || moves(at - 1) {
                    return None;
                }
                Some(DrawnOf::around(Row {
                    of: rows.clone(),
                    block: rows_drawn.block(at - 1)?,
                    revealed: revealed.clone(),
                    times: rows_drawn.times(at - 1, tick),
                }))
            })
            .ending(ending)
            .roomed(roomed)
            .label(words().app.task.view.thread);
        let face = TaskFace::new("task-face")
            .under(self.within)
            .clear_of(self.pill)
            .blocks(&self.blocks, list)
            .selecting({
                let model = self.model.clone();
                quote_selected(&self.selection, self.voice.as_ref(), move |words| {
                    model.composer().quote(words)
                })
            })
            .composer(parts::view(&self.composer));
        // Code opened since takes a canvas's place, as a canvas opened takes its.
        let on_top = self.opened.code().is_on_top();
        if self.canvas.is_some() && self.opened.is_open() && !on_top {
            self.canvas = None;
            self.beside = None;
        }
        // And a page's, which the app still has: `p` shows it again.
        if self.beside.is_some() && self.opened.is_open() && self.canvas.is_none() {
            self.beside = None;
            hide(&head.task.id, cx);
        }
        self.opened.set_editor({
            let (me, worktree) = (cx.entity().downgrade(), head.task.worktree.clone());
            let editor = self.editor(head).is_some();
            move |path| {
                let path = crate::shared::items::handed::editor_path(path, worktree.as_deref())
                    .filter(|_| editor)?;
                let me = me.clone();
                Some(Rc::new(move |_: &mut Window, cx: &mut App| {
                    if let Some(me) = me.upgrade() {
                        me.read(cx).open_file(Some(path.clone()));
                    }
                }))
            }
        });
        // Code a canvas names is over it, until it goes back.
        let (beside, opened) = (self.beside.clone().filter(|_| !on_top), self.opened.clone());
        opened.code().set_steps(opened.code().is_open().then(|| {
            let steps = cx.entity().downgrade();
            Steps {
                items: self.said().into(),
                go: Rc::new(move |by, _, cx| {
                    let _ = steps.update(cx, |this, cx| this.step(by > 0, cx));
                }),
            }
        }));
        let page = beside.is_some() || opened.is_page();
        let versions = rounds_drawn.versions.clone();
        let ran = ran_last(items);
        let me = cx.entity();
        let face = (self.benches).lay(face, page, window, cx, |width, _, _| match beside {
            Some(beside) => Some(opened.code().over(div().size_full().child(beside))),
            None => opened.is_open().then(|| {
                let key = (width.to_bits(), ran.clone());
                let draw =
                    move |this: &mut TaskScreen, window: &mut Window, cx: &mut Context<_>| {
                        this.opened
                            .panel(
                                width,
                                althar_words::clock::now(),
                                &ran,
                                &*versions,
                                window,
                                cx,
                            )
                            .unwrap_or_else(|| div().into_any_element())
                    };
                parts::part_of("beside", key, &me, draw).into_any_element()
            }),
        });
        // What the lead names opens beside the thread, from any part of it.
        let canvas = match &self.room {
            Some(room) => room.opened.clone(),
            None => self.canvas.clone(),
        };
        let of = (
            moved(),
            self.model.thread_id().to_owned(),
            canvas.clone().map(|canvas| canvas.to_string()),
            links(Some(&head.task.id), cx),
        );
        let mut kept = std::mem::take(&mut self.shell);
        let shell = kept.of(of, || {
            let mut shell = self.opened.shell(true);
            shell.opened_canvas = canvas.map(Into::into);
            self.links_of(&mut shell, &head.task.id, cx);
            shell.open_canvas = Some(Rc::new(move |canvas: CanvasRef, _, cx| {
                let open = OpenCanvas {
                    canvas_id: canvas.canvas_id.to_string(),
                    version: canvas.version,
                    follow: false,
                };
                let _ = me_too.update(cx, |this, cx| this.go_to_canvas(open, cx));
            }));
            shell
        });
        self.shell = kept;
        el(&STYLES, "face")
            .element(ThreadShellProvider::new(
                shell,
                moving(&head.task.id, &queued, moves, face).revision(stood),
            ))
            .into_any_element()
    }

    /// Its steps, as the runtime keeps them.
    pub(super) fn graph_face(
        &self,
        head: &Rc<ThreadSnapshot>,
        items: &[ThreadItem],
        now: Timestamp,
        cx: &mut Context<TaskScreen>,
    ) -> AnyElement {
        let names = self.model.names();
        let named = |agent: &str, model: Option<&str>| names.model(Some(agent), model, None);
        let Some(graph) = task_graph_of(head, items, &named, &now.to_string()) else {
            return el(&STYLES, "outputsFace").into_any_element();
        };
        let me = cx.entity().downgrade();
        let (opens, shows, answers, acts) = (me.clone(), me.clone(), me.clone(), me);
        let graph = Rc::new(graph);
        let steps = graph.clone();
        let on_call: OnCall = Rc::new(move |act, _, cx| {
            let _ = answers.update(cx, |this, cx| this.call(act, cx));
        });
        let (asking, refused, by) = (head.clone(), self.refused.clone(), self.stuck_by());
        let dismisses = self.model.clone();
        let face = graph_view::graph_face(graph_view::Face {
            graph,
            open: self.graph_open.clone(),
            on_open: Rc::new(move |id, _, cx| {
                // A review that found something opens on it in the code, not in a popover.
                let found = id.as_ref().and_then(|id| steps.findings(id));
                let _ = opens.update(cx, |this, cx| {
                    if let Some(review) = found {
                        this.model.changes().show_findings(&review, None);
                        cx.notify();
                        return;
                    }
                    this.graph_open = id;
                    cx.notify();
                });
            }),
            on_show: Rc::new(move |item, _, cx| {
                let _ = shows.update(cx, |this, cx| {
                    this.graph_open = None;
                    match item {
                        Some(item) => this.show_item(item, cx),
                        None => this.set_face(Face::Talk, cx),
                    }
                });
            }),
            calls: Rc::new(move |facts, _, _| {
                // As the conversation draws them, of this step alone.
                let mut head = (*asking).clone();
                head.attention = facts
                    .calls
                    .iter()
                    .filter(|call| call.kind != AttentionRequestKind::Question)
                    .cloned()
                    .map(HeardAttentionRequest::AttentionRequest)
                    .collect();
                // Opened by the person, a permission takes the keys.
                calls(&head, true, &refused, &by, now, &on_call)
            }),
            on: Rc::new(move |act, _, cx| {
                let _ = acts.update(cx, |this, cx| this.act(act, cx));
            }),
            error: self.model.error(),
            on_dismiss: Rc::new(move |_, _| dismisses.conversation().dismiss_error()),
        });
        face.class(&STYLES, "graphFace").into_any_element()
    }

    /// A review running now, while its lead waits: by who reviews, and for how long.
    fn reviewing(&self, head: &ThreadSnapshot, now: Timestamp) -> Option<Reviewing> {
        let task = &head.task;
        let busy = head
            .session
            .as_ref()
            .is_some_and(|session| session.turn_running);
        if busy || task.phase != Some(TaskPhase::Running) || task.step.as_deref() != Some("review")
        {
            return None;
        }
        let reviewer = task
            .steps
            .iter()
            .find(|step| step.key.as_str() == "review" && !step.skipped)?;
        Some(Reviewing {
            model: kit::model(&self.model.names().model(
                Some(&reviewer.agent_id),
                reviewer.model.as_deref(),
                None,
            )),
            took: took_of(head, &now.to_string()).unwrap_or_default(),
        })
    }

    /// Opens another task, by its thread.
    pub(super) fn opens(&self, thread_id: &str) -> impl Fn(&mut Window, &mut App) + 'static {
        let (goes, place) = (
            self.goes.clone(),
            Place::thread(thread_id.to_owned()).in_workspace(self.model.workspace().id.clone()),
        );
        move |_, cx| goes.go(place.clone(), cx)
    }

    /// What waits for it.
    pub(super) fn waited_by(&self, head: &ThreadSnapshot) -> Vec<WaitedByTask> {
        let meta = words().app.shared.blockers.starts_once;
        head.task
            .waited_by
            .iter()
            .flatten()
            .map(|one| {
                WaitedByTask::new(one.task_id.clone(), one.title.clone(), meta)
                    .on_open(self.opens(&one.thread_id))
            })
            .collect()
    }

    /// What it waits for, while it waits: each opens, and can be let go of, or reopened where it was abandoned.
    pub(super) fn waits(&self, head: &ThreadSnapshot) -> Option<Vec<WaitsForTask>> {
        let waiting = Waiting {
            phase: head.task.phase,
            waits_for: head.task.waits_for.as_deref(),
        };
        if open_blockers(waiting).is_empty() {
            return None;
        }
        let list = head.task.waits_for.iter().flatten().map(|one| {
            let (reopens, stops) = (self.model.clone(), self.model.clone());
            let (reopened, stopped) = (one.task_id.clone(), one.task_id.clone());
            WaitsForTask::new(
                one.task_id.clone(),
                one.title.clone(),
                kit::named(one.stands.as_str())
                    .unwrap_or(althar_kit::foundations::BlockerStands::Planned),
            )
            .on_open(self.opens(&one.thread_id))
            .on_reopen(move |_, _| reopens.reopen_blocker(&reopened))
            .on_stop_waiting(move |_, _| stops.stop_waiting(&stopped))
        });
        Some(list.collect())
    }

    /// What it made: its change and what it can do with it, or, before it made anything, what is true of it.
    /// The hosts its one repository, only on this computer, can be put on from its card.
    fn put_on(&self, head: &ThreadSnapshot, cx: &mut Context<TaskScreen>) -> Option<PutOn> {
        let [only] = head.task.here.as_slice() else {
            return None;
        };
        if only.remote.is_some() {
            return None;
        }
        // An older workspace doesn't let a window on another computer.
        let calls = self.model.workspace().calls().clone();
        if !(calls.can_call("ListRepositoryOwners") && calls.can_call("PublishRepository")) {
            return None;
        }
        let list = self.connections.data();
        let choices = host_choices(list.as_deref());
        let me = cx.entity().downgrade();
        Some(PutOn {
            hosts: choices.hosts,
            putting: self.putting.read(Clone::clone),
            on_put: Rc::new(move |id, _, cx| {
                let _ = me.update(cx, |this, _| this.put_on_host(id));
            }),
        })
    }

    /// Connects a service beside its outputs.
    fn connect(&self, service: Service) {
        let connecting = self.connecting.downgrade();
        let walk = Connect::new(
            self.model.workspace().clone(),
            self.host.clone(),
            Walks {
                service,
                again: None,
                server: false,
            },
            &self.scope,
            move || {
                if let Some(connecting) = connecting.upgrade() {
                    end_walk(&connecting);
                }
            },
        );
        end_walk(&self.connecting);
        self.connecting
            .update(|connecting| *connecting = Some(walk));
    }

    /// Opens the form that puts its repository on a host connected; else connects it beside them.
    pub(super) fn put_on_host(&self, id: &str) {
        let list = self.connections.data();
        let choices = host_choices(list.as_deref());
        let Some(connection) = choices.ready.iter().find(|one| one.id == id) else {
            // One to connect first, by its service.
            if let Ok(service) = serde_json::from_value(serde_json::Value::from(id)) {
                self.connect(service);
            }
            return;
        };
        let Some(head) = self.model.head() else {
            return;
        };
        let [only] = head.task.here.as_slice() else {
            return;
        };
        let ends = || {
            let putting = self.putting.downgrade();
            move || {
                if let Some(putting) = putting.upgrade() {
                    putting.update(|putting| *putting = None);
                }
            }
        };
        let form = PutOnHost::new(
            self.model.workspace().clone(),
            &self.scope,
            &head.project.id,
            &only.repository,
            &only.name,
            &only.branch,
            HostConnection {
                id: connection.id.clone(),
                name: connection.name.clone(),
                product: connection.product,
                thing: thing_on(service_of_product(connection.product)).to_owned(),
            },
            ends(),
            ends(),
        );
        self.putting
            .update(|putting| *putting = Some(Rc::new(form)));
    }

    pub(super) fn outputs_face(
        &self,
        head: &ThreadSnapshot,
        items: &[ThreadItem],
        window: &mut Window,
        cx: &mut Context<TaskScreen>,
    ) -> AnyElement {
        let face = el(&STYLES, "outputsFace");
        let names = self.model.names();
        let pictures =
            head.task.kind != Some(TaskKind::Review) && !outcome_of(head, items).shots.is_empty();
        if !has_outputs(&head.task) && !pictures {
            let lead = head.session.as_ref().map_or_else(
                || words().app.task.view.lead.to_owned(),
                |session| {
                    let model = self.model.lead_model(session);
                    names
                        .model(Some(&session.agent_id), model.as_deref(), None)
                        .name
                },
            );
            let nothing = nothing_of(head, &lead);
            let looked = looked_of(head.task.worktree.as_deref(), items);
            return face
                .element(NoOutputs::new(
                    "no-outputs",
                    NoOutputsProps {
                        title: nothing.title.into(),
                        note: Some(nothing.note.into()),
                        working: nothing.working,
                        looked: looked.into_iter().map(Into::into).collect(),
                        heading_level: None,
                    },
                ))
                .into_any_element();
        }
        let me = cx.entity().downgrade();
        let tell = Rc::new(move |words: String, _: &mut Window, cx: &mut App| {
            let _ = me.update(cx, |this, cx| {
                let sending = this.model.send(&words, false, None, Default::default());
                this.model.scope().detach(async move {
                    sending.await;
                });
                cx.notify();
            });
        });
        let place = self.place().name;
        let put_on = self.put_on(head, cx);
        let connecting = self.connecting.read(Clone::clone);
        let home = self.place().title;
        let connects = cx.entity().downgrade();
        // A file a lead's report names, beside it, as beside the thread.
        self.opened.code().set_steps(None);
        let opened = self.opened.clone();
        let named = (connecting.is_none() && opened.code().is_open())
            .then(|| {
                let ran = ran_last(items);
                let page = opened.is_page();
                self.benches.beside(page, window, cx, |width, window, cx| {
                    (opened.code()).panel(width, althar_words::clock::now(), &ran, window, cx)
                })
            })
            .flatten();
        let face = match (&connecting, &named) {
            (Some(_), _) => el(&STYLES, "withPanel"),
            (None, Some((width, _))) => {
                el(&STYLES, "withPanel").style("--panel-width", format!("{width}px"))
            }
            (None, None) => face,
        };
        let whole = f32::from(window.viewport_size().width);
        // Beside the panel, as wide as it leaves (`.withPanel`'s columns).
        let panel = (whole * 0.38).clamp(420., 600.);
        let words = outputs(&Shown {
            width: match (&connecting, &named) {
                (Some(_), _) => whole - panel,
                (None, Some((width, _))) => whole - width,
                (None, None) => whole,
            },
            put_on,
            head,
            items,
            model: &self.model,
            names: &names,
            saved: &self.saved,
            place: &place,
            on_file: Some({
                let model = self.model.clone();
                Rc::new(move |path, _, _| model.changes().show(path))
            }),
            tell,
            on_connect: Rc::new(move |_, cx| {
                let _ = connects.update(cx, |this, _| {
                    let head = this.model.head();
                    if let Some(host) = head.as_ref().and_then(|head| head.host.as_ref()) {
                        this.connect(service_of_product(host.product));
                    }
                });
            }),
        });
        let face = face.element(selectable(&self.outputs_words, words));
        match connecting {
            Some(walk) => {
                let connecting = self.connecting.clone();
                face.element(connect_panel(&walk, &home, move |_, _| {
                    end_walk(&connecting);
                }))
            }
            None => match named {
                Some((_, bench)) => face.element(bench),
                None => face,
            },
        }
        .into_any_element()
    }
}
