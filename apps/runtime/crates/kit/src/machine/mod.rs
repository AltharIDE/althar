//! The runtime's processes (packages/runtime/src/kit/machine and packages/provider-adapters/src/processes;
//! docs/plans/native/runtime.md, 1.3 and 1.7): where its short commands start, how it reaches every process something
//! it started started in turn, and how it reads the computer's processes.
//!
//! - `spawner`: commands started in lanes on threads of their own, never on a thread that answers the person, their
//!   output whole up to a limit, the person's never waiting behind the background's.
//! - `groups`: a tree of processes owned as one (a Unix process group, a Windows Job Object), and its staged stop.
//! - `stopping`: processes Althar doesn't run itself, each stopped with the group it leads.
//! - `left`: a program of the person's own, started and left running.
//! - `name`: what the computer calls itself.
//! - `owners`: whose work each process is, and what each piece of work used between two listings.
//! - `ports`: the ports something listens on, by its processes, and which processes a command runs as.
//! - `reader`: every process with its parent, when it started, its CPU time and its memory, and the start time of one
//!   written as the TypeScript writes it, so a process record one runtime wrote is recognised by the other.
//! - `reading`: how hard the computer works: its cores' time, its memory and swap, and what waits to run.
//! - `at_once`: how many tasks may be at work at once on it, by default.
//! - `size`: how many cores and how much memory the computer has.
//! - `system`: what system it runs, as it names itself.
//! - `terminal`: a shell in a pseudo-terminal, as an editor opens one.
//! - `tree`: what is worked out from a listing: a process's descendants, their CPU time, whether a tree did work.
//! - `work`: whose work a process is, as its environment says it.
//!
//! Everything here that waits on the computer blocks the thread it runs on: a start, a read of /proc. The spawner runs
//! its starts on threads of its own; what reads processes is called from a thread that may wait.

pub mod at_once;
pub mod groups;
pub mod left;
pub mod name;
pub mod owners;
pub mod ports;
pub mod pressure;
pub mod reader;
pub mod reading;
pub mod size;
pub mod spawner;
pub mod stopping;
pub mod system;
pub mod terminal;
pub mod tree;
pub mod work;

mod os;
