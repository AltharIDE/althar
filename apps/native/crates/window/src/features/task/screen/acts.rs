//! What is pressed in a task's thread and on its calls, done.

use althar_contract::ThreadSnapshot;
use althar_kit::primitives::{Align, Button, ButtonSize, Menu, MenuItem, SplitButton};
use althar_words::words;
use futures_lite::future::BoxedLocal;
use gpui_kit::{AnyElement, App, Context, IntoElement as _, ParentElement as _};
use std::rc::Rc;

use super::{Browsing, TaskScreen};
use crate::features::canvases::beside::opens_artifact;
use crate::features::report::words::About;
use crate::features::task::calls_view::CallAct;
use crate::features::task::changes_view::{OpenPath, editor_line};
use crate::features::task::stuck_view::held_as;
use crate::navigation::{At as Where, Place};
use crate::shared::calls::reply_of;
use crate::shared::cards::run_of::{fix_of, printed_by};
use crate::shared::code::open_in::{At, Editor, text_in, text_more};
use crate::shared::thread::view::{Answering, ThreadAct, Trusting};
use crate::views::Going;

impl TaskScreen {
    /// Does what is pressed in the thread.
    pub(super) fn act(&mut self, act: ThreadAct, cx: &mut Context<TaskScreen>) {
        let model = &self.model;
        match act {
            ThreadAct::TryAgain => model.conversation().try_again(),
            ThreadAct::Compact => model.conversation().compact(),
            ThreadAct::SignIn(agent) => self.sign_in(agent, cx),
            ThreadAct::Rules => self.rules(cx),
            ThreadAct::OpenTask(thread) => self.goes.go(
                Place::thread(thread).in_workspace(self.workspace.clone()),
                cx,
            ),
            ThreadAct::PassOn(words) => {
                let sending = model.send(&words, false, None, Default::default());
                model.scope().detach(async move {
                    sending.await;
                });
            }
            ThreadAct::TrustBot { item, login } => {
                self.trusting.insert(item.clone(), Trusting::Sent);
                let trusting = model.trust_bot(&login);
                cx.spawn(async move |this, cx| {
                    let came = match trusting.await {
                        None => Trusting::Trusted,
                        Some(why) => Trusting::Failed(why),
                    };
                    let _ = this.update(cx, |this, cx| {
                        this.trusting.insert(item, came);
                        cx.notify();
                    });
                })
                .detach();
                cx.notify();
            }
            ThreadAct::UndoFrom(item) => model.turn_undo().ask(&model.items(), &item),
            ThreadAct::Answer {
                attention_id,
                answers,
                picked,
            } => {
                // Said at once, and so it stays once the runtime says so.
                let mine = self.answers.entry(attention_id.clone()).or_default();
                *mine = Answering::on_its_way(picked);
                let answering = model.answer_question(&attention_id, answers);
                cx.spawn(async move |this, cx| {
                    let failed = answering.await;
                    let _ = this.update(cx, |this, cx| {
                        this.answers.entry(attention_id).or_default().came(failed);
                        cx.notify();
                    });
                })
                .detach();
            }
            ThreadAct::StopRun(id) => model.conversation().stop_launch(&id),
            ThreadAct::HelpRun(run) => {
                let printed = printed_by(model.workspace(), &run.launch_id);
                let composer = self.composer.downgrade();
                cx.spawn(async move |_, cx| {
                    let printed = printed.await;
                    let _ =
                        composer.update(cx, |composer, _| composer.help(&fix_of(&run), printed));
                })
                .detach();
            }
            ThreadAct::RunAgain(ran) => model.run_project(ran.runnable_id.as_deref()),
            ThreadAct::Push { head, url } => model.push(&head, &url),
            ThreadAct::JoinChange(change) => model.join_changes(&change),
            ThreadAct::DropChange(change) => model.drop_change(&change),
            ThreadAct::OpenUrl(url) => self.opens_address(&url, None, cx),
            ThreadAct::OpenRun(url, run) => self.opens_address(&url, Some(run), cx),
            ThreadAct::OpenFile(path) => self.open_file(Some(path)),
            ThreadAct::OpenComment { id, path } => {
                model.changes().show_comment(&id, Some(&path));
            }
            ThreadAct::OpenFindings { review, index } => {
                model.changes().show_findings(&review, index);
            }
            ThreadAct::OpenArtifact {
                project_id,
                artifact,
            } => {
                opens_artifact(&self.goes, &self.workspace, project_id, &artifact, cx);
            }
        }
        cx.notify();
    }

    /// An agent's sign-in, started, in Settings.
    fn sign_in(&self, agent: String, cx: &mut App) {
        let going = Going::SignIn {
            agent,
            account: None,
        };
        self.goes.tell(going, cx);
    }

    /// The editor the task's files open in, where one is found here and its folder is on this computer.
    pub(super) fn editor(&self, head: &ThreadSnapshot) -> Option<Editor> {
        let here = head.task.worktree.is_some() && head.task.worker_id.is_none();
        self.editors
            .as_ref()
            .filter(|_| here)
            .and_then(|(_, editors)| editors.list().main())
    }

    /// Opens the task's folder in the editor files open in, at a file where one is named.
    pub(super) fn open_file(&self, path: Option<String>) {
        self.open_at(At { path, line: None });
    }

    fn open_at(&self, at: At) {
        let head = self.model.head();
        let editor = head.and_then(|head| self.editor(&head));
        if let (Some((_, editors)), Some(editor)) = (&self.editors, editor) {
            editors.open(&editor.id, &at);
        }
    }

    /// An editor opening the task's folder at the file being read and its first change, over what it changed; and what opens
    /// a file it links to.
    pub(super) fn open_in_change(
        &self,
        head: &ThreadSnapshot,
        cx: &mut Context<TaskScreen>,
    ) -> (Option<AnyElement>, Option<OpenPath>) {
        let changes = self.model.changes();
        let found = self.editor(head).filter(|_| changes.is_open());
        let (Some(main), Some((_, editors))) = (found, &self.editors) else {
            return (None, None);
        };
        let me = cx.entity().downgrade();
        let open: OpenPath = {
            let me = me.clone();
            Rc::new(move |path, _, cx| {
                let _ = me.update(cx, |this, _| this.open_file(Some(path.to_owned())));
            })
        };
        let path = changes.selected(head);
        let line = path.as_deref().and_then(|path| editor_line(changes, path));
        let at = At { path, line };
        let into = move |editor: String| {
            let (me, at) = (me.clone(), at.clone());
            move |cx: &mut App| {
                let _ = me.update(cx, |this, _| {
                    if let Some((_, editors)) = &this.editors {
                        editors.open(&editor, &at);
                    }
                });
            }
        };
        let others: Vec<Editor> = editors
            .list()
            .editors()
            .into_iter()
            .filter(|editor| editor.id != main.id)
            .collect();
        let opens = into(main.id.clone());
        let button = if others.is_empty() {
            Button::new("open-in", text_in(&main.name))
                .size(ButtonSize::Small)
                .on_click(move |_, _, cx| opens(cx))
                .into_any_element()
        } else {
            SplitButton::new("open-in", text_in(&main.name), text_more())
                .size(ButtonSize::Small)
                .on_click(move |_, _, cx| opens(cx))
                .menu(move |trigger| {
                    others
                        .into_iter()
                        .fold(
                            Menu::new("open-in-more", trigger, text_more()).align(Align::End),
                            |menu, editor| {
                                let opens = into(editor.id);
                                menu.child(
                                    MenuItem::new(text_in(&editor.name))
                                        .on_select(move |_, _, cx| opens(cx)),
                                )
                            },
                        )
                        .into_any_element()
                })
                .into_any_element()
        };
        (Some(button), Some(open))
    }

    pub(super) fn rules(&self, cx: &mut App) {
        if let Some(project) = &self.project {
            let place = Place::on(
                self.workspace.clone(),
                Where::Project {
                    project_id: project.clone(),
                    search: crate::navigation::place::ProjectSearch {
                        room: Some("settings".into()),
                        section: Some("rules".into()),
                        automation: None,
                    },
                },
            );
            self.goes.go(place, cx);
        }
    }

    /// Starts the card of its step held for a usage limit afresh where what was pressed on it didn't go through.
    fn held_afresh_where_refused(&self, answering: BoxedLocal<bool>, cx: &mut Context<TaskScreen>) {
        let head = self.model.head();
        if let Some(waits) = head.as_ref().and_then(|head| head.task.waits.as_ref()) {
            self.afresh_where_refused(held_as(waits), None, answering, cx);
        }
    }

    /// Answers a call: its card shows the answer from the press, and starts afresh where it didn't go through.
    pub(super) fn call(&mut self, act: CallAct, cx: &mut Context<TaskScreen>) {
        match act {
            CallAct::AllowEverything => self.model.set_allow_everything(true),
            CallAct::Rules => self.rules(cx),
            CallAct::Checkout { id, answer } => {
                let answering = self.model.answer_checkout(&id, answer);
                self.afresh_where_refused(id, None, answering, cx);
            }
            CallAct::Permission { id, answer } => {
                let reply = reply_of(&answer);
                let answering =
                    self.model
                        .answer(&id, reply.allow, reply.reason.as_deref(), reply.always);
                self.afresh_where_refused(id, reply.reason, answering, cx);
            }
            CallAct::Stuck { id, answer } => {
                let note = answer["note"].as_str().map(str::to_owned);
                let answering = self.model.answer_stuck(&id, answer);
                self.afresh_where_refused(id, note, answering, cx);
            }
            CallAct::FixWithCoordinator(id) => {
                let asking = self.model.fix_with_coordinator(&id);
                self.fixing.push(id.clone());
                // Offered again where it didn't go through: the coordinator wasn't asked.
                cx.spawn(async move |this, cx| {
                    if !asking.await {
                        let _ = this.update(cx, |this, cx| {
                            this.fixing.retain(|one| *one != id);
                            cx.notify();
                        });
                    }
                })
                .detach();
            }
            CallAct::HandOverHeld(to) => {
                let handing = self.model.hand_over_held(
                    &to.agent_id,
                    Some(&to.account_id),
                    to.model.as_deref(),
                );
                self.held_afresh_where_refused(handing, cx);
            }
            CallAct::SkipReview => {
                let skipping = self.model.skips_review();
                self.held_afresh_where_refused(skipping, cx);
            }
            CallAct::Settings(section) => self.settings(section, cx),
            CallAct::SignIn(agent) => self.sign_in(agent, cx),
            CallAct::Install(agent) => self.goes.tell(Going::OpenAgent(agent), cx),
            CallAct::Computer(id) => self.goes.tell(Going::OpenComputer(Some(id)), cx),
            CallAct::Report(step) => {
                let head = self.model.head();
                let about = About::Failed {
                    what: words().app.projects.report.stuck(&step),
                    project_id: self.project.clone(),
                    task_id: head.as_ref().map(|head| head.task.id.clone()),
                    thread_id: head.map(|head| head.thread_id.clone()),
                };
                self.goes.tell(Going::Report(about), cx);
            }
            CallAct::Browse { without, take } => {
                self.browsing = Some(Browsing { without, take });
            }
        }
        cx.notify();
    }
}
