//! Merge when checks pass, and Don't merge (`press`, `keepPress`, `unpress`, packages/runtime/src/coordinator/mergeLine.ts):
//! each noted and answered at once, from what Althar has kept of the pull request; what it does with the host is done behind
//! it, and seen through as the runtime closes. One a stop cut short all the same is taken up at the next launch.

use std::sync::Arc;

use althar_connectors::json::Num;
use althar_connectors::model::{ChangeState, CodeHost, MergeMethod, QueueKind, Repository};
use althar_connectors::products::LinkRef;
use althar_connectors::products::product_info;
use althar_kit::background::contained;
use althar_record::Writing;
use althar_record::rusqlite::Connection;
use althar_rt_place::code_hosts::check_logs::host_name;
use althar_rt_place::code_hosts::said_words::name_of;
use althar_rt_read::standing::errand_words::merge_goes;
use althar_rt_read::standing::errands::{Of, kept_steps};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, ReadError};

use super::entries::Request;
use super::notes::Notes;
use super::press::{Pressed, Said, last_of, letting_go, say, say_if, subject};
use super::reporting::is_held;
use super::words::{HELD, PUSHED, STACKED, UNSENT, astray};
use super::{Line, MergeLine};
use crate::changes::merging::LeftOut;
use crate::changes::records::{Snapshot, json_of};
use crate::errands::taking::MERGE;
use crate::errands::{ToKeep, Wait, seen_in};
use crate::failed::{Failed, refused};

/// How long after a stop cut a Don't merge short it is still done.
const LET_GO_WITHIN: i64 = 60 * 60_000;

const UNREACHED: &str = "Althar couldn’t reach its host to take it out: if it was set to merge there, it may still merge.";

/// The task's own pull request at `url`, as its link keeps it: a press acts only on that, never on another of the project's
/// named beside some task, so its Ship hold and its card are that task's.
fn link_of(
    connection: &Connection,
    (project_id, task_id, url): (&str, &str, &str),
) -> Result<Option<(String, String, Snapshot)>, ReadError> {
    let link: Option<(String, String, String, String)> = first(
        connection,
        "SELECT id, url, product, snapshot FROM external_links WHERE project_id = ?1 AND task_id = ?2
            AND kind = 'change' AND lower(url) = ?3 ORDER BY created_at DESC, rowid DESC LIMIT 1",
        (project_id, task_id, url.to_lowercase()),
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
    )?;
    let whole = |(id, url, product, kept): (String, String, String, String)| {
        Ok((url, product, Snapshot::read(&id, &kept)?))
    };
    link.map(whole).transpose()
}

fn not_its() -> Failed {
    refused("That pull request isn’t this task’s.")
}

/// Whether a pull request of the task's is stacked on another of its own still open (its target is that one's branch): Merge
/// merges the one below first; a press held to this head alone would merge it into that branch.
fn is_stacked(connection: &Connection, task_id: &str, url: &str) -> Result<bool, ReadError> {
    // A branch of that name in another repository isn't it.
    let below: Option<i64> = first(
        connection,
        "SELECT 1 FROM repository_changes c JOIN folders w ON w.id = c.folder_id
            JOIN folders a ON a.task_id = w.task_id AND a.binding_id = w.binding_id AND a.toward = w.branch AND a.id <> w.id
            JOIN repository_changes ac ON ac.folder_id = a.id AND lower(ac.pull_request_url) = ?2
            JOIN external_links l ON l.url = c.pull_request_url AND l.kind = 'change' AND l.task_id = ?1
            WHERE w.task_id = ?1 AND l.state = 'open' LIMIT 1",
        (task_id, url.to_lowercase()),
        |row| row.get(0),
    )?;
    Ok(below.is_some())
}

/// The errands with a merge of this pull request still to make: the next step of theirs or a later one, or a merge of its whole
/// task that names none of its pull requests yet. Only the one named, where one is.
fn waiting_on(
    connection: &Connection,
    (task_id, url): (&str, &str),
    only: Option<&str>,
) -> Result<Vec<String>, ReadError> {
    let mut waiting: Vec<String> = rows(
        connection,
        "SELECT DISTINCT e.id FROM errands e JOIN errand_steps s ON s.errand_id = e.id
            WHERE e.state IN ('open', 'paused') AND s.state = 'waiting' AND s.tool = ?3
              AND (lower(s.target) = ?1 OR (s.task_id = ?2 AND s.target LIKE 'task:%'))",
        (url.to_lowercase(), task_id, MERGE),
        |row| row.get(0),
    )?;
    waiting.retain(|id| only.is_none_or(|only| only == id));
    Ok(waiting)
}

impl MergeLine {
    /// The project of a task whose merge is pressed, if it is there still.
    pub async fn project_of(&self, task_id: &str) -> Result<Option<String>, ReadError> {
        let (its, task_id) = (
            "SELECT project_id FROM tasks WHERE id = ?1",
            task_id.to_owned(),
        );
        let read =
            move |connection: &Connection| first(connection, its, [&task_id], |row| row.get(0));
        self.0.read(read).await
    }

    /// The person's Merge when checks pass, on their task's pull request at the head they saw: an errand of the line's, kept from
    /// the press in the task's thread, which the line takes step by step and merges once green. What would step it out of line
    /// (its checks failing, a push, a conflict) sends it back instead, saying why.
    ///
    /// Bitbucket Cloud's merge can't be held to a head, so one scheduled there could take a push nobody saw: it isn't offered.
    pub async fn press(&self, pressed: Pressed, head: String) -> Result<(), Failed> {
        let line = &self.0;
        let of = pressed.clone();
        let read = line.read(move |connection| {
            let Some(link) = link_of(connection, (&of.project_id, &of.task_id, &of.url))? else {
                return Ok(None);
            };
            let stacked = is_stacked(connection, &of.task_id, &link.0)?;
            Ok(Some((link, stacked)))
        });
        let ((url, product, kept), stacked) = read.await?.ok_or_else(not_its)?;
        // A host whose merge takes no head would merge whatever was pushed since: only Bitbucket Cloud's.
        let hosting = product_info(&product).and_then(|info| info.hosting);
        let refusal = if hosting.is_some_and(|hosting| !hosting.merges_at_head) {
            Some(
                "Bitbucket Cloud can’t hold a merge to the head you saw, so merge it once its checks pass.",
            )
        } else if !kept.is_open() {
            Some("It isn’t open.")
        } else if kept.draft() {
            Some("It’s a draft: mark it ready first.")
        } else if kept.head_sha().is_some_and(|kept| kept != head) {
            Some("It moved on since you saw it. Look again.")
        } else if stacked {
            Some(STACKED)
        } else {
            None
        };
        if let Some(refusal) = refusal {
            return Err(refused(refusal));
        }
        line.changes.back_first(&pressed.task_id).await?;
        let pressed = Pressed { url, ..pressed };
        let noted = pressed.clone();
        let noting = move |writing: &Writing<'_>| say(writing, &noted, "asked", Said::default());
        line.ledger.write(None, noting).await?;
        let its = line.clone();
        let (background, scope) = (&line.background, &line.scope);
        background.finish("MergeLine.press", scope, async move {
            let keeping = Box::pin(its.keep_press(&pressed, &head));
            let kept = its.locks.with_lock(&pressed.project_id, keeping).await;
            // Said to this press only while it is still the person's last word: a newer press, or Don't merge, isn't overwritten.
            if let Err(failed) = kept {
                its.not_kept(&pressed, failed.says()).await;
            }
            its.poke.offer(());
        });
        Ok(())
    }

    /// The person's Don't merge, on a pull request of their task's waiting to merge when its checks pass: noted, and the merge
    /// errand the person saw it wait in called off, by whoever it was kept, at once, or every one waiting on it where none is
    /// named; behind it, the host's queue, train or auto-merge lets go of it, unless another merge of it goes on. Where the host
    /// won't, the card says so. Pressing Merge when checks pass again puts it back.
    pub async fn unpress(&self, pressed: Pressed, errand: Option<String>) -> Result<(), Failed> {
        let line = &self.0;
        let of = pressed.clone();
        let read = line
            .read(move |connection| link_of(connection, (&of.project_id, &of.task_id, &of.url)));
        let (url, ..) = read.await?.ok_or_else(not_its)?;
        let pressed = Pressed { url, ..pressed };
        let (noted, only) = (pressed.clone(), errand.clone());
        let noting = move |writing: &Writing<'_>| {
            let said = Said {
                errand: only.clone(),
                ..Said::default()
            };
            say(writing, &noted, "left", said)?;
            letting_go(writing, &noted, "let_go")?;
            let of = (noted.task_id.as_str(), noted.url.as_str());
            seen_in(writing, |connection| {
                waiting_on(connection, of, only.as_deref())
            })
        };
        for errand_id in line.ledger.write(None, noting).await? {
            line.errands.call_off_for_them(&errand_id).await?;
        }
        line.let_go_behind(pressed, errand);
        Ok(())
    }
}

/// What a stop left of a press: the press, the one errand a Don't merge is of, and whether it is a Merge when checks pass, and
/// recent.
struct CutShort {
    pressed: Pressed,
    errand: Option<String>,
    asked: bool,
    recent: bool,
}

/// The presses a stop cut short: a Merge when checks pass lately whose errand was never kept, and a Don't merge whose host
/// wasn't seen to let go.
fn cut_short(
    connection: &Connection,
    (now, began): (i64, i64),
) -> Result<Vec<CutShort>, ReadError> {
    let subjects: Vec<(String, String)> = rows(
        connection,
        "SELECT DISTINCT project_id, subject_id FROM observations WHERE subject_type = 'merge_line' AND kind = 'press'",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let mut left = Vec::new();
    for (project_id, subject) in subjects {
        let notes = Notes::of(connection, &subject)?;
        let Some(last) = notes.last("press") else {
            continue;
        };
        let Some(press_id) = last.text("press").map(str::to_owned) else {
            continue;
        };
        // Pressed since this launch began: it is on its way.
        if last.age(began).is_none_or(|age| age <= 0) {
            continue;
        }
        let recent = last.is_within(now, LET_GO_WITHIN);
        let errand = last.text("errand").map(str::to_owned);
        let asked = last.text("state") == Some("asked");
        let its = if asked && errand.is_none() && recent {
            let kept = "SELECT 1 FROM errands WHERE message_id = 'press:' || ?1 LIMIT 1";
            let kept: Option<i64> = first(connection, kept, [&press_id], |row| row.get(0))?;
            let url = subject.strip_prefix("press ").unwrap_or(&subject);
            let its = "SELECT task_id, url FROM external_links WHERE project_id = ?1 AND kind = 'change'
                AND lower(url) = ?2 AND state = 'open' AND task_id IS NOT NULL ORDER BY created_at DESC, rowid DESC LIMIT 1";
            let its = first(connection, its, [&project_id, url], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })?;
            its.filter(|_| kept.is_none())
        } else if last.text("state") == Some("left") {
            let of = |note: &&super::notes::Note| note.text("press") == Some(&press_id);
            let begun = notes.last("let_go").filter(of);
            let begun = begun.filter(|_| !notes.all("gone").any(|note| of(&note)));
            begun.and_then(|note| {
                let (task_id, url) = (note.text("taskId")?, note.text("url")?);
                Some((task_id.to_owned(), url.to_owned()))
            })
        } else {
            None
        };
        if let Some((task_id, url)) = its {
            let pressed = Pressed {
                project_id,
                task_id,
                url,
                press_id,
            };
            left.push(CutShort {
                pressed,
                errand,
                asked,
                recent,
            });
        }
    }
    Ok(left)
}

impl Line {
    /// Says what became of a press, while it is still the person's last word.
    async fn say_or_log(&self, pressed: &Pressed, was: &'static str, reason: String) {
        let said = Said {
            reason: Some(reason),
            ..Said::default()
        };
        if let Err(error) = self.say_press(pressed, (was, "sent_back"), said).await {
            tracing::warn!(%error, "Could not say what became of a press");
        }
    }

    /// A press that wasn't kept, said why. Where a Don't merge came before it, its host lets go too, or that is said: nothing
    /// is to merge it now.
    async fn not_kept(&self, pressed: &Pressed, mut why: String) {
        let its = subject(&pressed.url);
        let left = self.notes_on(its).await.is_ok_and(|notes| {
            let before = |note: &&super::notes::Note| {
                note.text("state") == Some("asked") && note.text("press") != Some(&pressed.press_id)
            };
            let before = notes.all("press").rfind(before);
            let before = before.map_or(0, |note| note.row);
            notes.last("let_go").is_some_and(|note| note.row > before)
        });
        if left {
            // It calls off no errand of anyone's: none is named by a press's id.
            let none = Some(pressed.press_id.as_str());
            let letting = self.let_go(pressed, none);
            let still = match self.locks.with_lock(&pressed.project_id, letting).await {
                Ok(still) => still,
                Err(failed) => {
                    tracing::warn!(why = %failed.says(), "Could not take a pull request out of its queue");
                    Some(UNREACHED.to_owned())
                }
            };
            if let Some(still) = still {
                why = format!(
                    "{} {still}",
                    why.strip_prefix("Not merged: ").unwrap_or(&why)
                );
            }
        }
        self.say_or_log(pressed, "asked", why).await;
    }

    /// Where the project's pull request at an address is.
    async fn place_of(
        &self,
        project_id: &str,
        url: &str,
    ) -> Result<(Arc<dyn CodeHost>, Repository, Num), Failed> {
        let Some(found) = self.connections.resolve(url).await? else {
            return Err(refused(
                "Althar isn’t connected to where that link points. The person connects its host in Settings.",
            ));
        };
        let (LinkRef::Change { path, number, .. }, Some(host)) =
            (found.reference, found.adapters.host)
        else {
            return Err(refused("That link isn’t a pull request."));
        };
        let named = format!("{}:{}", host.product().as_str(), path.join("/"));
        let (host, repository) = match self.place_at(project_id, &named).await {
            Err(Failed::Act(ActError::Said { .. })) => {
                let path = path.join("/");
                return Err(refused(format!(
                    "That pull request is on {path}, which isn’t one of the project’s repositories."
                )));
            }
            there => there?,
        };
        Ok((host, repository, number))
    }

    /// What a press does with the host, behind it, under the project's lock as the sweep is: the pull request read again at the
    /// head the person saw, and its merge errand kept, unless Don't merge or another press came first. Refused, the press comes
    /// back, saying why.
    async fn keep_press(&self, pressed: &Pressed, head: &str) -> Result<(), Failed> {
        let Pressed {
            project_id,
            task_id,
            url,
            press_id,
        } = pressed;
        let of = pressed.clone();
        let still = move |connection: &Connection| {
            let last = last_of(connection, &of.url)?;
            Ok(last.is_some_and(|last| last.is("asked", &of.press_id)))
        };
        if !self.read(still.clone()).await? {
            return Ok(());
        }
        let (host, repository, number) = self.place_of(project_id, url).await?;
        let words = host.words();
        let name = name_of(words.short, words.prefix, number);
        let change = host.change(&repository, number, true).await?;
        match change.state {
            ChangeState::Merged => return Ok(()),
            ChangeState::Closed => {
                return Err(refused(format!("Not merged: {name} was closed.")));
            }
            ChangeState::Open => {}
        }
        if change.draft {
            return Err(refused(format!("Not merged: {name} is a draft.")));
        }
        if change.head_sha.as_deref() != Some(head) {
            return Err(refused(PUSHED));
        }
        let (task, at) = (task_id.clone(), url.clone());
        if self
            .read(move |connection| is_stacked(connection, &task, &at))
            .await?
        {
            return Err(refused(STACKED));
        }
        // What merges is all its lead left, or the press comes back saying so; and it goes where its work is to go.
        let leaving = self.changes.left_out_now(task_id, url);
        match self.changes.alone(task_id, leaving).await? {
            LeftOut::Nothing => {}
            LeftOut::ForShip => return Err(refused(HELD)),
            LeftOut::Unsent => return Err(refused(UNSENT)),
            LeftOut::SentNow => return Err(refused(PUSHED)),
        }
        if let Some(into) = self.changes.strays((task_id, url), &change.target).await? {
            return Err(refused(astray(&into, &change.target)));
        }
        // Waiting already, however it was asked for: the one errand goes on, and this press follows it to its end, which its card
        // reads under this press, whoever kept it.
        let is_it = |target: &str| {
            let target = target.to_lowercase();
            [&change.url, url]
                .iter()
                .any(|url| url.to_lowercase() == target)
        };
        let mut waiting = self.entries(project_id).await?.into_iter();
        if let Some(joined) = waiting.find(|entry| entry.open && is_it(&entry.target)) {
            let said = Said {
                errand: Some(joined.errand_id),
                ..Said::default()
            };
            self.say_press(pressed, ("asked", "asked"), said).await?;
            return Ok(());
        }
        let task = task_id.clone();
        let its = "SELECT id FROM threads WHERE task_id = ?1 AND kind = 'task' LIMIT 1";
        let thread = self.read(move |connection| first(connection, its, [&task], |row| row.get(0)));
        let Some(thread_id) = thread.await? else {
            return Err(refused("That task has no thread to keep its merge in."));
        };
        let way = self
            .ways_of(host.as_ref(), &repository, &change.target)
            .await?;
        let path = repository.path.join("/");
        let step = ToKeep {
            key: "merge",
            tool: MERGE,
            task_id: task_id.clone(),
            // By the address its task follows it at, which its card reads it by.
            target: url.clone(),
            head: head.to_owned(),
            branch: change.target.clone(),
            says: format!("Merge {name}"),
            request: json_of(&Request {
                repository: format!("{}:{path}", host.product().as_str()),
                number,
                method: repository
                    .merges
                    .first()
                    .copied()
                    .unwrap_or(MergeMethod::Merge),
                now: false,
                title: Some(change.title.clone()),
            }),
            waits: vec![
                Wait {
                    kind: match way.queue {
                        Some(QueueKind::MergeQueue) => "merge_queue",
                        Some(QueueKind::MergeTrain) => "merge_train",
                        None => "merge_line",
                    },
                    target: format!("{path} {}", change.target),
                    says: "it’s its turn",
                },
                Wait {
                    kind: "checks",
                    target: head.to_owned(),
                    says: "its checks pass",
                },
            ],
        };
        // Don't merge, or another press, may have come while the host was read: this press is no longer the person's word.
        let stands = move |writing: &Writing<'_>| seen_in(writing, still);
        let to = (project_id.clone(), thread_id);
        let words = "Merge when checks pass";
        self.errands
            .keep_pressed(to, press_id, words, vec![step], stands)
            .await?;
        Ok(())
    }

    /// Has the host let go of a pull request the person's Don't merge is on, behind it.
    fn let_go_behind(self: &Arc<Self>, pressed: Pressed, errand: Option<String>) {
        let its = self.clone();
        self.background
            .finish("MergeLine.unpress", &self.scope, async move {
                let letting = async {
                    let letting = contained(Box::pin(its.let_go(&pressed, errand.as_deref())));
                    let still = match letting.await {
                        Some(Ok(still)) => still,
                        // Not reached at all: the host may still have it set to merge, which is said, not only logged.
                        failed => {
                            let why = failed
                                .and_then(Result::err)
                                .map(|failed| failed.to_string());
                            tracing::warn!(why, "Could not take a pull request out of its queue");
                            Some(UNREACHED.to_owned())
                        }
                    };
                    let noted = pressed.clone();
                    let noting = move |writing: &Writing<'_>| {
                        // What the host does after is said to this Don't merge, only while it is the person's last word.
                        if let Some(reason) = still {
                            let said = Said {
                                reason: Some(reason),
                                ..Said::default()
                            };
                            say_if(writing, &noted, ("left", "sent_back"), said)?;
                        }
                        letting_go(writing, &noted, "gone")
                    };
                    if let Err(error) = its.ledger.write(None, noting).await {
                        tracing::warn!(%error, "Could not say what became of a Don’t merge");
                    }
                };
                its.locks.with_lock(&pressed.project_id, letting).await;
                its.poke.offer(());
            });
    }

    /// Takes a pull request out of its host's queue, train or auto-merge, as Don't merge has it: why it may still merge there,
    /// where it wasn't let go of.
    async fn let_go(
        &self,
        pressed: &Pressed,
        only: Option<&str>,
    ) -> Result<Option<String>, Failed> {
        let (host, repository, number) = self.place_of(&pressed.project_id, &pressed.url).await?;
        let change = host.change(&repository, number, true).await?;
        let (task, at, one) = (
            pressed.task_id.clone(),
            change.url.clone(),
            only.map(str::to_owned),
        );
        let waiting = self
            .read(move |connection| waiting_on(connection, (&task, &at), one.as_deref()))
            .await?;
        for errand_id in waiting {
            self.errands.call_off_for_them(&errand_id).await?;
        }
        if !is_held(&change) {
            return Ok(None);
        }
        // Another merge of it goes on, as its card says: it stays where that one wants it. A press since, still on its way, puts
        // it back in itself once it is kept.
        let (its, there) = (pressed.clone(), change.url.clone());
        let goes_on = self.read(move |connection| {
            let task_id = its.task_id.as_str();
            for url in [its.url.as_str(), &there] {
                let kept = kept_steps(connection, Of::PullRequest { url, task_id })?;
                if kept.iter().any(merge_goes) {
                    return Ok(true);
                }
            }
            Ok(false)
        });
        if goes_on.await? {
            return Ok(None);
        }
        let its = host_name(host.as_ref());
        let still = || {
            Some(format!(
                "{its} still has it set to merge: take it out on {its}."
            ))
        };
        if host.leave_queue(&repository, &change).await.is_err() {
            return Ok(still());
        }
        // Read back: only the host's own word that it no longer has it set to merge says it let go.
        let Ok(after) = host.change(&repository, number, true).await else {
            return Ok(Some(format!(
                "Althar couldn’t confirm {its} took it out: if it’s still set to merge there, it may still merge."
            )));
        };
        if is_held(&after) {
            return Ok(still());
        }
        if after.state == ChangeState::Open {
            self.errands
                .let_go(&pressed.project_id, &pressed.url)
                .await?;
        }
        Ok(None)
    }

    /// At launch: a Merge when checks pass whose errand a stop left unkept comes back, saying so, and a Don't merge whose host
    /// wasn't seen to let go is done again, or, longer after, said to be so.
    pub(super) async fn take_up(self: &Arc<Self>) {
        let at = (self.now(), self.began);
        let left = match self.read(move |connection| cut_short(connection, at)).await {
            Ok(left) => left,
            Err(error) => {
                tracing::warn!(place = "MergeLine.takeUp", %error, "Could not read the presses a stop cut short");
                return;
            }
        };
        for one in left {
            if one.asked {
                let said =
                    "Althar stopped before it could keep this. Press Merge when checks pass again.";
                self.not_kept(&one.pressed, said.to_owned()).await;
            } else if one.recent {
                self.let_go_behind(one.pressed, one.errand);
            } else {
                let said = "Althar stopped before it could take it out: if it was set to merge on its host, it may still merge.";
                self.say_or_log(&one.pressed, "left", said.to_owned()).await;
            }
        }
    }
}
