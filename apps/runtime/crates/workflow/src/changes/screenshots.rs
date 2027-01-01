//! A task's screenshots on its pull request (ADR-077; packages/runtime/src/workflow/pullRequests/pullRequestScreenshots.ts):
//! the ones its Outputs show as it is now, in one comment Althar writes, and writes anew as they change. The person posts them,
//! leaving out the views they choose, which stay out of that pull request from then on, and the comment follows Outputs from
//! then on; or, where the project's rules say, Althar posts them on its own too (ADR-079). Each picture is uploaded to the host
//! once, by its digest: the host keeps an upload for good. Where reviewers have reviewed since the comment was last written, a
//! line says the screenshots changed, as an edit tells nobody. What Althar posts on its own and couldn't is kept on its card,
//! and tried again a while later. A comment whose answer was lost is found again by its mark, so it isn't posted twice.

use std::collections::HashMap;
use std::time::Duration;

use althar_connectors::dates::date_parse;
use althar_connectors::errors::{ConnectorFailed, Reason};
use althar_connectors::model::{CodeHost, PictureUpload, Reply};
use althar_connectors::products::info_of;
use althar_kit::background::{First, contained};
use althar_kit::clock::iso_of_millis;
use althar_kit::errors::{ErrorCode, ScreenshotsRefusedWhy};
use althar_kit::files::fit_picture;
use althar_kit::js::slice_to;
use althar_record::rusqlite::Connection;
use althar_record::rusqlite::params;
use althar_record::{Cause, Writing, sql};
use althar_rt_read::thread::gallery::keep;
use althar_rt_read::thread::screenshots::{
    Posted, Posting, changed_between, posting_of, standing_of,
};
use althar_rt_store::cards::touch_task;
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, Lane, ReadError};
use serde_json::{Map, Value};

use super::reaching::Reached;
use super::records::{Link, links_of};
use super::turns::Listening;
use super::{Changes, EVERY, Inner};
use crate::failed::Failed;
use crate::pull_requests::screenshots_comment::{
    PostedShot, comment_body, earlier_after, is_screenshots_comment, updated_note,
};

/// How long after posting on its own failed it is tried again, the screenshots unchanged, in milliseconds.
const RETRY_AFTER: i64 = 10 * 60 * 1000;

/// How long making a picture fit may take.
const FITS_WITHIN: Duration = Duration::from_secs(60);

/// What a picture may take where its host doesn't say, in bytes.
const PICTURE_LIMIT: u64 = 10_000_000;

/// The most a card says of a try that failed.
const MOST_WORDS: usize = 300;

/// What Althar keeps of a pull request's screenshots.
#[derive(Clone, Default)]
struct Kept {
    comment_id: Option<String>,
    comment_url: Option<String>,
    shown: Vec<PostedShot>,
    earlier: Vec<PostedShot>,
    left_out: Vec<String>,
    /// Where the host serves each picture it had, by its digest.
    uploads: Map<String, Value>,
    posted_at: Option<String>,
    failed: Option<String>,
    updated_at: String,
}

impl Kept {
    /// As it was kept; none before they were first posted. A part that doesn't read is none of it.
    fn read(connection: &Connection, link_id: &str) -> Result<Option<Self>, ReadError> {
        fn part<T: serde::de::DeserializeOwned + Default>(kept: &str) -> T {
            serde_json::from_str(kept).unwrap_or_default()
        }
        first(
            connection,
            "SELECT comment_id, comment_url, shown, earlier, left_out, uploads, posted_at, failed, updated_at
              FROM pull_request_pictures WHERE link_id = ?1",
            [link_id],
            |row| {
                let text = |at| row.get::<_, String>(at);
                Ok(Self {
                    comment_id: row.get(0)?,
                    comment_url: row.get(1)?,
                    shown: part(&text(2)?),
                    earlier: part(&text(3)?),
                    left_out: part(&text(4)?),
                    uploads: Some(part::<Map<String, Value>>(&text(5)?))
                        .filter(|uploads| uploads.values().all(Value::is_string))
                        .unwrap_or_default(),
                    posted_at: row.get(6)?,
                    failed: row.get(7)?,
                    updated_at: row.get(8)?,
                })
            },
        )
    }

    fn write(&self, writing: &Writing<'_>, link: &Link) -> Result<(), ActError> {
        writing.run(
            sql!("INSERT INTO pull_request_pictures (link_id, project_id, comment_id, comment_url, shown, earlier, left_out,
                uploads, posted_at, failed, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
              ON CONFLICT (link_id) DO UPDATE SET comment_id = excluded.comment_id, comment_url = excluded.comment_url,
                shown = excluded.shown, earlier = excluded.earlier, left_out = excluded.left_out, uploads = excluded.uploads,
                posted_at = excluded.posted_at, failed = excluded.failed, updated_at = excluded.updated_at"),
            params![
                link.id,
                link.project_id,
                self.comment_id,
                self.comment_url,
                serde_json::to_string(&self.shown).unwrap_or_default(),
                serde_json::to_string(&self.earlier).unwrap_or_default(),
                serde_json::to_string(&self.left_out).unwrap_or_default(),
                serde_json::to_string(&self.uploads).unwrap_or_default(),
                self.posted_at,
                self.failed,
                writing.timestamp()?,
            ],
        )?;
        Ok(())
    }

    fn shown_as(&self) -> Vec<Value> {
        let shown = self.shown.iter().map(serde_json::to_value);
        shown.filter_map(Result::ok).collect()
    }

    /// As its standing reads it.
    fn posted(&self) -> Posted {
        Posted {
            comment_id: self.comment_id.clone(),
            comment_url: self.comment_url.clone(),
            shown: self.shown_as().into(),
            left_out: self.left_out.clone(),
            failed: self.failed.clone(),
        }
    }
}

fn refused(why: ScreenshotsRefusedWhy, caption: Option<&str>) -> Failed {
    let caption = caption.map(str::to_owned);
    Failed::from(ErrorCode::ScreenshotsRefused {
        why,
        caption,
        service: None,
        noun: None,
    })
}

/// The service a pull request is on, as its adapter names it: Bitbucket, Cloud's and Data Center's alike.
fn service_of(host: &dyn CodeHost) -> &'static str {
    let hosting = info_of(host.product()).hosting;
    hosting.map_or("This host", |hosting| hosting.service)
}

fn takes_none(on: &Reached) -> Failed {
    Failed::from(ErrorCode::ScreenshotsRefused {
        why: ScreenshotsRefusedWhy::NoPictures,
        caption: None,
        service: Some(service_of(on.host.as_ref()).to_owned()),
        noun: Some(on.seen.called().0.to_owned()),
    })
}

/// How large a picture a host refused may be the next time, only where the limit it says is of what was sent.
fn smaller_than(error: &ConnectorFailed, bytes: usize, limit: usize) -> Option<usize> {
    if error.reason != Reason::Rejected {
        return None;
    }
    match error.upload_limit {
        Some(said) => (said.0 <= bytes as f64).then_some(said.0 as usize),
        None => (error.status == Some(413)).then_some(bytes.min(limit / 2)),
    }
}

/// A picture as it goes up, with what is said of it where it isn't the original.
struct Fitted {
    picture: PictureUpload,
    note: Option<&'static str>,
}

/// It as it is where it is small enough, else a smaller JPEG of it; none where none is small enough. The original stays in
/// Outputs.
fn fitted(shot: &Posting, bytes: Vec<u8>, limit: usize) -> Result<Option<Fitted>, String> {
    if bytes.len() < limit {
        let picture = PictureUpload {
            bytes,
            name: shot.name.clone(),
            media_type: shot.media_type.clone(),
        };
        return Ok(Some(Fitted {
            picture,
            note: None,
        }));
    }
    let made = fit_picture(&bytes, limit).map_err(|error| error.to_string())?;
    let stem = match shot.name.rsplit_once('.') {
        Some((stem, extension)) if !extension.is_empty() => stem,
        _ => &shot.name,
    };
    let still = shot.media_type == "image/gif" || shot.media_type.starts_with("video/");
    Ok(made.map(|bytes| Fitted {
        picture: PictureUpload {
            bytes,
            name: format!("{stem}.jpg"),
            media_type: "image/jpeg".to_owned(),
        },
        note: Some(match still {
            true => "Still frame",
            false => "Resized for upload",
        }),
    }))
}

/// The open tasks with an open pull request, of a project or all.
fn tasks_of(connection: &Connection, project_id: Option<&str>) -> Result<Vec<String>, ReadError> {
    rows(
        connection,
        "SELECT DISTINCT l.task_id FROM external_links l JOIN tasks k ON k.id = l.task_id
            WHERE l.kind = 'change' AND k.state = 'open' AND l.state = 'open' AND (?1 IS NULL OR l.project_id = ?1)",
        [project_id],
        |row| row.get(0),
    )
}

impl Changes {
    /// Puts the task's screenshots, as its Outputs show them now, in the comment on its pull request at `url`, or writes that
    /// comment anew; `left_out` the views the person left out, kept from then on.
    pub async fn post_screenshots(
        &self,
        cause: Cause,
        task_id: String,
        url: String,
        left_out: Vec<String>,
    ) -> Result<(), Failed> {
        self.asked(cause, "Screenshots.post", task_id, move |of, task_id| async move {
            of.listening.post(&task_id, &url, Some(left_out)).await
        })
        .await
    }

    /// Posts what changed on each open pull request of a project's tasks, as its rules are newly turned so. Apart: this returns
    /// before any is posted. One that fails says so on its card.
    pub fn sync_screenshots(&self, project_id: &str) {
        let (changes, project_id) = (self.clone(), project_id.to_owned());
        let listening = &self.0.listening;
        let syncing = async move { Box::pin(changes.sync_all(Some(project_id), true)).await };
        (listening.background).fork("Screenshots.sync", &listening.scope, syncing);
    }

    /// As listening goes round: what changed goes up where the rules say, and a try that failed again once its wait is over.
    pub fn follow_screenshots(&self) {
        // Its loop holds what it is made of, never what holds the loop's scope open.
        let of = self.0.clone();
        let listening = &self.0.listening;
        let round = move || {
            let changes = Changes(of.clone());
            Box::pin(async move { changes.sync_all(None, false).await })
        };
        let (background, scope) = (&listening.background, &listening.scope);
        background.every("Screenshots.round", scope, EVERY, First::Interval, round);
    }

    async fn sync_all(&self, project_id: Option<String>, force: bool) {
        let listening = &self.0.listening;
        let tasks = listening.read(move |connection| tasks_of(connection, project_id.as_deref()));
        let tasks = match tasks.await {
            Ok(tasks) => tasks,
            Err(error) => {
                tracing::warn!(place = "Screenshots.sync", %error, "Could not look for screenshots to post");
                return;
            }
        };
        for task_id in tasks {
            let syncing = Box::pin(self.sync_task(&task_id, force));
            if let Some(Err(error)) = contained(syncing).await {
                tracing::warn!(place = "Screenshots.sync", %error, "Could not look at a task’s screenshots");
            }
        }
    }

    /// Posts what changed on a task's open pull requests: on each, where its project's rules say; else where the comment is
    /// posted already, so it never shows pictures Outputs dropped. One that fails keeps to itself.
    async fn sync_task(&self, task_id: &str, force: bool) -> Result<(), Failed> {
        let listening = &self.0.listening;
        let open = listening.open_with_pictures(task_id).await?;
        let Some((link, _)) = open.first() else {
            return Ok(());
        };
        let rules = listening.policies.current(&link.project_id).await;
        let rules = rules.is_ok_and(|current| current.rules.posts_screenshots());
        for (link, url) in open {
            let kept = listening.kept_of(&link).await?;
            // The rules off, the person posts first: from then on, the comment follows Outputs.
            let posted = kept.as_ref().is_some_and(|kept| kept.comment_id.is_some());
            if !rules && !posted {
                continue;
            }
            let now = listening.shots_now(task_id).await?;
            let standing = standing_of(&now, kept.as_ref().map(Kept::posted).as_ref(), true);
            // Nothing to post, as every view is left out or none is kept, is unposted with none changed; a posted comment it
            // empties has changed.
            if standing["standing"] == "posted"
                || (standing["standing"] == "unposted" && standing["changed"] == 0)
            {
                continue;
            }
            // One that failed waits a while before it is tried again by itself.
            let failed_at = kept.filter(|kept| kept.failed.is_some());
            let failed_at = failed_at.and_then(|kept| date_parse(&kept.updated_at));
            if !force && failed_at.is_some_and(|at| at + RETRY_AFTER > listening.now()) {
                continue;
            }
            let posting = move |of: std::sync::Arc<Inner>, task_id: String| async move {
                of.listening.post(&task_id, &url, None).await
            };
            let posted = self.in_turn("Screenshots.post", task_id.to_owned(), posting);
            if let Err(error) = posted.await {
                tracing::debug!(%error, "A task’s screenshots were not posted");
            }
        }
        Ok(())
    }
}

impl Listening {
    /// The task's open pull requests whose host takes pictures in its conversations, each with its address. What the host can do
    /// is the connection's own, read here without asking it anything.
    async fn open_with_pictures(&self, task_id: &str) -> Result<Vec<(Link, String)>, Failed> {
        let task = task_id.to_owned();
        let links = self.read(move |connection| links_of(connection, &task));
        let mut open = Vec::new();
        for link in links.await? {
            let url = link.seen().ok().filter(|seen| seen.is_open());
            let (Some(url), Some(connection_id)) = (url, &link.connection_id) else {
                continue;
            };
            let adapters = self.connections.adapters(connection_id).await;
            let host = adapters.ok().and_then(|(_, adapters)| adapters.host);
            if host.is_some_and(|host| host.capabilities().pictures) {
                open.push((link, url.url().to_owned()));
            }
        }
        Ok(open)
    }

    /// The task's screenshots as its Outputs show them now: its lead's reports since it became a change.
    async fn shots_now(&self, task_id: &str) -> Result<Vec<Value>, Failed> {
        let task = task_id.to_owned();
        let read = self.ledger.write(None, move |writing| {
            let thread: Option<String> = writing.read(|connection| {
                let thread = "SELECT id FROM threads WHERE task_id = ?1 AND kind = 'task'";
                first(connection, thread, [&task], |row| row.get(0)).map_err(ActError::from)
            })?;
            match thread {
                Some(thread) => Ok(keep(writing, &thread)?.shots),
                None => Ok::<_, ActError>(Vec::new()),
            }
        });
        Ok(read.await?)
    }

    async fn keeps(&self, link: &Link, kept: Kept) -> Result<(), Failed> {
        self.writes_kept(link, kept, None).await
    }

    /// Keeps it, and tells those watching the task's card.
    async fn keeps_and_says(&self, link: &Link, kept: Kept) -> Result<(), Failed> {
        let task = Some(link.task_id.clone());
        self.writes_kept(link, kept, task).await
    }

    async fn writes_kept(
        &self,
        link: &Link,
        kept: Kept,
        task: Option<String>,
    ) -> Result<(), Failed> {
        let link = link.clone();
        let writing = move |writing: &Writing<'_>| {
            kept.write(writing, &link)?;
            task.map_or(Ok(()), |task| touch_task(writing, &task))
        };
        Ok(self.ledger.write(None, writing).await?)
    }

    async fn kept_of(&self, link: &Link) -> Result<Option<Kept>, Failed> {
        let link_id = link.id.clone();
        let kept = self.read(move |connection| Kept::read(connection, &link_id));
        Ok(kept.await?)
    }

    /// Posts them, for whoever has the task to itself. A try that failed is said on the card, until one goes up: not that there
    /// was nothing to post, which is said as it is asked.
    async fn post(
        &self,
        task_id: &str,
        url: &str,
        left_out: Option<Vec<String>>,
    ) -> Result<(), Failed> {
        let on = self.current(task_id, Some(url)).await?;
        let Err(error) = Box::pin(self.posts_on(&on, left_out)).await else {
            return Ok(());
        };
        let none = |why: &ScreenshotsRefusedWhy| *why == ScreenshotsRefusedWhy::None;
        let words = match &error {
            Failed::Host(failed) => failed.message.clone(),
            Failed::Act(ActError::Refused(code)) => match code.as_ref() {
                ErrorCode::ScreenshotsRefused { why, .. } if none(why) => return Err(error),
                ErrorCode::ScreenshotsRefused { .. } => {
                    (self.says)(Failed::from(code.as_ref().clone()))
                }
                _ => String::new(),
            },
            _ => String::new(),
        };
        let words = if words.is_empty() {
            tracing::warn!(%error, "Could not post a task’s screenshots");
            "Althar couldn’t post the screenshots.".to_owned()
        } else {
            slice_to(&words, MOST_WORDS)
        };
        let said = async {
            let mut kept = self.kept_of(&on.link).await?.unwrap_or_default();
            kept.failed = Some(words);
            self.keeps_and_says(&on.link, kept).await
        };
        if let Err(error) = said.await {
            tracing::warn!(%error, "Could not say a task’s screenshots were not posted");
        }
        Err(error)
    }

    async fn posts_on(&self, on: &Reached, given: Option<Vec<String>>) -> Result<(), Failed> {
        if !on.host.capabilities().pictures {
            return Err(takes_none(on));
        }
        let was = self.kept_of(&on.link).await?;
        let mut kept = was.clone().unwrap_or_default();
        let is_given = given.is_some();
        if let Some(left_out) = given {
            kept.left_out = left_out;
        }
        let now = self.shots_now(&on.link.task_id).await?;
        let posting = posting_of(&now, &kept.left_out);
        // Nothing to show: refused where the person left every view out, or nothing is posted yet; else the comment is written
        // anew without them, never left showing what Outputs dropped.
        if posting.is_empty() && (is_given || kept.comment_id.is_none() || kept.shown.is_empty()) {
            let why = match kept.left_out.is_empty() {
                true => ScreenshotsRefusedWhy::None,
                false => ScreenshotsRefusedWhy::AllLeftOut,
            };
            return Err(refused(why, None));
        }
        // What is left out is kept first: it holds whatever happens to the rest.
        if is_given {
            self.keeps(&on.link, kept.clone()).await?;
        }
        let notes = self.uploads(on, &posting, &mut kept).await?;
        let head = on.seen.head_sha().map(str::to_owned);
        let url_of = |digest: &str| kept.uploads.get(digest).and_then(Value::as_str);
        let posted = posting.iter().map(|shot| {
            // A view shown again as it was keeps the commit it was taken of.
            let before = kept.shown.iter().rev().find(|was| was.key == shot.key);
            let before = before.filter(|was| was.digest == shot.digest);
            PostedShot {
                key: shot.key.clone(),
                caption: shot.caption.clone(),
                digest: shot.digest.clone(),
                url: url_of(&shot.digest).unwrap_or_default().to_owned(),
                note: notes.get(&shot.digest).cloned(),
                head: before.map_or_else(|| head.clone(), |was| was.head.clone()),
            }
        });
        let posted: Vec<PostedShot> = posted.collect();
        let earlier = earlier_after(&kept.shown, &kept.earlier, &posted);
        let body = comment_body(&posted, &earlier, head.as_deref());
        let shown = kept.shown_as();
        let changed = changed_between(&posting, &shown.iter().collect::<Vec<_>>());

        let (host, number) = (on.host.as_ref(), on.seen.number());
        let account = self.account_of(on).await?;
        // Written anew where it is still there; posted again where someone deleted it.
        let existing = self.comment_of(on, &kept, &account).await?;
        let written = match &existing {
            None => None,
            Some(existing) => {
                let edit = host.edit_comment(&on.repository, number, existing, &body);
                match edit.ok_or_else(|| takes_none(on))?.await {
                    Ok(comment) => Some(comment),
                    Err(error) if error.reason == Reason::NotFound => None,
                    Err(error) => return Err(error.into()),
                }
            }
        };
        // A comment someone deleted isn't posted again only to say there is nothing to show.
        if written.is_none() && posting.is_empty() {
            kept.comment_id = None;
            kept.comment_url = None;
            kept.shown = Vec::new();
            kept.earlier = Vec::new();
            kept.failed = None;
            return self.keeps_and_says(&on.link, kept).await;
        }
        let updating = written.is_some();
        let says = |body: String| Reply {
            body,
            thread_id: None,
        };
        let comment = match written {
            Some(comment) => comment,
            None => host.reply(&on.repository, number, &says(body)).await?,
        };
        // An edit tells nobody: reviewers who reviewed since it was last written are told it changed, in a line.
        if let Some(posted_at) = kept
            .posted_at
            .as_deref()
            .filter(|_| updating && changed > 0)
        {
            let since = host.activity(&on.repository, number, Some(posted_at));
            let since = since.await?;
            let reviewed = (since.reviews.iter())
                .any(|review| review.author.id != account && review.at.as_str() > posted_at);
            if reviewed {
                let note = says(updated_note(changed, comment.url.as_deref()));
                host.reply(&on.repository, number, &note).await?;
            }
        }
        let failed = posted
            .iter()
            .filter(|shot| shot.url.is_empty())
            .map(|shot| {
                let note = shot.note.clone();
                note.unwrap_or_else(|| format!("Left out: {}", shot.caption))
            });
        let failed = failed.collect::<Vec<_>>().join(" ");
        kept.comment_id = Some(comment.id);
        kept.comment_url = comment.url;
        kept.posted_at = Some(iso_of_millis(
            date_parse(&comment.at).unwrap_or_else(|| self.now()),
        ));
        kept.failed = (!failed.is_empty()).then_some(failed);
        kept.shown = posted;
        kept.earlier = earlier;
        self.keeps_and_says(&on.link, kept).await
    }

    /// Who the connection is signed in as, by its service's own id.
    async fn account_of(&self, on: &Reached) -> Result<String, Failed> {
        let connection_id = on.link.connection_id.as_deref().unwrap_or_default();
        let (info, _) = self.connections.adapters(connection_id).await?;
        Ok(info.account_id)
    }

    /// The comment that shows the screenshots, where there is one: the one Althar keeps, while it is there, else one of the
    /// account's own with the mark, as when the record of posting it was lost.
    async fn comment_of(
        &self,
        on: &Reached,
        kept: &Kept,
        account: &str,
    ) -> Result<Option<String>, Failed> {
        if kept.comment_id.is_some() {
            return Ok(kept.comment_id.clone());
        }
        let activity = on.host.activity(&on.repository, on.seen.number(), None);
        let found = activity.await?.comments.into_iter().find(|comment| {
            comment.thread_id.is_none()
                && comment.author.id == account
                && is_screenshots_comment(&comment.body)
        });
        Ok(found.map(|comment| comment.id))
    }

    /// Uploads each picture the comment shows that its host hasn't had yet, keeping each as it goes up: one never goes twice.
    /// What is said of each that isn't shown as it is, by its digest.
    async fn uploads(
        &self,
        on: &Reached,
        posting: &[Posting],
        kept: &mut Kept,
    ) -> Result<HashMap<String, String>, Failed> {
        let mut notes = HashMap::new();
        for shot in posting {
            if kept.uploads.contains_key(&shot.digest) {
                let was = kept.shown.iter().find(|was| was.digest == shot.digest);
                if let Some(note) = was.and_then(|was| was.note.clone()) {
                    notes.insert(shot.digest.clone(), note);
                }
                continue;
            }
            match self.uploaded(on, shot).await? {
                Went::Up { url, note } => {
                    kept.uploads.insert(shot.digest.clone(), url.into());
                    notes.extend(note.map(|note| (shot.digest.clone(), note.to_owned())));
                }
                Went::Not(note) => {
                    notes.insert(shot.digest.clone(), note);
                }
            }
            // Only what went up: the rest stays as it was until the comment is written.
            self.keeps(&on.link, kept.clone()).await?;
        }
        Ok(notes)
    }

    /// Uploads one, smaller where its host takes no picture of its size.
    async fn uploaded(&self, on: &Reached, shot: &Posting) -> Result<Went, Failed> {
        let limit = on.host.capabilities().picture_limit;
        let limit = usize::try_from(limit.unwrap_or(PICTURE_LIMIT)).unwrap_or(usize::MAX);
        let mut fitted = match self.prepared(shot, limit).await? {
            Prepared::Fits(fitted) => fitted,
            Prepared::Never => {
                return Ok(Went::Not(format!(
                    "Left out: {} could not fit the host's upload limit.",
                    shot.name
                )));
            }
            Prepared::Failed => {
                return Ok(Went::Not(format!(
                    "Left out: {}. The image processor could not prepare it. Try again.",
                    shot.name
                )));
            }
        };
        let uploads = async |fitted: &Fitted| {
            let uploading = on.host.upload_picture(&on.repository, &fitted.picture);
            Ok::<_, Failed>(uploading.ok_or_else(|| takes_none(on))?.await)
        };
        let mut bytes = fitted.picture.bytes.len();
        let mut uploaded = uploads(&fitted).await?;
        let smaller = (uploaded.as_ref().err()).and_then(|error| smaller_than(error, bytes, limit));
        // None that small, and what its host said of the one it refused is why.
        if let Some(smaller) = smaller
            && let Prepared::Fits(again) = self.prepared(shot, smaller).await?
        {
            fitted = again;
            bytes = fitted.picture.bytes.len();
            uploaded = uploads(&fitted).await?;
        }
        let error = match uploaded {
            Ok(url) => {
                let note = fitted.note;
                return Ok(Went::Up { url, note });
            }
            Err(error) => error,
        };
        let (status, reason) = (error.status, error.reason.as_str());
        tracing::warn!(
            status,
            reason,
            bytes,
            "Could not upload a pull request’s picture"
        );
        if error.reason != Reason::Rejected {
            return Err(error.into());
        }
        let service = service_of(on.host.as_ref());
        Ok(Went::Not(format!(
            "Left out: {}. {service} said: {}",
            shot.name, error.message
        )))
    }

    /// The picture as it can go up, off the threads that answer.
    async fn prepared(&self, shot: &Posting, limit: usize) -> Result<Prepared, Failed> {
        let its = shot.clone();
        let fitting = self.queries.read_kept(
            Lane::Background,
            |_, _| Ok(()),
            move |(), artifacts| {
                let bytes = artifacts.read(&its.digest);
                Ok(bytes.map(|bytes| fitted(&its, bytes, limit)))
            },
        );
        let fitting = tokio::time::timeout(FITS_WITHIN, fitting);
        let Some(Ok(read)) = contained(Box::pin(fitting)).await else {
            tracing::warn!("Preparing a pull request’s picture took too long, or stopped");
            return Ok(Prepared::Failed);
        };
        Ok(match read? {
            None => return Err(refused(ScreenshotsRefusedWhy::Unkept, Some(&shot.caption))),
            Some(Ok(Some(fitted))) => Prepared::Fits(fitted),
            Some(Ok(None)) => Prepared::Never,
            Some(Err(error)) => {
                tracing::warn!(error, "Could not prepare a pull request’s picture");
                Prepared::Failed
            }
        })
    }
}

/// What came of uploading one.
enum Went {
    Up {
        url: String,
        note: Option<&'static str>,
    },
    /// Why it is left out, as the comment says it in its place.
    Not(String),
}

/// What came of making one fit.
enum Prepared {
    Fits(Fitted),
    /// Small enough at no size.
    Never,
    Failed,
}
