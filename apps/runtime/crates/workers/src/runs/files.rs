//! The files of a run's folder on its worker (packages/worker-protocol/src/agentRuns/agentFiles.ts): one read, or a part of one;
//! what a folder holds; one put beneath its `.althar`; and refs the workspace brings into it, from a bundle. One of each kind at a
//! time, the next waiting its turn, each until the worker answers or its stream is given up.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use ring::digest::{SHA256, digest};
use tokio::sync::{Mutex as Turns, oneshot};
use tokio::time::Instant;

use crate::protocol::wire::{self, agent_home_frame, agent_worker_frame};
use crate::runs::checkout::{Checkout, Contents, is_object_id, transfer_time};
use crate::runs::commands::MOST_CHUNK;
use crate::runs::process::Process;
use crate::runs::settled::Refused;
use crate::runs::state::{Deadline, Failure, Phase, State, Stream};

/// The largest file a worker sends of its folder, or the workspace reads of its copy in its place.
pub const MOST_FILE: usize = 16 * 1024 * 1024;
/// The most of a file a worker sends as one part of it.
pub const MOST_PART: usize = 2 * 1024 * 1024;
/// The most files a worker lists of a folder: more, and it says it can't.
pub const MOST_LISTED: usize = 512;
/// The most refs one bring sets on a worker.
pub const MOST_REFS: usize = 16;
const ANSWERS_WITHIN: Duration = Duration::from_mins(1);
/// Asked on whether or not whoever asked still waits: the worker's answer to one is never taken for another's.
const ASKING: &str = "asking a worker of its folder's files";

/// A file of a worker's folder, or a part of one: with how large the whole is, and what tells its bytes from another version's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileRead {
    pub bytes: Vec<u8>,
    pub sha256: String,
    pub total: u64,
    pub version: String,
}

/// A file beneath a folder of a worker's checkout, by its path from that folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub path: String,
    pub size: u32,
}

/// A ref the workspace brings into a run's checkout, by its full name there, at a commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ref {
    pub name: String,
    pub commit: String,
}

/// The bundle that carries refs to a worker.
#[derive(Clone)]
pub struct Bundle {
    pub size: u64,
    pub sha256: [u8; 32],
    pub contents: Contents,
}

impl std::fmt::Debug for Bundle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Bundle")
            .field("size", &self.size)
            .finish_non_exhaustive()
    }
}

/// Whether text is a file's path beneath a folder there: plain pieces, and nothing of git's.
pub fn is_file_path(path: &str) -> bool {
    path.len() <= 512
        && !path.contains(|c: char| c == '\\' || c.is_control())
        && path
            .split('/')
            .all(|piece| !matches!(piece, "" | "." | "..") && piece.to_lowercase() != ".git")
}

/// Where a worker takes a file the workspace puts in a run's checkout: beneath its .althar folder, and nowhere else.
pub fn is_put_path(path: &str) -> bool {
    path.starts_with(".althar/") && is_file_path(path)
}

/// Where a worker sets a ref the workspace brings: never HEAD, nor a name of Althar's own transfer.
pub fn is_ref(one: &Ref) -> bool {
    let name = one.name.as_str();
    let kinds = ["refs/remotes/", "refs/tags/", "refs/heads/", "refs/althar/"];
    let own = ["refs/althar/incoming/", "refs/althar/have/"];
    let within = ["..", "@{", "//", "/."];
    kinds.iter().any(|kind| name.starts_with(kind))
        && !own.iter().any(|kind| name.starts_with(kind))
        && name.len() <= 255
        && !name.contains(|c: char| c.is_control() || " ~^:?*[\\".contains(c))
        && !within.iter().any(|one| name.contains(one))
        && !name.ends_with('/')
        && !name.ends_with(".lock")
        && is_object_id(&one.commit)
}

struct Arriving {
    size: usize,
    sha256: Vec<u8>,
    bytes: Vec<u8>,
    total: u64,
    version: String,
}

struct Reading {
    id: String,
    /// The most that may come: what was asked for of it.
    most: usize,
    is_part: bool,
    until: Instant,
    /// None once the worker has no such file it can give.
    answer: oneshot::Sender<Result<Option<FileRead>, Refused>>,
    arriving: Option<Arriving>,
}

struct Asked<T> {
    id: String,
    until: Instant,
    answer: oneshot::Sender<Result<T, Refused>>,
}

/// What of a run's files its worker is asked for now.
#[derive(Default)]
pub(crate) struct Files {
    reading: Option<Reading>,
    putting: Option<Asked<()>>,
    listing: Option<Asked<Vec<Listed>>>,
    bringing: Option<Asked<()>>,
    pub turns: FileTurns,
}

/// Whose turn it is, for each kind.
#[derive(Clone, Default)]
pub(crate) struct FileTurns {
    reads: Arc<Turns<()>>,
    puts: Arc<Turns<()>>,
    lists: Arc<Turns<()>>,
    brings: Arc<Turns<()>>,
}

impl Files {
    pub(crate) fn deadlines(&self) -> impl Iterator<Item = Deadline> {
        let reading = self.reading.as_ref().map(|one| one.until);
        let putting = self.putting.as_ref().map(|one| one.until);
        let listing = self.listing.as_ref().map(|one| one.until);
        let bringing = self.bringing.as_ref().map(|one| one.until);
        [
            (reading, "The worker did not return the requested file."),
            (putting, "The worker did not say whether it wrote the file."),
            (listing, "The worker did not list the folder."),
            (bringing, "The worker did not say whether it took the refs."),
        ]
        .into_iter()
        .filter_map(|(until, why)| until.map(|until| (until, why)))
    }

    /// Lets go of all that was asked, for this reason. Whoever asked may have gone.
    pub(crate) fn close(&mut self, why: &Refused) {
        if let Some(one) = self.reading.take() {
            let _ = one.answer.send(Err(why.clone()));
        }
        if let Some(one) = self.listing.take() {
            let _ = one.answer.send(Err(why.clone()));
        }
        for one in [self.putting.take(), self.bringing.take()]
            .into_iter()
            .flatten()
        {
            let _ = one.answer.send(Err(why.clone()));
        }
    }

    /// Takes what a worker answers of the run's files, `run_id`; `owns` is whether the run is the worker's still.
    pub(crate) fn take(
        &mut self,
        run_id: &str,
        owns: bool,
        said: agent_worker_frame::Payload,
    ) -> Result<(), Failure> {
        use agent_worker_frame::Payload;
        let of = |file: &Option<wire::AgentFileRef>| {
            let its = file.as_ref().filter(|file| owns && file.run_id == run_id);
            its.map(|file| file.file_id.clone()).unwrap_or_default()
        };
        match said {
            Payload::FileResult(said) => self.header(&of(&said.file), &said),
            Payload::FileChunk(said) => self.chunk(&of(&said.file), &said.data),
            Payload::FilePutResult(said) => {
                let id = of(&said.file);
                let Some(put) = self.putting.take_if(|put| put.id == id) else {
                    let why = "The worker answered a file the workspace didn’t put.";
                    return Err(Failure::invalid(why));
                };
                let unwritten = "The worker couldn’t write the file in its checkout.";
                // Whoever asked may have gone, here and below.
                let _ = put.answer.send(match said.unavailable {
                    true => Err(Refused::new(unwritten)),
                    false => Ok(()),
                });
                Ok(())
            }
            Payload::RefsResult(said) => {
                let id = of(&said.file);
                let Some(bring) = self.bringing.take_if(|bring| bring.id == id) else {
                    let why = "The worker answered refs the workspace didn’t bring.";
                    return Err(Failure::invalid(why));
                };
                let is_plain = said.problem.encode_utf16().count() <= 300
                    && !said.problem.is_empty()
                    && !said.problem.contains(char::is_control);
                let _ = bring.answer.send(match (said.unavailable, is_plain) {
                    (false, _) => Ok(()),
                    (true, true) => Err(Refused::new(said.problem)),
                    (true, false) => {
                        let why = "The worker couldn’t set the refs in its checkout.";
                        Err(Refused::new(why))
                    }
                });
                Ok(())
            }
            Payload::FileListing(said) => self.listed(&of(&said.file), &said),
            _ => Ok(()),
        }
    }

    fn listed(&mut self, id: &str, said: &wire::AgentFileListing) -> Result<(), Failure> {
        if self.listing.as_ref().is_none_or(|one| one.id != id) {
            let why = "The worker listed a folder the workspace didn’t ask for.";
            return Err(Failure::invalid(why));
        }
        if (said.unavailable && !said.files.is_empty()) || !is_listing(&said.files) {
            let why = "The worker sent an invalid folder listing.";
            return Err(Failure::invalid(why));
        }
        let gone = || {
            Refused::new(format!(
                "The folder isn’t there on the worker, or holds more than {MOST_LISTED} files."
            ))
        };
        if let Some(one) = self.listing.take() {
            let files = said.files.iter().map(|file| Listed {
                path: file.path.clone(),
                size: file.size,
            });
            let _ = one.answer.send(match said.unavailable {
                true => Err(gone()),
                false => Ok(files.collect()),
            });
        }
        Ok(())
    }

    fn header(&mut self, id: &str, said: &wire::AgentFileResult) -> Result<(), Failure> {
        let Some(reading) = self.reading.as_mut().filter(|one| one.id == id) else {
            let why = "The worker sent a file for a different request.";
            return Err(Failure::invalid(why));
        };
        let size = usize::try_from(said.size).unwrap_or(usize::MAX);
        let is_described = if said.unavailable {
            size == 0 && said.sha256.is_empty()
        } else {
            said.sha256.len() == 32
        };
        let is_part = !reading.is_part
            || said.unavailable
            || (said.total >= u64::from(said.size)
                && said.total < 1 << 53
                && !said.version.is_empty()
                && said.version.encode_utf16().count() <= 200);
        if reading.arriving.is_some() || size > reading.most || !is_described || !is_part {
            let why = "The worker sent an invalid file header.";
            return Err(Failure::invalid(why));
        }
        if said.unavailable {
            if let Some(reading) = self.reading.take() {
                let _ = reading.answer.send(Ok(None));
            }
            return Ok(());
        }
        let (total, version) = if reading.is_part {
            (said.total, said.version.clone())
        } else {
            (u64::from(said.size), String::new())
        };
        reading.arriving = Some(Arriving {
            size,
            sha256: said.sha256.clone(),
            bytes: Vec::with_capacity(size),
            total,
            version,
        });
        self.finish()
    }

    fn chunk(&mut self, id: &str, data: &[u8]) -> Result<(), Failure> {
        let Some(reading) = self.reading.as_mut().filter(|one| one.id == id) else {
            let why = "The worker sent a file for a different request.";
            return Err(Failure::invalid(why));
        };
        let arriving = reading.arriving.as_mut().filter(|arriving| {
            (1..=MOST_CHUNK).contains(&data.len())
                && arriving.bytes.len() + data.len() <= arriving.size
        });
        let Some(arriving) = arriving else {
            let why = "The worker sent an invalid file chunk.";
            return Err(Failure::invalid(why));
        };
        arriving.bytes.extend_from_slice(data);
        self.finish()
    }

    fn finish(&mut self) -> Result<(), Failure> {
        let is_whole = |reading: &mut Reading| {
            let arriving = reading.arriving.as_ref();
            arriving.is_some_and(|one| one.bytes.len() == one.size)
        };
        let Some(reading) = self.reading.take_if(is_whole) else {
            return Ok(());
        };
        let Some(arriving) = reading.arriving else {
            return Ok(());
        };
        let sha256 = digest(&SHA256, &arriving.bytes);
        if sha256.as_ref() != arriving.sha256 {
            let why = "The worker returned the wrong file checksum.";
            // It is its stream's end, which says so; whoever asked hears of that.
            let _ = reading.answer.send(Err(Refused::new(why)));
            return Err(Failure::invalid(why));
        }
        let _ = reading.answer.send(Ok(Some(FileRead {
            sha256: althar_rt_reach::encoded::hex(sha256.as_ref()),
            bytes: arriving.bytes,
            total: arriving.total,
            version: arriving.version,
        })));
        Ok(())
    }
}

/// Whether what a worker lists is a listing: so many files at most, each once, by a path beneath the folder.
pub(crate) fn is_listing(files: &[wire::AgentListedFile]) -> bool {
    let paths: HashSet<_> = files.iter().map(|one| &one.path).collect();
    files.len() <= MOST_LISTED
        && paths.len() == files.len()
        && files.iter().all(|one| is_file_path(&one.path))
}

/// Which file a message is about.
fn file_of(run_id: &str) -> Result<wire::AgentFileRef, Refused> {
    Ok(wire::AgentFileRef {
        run_id: run_id.to_owned(),
        file_id: crate::new_id("wfl").map_err(|error| Refused::new(error.message))?,
    })
}

fn lost() -> Refused {
    Refused::new("The worker connection was lost.")
}

impl Process {
    /// Asks something of the run's files: `ask` keeps who waits, and gives what to say.
    fn ask(
        &self,
        why_not: &str,
        ask: impl FnOnce(&mut Files, String) -> Result<agent_home_frame::Payload, Refused>,
    ) -> Result<(), Refused> {
        self.pool.with(|state, on| {
            let id = state.stream_running(on, &self.worker_id, &self.run_id, why_not)?;
            let Some(run) = state.streams.get_mut(&id).and_then(Stream::run_mut) else {
                return Err(Refused::new(why_not));
            };
            let says = ask(&mut run.files, self.run_id.clone())?;
            state.say(id, says);
            Ok(())
        })
    }

    fn file_turns(&self) -> Result<FileTurns, Refused> {
        let why = "This worker file is unavailable.";
        self.pool.with(|state, on| {
            let id = state.stream_running(on, &self.worker_id, &self.run_id, why)?;
            let run = state.streams.get(&id).and_then(Stream::run);
            run.map(|run| run.files.turns.clone()).ok_or_else(lost)
        })
    }

    /// A repository of the run's by its folder, or, where it lists and reads its folder, a set's own folder (none).
    fn owns_folder(&self, folder_id: &str, with_root: bool) -> Result<(), Refused> {
        let repositories = &self.facts.repositories;
        let owns = match folder_id {
            "" => repositories.is_empty() || (with_root && self.facts.offers.folder_files),
            _ => repositories.contains(folder_id),
        };
        owns.then_some(())
            .ok_or_else(|| Refused::new("This run does not own that repository."))
    }

    async fn asked_for(
        &self,
        folder_id: &str,
        path: &str,
        part: Option<(u64, usize)>,
    ) -> Result<Option<FileRead>, Refused> {
        self.owns_folder(folder_id, true)?;
        let turns = self.file_turns()?;
        let _turn = turns.reads.lock().await;
        let (answer, answered) = oneshot::channel();
        let file = file_of(&self.run_id)?;
        self.ask("This worker file is unavailable.", |files, _| {
            files.reading = Some(Reading {
                id: file.file_id.clone(),
                most: part.map_or(MOST_FILE, |(_, length)| length),
                is_part: part.is_some(),
                until: Instant::now() + ANSWERS_WITHIN,
                answer,
                arriving: None,
            });
            let part = part.map(|(offset, length)| wire::AgentFilePart {
                offset,
                length: u32::try_from(length).unwrap_or(u32::MAX),
            });
            Ok(agent_home_frame::Payload::FileRequest(
                wire::AgentFileRequest {
                    file: Some(file),
                    workspace_id: folder_id.to_owned(),
                    relative_path: path.to_owned(),
                    part,
                },
            ))
        })?;
        answered.await.unwrap_or_else(|_| Err(lost()))
    }

    /// A file of the run's folder, or of a repository of its set.
    pub async fn read_file(&self, path: &str, folder_id: &str) -> Result<FileRead, Refused> {
        if !is_file_path(path) {
            return Err(Refused::new("This worker file is unavailable."));
        }
        let (own, path, folder_id) = (self.clone(), path.to_owned(), folder_id.to_owned());
        let asked = async move { own.asked_for(&folder_id, &path, None).await };
        let read = self.pool.whole(ASKING, asked).await?;
        let gone = "The file is unavailable in this worker checkout.";
        read.ok_or_else(|| Refused::new(gone))
    }

    /// A part of a file of any size there, after the parts asked for before it; none where it has no such file.
    pub async fn read_part(
        &self,
        path: &str,
        offset: u64,
        length: usize,
        folder_id: &str,
    ) -> Result<Option<FileRead>, Refused> {
        if !is_file_path(path) {
            return Ok(None);
        }
        let part = Some((offset, length.min(MOST_PART)));
        let (own, path, folder_id) = (self.clone(), path.to_owned(), folder_id.to_owned());
        let asked = async move { own.asked_for(&folder_id, &path, part).await };
        self.pool.whole(ASKING, asked).await
    }

    /// The regular files beneath a folder of the checkout, by their paths from it, as the worker lists them.
    pub async fn list_files(&self, path: &str, folder_id: &str) -> Result<Vec<Listed>, Refused> {
        let (own, path, folder_id) = (self.clone(), path.to_owned(), folder_id.to_owned());
        let asked = async move { own.lists(&path, &folder_id).await };
        self.pool.whole(ASKING, asked).await
    }

    async fn lists(&self, path: &str, folder_id: &str) -> Result<Vec<Listed>, Refused> {
        self.owns_folder(folder_id, true)?;
        let why = "The worker can’t list this folder now.";
        if !is_file_path(path) {
            return Err(Refused::new(why));
        }
        let turns = self.file_turns()?;
        let _turn = turns.lists.lock().await;
        let (answer, answered) = oneshot::channel();
        let file = file_of(&self.run_id)?;
        self.ask(why, |files, _| {
            files.listing = Some(Asked {
                id: file.file_id.clone(),
                until: Instant::now() + ANSWERS_WITHIN,
                answer,
            });
            Ok(agent_home_frame::Payload::FileList(wire::AgentFileList {
                file: Some(file),
                workspace_id: folder_id.to_owned(),
                relative_path: path.to_owned(),
            }))
        })?;
        answered.await.unwrap_or_else(|_| Err(lost()))
    }

    /// Puts a file beneath its checkout's .althar folder, replacing one there: done once the worker says it was written.
    pub async fn write_file(
        &self,
        path: &str,
        bytes: Bytes,
        folder_id: &str,
    ) -> Result<(), Refused> {
        let (own, path, folder_id) = (self.clone(), path.to_owned(), folder_id.to_owned());
        let asked = async move { own.puts(&path, &bytes, &folder_id).await };
        self.pool.whole(ASKING, asked).await
    }

    async fn puts(&self, path: &str, bytes: &[u8], folder_id: &str) -> Result<(), Refused> {
        self.owns_folder(folder_id, true)?;
        let why = "The worker can’t take this file now.";
        if !is_put_path(path) || bytes.len() > MOST_FILE {
            return Err(Refused::new(why));
        }
        let turns = self.file_turns()?;
        let _turn = turns.puts.lock().await;
        let (answer, answered) = oneshot::channel();
        let file = file_of(&self.run_id)?;
        let out = self.outbox(why)?;
        self.ask(why, |files, _| {
            files.putting = Some(Asked {
                id: file.file_id.clone(),
                until: Instant::now() + ANSWERS_WITHIN,
                answer,
            });
            Ok(agent_home_frame::Payload::FilePut(wire::AgentFilePut {
                file: Some(file.clone()),
                workspace_id: folder_id.to_owned(),
                relative_path: path.to_owned(),
                size: u32::try_from(bytes.len()).unwrap_or(u32::MAX),
                sha256: digest(&SHA256, bytes).as_ref().to_vec(),
            }))
        })?;
        for data in bytes.chunks(MOST_CHUNK) {
            // Its stream went: what waits hears of it below.
            let Some(turn) = out.turn().await else { break };
            let chunk = wire::AgentFileChunk {
                file: Some(file.clone()),
                data: data.to_vec(),
            };
            out.say_in(turn, agent_home_frame::Payload::FilePutChunk(chunk));
        }
        answered.await.unwrap_or_else(|_| Err(lost()))
    }

    /// Brings refs into a repository of the checkout, from a bundle thin against what it holds: done once the worker says each is
    /// set at its commit, or why not, in words to show.
    pub async fn bring_refs(
        &self,
        refs: Vec<Ref>,
        bundle: Bundle,
        folder_id: &str,
    ) -> Result<(), Refused> {
        let (own, folder_id) = (self.clone(), folder_id.to_owned());
        let asked = async move { own.brings(&refs, &bundle, &folder_id).await };
        self.pool.whole(ASKING, asked).await
    }

    async fn brings(&self, refs: &[Ref], bundle: &Bundle, folder_id: &str) -> Result<(), Refused> {
        self.owns_folder(folder_id, false)?;
        let why = "The worker can’t take these refs now.";
        let names: HashSet<_> = refs.iter().map(|one| &one.name).collect();
        let is_whole = (1..=MOST_REFS).contains(&refs.len())
            && refs.iter().all(is_ref)
            && names.len() == refs.len()
            && (1..=u64::from(u32::MAX)).contains(&bundle.size);
        if !is_whole {
            return Err(Refused::new(why));
        }
        let turns = self.file_turns()?;
        let _turn = turns.brings.lock().await;
        let (answer, answered) = oneshot::channel();
        let file = file_of(&self.run_id)?;
        let out = self.outbox(why)?;
        self.ask(why, |files, _| {
            files.bringing = Some(Asked {
                id: file.file_id.clone(),
                until: Instant::now() + ANSWERS_WITHIN + transfer_time(bundle.size),
                answer,
            });
            let named = refs.iter().map(|one| wire::AgentRef {
                name: one.name.clone(),
                commit: one.commit.clone(),
            });
            Ok(agent_home_frame::Payload::RefsPut(wire::AgentRefsPut {
                file: Some(file.clone()),
                workspace_id: folder_id.to_owned(),
                size: u32::try_from(bundle.size).unwrap_or(u32::MAX),
                sha256: bundle.sha256.to_vec(),
                refs: named.collect(),
            }))
        })?;
        let sends = async {
            let as_checkout = Checkout {
                size: bundle.size,
                sha256: bundle.sha256,
                head: String::new(),
                basis: None,
                staged: None,
                remote: None,
                known: None,
                contents: bundle.contents.clone(),
            };
            let sent = super::starts::sent(&out, &as_checkout, |data| {
                agent_home_frame::Payload::RefsChunk(wire::AgentFileChunk {
                    file: Some(file.clone()),
                    data: data.to_vec(),
                })
            });
            if sent.await.is_none() {
                return Err(Refused::new("The worker couldn’t take the refs."));
            }
            // Sent whole: now it is the worker's to say.
            std::future::pending().await
        };
        tokio::select! {
            biased;
            said = answered => said.unwrap_or_else(|_| Err(lost())),
            failed = sends => {
                self.pool.with(|state, _| state.unbring(&self.worker_id, &self.run_id, &file.file_id));
                failed
            }
        }
    }
}

impl State {
    /// Forgets refs that couldn't be sent whole.
    fn unbring(&mut self, worker_id: &str, run_id: &str, file_id: &str) {
        let id = self.stream_with(worker_id, run_id);
        let stream = id.and_then(|id| self.streams.get_mut(&id));
        if let Some(run) = stream.and_then(Stream::run_mut) {
            run.files.bringing.take_if(|one| one.id == file_id);
        }
    }

    /// Takes what a worker answers of a run's files on its stream.
    pub(crate) fn files_said(
        &mut self,
        id: u64,
        owns: bool,
        said: agent_worker_frame::Payload,
    ) -> Result<(), Failure> {
        use agent_worker_frame::Payload;
        let run = self.streams.get_mut(&id).and_then(Stream::run_mut);
        let offers = |of: fn(&wire::AgentWorkerCapability) -> bool| {
            run.as_ref().is_some_and(|run| of(&run.capability))
        };
        match &said {
            Payload::FilePutResult(_) if !offers(|one| one.file_writes) => {
                let why = "The worker answered a file the workspace didn’t put.";
                return Err(Failure::out_of_turn(why));
            }
            Payload::RefsResult(_) if !offers(|one| one.ref_puts) => {
                let why = "The worker answered refs the workspace didn’t bring.";
                return Err(Failure::out_of_turn(why));
            }
            Payload::FileListing(_) if !offers(|one| one.folder_files) => {
                let why = "There is no active folder for this folder.";
                return Err(Failure::denied(why));
            }
            Payload::FileResult(_) | Payload::FileChunk(_) if !offers(|one| one.file_reads) => {
                let why = "There is no active folder for this file.";
                return Err(Failure::denied(why));
            }
            _ => {}
        }
        match run {
            Some(run) if run.phase != Phase::Stopping => {
                let run_id = run.assignment.run_id.clone();
                run.files.take(&run_id, owns, said)
            }
            _ => Ok(()),
        }
    }
}

/// A send of bytes held already.
pub fn contents_of(bytes: Bytes) -> Contents {
    use futures_util::StreamExt;
    Arc::new(move || {
        let bytes = bytes.clone();
        futures_util::stream::once(async move { Ok(bytes) }).boxed()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_and_a_ref_name_only_what_a_worker_may_give_or_take() {
        assert!(is_file_path("src/a b.rs") && is_file_path(".github/a"));
        for path in [
            "",
            "/a",
            "a//b",
            "a/../b",
            "./a",
            "a/.GIT/config",
            "a\\b",
            "a\nb",
            "a\u{85}b",
        ] {
            assert!(!is_file_path(path), "{path:?}");
        }
        assert!(!is_file_path(&"a".repeat(513)));
        assert!(
            is_put_path(".althar/canvases/a.json")
                && !is_put_path("a")
                && !is_put_path(".althar/../a")
        );
        let named = |name: &str| {
            let (name, commit) = (name.to_owned(), "a".repeat(40));
            is_ref(&Ref { name, commit })
        };
        assert!(named("refs/remotes/origin/main") && named("refs/althar/pushing/a"));
        for name in [
            "HEAD",
            "refs/notes/a",
            "refs/althar/incoming/a",
            "refs/althar/have/a",
            "refs/heads/a..b",
            "refs/heads/a.lock",
            "refs/heads/a/",
            "refs/heads/.a",
            "refs/heads/a b",
            "refs/heads/@{a",
        ] {
            assert!(!named(name), "{name}");
        }
    }
}
