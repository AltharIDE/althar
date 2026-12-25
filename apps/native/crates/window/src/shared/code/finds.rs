//! What the names in a thread's messages name, as the runtime finds them where the thread's agent works (`FindCode`; the
//! renderer's `shared/code/finds.ts`). Each message asks for its own names, by the item it is, so a coordinator's is read
//! as main was when it said it; the messages of a thread that ask in the same moment, as a thread first shows, go to the
//! runtime as one question, which lists the place's files once for all of them. Kept a little while: a lead's worktree
//! changes as it works, and a name may come to name a file.

use std::cell::RefCell;
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context, Poll, Waker};

use althar_client::reads::{Again, ReadEvent};
use althar_client::{Calls, Failed, Read, ReadKey, Reads};
use althar_contract::{
    CodeFound, CodePlace, CodeText, FileDiff, FindCodePayload, FindCodePayloadMessage,
    GetFileDiffPayload, Lane, ReadCodePayload, calls,
};
use althar_store::sync::Runtime;
use futures_lite::future::FutureExt;

/// How long what a name names, or a file read, is taken as it is: a peek over the same name again isn't asked again.
pub const CODE_FRESH: u64 = 30_000;

/// The most the runtime is asked of in one question (the contract's `CODE_NAMES`).
pub const NAMES_PER_MESSAGE: usize = 100;
pub const MESSAGES: usize = 200;

/// The reads of code, by their keys (`codeKeys`).
pub mod code_keys {
    use super::ReadKey;

    pub fn found(thread_id: &str, item_id: Option<&str>, names: &[String]) -> ReadKey {
        ReadKey::new("code")
            .and(thread_id)
            .and(item_id.unwrap_or(""))
            .and(&names.join("\n"))
    }

    /// Where the thread's agent works: its task's branch, or the default branch.
    pub fn place(thread_id: &str) -> ReadKey {
        ReadKey::new("code-place").and(thread_id)
    }

    pub fn text(thread_id: &str, path: &str, commit: Option<&str>, line: Option<i64>) -> ReadKey {
        ReadKey::new("code-text")
            .and(thread_id)
            .and(path)
            .and(commit.unwrap_or("now"))
            .and(&line.unwrap_or(0).to_string())
    }

    pub fn image(thread_id: &str, path: &str) -> ReadKey {
        ReadKey::new("code-image").and(thread_id).and(path)
    }

    pub fn change(task_id: &str, path: &str) -> ReadKey {
        ReadKey::new("code-change").and(task_id).and(path)
    }
}

/// A name's found, by its name.
pub fn found_name(found: &CodeFound) -> &str {
    match found {
        CodeFound::CodeFile(file) => &file.name,
        CodeFound::Missing(missing) => &missing.name,
        CodeFound::Several(several) => &several.name,
    }
}

/// A document's pictures are read again as it is: each time a read of what the page is drawn from completes (a read of
/// the same words completes too, and a picture at the same path may have changed under them), the pictures it names are
/// asked for afresh, so one the agent replaced follows. The first read is no change: the pictures ask for themselves as
/// they come.
pub struct ImagesFollow {
    reads: Reads,
    listener: u64,
}

impl ImagesFollow {
    pub fn new(reads: &Reads, page: ReadKey) -> ImagesFollow {
        let seen = Rc::new(RefCell::new(false));
        let again = reads.clone();
        let listener = reads.listen(move |event| {
            if let ReadEvent::Landed(key) = event
                && *key == page
            {
                // From nothing read yet to the first read, the pictures are asking for themselves.
                if std::mem::replace(&mut *seen.borrow_mut(), true) {
                    for image in again.keys("code-image", None) {
                        again.invalidate(&image, Again::Shown, Lane::Immediate);
                    }
                }
            }
        });
        ImagesFollow {
            reads: reads.clone(),
            listener,
        }
    }
}

impl Drop for ImagesFollow {
    fn drop(&mut self) {
        self.reads.unlisten(self.listener);
    }
}

type Found = Result<Vec<CodeFound>, Failed>;

/// A question's answer, waited on.
#[derive(Default)]
struct Answer {
    found: RefCell<Option<Found>>,
    waker: RefCell<Option<Waker>>,
}

impl Answer {
    fn settle(&self, found: Found) {
        *self.found.borrow_mut() = Some(found);
        if let Some(waker) = self.waker.borrow_mut().take() {
            waker.wake();
        }
    }
}

struct Waiting(Rc<Answer>);

impl Future for Waiting {
    type Output = Found;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Found> {
        match self.0.found.borrow_mut().take() {
            Some(found) => Poll::Ready(found),
            None => {
                *self.0.waker.borrow_mut() = Some(cx.waker().clone());
                Poll::Pending
            }
        }
    }
}

struct Asking {
    item_id: Option<String>,
    names: Vec<String>,
    answer: Rc<Answer>,
}

/// The questions waiting to go, by thread, for a workspace: asked with the other messages of the thread that ask now, in
/// one question (`askCode`). Clones are the same.
#[derive(Clone)]
pub struct CodeAsks {
    calls: Calls,
    reads: Reads,
    runtime: Runtime,
    waiting: Rc<RefCell<HashMap<String, Vec<Asking>>>>,
}

impl CodeAsks {
    pub fn new(calls: &Calls, reads: &Reads, runtime: &Runtime) -> CodeAsks {
        CodeAsks {
            calls: calls.clone(),
            reads: reads.clone(),
            runtime: runtime.clone(),
            waiting: Rc::default(),
        }
    }

    /// What a message's names name: asked with the other messages of the thread that ask now, in one question.
    pub fn ask(
        &self,
        thread_id: &str,
        item_id: Option<&str>,
        names: &[String],
    ) -> futures_lite::future::BoxedLocal<Found> {
        let answer = Rc::new(Answer::default());
        let asking = Asking {
            item_id: item_id.map(str::to_owned),
            names: names.to_vec(),
            answer: answer.clone(),
        };
        let first = {
            let mut waiting = self.waiting.borrow_mut();
            match waiting.get_mut(thread_id) {
                Some(asked) => {
                    asked.push(asking);
                    false
                }
                None => {
                    waiting.insert(thread_id.to_owned(), vec![asking]);
                    true
                }
            }
        };
        if first {
            let (asks, thread_id) = (self.clone(), thread_id.to_owned());
            self.runtime.spawn.spawn(
                async move {
                    asks.runtime.clock.sleep(0).await;
                    let all = asks
                        .waiting
                        .borrow_mut()
                        .remove(&thread_id)
                        .unwrap_or_default();
                    asks.send(&thread_id, all);
                }
                .boxed_local(),
            );
        }
        Waiting(answer).boxed_local()
    }

    fn send(&self, thread_id: &str, asked: Vec<Asking>) {
        let mut asked = asked.into_iter().peekable();
        while asked.peek().is_some() {
            let part: Vec<Asking> = asked.by_ref().take(MESSAGES).collect();
            let call = self.calls.call::<calls::FindCode>(FindCodePayload {
                thread_id: thread_id.to_owned(),
                messages: part
                    .iter()
                    .map(|one| FindCodePayloadMessage {
                        item_id: one.item_id.clone(),
                        names: one.names.iter().take(NAMES_PER_MESSAGE).cloned().collect(),
                        ..Default::default()
                    })
                    .collect(),
                ..Default::default()
            });
            let (reads, thread_id) = (self.reads.clone(), thread_id.to_owned());
            self.runtime.spawn.spawn(
                async move {
                    match call.await {
                        Ok(answer) => {
                            reads.set::<CodePlace>(&code_keys::place(&thread_id), |_| {
                                Some(answer.place.clone())
                            });
                            for (index, one) in part.iter().enumerate() {
                                one.answer.settle(Ok(answer
                                    .messages
                                    .get(index)
                                    .map(|message| message.found.clone())
                                    .unwrap_or_default()));
                            }
                        }
                        Err(failed) => {
                            for one in &part {
                                one.answer.settle(Err(failed.clone()));
                            }
                        }
                    }
                }
                .boxed_local(),
            );
        }
    }

    /// Asks what the last words of a thread name before it shows, each text's names with the item it is asked by, in one
    /// question: found by then, their files are links as it is first drawn, and it isn't drawn again for them.
    pub fn ahead(&self, thread_id: &str, said: &[(Option<String>, Vec<String>)]) {
        for (item_id, names) in said {
            (self.reads).read_ahead(&self.found_read(thread_id, item_id.as_deref(), names));
        }
    }

    /// What a message's names name, by name (`foundRead`). What the names found so far still name while more are looked
    /// for isn't kept here (TanStack's `placeholderData`): the screen holds the last it was shown.
    pub fn found_read(
        &self,
        thread_id: &str,
        item_id: Option<&str>,
        names: &[String],
    ) -> Read<HashMap<String, CodeFound>> {
        let (asks, thread, item, wanted) = (
            self.clone(),
            thread_id.to_owned(),
            item_id.map(str::to_owned),
            names.to_vec(),
        );
        Read::new(code_keys::found(thread_id, item_id, names), move |_, _| {
            let asked = asks.ask(&thread, item.as_deref(), &wanted);
            async move {
                Ok(asked
                    .await?
                    .into_iter()
                    .map(|found| (found_name(&found).to_owned(), found))
                    .collect())
            }
            .boxed_local()
        })
        .stale_after(Some(CODE_FRESH))
        .kept_for(Some(10 * 60_000))
    }
}

/// Where the thread's agent works, as the runtime last said with what it found; asked alone where nothing has asked yet.
pub fn place_read(thread_id: &str) -> Read<CodePlace> {
    let thread = thread_id.to_owned();
    Read::new(code_keys::place(thread_id), move |calls, lane| {
        let call = calls.call_in::<calls::FindCode>(
            FindCodePayload {
                thread_id: thread.clone(),
                messages: Vec::new(),
                ..Default::default()
            },
            lane,
        );
        async move { Ok(call.await?.place) }.boxed_local()
    })
}

/// A file's lines, read around a line, and as it was at a commit where one is given.
pub fn text_read(
    thread_id: &str,
    path: &str,
    commit: Option<&str>,
    line: Option<i64>,
) -> Read<CodeText> {
    let payload = ReadCodePayload {
        thread_id: thread_id.to_owned(),
        path: path.to_owned(),
        commit: commit.map(str::to_owned),
        line,
        ..Default::default()
    };
    Read::call::<calls::ReadCode>(code_keys::text(thread_id, path, commit, line), payload)
        .stale_after(Some(CODE_FRESH))
        .kept_for(Some(5 * 60_000))
}

/// A picture a markdown file names beside it, read from where the thread's agent works.
pub fn image_read(thread_id: &str, path: &str) -> Read<CodeText> {
    let payload = ReadCodePayload {
        thread_id: thread_id.to_owned(),
        path: path.to_owned(),
        image: Some(true),
        ..Default::default()
    };
    Read::call::<calls::ReadCode>(code_keys::image(thread_id, path), payload)
        .stale_after(Some(CODE_FRESH))
        .kept_for(Some(5 * 60_000))
}

/// What the task changed in a file, as the diff of it.
#[derive(Clone, Debug, PartialEq)]
pub struct ChangedFile {
    pub lines: Vec<althar_contract::DiffLine>,
    /// The lines are the file's every one, as a page marks its change from.
    pub whole: bool,
    /// Where the file was before the change, for one that was there; none for one it added.
    pub before: Option<String>,
}

/// What the task changed in a file, read as it is asked for (`useChangedFile`'s read); `again` reads it again as what it
/// follows changes.
pub fn change_read(task_id: &str, path: &str, again: &str) -> Read<ChangedFile> {
    let (task, file) = (task_id.to_owned(), path.to_owned());
    Read::new(
        code_keys::change(task_id, path).and(again),
        move |calls, lane| {
            let call = calls.call_in::<calls::GetFileDiff>(
                GetFileDiffPayload {
                    task_id: task.clone(),
                    path: file.clone(),
                    ..Default::default()
                },
                lane,
            );
            async move {
                let diff: FileDiff = call.await?;
                Ok(ChangedFile {
                    // Whole only where the runtime says so: a diff in hunks starts at line one too, and ends before the
                    // file does.
                    whole: diff.whole == Some(true) && !diff.truncated,
                    before: (diff.file.status != althar_contract::ChangedFileStatus::Added).then(
                        || {
                            diff.file
                                .from
                                .clone()
                                .unwrap_or_else(|| diff.file.path.clone())
                        },
                    ),
                    lines: diff.lines,
                })
            }
            .boxed_local()
        },
    )
}
