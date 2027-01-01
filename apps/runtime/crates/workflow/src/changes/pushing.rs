//! Pushing a task's branch to its pull request (`push`, `replace`, `mergeNote`, `ontoPullRequest`, `stillOnHead`,
//! `pushedTo`, packages/runtime/src/workflow/changes/changeHost.ts; what changes.ts asks first).
//!
//! What goes is the commit the person saw, or what crediting made of it, by its id: never the branch as it stands, which its
//! lead may have moved since. A plain push replaces nothing; [`Listening::replace`] alone does, and only the commit the person
//! saw there. What was sent is kept in one transaction once the remote has it: a stop between the two leaves the same press to
//! find it there already, which sends nothing anew, and keeps it then.

use std::path::Path;
use std::sync::Arc;

use althar_domain::AggregateType;
use althar_git::remotes::Push;
use althar_kit::errors::{ChangedSinceSeenWhat, ErrorCode, PushRefusal, ShipRefusal};
use althar_kit::js::patterns;
use althar_record::{Fact, Writing, fields, set, sql};
use althar_rt_place::code_hosts::credit_branch::{Credited, Crediting, is_still};
use althar_rt_place::settings;
use althar_rt_store::ActError;
use althar_rules::context::RuleId;

use super::hands::Turns;
use super::heard::{Heard, hear, line, show};
use super::holding::{is_held, kept_open};
use super::keeping::{keep_seen, nothing_else};
use super::kept::{asked_of, settle_one};
use super::plan_ending::step_owes;
use super::reaching::{Pushing, own_sign_in};
use super::turns::Listening;
use crate::conflicts::rounds::taken;
use crate::failed::{Failed, PushRefused};

patterns! {
    COMMIT = new(r"^[0-9a-f]{7,64}$");
    WHOLE_ID = new(r"^[0-9a-f]{40,64}$");
    /// The remote's branch isn't on the commit a push was to replace.
    STALE = any_case(r"\(stale info\)");
}

/// Whose write it is.
const BY: &str = "changeHost.pushedTo";

/// What a task stepped back from its pull request is told where it is pushed to all the same.
const KEPT_OPEN: &str = "Nothing pushed: this task ends on its branch now, stepped back from its pull request (as for \
    prototyping), so its pull request stays as it is. Make it a change again (change_part with preset Change, or ending draft \
    or ready) and Ship sends what waits there, after its review.";

/// Whether what a client says it saw is a commit's id, whole or cut short: git takes other words for one too.
pub(super) fn is_commit(said: &str) -> bool {
    COMMIT.test(said)
}

fn changed(what: Option<ChangedSinceSeenWhat>) -> Failed {
    ErrorCode::ChangedSinceSeen { what }.into()
}

/// What a push was, for the record and for its lead.
#[derive(Clone, Copy)]
enum Sent<'a> {
    /// The person's, or their Ship's: what the lead asked them to push, it hears.
    Asked,
    /// One that replaced this commit there, as the person confirmed.
    Forced { replaced: &'a str },
    /// Althar's own, as the lead's turn ended: its lead isn't told, and reads it on the pull request.
    ByAlthar,
}

impl Listening {
    /// A task's branch credited up to `head` before it is sent, what the person wrote outside every turn as they made it: `known`
    /// is what was sent already.
    pub(super) async fn credited(
        &self,
        task_id: &str,
        path: &Path,
        branch: &str,
        head: &str,
        known: &[Option<&str>],
    ) -> Result<Credited, Failed> {
        let (task, now) = (task_id.to_owned(), self.now());
        let read = self.read(move |connection| {
            let co_author = settings::switches(connection)?.co_author.on;
            Ok((co_author, Turns::of(connection, &task, now)?))
        });
        let (co_author, turns) = read.await?;
        let agents = self.agents.all();
        let named = agents.iter().map(|agent| agent.entry().name.clone());
        let crediting = Crediting {
            git: self.git.clone(),
            path: path.to_owned(),
            branch: branch.to_owned(),
            known: known.iter().flatten().map(|&one| one.to_owned()).collect(),
            co_author,
            agents: named.collect(),
            in_a_turn: Arc::new(move |at| turns.has(at)),
            memory: self.memory.clone(),
        };
        Ok(crediting.up_to(head).await?)
    }

    /// A branch that holds all its pull request has on another history, as one left on what a squash-merge replaced holds it,
    /// moved onto the pull request's head before it is pushed: its own commits since made again there, each going on cleanly, as
    /// the card counted them. What the person saw, its head, becomes what it was made as; anything else is pushed as it is.
    async fn onto_pull_request(
        &self,
        of: &Pushing,
        seen: &str,
        known: &[Option<&str>],
    ) -> Result<String, Failed> {
        let (git, path) = (&self.git, of.folder.path.as_path());
        let as_it_is = Ok(seen.to_owned());
        let branch = format!("refs/heads/{}", of.folder.branch);
        let mut revisions = vec!["HEAD", &branch, &of.folder.base, seen];
        revisions.extend(known.iter().flatten());
        let mut found = git.commits_of(path, &revisions).await.into_iter();
        let mut next = || found.next().flatten();
        let (head, on, base, saw) = (next(), next(), next(), next());
        let Some(theirs) = found.flatten().next() else {
            return as_it_is;
        };
        let Some(head) =
            head.filter(|head| Some(head) == on.as_ref() && Some(head) == saw.as_ref())
        else {
            return as_it_is;
        };
        // Credited copies of what the branch has: crediting moves it on, as it pushes.
        for commit in self.memory.made_from(&theirs).await {
            if git.is_under(path, &commit, &head).await {
                return as_it_is;
            }
        }
        let tips: Vec<&str> = base.as_deref().into_iter().collect();
        let Some(onto) = git.made_onto(path, &theirs, &head, &tips).await else {
            return as_it_is;
        };
        // Nor in the middle of a step of git's, whose end would find its branch gone from under it.
        if !is_still(git, path, &of.folder.branch).await {
            return as_it_is;
        }
        // What the pull request has besides, such as its target's newer commits, comes into its files; where what isn't committed
        // is in the way, nothing moves.
        let made = onto.made;
        let reads = !git.same_tree(path, &made, &head).await;
        let read = ["read-tree", "-m", "-u", &head, &made];
        if reads && !git.outcome(path, read).await.is_ok() {
            return as_it_is;
        }
        let why = "Althar: onto its pull request";
        let moved = git
            .git(path, ["update-ref", "-m", why, &branch, &made, &head])
            .await;
        if let Err(failed) = moved {
            // Its files go back with a branch that stays.
            if reads {
                git.outcome(path, ["read-tree", "-m", "-u", &made, &head])
                    .await;
            }
            return Err(failed.into());
        }
        Ok(made)
    }

    /// What the person saw, or what crediting made of it, still on the branch: one rewritten away since isn't pushed. A push the
    /// lead asked for that showed it shows what is on it now.
    async fn still_on_head(
        &self,
        task_id: &str,
        of: &Pushing,
        [seen, head]: [&str; 2],
        tip: Option<&str>,
        known: &[Option<&str>],
    ) -> Result<(), Failed> {
        let path = of.folder.path.as_path();
        if self.git.on_head(path, seen).await || self.git.on_head(path, head).await {
            return Ok(());
        }
        let on = (task_id, of.on.seen.url());
        if let Err(error) = self.moved_asked(on, path, tip, known).await {
            tracing::warn!(%error, "Could not show the branch as it is now");
        }
        Err(changed(Some(ChangedSinceSeenWhat::Branch)))
    }

    /// Pushes the task's branch to its open pull request, up to `seen`, as the person says: it takes the change into their hands,
    /// so from here its lead's fixes wait for them (ADR-040). Held for Ship, it isn't theirs to take: Ship sends what waits, after
    /// its review. The pull request's address.
    pub(super) async fn push(
        &self,
        task_id: &str,
        seen: &str,
        url: Option<&str>,
    ) -> Result<String, Failed> {
        let (task, device) = (task_id.to_owned(), self.instance.device_id.clone());
        let (kept_open, held) = self
            .read(move |connection| {
                let kept_open = kept_open(connection, &task)?;
                Ok((kept_open, is_held(connection, &device, &task)?))
            })
            .await?;
        // Stepped back into prototyping: its pull request stays as it is, whoever asks, until it is a change again.
        if kept_open {
            return Err(Failed::Refused(KEPT_OPEN.into()));
        }
        self.back_first(task_id).await?;
        // One a Ship never sends waits for none of what is held elsewhere in the task.
        if held && !self.is_theirs(task_id, url).await {
            return Err(ErrorCode::ShipRefused {
                why: ShipRefusal::Held,
            }
            .into());
        }
        self.takes(task_id).await?;
        if !is_commit(seen) {
            return Err(changed(Some(ChangedSinceSeenWhat::Branch)));
        }
        self.bases_found(task_id).await?;
        let mut unheld = self.hold_before_push(task_id).await?;
        let of = self.pushing_to(task_id, url).await?;
        unheld.of(&of.folder.id)?;
        if of.folder.held_at.is_some() {
            return Err(ErrorCode::ShipRefused {
                why: ShipRefusal::Held,
            }
            .into());
        }
        self.push_up(task_id, &of, seen, Sent::Asked).await?;
        Ok(of.on.seen.url().to_owned())
    }

    async fn is_theirs(&self, task_id: &str, url: Option<&str>) -> bool {
        let on = self.current(task_id, url).await;
        on.is_ok_and(|on| on.seen.is("guarded"))
    }

    /// Pushes a commit of the task's branch to one of its open pull requests as Ship does, past what holds it: taken out of its
    /// merge queue first, which locks its branch.
    pub(super) async fn push_shipped(
        &self,
        task_id: &str,
        head: &str,
        url: &str,
    ) -> Result<(), Failed> {
        self.out_of_queue(task_id, url).await?;
        let of = self.pushing_to(task_id, Some(url)).await?;
        self.not_onto_theirs(task_id, &of).await?;
        self.push_up(task_id, &of, head, Sent::Asked).await?;
        Ok(())
    }

    /// Pushes a commit its lead left on the task's branch to one of its open pull requests, as Althar's own: whether it went, as
    /// what the person's turns committed waits for Ship, and what came past the step of a run yet to publish waits for the person.
    pub(super) async fn push_own(
        &self,
        task_id: &str,
        head: &str,
        url: &str,
    ) -> Result<bool, Failed> {
        let task = task_id.to_owned();
        if self
            .read(move |connection| step_owes(connection, &task))
            .await?
        {
            return Ok(false);
        }
        let mut unheld = self.hold_before_push(task_id).await?;
        let of = self.pushing_to(task_id, Some(url)).await?;
        unheld.of(&of.folder.id)?;
        self.not_onto_theirs(task_id, &of).await?;
        if of.folder.held_at.is_some() {
            return Ok(false);
        }
        self.push_up(task_id, &of, head, Sent::ByAlthar).await?;
        Ok(true)
    }

    /// Pushes what its lead made for a round of resolving a conflict to that pull request, which leaves it in Althar's hands:
    /// the commit that went. Held for Ship, nothing goes.
    pub(super) async fn push_made(
        &self,
        task_id: &str,
        head: &str,
        url: &str,
    ) -> Result<String, Failed> {
        let mut unheld = self.hold_before_push(task_id).await?;
        let of = self.pushing_to(task_id, Some(url)).await?;
        unheld.of(&of.folder.id)?;
        self.not_onto_theirs(task_id, &of).await?;
        if of.folder.held_at.is_some() {
            return Err(ErrorCode::ShipRefused {
                why: ShipRefusal::Held,
            }
            .into());
        }
        self.push_up(task_id, &of, head, Sent::Asked).await
    }

    /// Sends what was seen of a branch, credited, to its pull request, as a plain push, and keeps that it went: the commit that
    /// did.
    async fn push_up(
        &self,
        task_id: &str,
        of: &Pushing,
        seen: &str,
        by: Sent<'_>,
    ) -> Result<String, Failed> {
        let path = of.folder.path.as_path();
        let tip = self.tip_before_push(of).await?;
        let (tip, [sent, last]) = (tip.as_deref(), of.known());
        let moved = self.onto_pull_request(of, seen, &[tip, last, sent]).await?;
        let credited = self
            .credited(task_id, path, &of.folder.branch, &moved, &[last, sent, tip])
            .await?;
        // What Althar last pushed before what it last saw: a pull request read before that push is behind it.
        self.still_on_head(task_id, of, [&moved, &credited.head], tip, &of.known())
            .await?;
        self.push_plain(of, &credited.head).await?;
        credited.settle().await;
        self.pushed_to(task_id, of, [seen, &credited.head], by)
            .await?;
        Ok(credited.head)
    }

    /// Pushes a commit onto a pull request's own branch, where it adds to what is there. Refused, it says why in a sentence, not
    /// git's hint: the pull request has commits the branch doesn't.
    pub(super) async fn push_plain(&self, of: &Pushing, head: &str) -> Result<(), Failed> {
        let (path, branch) = (of.folder.path.as_path(), of.folder.branch.as_str());
        let push = Push {
            commit: Some(head),
            onto: Some(of.onto()),
            lease: None,
        };
        let back = &self.work_back;
        let task_id = &of.on.link.task_id;
        let mut pushed = back.push_to(task_id, path, &of.to, branch, push).await;
        if let Err(failed) = &pushed
            && let Some(own) = own_sign_in(of.is_contributors(), &of.to, failed)
        {
            pushed = back.push_to(task_id, path, &own, branch, push).await;
        }
        pushed.map_err(|failed| PushRefused::of(of.on.seen.name(), &failed, None))?;
        Ok(())
    }

    /// Replaces the commits on the task's pull request with its branch here, up to the commit the person saw, once its published
    /// commits were rewritten. A force push, which the project's rules keep for the person: their press, confirmed on the card, is
    /// their answer, and the record says so. Only while the pull request is still at `replaces`, the head they saw it at
    /// (`--force-with-lease`), so what anyone else pushed meanwhile is never lost. Where the rules never allow a force push,
    /// nothing is pushed.
    pub(super) async fn replace(
        &self,
        task_id: &str,
        seen: &str,
        replaces: &str,
        url: Option<&str>,
    ) -> Result<(), Failed> {
        self.back_first(task_id).await?;
        self.takes(task_id).await?;
        if !WHOLE_ID.test(replaces) {
            return Err(changed(None));
        }
        if !is_commit(seen) {
            return Err(changed(Some(ChangedSinceSeenWhat::Branch)));
        }
        let of = self.pushing_to(task_id, url).await?;
        let to = of.on.seen.name();
        let refused = |why| Err(PushRefused::unsent(why, &to).into());
        if of.is_contributors() {
            return refused(PushRefusal::ContributorForcePush);
        }
        let rules = self.policies.current(&of.on.link.project_id).await?.rules;
        if rules.rule_set().never.contains(&RuleId::ForcePush) {
            return refused(PushRefusal::Never);
        }
        let path = of.folder.path.as_path();
        let known = [Some(replaces), of.sent.as_deref()];
        let credited = self
            .credited(task_id, path, &of.folder.branch, seen, &known)
            .await?;
        self.still_on_head(task_id, &of, [seen, &credited.head], None, &known)
            .await?;
        let push = Push {
            commit: Some(&credited.head),
            onto: Some(of.onto()),
            lease: Some(replaces),
        };
        let pushed = self
            .work_back
            .push_to(task_id, path, &of.to, &of.folder.branch, push)
            .await;
        pushed.map_err(|failed| match STALE.test(&failed.stderr) {
            true => PushRefused::unsent(PushRefusal::Moved, &to),
            false => PushRefused::of(&to, &failed, None),
        })?;
        credited.settle().await;
        let forced = Sent::Forced { replaced: replaces };
        self.pushed_to(task_id, &of, [seen, &credited.head], forced)
            .await
    }

    /// A task's change is the person's from now (ADR-040).
    pub(super) async fn takes(&self, task_id: &str) -> Result<(), Failed> {
        let task = task_id.to_owned();
        let taking = move |writing: &Writing<'_>| taken(writing, &task, "pushed");
        Ok(self.ledger.write(None, taking).await?)
    }

    /// Pushed: the record and the pull request's head say so, for the card to count from; the host's next look has the last word.
    /// What the lead asked the person to push that went up says so too, and the lead hears it, first, by a command a second telling
    /// has as well: a stop before the rest is kept leaves it to be told by the next press, once in all.
    async fn pushed_to(
        &self,
        task_id: &str,
        of: &Pushing,
        [seen, head]: [&str; 2],
        by: Sent<'_>,
    ) -> Result<(), Failed> {
        let (link, snapshot) = (&of.on.link, &of.on.seen);
        let path = of.folder.path.as_path();
        let went = self
            .asked_for((task_id, snapshot.url()), path, &[seen, head])
            .await;
        let went = went.unwrap_or_else(|error| {
            tracing::warn!(%error, "Could not read what the lead asked to push");
            Vec::new()
        });
        if !matches!(by, Sent::ByAlthar)
            && let Err(error) = self.tell_pushed(link, &went).await
        {
            tracing::warn!(%error, "Could not tell the lead what was pushed");
        }
        let went: Vec<String> = went.into_iter().map(|asked| asked.id).collect();
        let (link, before, head) = (link.clone(), snapshot.clone(), head.to_owned());
        let (system, person) = (
            self.instance.system_id.clone(),
            self.instance.person_id.clone(),
        );
        let forced = match by {
            Sent::Forced { replaced } => Some(replaced.to_owned()),
            _ => None,
        };
        let keeping = move |writing: &Writing<'_>| {
            if let Some(replaced) = &forced {
                let set = set!("external_links"; "updated_at" => writing.timestamp()?);
                let revision = writing.change(&link.id, &set)?;
                writing.record(&Fact {
                    project_id: Some(&link.project_id),
                    aggregate_type: AggregateType::ExternalLink,
                    aggregate_id: &link.id,
                    revision,
                    kind: "external_link.force_pushed",
                    // The person's own press answers the force push the rules keep for them.
                    payload: fields! {
                        "url" => before.url(),
                        "replaced" => replaced.as_str(),
                        "head" => head.as_str(),
                        "rule" => "force-push",
                        "answeredBy" => "person",
                    },
                    actor_id: &person,
                    command_id: None,
                })?;
                show(
                    writing,
                    &link,
                    &line(format!("Force-pushed to {}.", before.name())),
                )?;
            }
            writing.run(
                sql!(
                    "UPDATE repository_changes SET head_commit = ?1, updated_at = ?2, revision = revision + 1
                    WHERE pull_request_url = ?3 AND project_id = ?4"
                ),
                (&head, writing.timestamp()?, before.url(), &link.project_id),
            )?;
            // When it went up, for its checks to show within a while of: the record's own time moves with every look.
            let heard = Heard::new(
                "pushed",
                format!("pushed:{head}"),
                fields! { "sha" => head.as_str() },
            );
            hear(writing, &system, &link, &heard, None)?;
            let mut after = before.clone();
            after.set("headSha", head.as_str());
            keep_seen(writing, &system, &link, &after, BY, nothing_else())?;
            let asked = writing.read(|connection| {
                Ok::<_, ActError>(asked_of(connection, &link.task_id, before.url())?)
            })?;
            for asked in asked.into_iter().filter(|asked| went.contains(&asked.id)) {
                settle_one(writing, asked, "pushed")?;
            }
            Ok::<_, ActError>(())
        };
        self.ledger.write(None, keeping).await?;
        self.lead.host_moved(&of.on.link.project_id);
        self.pace.news(task_id, self.now() as f64);
        Ok(())
    }

    /// What the lead is told so its branch takes the pull request's commits in by merging, and a plain push works again. The pull
    /// request's head is fetched here first, since the lead can't reach the host. Where the lead rewrote what Althar pushed, it
    /// starts again from that and keeps its fixes; where someone else pushed, it merges what they pushed.
    pub(super) async fn merge_note(
        &self,
        task_id: &str,
        url: Option<&str>,
    ) -> Result<String, Failed> {
        let of = self.pushing_to(task_id, url).await?;
        let (path, onto) = (of.folder.path.as_path(), of.onto());
        let into = format!("refs/althar/pull-request/{onto}");
        // Where it can't be fetched, git's own words say why.
        let mut head = self.git.fetched_into(path, &of.to, onto, &into).await;
        if let Err(failed) = &head
            && let Some(own) = own_sign_in(of.is_contributors(), &of.to, failed)
        {
            head = self.git.fetched_into(path, &own, onto, &into).await;
        }
        let head = head?;
        let (to, short) = (of.on.seen.name(), &head[..12]);
        let (branch, base) = (&of.folder.branch, &of.folder.base);
        let rewritten = of.sent.as_ref() == Some(&head) && !self.git.on_head(path, &head).await;
        if !rewritten {
            return Ok(format!(
                "{to} has commits your branch {branch} doesn't: someone pushed to it, such as with the host's \"Update branch\". Althar fetched them here as {into}, at {short}. Merge them into your branch with `git merge {head}`, settle any conflict so both sides' changes hold, run the checks, and commit the merge. Merge, never rebase. Then say so: Althar pushes it as a plain push."
            ));
        }
        // A hard reset loses what isn't committed: the note has it committed, and the backup checked, before any reset.
        let left = self.git.uncommitted_files(path).await.unwrap_or_default();
        let left = match left.as_slice() {
            [] => String::new(),
            left => format!(" (not committed now: {})", left.join(", ")),
        };
        let saved = format!("{branch}-rewritten");
        Ok([
            format!("Your branch {branch} was rewritten after it was pushed, so {to} won't take a plain push of it: its commits are no longer under yours. {to} is at {short}. Put your work back on top of it, keeping your fixes, in this order:"),
            format!("1. Commit everything not committed yet, so the reset below can't lose it{left}. `git status --short` must then print nothing."),
            format!("2. Save where you are with `git branch {saved}` (another name, if that one is taken, used below in its place), and check `git rev-parse {saved} HEAD` prints the same commit twice."),
            format!("3. Only once both hold: reset to the pull request's head with `git reset --hard {head}`, and merge {base} into it with `git merge {base}`."),
            format!("4. Bring in each change of {saved} that isn't there yet as new commits: `git diff HEAD {saved}` shows what differs."),
            format!("Merge, never rebase, amend or squash commits that are pushed. Run the checks, commit, and say so: Althar pushes it as a plain push. Keep {saved} until it has."),
        ].join("\n"))
    }
}
