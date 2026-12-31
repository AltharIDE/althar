//! What the workspace brings back of a run it reconciles, where it kept what it last took of its folder
//! (packages/worker-protocol/src/agentRuns/agentBrought.ts): as a worker comes back without a run it kept, after it restarted, its
//! folder there still holds what its lead did since the workspace's last checkpoint. The worker sends each checkout asked for, and
//! the canvases above a repository set's repositories where asked, before it lets the folder go.

use futures_util::future::BoxFuture;

use crate::protocol::wire::{self, agent_worker_frame};
use crate::runs::checkout::{commits_agree, held_for, is_object_id};
use crate::runs::files::{Listed, MOST_FILE, is_listing};
use crate::runs::received::{Part, Parts, Unkept};
use crate::runs::said::is_shown;

/// A checkout of a run the workspace reconciles, asked for from what the workspace last took of it.
#[derive(Clone, Debug, Default)]
pub struct CheckoutAsked {
    /// The repository's folder in a repository set, or empty for a run of one repository.
    pub folder_id: String,
    /// Its directory in a repository set's, or empty for a run of one repository.
    pub directory: String,
    pub base_tree: String,
    pub base_head: String,
    /// Commits the workspace holds, as the project's main: left out of what comes.
    pub holds: Vec<String>,
}

/// What came back of one checkout asked for: its changes since its base, as a snapshot brings them.
#[derive(Clone, Debug)]
pub struct CheckoutBrought {
    pub folder_id: String,
    pub tree: String,
    pub head: String,
    pub patch: Part,
    pub commits: Part,
    pub from_head: bool,
}

/// What came of a run the workspace reconciles, as its worker said how the run ended.
#[derive(Clone, Debug)]
pub enum Brought {
    /// All it asked for, its canvases by their paths beneath `.althar/canvases` where it asked for them and they are there.
    Whole {
        checkouts: Vec<CheckoutBrought>,
        canvases: Option<Vec<(String, Part)>>,
    },
    /// Nothing, from a worker of a release that sends none.
    Older,
    /// Nothing, from one whose project no longer grants it the run.
    Withdrawn,
    /// Less than that, and why.
    Short(String),
}

/// Whether the worker's project still grants it the run, asked before each write.
pub type Permitted = std::sync::Arc<dyn Fn() -> bool + Send + Sync>;
/// Lands what came, before the run's end is recorded, as the worker removes its folder only then: true where all of it is the
/// workspace's now. Called once, whatever happens.
pub type Lands =
    Box<dyn FnOnce(Brought, Option<Permitted>) -> BoxFuture<'static, bool> + Send + Sync>;

/// What the workspace asks for of a run it reconciles, and how it lands.
pub struct BringingBack {
    pub asked: Vec<CheckoutAsked>,
    /// It asks for the canvases above a repository set's repositories too.
    pub canvases: bool,
    pub lands: Lands,
}

/// A checkout, or a canvas, as its bytes come.
struct Coming {
    /// Bytes of each part still to come.
    left: [u64; 2],
    /// None where the workspace had no room for them: their bytes are let go as they come.
    parts: Option<Parts>,
    of: Of,
}

enum Of {
    Checkout {
        folder_id: String,
        tree: String,
        head: String,
        from_head: bool,
    },
    Canvas(String),
}

/// Receives, on a stream reconciling a run, what it asked for, in order: each checkout's `snapshot` frame and the `patch` and
/// `commits` frames that follow, as a snapshot answers; then, where asked, the canvases' listing and each file listed.
pub(crate) struct Receiving {
    run_id: String,
    asked: Vec<CheckoutAsked>,
    canvases: Option<wire::AgentFileRef>,
    lands: Option<Lands>,
    permitted: Permitted,
    next: usize,
    coming: Option<Coming>,
    /// Why it isn't all whole, where it isn't.
    short: Vec<String>,
    checkouts: Vec<CheckoutBrought>,
    /// The canvases listed, as they come, and how many were answered so far, whether they came or not.
    listed: Option<Vec<Listed>>,
    answered: usize,
    /// No canvases' folder there: the workspace's stay as they are, as a checkpoint leaves them.
    absent: bool,
    drawn: Vec<(String, Part)>,
}

/// It wasn't asked for, or isn't what was said.
#[derive(Debug)]
pub(crate) struct Unasked;

const NO_ROOM: &str = "The workspace had no room for the changes the worker sent.";
const NO_ROOM_DRAWN: &str = "The workspace had no room for the canvases the worker sent.";

impl Receiving {
    pub(crate) fn new(run_id: &str, bringing: BringingBack, permitted: Permitted) -> Option<Self> {
        let file = |file_id| wire::AgentFileRef {
            run_id: run_id.to_owned(),
            file_id,
        };
        Some(Self {
            run_id: run_id.to_owned(),
            canvases: match bringing.canvases {
                true => Some(file(crate::new_id("wfl").ok()?)),
                false => None,
            },
            asked: bringing.asked,
            lands: Some(bringing.lands),
            permitted,
            next: 0,
            coming: None,
            short: Vec::new(),
            checkouts: Vec::new(),
            listed: None,
            answered: 0,
            absent: false,
            drawn: Vec::new(),
        })
    }

    /// What its worker is asked for.
    pub(crate) fn asks(
        &self,
    ) -> (
        Vec<wire::AgentReconcileCheckout>,
        Option<wire::AgentFileRef>,
    ) {
        let asked = self.asked.iter().map(|one| wire::AgentReconcileCheckout {
            workspace_id: one.folder_id.clone(),
            directory: one.directory.clone(),
            base_tree: one.base_tree.clone(),
            base_head: one.base_head.clone(),
            holds: held_for(&one.holds, &one.base_head),
            patch_from_head: true,
        });
        (asked.collect(), self.canvases.clone())
    }

    /// Takes a frame of it, once the workspace's disk has.
    pub(crate) async fn take(&mut self, said: agent_worker_frame::Payload) -> Result<(), Unasked> {
        use agent_worker_frame::Payload;
        if self.lands.is_none() {
            // Withdrawn: what still comes is let go.
            return Ok(());
        }
        let is_canvas = |file: &Option<wire::AgentFileRef>| *file == self.canvases;
        match said {
            Payload::Snapshot(said) if said.run_id == self.run_id => self.snapshot(said).await,
            Payload::Patch(said) if said.run_id == self.run_id => self.bytes(0, &said.data).await,
            Payload::Commits(said) if said.run_id == self.run_id => self.bytes(1, &said.data).await,
            Payload::FileListing(said) if is_canvas(&said.file) => self.listing(&said),
            Payload::FileResult(said) if is_canvas(&said.file) => self.canvas(&said).await,
            Payload::FileChunk(said) if is_canvas(&said.file) && self.is_drawing() => {
                self.bytes(0, &said.data).await
            }
            _ => Err(Unasked),
        }
    }

    fn is_drawing(&self) -> bool {
        matches!(
            &self.coming,
            Some(Coming {
                of: Of::Canvas(_),
                ..
            })
        )
    }

    /// Whether each checkout asked for was answered: the canvases come only then.
    fn is_past_checkouts(&self) -> bool {
        self.canvases.is_some() && self.next == self.asked.len()
    }

    async fn snapshot(&mut self, said: wire::AgentSnapshotResult) -> Result<(), Unasked> {
        let asked = self.asked.get(self.next);
        let asked = asked.filter(|one| self.coming.is_none() && one.folder_id == said.workspace_id);
        let asked = asked.ok_or(Unasked)?;
        // Not there, or not readable: it stays on the worker, with the folder.
        if said.unavailable {
            self.next += 1;
            self.short.push(match said.problem.as_str() {
                "" => "The worker couldn’t read the task’s checkout there.".to_owned(),
                _ => said.problem,
            });
            return Ok(());
        }
        let holds = !held_for(&asked.holds, &asked.base_head).is_empty();
        let is_whole = is_object_id(&said.tree)
            && is_object_id(&said.head)
            && said.sha256.len() == 32
            && said.commits_sha256.len() == 32
            && commits_agree(&said.head, &asked.base_head, said.commits_size, holds)
            && said.index.is_none();
        if !is_whole {
            return Err(Unasked);
        }
        self.next += 1;
        let sizes = [
            (said.size, said.sha256.as_slice()),
            (said.commits_size, &said.commits_sha256),
        ];
        let parts = Parts::new(&sizes).await.ok();
        if parts.is_none() {
            // No room for them here: they stay on the worker until there is.
            self.short.push(NO_ROOM.to_owned());
        }
        self.coming = Some(Coming {
            left: [u64::from(said.size), u64::from(said.commits_size)],
            parts,
            of: Of::Checkout {
                folder_id: said.workspace_id,
                tree: said.tree,
                head: said.head,
                from_head: said.patch_from_head,
            },
        });
        self.finish().await;
        Ok(())
    }

    fn listing(&mut self, said: &wire::AgentFileListing) -> Result<(), Unasked> {
        if self.listed.is_some() || self.coming.is_some() || !self.is_past_checkouts() {
            return Err(Unasked);
        }
        if said.unavailable {
            self.listed = Some(Vec::new());
            // None there: the workspace's stay as they are. One there it couldn't list whole stays on the worker, with the folder.
            if said.problem.is_empty() {
                self.absent = true;
            } else if is_shown(&said.problem, 600) {
                self.short.push(said.problem.clone());
            } else {
                let why = "The worker couldn’t list the task’s canvases there.";
                self.short.push(why.to_owned());
            }
            return Ok(());
        }
        let fits = |size: u32| usize::try_from(size).is_ok_and(|size| size <= MOST_FILE);
        if !is_listing(&said.files) || !said.files.iter().all(|one| fits(one.size)) {
            return Err(Unasked);
        }
        let listed = said.files.iter().map(|one| Listed {
            path: one.path.clone(),
            size: one.size,
        });
        self.listed = Some(listed.collect());
        Ok(())
    }

    async fn canvas(&mut self, said: &wire::AgentFileResult) -> Result<(), Unasked> {
        let listed = self.listed.as_ref().and_then(|all| all.get(self.answered));
        let asked = listed.filter(|_| self.coming.is_none()).ok_or(Unasked)?;
        let path = asked.path.clone();
        if said.unavailable {
            self.answered += 1;
            let why = format!("The worker couldn’t send the canvas {path}.");
            self.short.push(why);
            return Ok(());
        }
        let fits = usize::try_from(said.size).is_ok_and(|size| size <= MOST_FILE);
        if !fits || said.sha256.len() != 32 {
            return Err(Unasked);
        }
        let parts = Parts::new(&[(said.size, &said.sha256)]).await.ok();
        if parts.is_none() {
            self.short.push(NO_ROOM_DRAWN.to_owned());
        }
        self.coming = Some(Coming {
            left: [u64::from(said.size), 0],
            parts,
            of: Of::Canvas(path),
        });
        self.finish().await;
        Ok(())
    }

    async fn bytes(&mut self, at: usize, data: &[u8]) -> Result<(), Unasked> {
        let coming = self.coming.as_mut().ok_or(Unasked)?;
        let size = data.len() as u64;
        if size == 0 || size > coming.left[at] {
            return Err(Unasked);
        }
        coming.left[at] -= size;
        if let Some(parts) = &mut coming.parts
            && !parts.write(at, data).await
        {
            return Err(Unasked);
        }
        self.finish().await;
        Ok(())
    }

    /// Keeps what was coming, once all of it is here.
    async fn finish(&mut self) {
        let Some(coming) = self.coming.take_if(|coming| coming.left == [0, 0]) else {
            return;
        };
        let whole = match coming.parts {
            Some(parts) => Some(parts.finish().await),
            None => None,
        };
        match (coming.of, whole) {
            (of, None) => self.answered += usize::from(matches!(of, Of::Canvas(_))),
            (
                Of::Checkout {
                    folder_id,
                    tree,
                    head,
                    from_head,
                },
                Some(whole),
            ) => match whole {
                Ok(parts) => {
                    let mut parts = parts.into_iter();
                    self.checkouts.push(CheckoutBrought {
                        folder_id,
                        tree,
                        head,
                        patch: parts.next().unwrap_or_default(),
                        commits: parts.next().unwrap_or_default(),
                        from_head,
                    });
                }
                Err(_) => {
                    let why = "The changes the worker sent arrived damaged.";
                    self.short.push(why.to_owned());
                }
            },
            (Of::Canvas(path), Some(whole)) => {
                self.answered += 1;
                match whole {
                    Ok(parts) => {
                        let part = parts.into_iter().next().unwrap_or_default();
                        self.drawn.push((path, part));
                    }
                    Err(Unkept::Here(_) | Unkept::Damaged) => self
                        .short
                        .push(format!("The canvas {path} arrived damaged.")),
                }
            }
        }
    }

    /// Its project no longer grants the worker the run: nothing it sent lands, and what came is let go. The frames after are taken
    /// and dropped, so the worker can still say how the run ended.
    pub(crate) fn withdraw(&mut self) -> Option<BoxFuture<'static, bool>> {
        self.coming = None;
        self.checkouts.clear();
        self.drawn.clear();
        let lands = self.lands.take()?;
        Some(lands(Brought::Withdrawn, None))
    }

    /// Hands what came to land, once: as the worker says how the run ended (`said`), or with nothing as its stream ends first. True
    /// where it all came and landed, so the end may be recorded. The worker said it sends what it is asked, so one that sends
    /// nothing at all hasn't sent it: it keeps its folder, and is asked again.
    pub(crate) async fn end(mut self, said: bool) -> bool {
        let Some(lands) = self.lands.take() else {
            return false;
        };
        if !said {
            let why =
                "The worker’s connection ended before the task’s last changes there came back.";
            lands(Brought::Short(why.to_owned()), None).await;
            return false;
        }
        let undrawn = self.canvases.is_some()
            && self
                .listed
                .as_ref()
                .is_none_or(|listed| self.answered < listed.len());
        if self.next < self.asked.len() || self.coming.is_some() || undrawn {
            let why = "The worker didn’t send all of the task’s last changes there.";
            self.short.push(why.to_owned());
        }
        if !self.short.is_empty() {
            lands(Brought::Short(self.short.join(" ")), None).await;
            return false;
        }
        let canvases = self.canvases.is_some() && !self.absent;
        let whole = Brought::Whole {
            checkouts: self.checkouts,
            canvases: canvases.then_some(self.drawn),
        };
        lands(whole, Some(self.permitted)).await
    }
}
