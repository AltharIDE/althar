//! What a turn tells its agent: the brief it starts from, what changed since its last, and what was said, with the images
//! and files sent with it. Gathered before the turn is claimed, as reading some of it takes a while.

use std::sync::Arc;

use althar_agents::connection::PromptPart;
use althar_kit::time::{TimeTold, Zone, time_again, time_again_line, time_line};
use althar_rt_place::instructions;
use althar_rt_store::{ActError, Lane, ReadError};

use super::super::Core;
use super::super::loading::{Loaded, Loading};
use super::super::running::{Aside, Running};
use super::super::sent::SentAsking;
use super::choosing::{Chosen, Input};
use crate::briefs::news::ModelNames;
use crate::goals::words::goal_brief;
use crate::state::prompt::{Said, as_told, prompt_for, sent_with_words};
use crate::state::thread::{Brief, TaskThread, ThreadContext};

/// What an aside that became work is told first.
const BECAME_WORK: &str = "This aside is a task now, on the board: what you do from here is a task's work, as a lead does it.";

/// What a turn is made of beside what waited, ready to be claimed.
pub(super) struct Ready {
    pub chosen: Chosen,
    /// What is said, input by input.
    said: Vec<Said>,
    /// Their images and files, in the order they are said, after what came with what the task was asked for.
    pub parts: Vec<PromptPart>,
    /// The images its agent doesn't get.
    pub withheld: usize,
    /// The brief it gives as its session had it, to go back where the agent never read it.
    pub brief: Option<Brief>,
    /// The same as it is told.
    briefed: Option<Brief>,
    /// What an aside that became work is told of a lead's work.
    became_work: Option<String>,
    /// What changed that comes first: the time after a gap, Althar's records after a compaction, copies that may be out of
    /// date, the person's instructions.
    news: Vec<String>,
    /// The agents and their models, for the coordinator's news.
    named: Option<ModelNames>,
    pub before: Before,
    /// It reads the coordinator's copies, brought up to date for it, and what it is told of them.
    pub copies: Option<Copies>,
    /// The compaction its records were given again after.
    pub records_after: Option<u64>,
}

/// The coordinator's copies as a turn reads them.
pub(super) struct Copies {
    /// How long bringing them up to date took, in milliseconds.
    pub took: i64,
    pub note: Option<String>,
}

/// What its agent had been told as the turn was made, and what the turn tells it.
#[derive(Clone, Debug, Default)]
pub(super) struct Before {
    pub time: Option<TimeTold>,
    /// The time told now, where it is.
    pub time_now: Option<TimeTold>,
    /// It was told first, after a gap, rather than in a brief.
    pub time_again: bool,
    pub instructions: Option<Option<String>>,
    /// The person's instructions as they stand; none where this turn doesn't follow them.
    pub instructions_now: Option<Option<String>>,
}

impl Ready {
    /// Whether it gives its agent the brief.
    pub fn is_briefed(&self) -> bool {
        self.brief.is_some()
    }

    /// Whether it carries something its thread shows.
    pub fn is_shown(&self) -> bool {
        self.chosen.inputs.iter().any(|input| input.shown)
    }

    /// Whether it carries the person's own word.
    pub fn has_persons_word(&self) -> bool {
        self.chosen.inputs.iter().any(Input::is_persons_word)
    }

    /// The whole of what its agent is told, as it is claimed: `turn_id` its own, and `news` what became of the
    /// coordinator's plans since it last spoke.
    pub fn prompt(&self, running: &Running, turn_id: &str, news: Option<String>) -> String {
        if self.chosen.compacting {
            return crate::briefs::compact::COMPACT.to_owned();
        }
        let mut first = self.news.clone();
        first.extend(news.or_else(|| self.became_work.clone()));
        let news = (!first.is_empty()).then(|| first.join("\n\n"));
        let words = prompt_for(&self.said, self.briefed.as_ref(), news.as_deref());
        let words = match &self.chosen.goal {
            None => words,
            // What the goal's brief says of the latest message: the person's only where they sent it, from the window or a
            // paired device.
            Some(goal) => {
                let mut waited = self.chosen.inputs.iter().rev();
                let latest = waited.find(|input| !input.noted);
                let persons = latest.is_some_and(Input::is_persons_word);
                let goal = goal_brief(goal, self.chosen.goal_round, turn_id, persons);
                format!("{goal}\n\n{words}")
            }
        };
        as_told(running.agent.commands, words)
    }

    /// The agents and models the coordinator's news names, where the turn tells it any.
    pub fn named(&self) -> Option<&ModelNames> {
        self.named.as_ref()
    }
}

/// A part of what a turn says that couldn't be read: said without it.
fn read_or_none<T>(what: &str, read: Result<Option<T>, impl std::fmt::Display>) -> Option<T> {
    read.unwrap_or_else(|error| {
        tracing::warn!(%error, "Could not read {what}");
        None
    })
}

impl Core {
    /// Makes a turn of what was chosen for it.
    pub(super) async fn ready(
        self: &Arc<Self>,
        running: &Arc<Running>,
        chosen: Chosen,
    ) -> Result<Ready, ActError> {
        let thread = &running.thread;
        let ids: Vec<String> = chosen.inputs.iter().map(|input| input.id.clone()).collect();
        let takes = running.info.images;
        let mut sent = self.images_for(&ids, takes).await?;
        let mut linked = self.files.for_turn(&ids).await?;
        let compacting = chosen.compacting;
        // A compaction says nothing of the brief: that is read with the next turn.
        let brief = running.now().brief.clone().filter(|_| !compacting);
        let copies = self.copies_for(thread, compacting).await;
        let became_work = self.became_work(running, compacting).await;
        let owed = running.now().context.owes_records();
        let owed = owed.filter(|_| !compacting);
        let records = match owed {
            Some(_) if brief.is_none() && became_work.is_none() => read_or_none(
                "Althar's records after a compaction",
                self.records(thread).await,
            ),
            _ => None,
        };
        let zone = (self.zone)();
        let mut told = Told::default();
        let (mut added, mut asking) = (Vec::new(), SentAsking::default());
        if let (ThreadContext::Task(task), Some(_)) = (thread, &brief) {
            // The lead is told how its worktrees were set up, in its brief, and sent the images and files the person sent
            // with what they asked for, with the brief, as with a message of theirs.
            added.extend(self.folders.told(&task.task_id).await);
            let sent = self.sent_asking(task, takes).await;
            let sent = read_or_none(
                "what was sent with what a task was asked for",
                sent.map(Some),
            );
            if let Some(sent) = sent {
                added.push(sent_with_words(sent.count()));
                asking = sent;
            }
        }
        // A lead and the coordinator are told the person's local date, time and zone from the computer's clock as the turn
        // is made, not as the session started (the coordinator's brief waits for the person's first words): once, in the
        // brief, and again first in the turn after a long gap, a new day or a compaction.
        let knows_time = match thread {
            ThreadContext::Coordinator(_) => true,
            ThreadContext::Task(task) => task.helper.is_none(),
            ThreadContext::Reviewer(_) => false,
        };
        let mut before = Before::default();
        if knows_time {
            told.time = self.time_told(running, &mut before, brief.is_some(), compacting, &zone);
            if brief.is_some() {
                added.push(time_line(self.now(), &zone));
            }
        }
        told.records = records;
        // Where a host didn't answer as its copies were made, the coordinator is told they may be out of date: as they
        // become so, or as of another time, and again with its brief or after a compaction, rather than every turn they stay
        // so.
        if let Some(note) = copies.as_ref().and_then(|copies| copies.note.clone()) {
            let again = brief.is_some() || told.records.is_some();
            let known = self.copies.told(thread.project_id());
            told.copies = (again || known.as_ref() != Some(&note)).then_some(note);
        }
        if knows_time && !compacting {
            let whole = told.records.is_some() || became_work.is_some();
            told.instructions = self
                .instructions_told(running, &mut before, brief.as_ref(), whole)
                .await;
        }
        added.retain(|said| !said.is_empty());
        let briefed = brief.clone().map(|brief| {
            let mut text = vec![brief.text];
            text.extend(added);
            Brief {
                text: text.join("\n\n"),
                ..brief
            }
        });
        // The coordinator is told what became of its plans in its models' names, which are read first: asking an agent may
        // take a while.
        let named = match thread {
            ThreadContext::Coordinator(_) if !compacting => read_or_none(
                "the models to name for the coordinator",
                self.briefs.models().await.map(Some),
            ),
            _ => None,
        };
        let count = |of: &std::collections::HashMap<String, usize>, id: &str| {
            of.get(id).copied().unwrap_or_default()
        };
        let said = chosen.inputs.iter().map(|input| Said {
            body: input.body.clone(),
            disposition: input.disposition,
            // What an agent out of usage was given goes on with word of that, by the name of the agent it went to.
            cut_short: input.cut_by.as_ref().map(|by| {
                let agent = self.agents.agent(by);
                agent.map_or_else(|_| by.clone(), |agent| agent.name.clone())
            }),
            withheld: count(&sent.withheld, &input.id),
            files_gone: count(&linked.gone, &input.id),
            dictated: input.dictated,
        });
        let said: Vec<Said> = said.collect();
        let withheld = asking.withheld + sent.withheld.values().sum::<usize>();
        let mut parts: Vec<PromptPart> = Vec::new();
        parts.extend(asking.images.into_iter().map(PromptPart::Image));
        parts.extend(asking.files.into_iter().map(PromptPart::File));
        for id in &ids {
            let images = sent.images.remove(id).unwrap_or_default();
            parts.extend(images.into_iter().map(PromptPart::Image));
            let files = linked.files.remove(id).unwrap_or_default();
            parts.extend(files.into_iter().map(PromptPart::File));
        }
        let gives_records = told.records.is_some() || brief.is_some() || became_work.is_some();
        Ok(Ready {
            chosen,
            said,
            parts,
            withheld,
            brief,
            briefed,
            became_work,
            news: told.in_order(),
            named,
            before,
            copies,
            records_after: owed.filter(|_| gives_records),
        })
    }

    /// The coordinator's copies of the repositories are fresh for each turn: made so as its last turn ended, while the
    /// person read and wrote, or now, where they weren't; offline, it reads what it has.
    async fn copies_for(&self, thread: &ThreadContext, compacting: bool) -> Option<Copies> {
        let ThreadContext::Coordinator(_) = thread else {
            return None;
        };
        if compacting {
            return None;
        }
        let from = self.now();
        self.copies.ready(thread.project_id()).await;
        let zone = (self.zone)();
        Some(Copies {
            took: (self.now() - from).max(0),
            note: self.copies.said(thread.project_id(), &zone),
        })
    }

    /// An aside that became work since its last turn is told, once, what a task's lead does: the brief it started without.
    async fn became_work(&self, running: &Running, compacting: bool) -> Option<String> {
        let ThreadContext::Task(task) = &running.thread else {
            return None;
        };
        let aside = {
            let now = running.now();
            now.aside.clone().filter(|_| now.brief.is_none())
        };
        let aside = aside.filter(|_| !compacting)?;
        let said = self.work_brief(running, task, aside).await;
        read_or_none("what an aside that became work is told", said)
    }

    async fn work_brief(
        &self,
        running: &Running,
        was: &TaskThread,
        aside: Aside,
    ) -> Result<Option<String>, ActError> {
        let task = was.task_id.clone();
        let read = move |connection: &althar_record::rusqlite::Connection| {
            crate::briefs::aside_state(connection, &task)
        };
        if self.reads.run(Lane::Interactive, read).await?.aside {
            return Ok(None);
        }
        running.now().aside = None;
        let brief = match self.load_thread(&was.thread_id, Loading::Beside).await {
            Ok(Loaded {
                thread: ThreadContext::Task(now),
                ..
            }) => self.briefs.work_brief(&now).await?,
            _ => self.briefs.work_brief(was).await?,
        };
        let mut said = vec![BECAME_WORK.to_owned(), brief];
        said.extend(aside.sandbox);
        Ok(Some(said.join("\n\n")))
    }

    /// What Althar's records say, for an agent that forgot them as its context was compacted.
    async fn records(&self, thread: &ThreadContext) -> Result<Option<String>, ActError> {
        let now = match thread {
            ThreadContext::Task(task) => {
                let loaded = self.load_thread(&task.thread_id, Loading::Beside).await?;
                Some(loaded.thread)
            }
            ThreadContext::Coordinator(_) | ThreadContext::Reviewer(_) => None,
        };
        let read: Result<Option<String>, ReadError> = self
            .briefs
            .after_compaction(now.as_ref().unwrap_or(thread))
            .await;
        Ok(read?)
    }

    fn time_told(
        &self,
        running: &Running,
        before: &mut Before,
        briefed: bool,
        compacting: bool,
        zone: &Zone,
    ) -> Option<String> {
        let at = self.now();
        let (told, last_ended) = {
            let now = running.now();
            (now.context.time_told.clone(), now.last.turn_ended_at)
        };
        let again = !briefed && !compacting && time_again(told.as_ref(), last_ended, at, zone);
        before.time = told;
        before.time_again = again;
        before.time_now = (briefed || again).then(|| TimeTold {
            at,
            zone: zone.name().to_owned(),
        });
        again.then(|| time_again_line(at, zone))
    }

    /// A lead and the coordinator follow the person's own instructions from the turn after the person changes them: read as
    /// the turn is made, given whole with the brief, the records after a compaction or the brief of work an aside became
    /// (`whole`), and otherwise first in the turn as they change. A brief made before they changed, as the coordinator's
    /// waiting for the person's first words, is told them too.
    async fn instructions_told(
        &self,
        running: &Running,
        before: &mut Before,
        brief: Option<&Brief>,
        whole: bool,
    ) -> Option<String> {
        let known = running.now().context.instructions_told.clone();
        before.instructions.clone_from(&known);
        let project = running.project_id().to_owned();
        let read = self.reads.run(Lane::Interactive, move |connection| {
            instructions::in_brief(connection, &project)
        });
        let now = match read.await {
            Ok(now) => Some(now),
            Err(error) => {
                tracing::warn!(%error, "Could not read the person's instructions");
                known.clone()
            }
        };
        before.instructions_now.clone_from(&now);
        let now = now?;
        if whole {
            return None;
        }
        let section = now.as_deref();
        match (brief, known) {
            (Some(brief), _) if instructions::gives(&brief.text, section) => None,
            (Some(_), _) => Some(instructions::changed(section)),
            (None, Some(known)) if known == now => None,
            // Not told them since a compaction that gave no records (a review's lead), they're given as they stand.
            (None, None) => now,
            (None, Some(_)) => Some(instructions::changed(section)),
        }
    }
}

/// What changed since its agent's last turn, each where there is any.
#[derive(Default)]
struct Told {
    time: Option<String>,
    records: Option<String>,
    copies: Option<String>,
    instructions: Option<String>,
}

impl Told {
    fn in_order(self) -> Vec<String> {
        let parts = [self.time, self.records, self.copies, self.instructions];
        parts.into_iter().flatten().collect()
    }
}
