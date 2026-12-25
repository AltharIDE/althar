//! A task's thread made into its rounds, again only as what they are made of moves; and its items found and shown.

use althar_contract::{
    AttentionRequestKind, NoticeItemContentStepKind, TaskPhase, ThreadItem, ThreadSnapshot,
};
use althar_kit_thread::virtual_blocks::Block as KitBlock;
use futures_lite::future::BoxedLocal;
use gpui_kit::{App, Context, WeakEntity, Window};
use jiff::Timestamp;
use std::collections::HashSet;
use std::rc::Rc;

use super::{FRAME, PAGES, TaskScreen};
use crate::data::merges::merge_standing_of;
use crate::features::project::worker_placement::{worker_name, worker_name_of};
use crate::features::task::model::presses;
use crate::features::task::outcome::outcome_of;
use crate::features::task::rounds_view::{Rounds, Started, items_in};
use crate::features::task::small_change::Findings;
use crate::features::task::small_change_view::planned;
use crate::features::task::standing::{Face, calls_of};
use crate::features::task::started_view::{board_of, started_chip};
use crate::features::task::stuck_view::StuckBy;
use crate::features::task::{small_change, small_change_view};
use crate::features::team::{ChangeTeam, team_change_of};
use crate::shared::models::catalog::ModelPrefs;
use crate::shared::thread::artifact_view::newest_in_rounds;
use crate::shared::thread::rounds::RoundBlock;
use crate::shared::thread::rows::MadeOf;
use crate::shared::thread::view::{DrawSmall, Draws, ThreadAct};
use crate::shared::thread::writing::Heard;
use crate::shared::words::{MINUTE, SECOND};

impl TaskScreen {
    /// The time its thread says things relative to, as often as it is said again.
    pub(super) fn tick(&self, head: &ThreadSnapshot, now: Timestamp) -> i64 {
        now.as_millisecond()
            / match self.moves(head) {
                true => SECOND,
                false => MINUTE,
            }
    }

    /// Its thread in rounds as of now: the ones it has, where nothing they are made of moved.
    pub(super) fn made(
        &mut self,
        head: &Rc<ThreadSnapshot>,
        items: &Rc<Vec<ThreadItem>>,
        now: Timestamp,
        cx: &mut Context<TaskScreen>,
    ) -> Rc<Rounds> {
        let made_of = MadeOf {
            head: Rc::downgrade(head),
            items: Rc::downgrade(items),
            heard: (self.heard, self.streams.read(cx).moves()),
            pending: self.conversation().pending(),
            tick: self.tick(head, now),
        };
        if let Some(rounds) = &self.rounds
            && self.made_of.as_ref() == Some(&made_of)
        {
            return rounds.clone();
        }
        if let Some(rounds) = self.heard_more(&made_of, items, now) {
            self.made_of = Some(made_of);
            return rounds;
        }
        self.views_made += 1;
        let me = cx.entity().downgrade();
        let (blocks, streams) = self.model.rounds(head, items, now);
        self.streams_in = Some(streams);
        let versions = {
            let parts: Vec<crate::shared::items::handed::VersionPart> = blocks
                .iter()
                // A round folded into its review's line too, as the lead settles it.
                .filter_map(|block| match block {
                    RoundBlock::Round(round) => Some(round),
                    RoundBlock::Verdict(verdict) => verdict.settle.as_ref(),
                    _ => None,
                })
                .flat_map(|round| round.parts.iter())
                .map(crate::shared::thread::parts::version_part)
                .collect();
            crate::shared::items::handed::document_versions(&parts, head.task.worktree.as_deref())
        };
        let settled: HashSet<String> = items
            .iter()
            .filter_map(|item| match item {
                ThreadItem::NoticeItem(notice) => notice.content.step.as_ref(),
                _ => None,
            })
            .filter(|step| {
                matches!(
                    step.kind,
                    NoticeItemContentStepKind::Joined | NoticeItemContentStepKind::Dropped
                )
            })
            .map(|step| step.name.clone())
            .collect();
        let shipped = head
            .task
            .changes
            .iter()
            .filter_map(|change| change.change.as_ref()?.name.clone())
            .collect();
        let busy = head
            .session
            .as_ref()
            .is_some_and(|session| session.turn_running);
        // A step that waits on the person: its call, not the thread, has the ways on.
        let stuck = calls_of(head).any(|call| call.kind == AttentionRequestKind::Stuck);
        let undoing = busy
            || self.conversation().pending()
            || self.conversation().busy().contains(presses::UNDO);
        self.opened.set_away(head.task.worker_id.is_some());
        let draws = Rc::new(Draws {
            own_app: self.opened.own_app(),
            thread_id: self.thread_id.clone(),
            task_id: Some(head.task.id.clone()),
            project: head.project.name.clone(),
            worktree: head.task.worktree.clone(),
            session: head.session.clone(),
            names: self.model.names(),
            signed: self.signed.clone(),
            card: None,
            small: Some(self.small_change(&me)),
            automation: None,
            cards: self.model.cards().clone(),
            retryable: head.retryable == Some(true),
            ways_out: !busy && !stuck,
            undoable: if undoing {
                HashSet::new()
            } else {
                head.undoable.iter().flatten().cloned().collect()
            },
            answers: self.answers.clone(),
            trusting: self.trusting.clone(),
            asking: self.asking.clone(),
            editor: self.editor(head).is_some(),
            agents_off: self.model.agents_off(),
            reads: self.parts.clone(),
            previews: self.model.composing().previews.clone(),
            pushing: self
                .conversation()
                .busy()
                .iter()
                .filter_map(|which| {
                    crate::features::task::model::doing::pushed(which).map(str::to_owned)
                })
                .collect(),
            opens_comments: !head.task.files.is_empty(),
            found: None,
            here: None,
            now,
            newest_artifacts: newest_in_rounds(&blocks),
            versions: Rc::new(versions),
            on: Rc::new(move |act, _, cx| {
                let _ = me.update(cx, |this, cx| this.act(act, cx));
            }),
        });
        let rounds = Rounds::new(
            blocks,
            draws,
            settled,
            shipped,
            head.task.phase == Some(TaskPhase::Settled),
            self.helpers.clone(),
            self.outcomes.clone(),
        );
        // The board is read for it only where its lead started any.
        let started = (head.started.as_ref())
            .filter(|started| !started.is_empty())
            .and_then(|_| board_of(&self.model, &head.project.id))
            .map(|board| {
                let (model, opens) = (self.model.clone(), self.opens_tasks(cx));
                let draw = move |thread: &str, title: &str| {
                    started_chip(&model, &board, thread, title, now, &opens)
                };
                Rc::new(draw) as Started
            });
        let rounds = (rounds.revealing(self.revealed.clone()))
            .starting(started)
            .collected(outcome_of(head, items));
        let rounds = Rc::new(rounds);
        let mut keys = vec![KitBlock {
            key: "opening".into(),
            ..KitBlock::default()
        }];
        keys.extend(rounds.keys());
        keys.push(KitBlock {
            key: "closing".into(),
            ..KitBlock::default()
        });
        self.blocks.set(keys);
        // A block in view is laid out as it is now: its words streamed, its clock ticked.
        self.blocks.list().remeasure();
        self.rounds = Some(rounds.clone());
        self.made_of = Some(made_of);
        if let Some(item) = self.revealing.take() {
            self.show_item(&item, cx);
        }
        rounds
    }

    /// Its rounds where only what streams moved since they were made, and it changes nothing but the words of the round at
    /// work: that round is made again, and every other stays as it was. None where they are to be made again.
    fn heard_more(
        &mut self,
        made_of: &MadeOf<ThreadSnapshot, Vec<ThreadItem>>,
        items: &[ThreadItem],
        now: Timestamp,
    ) -> Option<Rc<Rounds>> {
        let rounds = self.rounds.clone()?;
        if !self.made_of.as_ref()?.but_streams(made_of) {
            return None;
        }
        let round = match self.model.hears(self.streams_in.as_mut()?, items, now) {
            Heard::Nothing => return Some(rounds),
            Heard::More(round) => round,
            Heard::Else => return None,
        };
        let (at, rounds) = rounds.with(Box::new(round))?;
        self.rounds_made += 1;
        // Under what opens the thread. The message before it says how its answer begins.
        for at in at.saturating_sub(1)..=at {
            self.blocks.set_one(at + 1, rounds.key(at));
        }
        self.blocks.list().remeasure();
        let rounds = Rc::new(rounds);
        self.rounds = Some(rounds.clone());
        Some(rounds)
    }

    /// Its conversation: what opens its thread, its rounds, and what closes it, over its composer.
    /// Starts a call's card afresh where its answer didn't go through, to be answered again, with the `note` that went
    /// with it.
    pub(super) fn afresh_where_refused(
        &self,
        id: String,
        note: Option<String>,
        answering: BoxedLocal<bool>,
        cx: &mut Context<TaskScreen>,
    ) {
        cx.spawn(async move |this, cx| {
            if !answering.await {
                let _ = this.update(cx, |this, cx| {
                    let refused = this.refused.entry(id).or_default();
                    refused.times += 1;
                    refused.note = note;
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// What its stuck and limited steps are named and handed on by.
    pub(super) fn stuck_by(&self) -> StuckBy {
        StuckBy {
            agents: self.model.agents().unwrap_or_default(),
            known: self.model.models().unwrap_or_default(),
            off: self.model.agents_off(),
            names: self.model.names(),
            pins: ModelPrefs::read(&self.saved).pins,
            place: self.place().name,
            asked: self.fixing.clone(),
            worker: self.model.head().and_then(|head| {
                let id = head.task.worker_id.clone()?;
                let listed = self.model.workers(&head.project.id).list();
                let worker = listed
                    .iter()
                    .flat_map(|workers| workers.iter())
                    .find(|one| one.worker_id == id);
                let name = worker.map_or_else(|| worker_name_of(&id, None), worker_name);
                Some((id, name))
            }),
        }
    }

    /// Draws the thread's small changes, each as the task stands when it is drawn.
    pub(super) fn small_change(&self, me: &WeakEntity<TaskScreen>) -> DrawSmall {
        let (model, me) = (self.model.clone(), me.clone());
        Rc::new(move |card| {
            let on_board = model.on_board(&card.task_id);
            // Its pull requests are the head's to say where the card is this task's own.
            let head = model.head().filter(|head| head.task.id == card.task_id);
            let changes = head.as_ref().map_or(&[][..], |head| &head.task.changes);
            let changed = model.small_changes();
            let shown = small_change::shown(
                card,
                &changed.pressed(&card.task_id),
                planned(on_board.as_ref()),
                changes,
                |change| match &head {
                    Some(head) => model.outputs().standing(&head.task, &change.url),
                    None => merge_standing_of(Some(change), false, false, false),
                },
            );
            let (merges, finds, teams) = (model.clone(), me.clone(), me.clone());
            let (task, lead_only) = (card.task_id.clone(), shown.lead_only);
            let on = small_change_view::On {
                merge: Rc::new(move |accept, _, _| merges.outputs().accept(vec![accept])),
                find: Rc::new(move |found, _, cx| {
                    let _ = finds.update(cx, |this, cx| match found {
                        Findings::Thread(thread) => {
                            this.act(ThreadAct::OpenTask(thread.clone()), cx)
                        }
                        Findings::Item(item) => this.show_item(item, cx),
                    });
                }),
                team: on_board
                    .as_ref()
                    .is_some_and(|task| team_change_of(task).is_some())
                    .then(|| {
                        Rc::new(move |_: &mut Window, cx: &mut App| {
                            let _ = teams.update(cx, |this, cx| {
                                this.team = this.model.change_team(&task, lead_only);
                                cx.notify();
                            });
                        }) as Rc<dyn Fn(&mut Window, &mut App)>
                    }),
            };
            let busy = model.outputs().merging(changes).is_some();
            small_change_view::small_change(
                card,
                &card.title,
                shown,
                &model.names(),
                changed,
                busy,
                &on,
            )
        })
    }

    /// A team saved: its small change's card, where it has one, says it at once.
    pub(super) fn saved_team(&self, team: &ChangeTeam, items: &[ThreadItem]) {
        let saved = team.saved();
        let card = items.iter().rev().find_map(|item| match item {
            ThreadItem::SmallChangeItem(one) if one.content.task_id == team.task_id() => {
                Some(&one.content)
            }
            _ => None,
        });
        if let Some(card) = card.filter(|_| !saved.is_empty()) {
            let on_board = self.model.on_board(team.task_id());
            self.model
                .small_changes()
                .saved(card, planned(on_board.as_ref()), &saved);
        }
    }

    /// Brings an item of the thread into view, on the conversation's face.
    pub(super) fn show_item(&mut self, item: &str, cx: &mut Context<TaskScreen>) {
        self.set_face(Face::Talk, cx);
        if self.reveal(item) || !self.model.earlier() {
            return;
        }
        // Further back than what is read: earlier pages, until one has it.
        let item = item.to_owned();
        cx.spawn(async move |this, cx| {
            for _ in 0..PAGES {
                let Ok(Some(reading)) = this.update(cx, |this, cx| {
                    this.model.earlier().then(|| this.read_earlier(cx))
                }) else {
                    return;
                };
                reading.await;
                // Its blocks are made as it is drawn.
                cx.background_executor().timer(FRAME).await;
                let found = this.update(cx, |this, cx| {
                    let found = this.reveal(&item);
                    if found {
                        cx.notify();
                    }
                    found || this.earlier.failed().is_some()
                });
                if found.unwrap_or(true) {
                    return;
                }
            }
        })
        .detach();
    }

    /// The thread's items, in the order they read.
    pub(super) fn said(&self) -> Vec<String> {
        let blocks = self.rounds.iter().flat_map(|rounds| rounds.blocks.iter());
        blocks.flat_map(|block| items_in(block)).collect()
    }

    /// Opens the code the thread names next, or last, beside it, and brings where it is named into view.
    pub fn step(&mut self, forward: bool, cx: &mut Context<TaskScreen>) {
        if let Some((item, name)) = self.opened.code().step(&self.said(), forward) {
            self.reveal(&item);
            if let Some(block) = self.block_with(&item) {
                self.blocks.bring_name_to_middle(&block, name);
            }
            cx.notify();
        }
    }

    /// The block that holds an item, by its id.
    fn block_with(&self, item: &str) -> Option<String> {
        let mut blocks = self.rounds.as_ref()?.blocks.iter();
        let block = blocks.find(|block| items_in(block).iter().any(|one| one == item))?;
        Some(crate::shared::thread::lines::fold_lines::Foldable::id(&**block).to_owned())
    }

    /// Brings the block holding an item into view, where it is read; a review's line opens, to what it holds.
    fn reveal(&mut self, item: &str) -> bool {
        let Some(rounds) = &self.rounds else {
            // Not drawn yet: once it is.
            self.revealing = Some(item.to_owned());
            return true;
        };
        let holds = |block: &RoundBlock| items_in(block).iter().any(|held| *held == item);
        let Some(at) = rounds.blocks.iter().position(|block| holds(block)) else {
            return false;
        };
        if let RoundBlock::Verdict(verdict) = &*rounds.blocks[at] {
            let mut revealed = self.revealed.borrow_mut();
            let times = revealed.as_ref().map_or(0, |(_, times)| *times);
            *revealed = Some((verdict.id.clone(), times + 1));
        }
        let id = crate::shared::thread::lines::fold_lines::Foldable::id(&*rounds.blocks[at]);
        self.blocks.bring_to_middle(id);
        true
    }
}
