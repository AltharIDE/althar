//! What a task's lead does to its pull requests with its tools (`handChecks`, `rerunCheck`, reply_on_pull_request and
//! edit_pull_request, packages/runtime/src/workflow/changes/changeLeadTools.ts; `reply`, changeHost.ts): brings failing checks
//! to the person, runs checks again, and replies. What it names that is none of its task's is any of the project's
//! ([`crate::pull_requests`]).

use althar_connectors::model::{ChangeState, Check, Comment, Reply};
use althar_kit::js::{patterns, trim};
use althar_record::json::sha256_hex;
use althar_record::rusqlite::Connection;
use althar_record::{Writing, fields};
use althar_rt_place::code_hosts::check_logs::host_name;
use althar_rt_place::code_hosts::checks::Outcome;
use althar_rt_place::code_hosts::credit::for_host;
use althar_rt_place::code_hosts::said_words::signed;
use althar_rt_store::cards::touch_card;
use althar_rt_store::reads::first;
use althar_rt_store::{ReadError, content};

use super::Changes;
use super::checks::run_of;
use super::heard::{Heard, hear};
use super::lead_reads::{is_named, short_name_of};
use super::reaching::Reached;
use super::records::{json_of, word_of};
use super::reruns::{ASKED, Rerun};
use super::turns::Listening;
use crate::failed::Failed;
use crate::outward::Action;
use crate::pull_requests::rerunning::{Chosen, Saying, chosen, run_again};
use crate::pull_requests::writing::{Replying, replied_on, unknown};

patterns! {
    /// Named as any of the project's are, by its link or number, not as one of its task's (web#3).
    BY_LINK = any_case(r"^https?://");
    BY_NUMBER = new(r"^#?\d+$");
}

/// The pull request a lead's call is about.
pub(crate) enum Meant {
    /// One of its task's: the one at this address, or, without one, the one it follows.
    Its(Option<String>),
    /// Any of the project's, by its link or number.
    Another,
}

/// How many times a commit's checks were run again.
fn times_run_again(connection: &Connection, link_id: &str, sha: &str) -> Result<i64, ReadError> {
    let counted = first(
        connection,
        "SELECT count(*) AS n FROM observations WHERE subject_type = 'external_link' AND subject_id = ?1
              AND kind = 'checks_rerun' AND json_extract(payload, '$.sha') = ?2",
        [link_id, sha],
        |row| row.get(0),
    );
    Ok(counted?.unwrap_or(0))
}

fn refused<T>(words: String) -> Result<T, Failed> {
    Err(Failed::Refused(words.into()))
}

/// In plain words, as the card and the thread show them: code marks would show as they are.
fn plain(text: &str) -> String {
    trim(&text.replace('`', "")).to_owned()
}

impl Changes {
    /// Which pull request a lead means: by its repository and number, as read_pull_request does (web#3), else by its link or
    /// number any of the project's. A name of its task's kind that is none of them is refused with those there are; the
    /// TypeScript replies on the task's only one all the same, which isn't the one named.
    pub(crate) async fn meant(
        &self,
        task_id: &str,
        named: Option<&str>,
        others: &str,
    ) -> Result<Meant, Failed> {
        let seen = self.0.listening.all_seen(task_id).await?;
        let asked = named.map(|named| trim(named).to_lowercase());
        let asked = asked.filter(|asked| !asked.is_empty());
        let is_asked = |one: &&_| asked.as_ref().is_some_and(|asked| is_named(one, asked));
        let matching: Vec<_> = seen.iter().filter(is_asked).collect();
        match (&asked, &matching[..], &seen[..]) {
            (_, [one], _) => Ok(Meant::Its(Some(one.url().to_owned()))),
            (Some(asked), [], _) if BY_LINK.test(asked) || BY_NUMBER.test(asked) => {
                Ok(Meant::Another)
            }
            (None, _, [_]) | (_, _, []) => Ok(Meant::Its(None)),
            (_, _, [only]) => refused(format!(
                "This task's pull request is {}. Leave pull_request out for it, or name another of the project's by its link or number.",
                only.name()
            )),
            (_, _, several) => {
                let names: Vec<_> = several.iter().map(short_name_of).collect();
                refused(format!(
                    "This task has several pull requests: {}. Say which with pull_request, as one of those{others}.",
                    names.join(", ")
                ))
            }
        }
    }

    /// The agent of a session, as what it writes for a host is signed.
    pub(crate) async fn signer(&self, session_id: &str) -> Result<Option<String>, Failed> {
        let listening = &self.0.listening;
        let session = session_id.to_owned();
        let of = "SELECT agent_id FROM provider_sessions WHERE id = ?1";
        let agent = listening.read(move |connection| {
            first(connection, of, [&session], |row| row.get::<_, String>(0))
        });
        let agent = agent.await?.and_then(|id| listening.agents.find(&id));
        Ok(agent.map(|agent| agent.entry().name.clone()))
    }

    /// The agents' names, whose own credit stays out of what goes to a host.
    pub(crate) fn agent_names(&self) -> Vec<String> {
        self.0.listening.agent_names()
    }

    /// `hand_checks_to_person`: the checks failing on one of the task's pull requests are the person's, with why.
    pub(crate) async fn hand_checks(
        &self,
        task_id: &str,
        named: Option<&str>,
        (why, fix): (&str, Option<&str>),
    ) -> Result<String, Failed> {
        let listening = &self.0.listening;
        let handing = Box::pin(listening.hands_checks(task_id, named, (why, fix)));
        listening.locks.with_lock(task_id, handing).await
    }

    /// `rerun_check`: checks on one of the task's pull requests again, as one that may have failed by chance: the one named, or
    /// each that failed. The task is its alone meanwhile, so no look takes one asked for as one an earlier launch left.
    pub(crate) async fn rerun_for_lead(
        &self,
        task_id: &str,
        named: Option<&str>,
        check: Option<&str>,
    ) -> Result<String, Failed> {
        let listening = &self.0.listening;
        let running = Box::pin(listening.reruns(task_id, named, check));
        let (said, began) = listening.locks.with_lock(task_id, running).await?;
        if began {
            self.refresh(task_id);
        }
        Ok(said)
    }

    /// `reply_on_pull_request`, on one of the task's own.
    pub(crate) async fn reply_for_lead(
        &self,
        task_id: &str,
        url: Option<&str>,
        replying: Replying<'_>,
    ) -> Result<String, Failed> {
        let listening = &self.0.listening;
        let replying = Box::pin(listening.replies(task_id, url, replying));
        listening.locks.with_lock(task_id, replying).await
    }
}

impl Listening {
    async fn hands_checks(
        &self,
        task_id: &str,
        named: Option<&str>,
        (why, fix): (&str, Option<&str>),
    ) -> Result<String, Failed> {
        let (why, fix) = (plain(why), fix.map(plain).unwrap_or_default());
        if why.is_empty() {
            return refused(
                "Say why in why: one short line the person reads on the card.".to_owned(),
            );
        }
        let on = self.named_in(task_id, named).await?;
        let failing = (on.seen.checks()).filter(|checks| checks.outcome == Outcome::Failed);
        let head = on.seen.head_sha();
        let Some(head) = head.filter(|head| failing.is_some_and(|checks| checks.sha == *head))
        else {
            return refused(format!(
                "The checks on {} aren't failing now, so there's nothing to bring to the person.",
                on.seen.name()
            ));
        };
        let said = if fix.is_empty() {
            why.clone()
        } else {
            let ends = ['.', '!', '?'];
            format!("{}. {fix}", why.strip_suffix(ends).unwrap_or(&why))
        };
        let shown = content!(Notice;
            "source" => "runtime",
            "severity" => "warning",
            "title" => why,
            "description" if (!fix.is_empty()).then_some(fix),
        );
        let (link, head, system) = (
            on.link.clone(),
            head.to_owned(),
            self.instance.system_id.clone(),
        );
        let payload = fields! { "sha" => head.as_str(), "why" => said.as_str() };
        let handing = move |writing: &Writing<'_>| {
            let id = format!("handed:{head}:{}", writing.timestamp()?);
            let heard = Heard::new("checks_handed", id, payload);
            hear(writing, &system, &link, &heard, Some(shown))?;
            touch_card(writing, &link.task_id)
        };
        self.ledger.write(None, handing).await?;
        Ok(format!(
            "The person sees it on the task's card: \"{said}\" Leave the branch as it is for these checks: they'll tell you what to do."
        ))
    }

    /// What came of it, in words, and whether any began. That they are asked for is kept before their host is, as Althar's own
    /// (`Look::rerun`): a stop in the middle leaves no end nobody hears.
    async fn reruns(
        &self,
        task_id: &str,
        named: Option<&str>,
        check: Option<&str>,
    ) -> Result<(String, bool), Failed> {
        let on = self.named_in(task_id, named).await?;
        let (host, repository, name) = (on.host.as_ref(), &on.repository, on.seen.name());
        let now = host.change(repository, on.seen.number(), false).await?;
        if now.state != ChangeState::Open {
            let state = word_of(now.state);
            return refused(format!("{name} is {state}, so its checks don't run again."));
        }
        let Some(sha) = now.head_sha else {
            return Ok((format!("{name} has no commits, so no checks."), false));
        };
        let all = host.checks(repository, &sha, false).await?;
        let checks = match chosen(all, &name, check)? {
            Chosen::Run(checks) => checks,
            Chosen::Nothing(why) => return Ok((why, false)),
        };
        let (link, of) = (on.link.id.clone(), sha.clone());
        let times = self.read(move |connection| times_run_again(connection, &link, &of));
        let id = format!("rerun:{sha}:{}", times.await? + 1);
        let of_these = |checks: &[Check]| {
            let ran: Vec<_> = checks.iter().map(run_of).collect();
            let count = match checks.len() {
                1 => "a check".to_owned(),
                count => format!("{count} checks"),
            };
            Rerun {
                id: id.clone(),
                payload: fields! { "sha" => sha.as_str(), "by" => "lead", "ran" => json_of(&ran) },
                said: format!("Running {count} on {name} again."),
            }
        };
        let asked = of_these(&checks);
        let kept = fields! { "rerun" => asked.payload, "said" => asked.said };
        let asking = Heard::new(ASKED, id.as_str(), kept);
        let (link, system) = (on.link.clone(), self.instance.system_id.clone());
        let keeping =
            move |writing: &Writing<'_>| hear(writing, &system, &link, &asking, None).map(drop);
        self.ledger.write(None, keeping).await?;
        let tried = run_again((host, repository), checks).await;
        // Heard as a rerun's, so its new outcome is the lead's once it ends, and Althar doesn't run it again by itself.
        let running = tried.may_run();
        let (ran, began) = (of_these(&running), !running.is_empty());
        let (link, system) = (on.link.clone(), self.instance.system_id.clone());
        let answered = move |writing: &Writing<'_>| ran.answered(writing, (&system, &link), began);
        self.ledger.write(None, answered).await?;
        let service = host_name(host);
        let theirs = format!("{service}'s checks don't run again from Althar");
        let said = tried.said(&Saying {
            again: &|names, one| {
                let (fails, goes) = match one {
                    true => ("it fails", "it goes"),
                    false => ("they fail", "they go"),
                };
                format!(
                    "Running {names} on {name} again. If {fails} again, you'll be told, as for any checks; read_pull_request shows how {goes} meanwhile."
                )
            },
            why: host.hosting().says.not_rerun.unwrap_or(&theirs),
            pageless: "Ask the person to run it again where it ran.",
            refused: &format!("{service} refused to run"),
        });
        Ok((said, began))
    }

    /// Posted as the person's account, so it says who wrote it. The same words in the same place go once.
    async fn replies(
        &self,
        task_id: &str,
        url: Option<&str>,
        replying: Replying<'_>,
    ) -> Result<String, Failed> {
        let on: Reached = self.current(task_id, url).await?;
        let Replying {
            body,
            thread_id,
            by,
        } = replying;
        let digest = sha256_hex(&format!("{}\0{body}", thread_id.unwrap_or_default()));
        let action = Action {
            retryable: false,
            ..on.action(
                "reply",
                format!("reply:{}:{}", on.link.id, &digest[..32]),
                fields! { "number" => json_of(&on.seen.number()), "threadId" => json_of(&thread_id) },
            )
        };
        let reply = Reply {
            body: signed(&for_host(body, &self.agent_names()), by, None),
            thread_id: thread_id.map(str::to_owned),
        };
        let asking = on.host.reply(&on.repository, on.seen.number(), &reply);
        let replied: Result<Comment, _> = self.outside.act(action, None, |_| true, asking).await;
        replied.map_err(|error| match error {
            Failed::Host(failed) => {
                unknown(&replied_on(&on.seen.name()), failed).unwrap_or_else(Failed::Host)
            }
            error => error,
        })?;
        self.pace.news(task_id, self.now() as f64);
        Ok(format!("Replied on {}.", on.seen.name()))
    }
}
