//! A worker added over SSH from Settings › Computers, and an agent's sign-in there, as Electron's
//! `apps/desktop/src/main/workspaces/workerSetup.ts` does it (the steps are said in `apps/desktop/src/workspaces/workers.ts`):
//! `ssh.sh`'s worker operations, piped to the machine's sh by the person's own OpenSSH, with its host keys checked and
//! nothing forwarded. The machine is looked over, given a user of its own where it was reached as root, and gets the signed
//! release (downloaded there, or sent from here); the release makes the worker's key, the window has its workspace sign it,
//! and the worker starts as its own service. Every step can run again.
//!
//! - [`add`]: the setup itself, one at a time for the whole app: its steps (reach, look, get, enroll, start, check), what
//!   the person does to it, and what is told to the window at each change.
//! - [`over`]: `ssh.sh` run over OpenSSH, an operation at a time: its events, how it ended, a new host key seen, the key a
//!   login used.
//! - [`checks`]: asking a worker already added: its agents, its sandbox, and whether it reaches its workspace.
//! - [`sign_in`]: an agent's sign-in on a worker, over a connection of its own that carries a pasted code back.
//! - [`events`]: what the worker's events say, kept to what the window shows (`checkOf`, `reachOf`).
//! - [`lines`]: the pure words and arguments: what may go to the log, the arguments every worker SSH call has, and a worker's
//!   SSH address.
//! - [`system`]: the computer and the log, as ports a test fakes, and the computer as the setup module has it.
//!
//! Not ported: `workerMain.ts` (its IPC channels and dialogs), `workerSnapshot.ts` and `workerWorkspace.ts` (the
//! window's side of enrolling: its workspace signs the key) are Electron's own, and the shell's window calls this directly;
//! none of the pure logic in them is what `workerSetup.test.ts` needs. Of that test file, the three about the release
//! (`workspaces::release`) and the one that runs a program to its deadline (`workspaces::run`) are tested there.
//!
//! Not as in the TS: a call that waited on a promise blocks, and the shell calls it on a thread of its own, never the
//! window's; the work of a setup runs on a thread of its own, called off by a `Cancel` where the TS has an
//! `AbortController`. A thrown error is a [`Fail`] returned. `changed` and `said` are called with a lock held, so they
//! must only hand the change on, never call back in. The log has no stack to keep for an error that wasn't a step's.

pub mod add;
pub mod checks;
pub mod events;
pub mod lines;
pub mod over;
pub mod sign_in;
pub mod system;

pub use add::Workers;
pub use over::Fail;
pub use system::{Child, Interactive, Level, Program, SetupBacked, WorkerLog, WorkerSystem};
