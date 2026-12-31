//! The threads the runtime works on: a few that answer, and those for what blocks.

use tokio::runtime::{Builder, Runtime};

/// Threads that answer: they only pass on what others work out, so few do whatever the computer has.
const ANSWERING: (usize, usize) = (2, 4);

/// Threads for what blocks: opening the store, and the places `Cpu` has, with some to spare. They go when idle.
///
/// On Windows a process's pipes are read on them too, one thread each for as long as the process says nothing: two for each
/// agent, terminal and run. As few as elsewhere would all be held by four agents, and nothing would be read from the disk,
/// nor another agent heard, until one of them went. So there it is as many as tokio gives by itself.
const BLOCKING: usize = if cfg!(windows) { 512 } else { 8 };

/// The stack each may use, as a program's first thread has on Linux. A tool that starts a task is polled from the server
/// down to git in one go, over a hundred calls deep, and went past the 2 MB a thread has otherwise in a build without
/// optimizations. Only what a thread has used takes memory.
const STACK: usize = 8 * 1024 * 1024;

/// The runtime's own.
pub fn threads() -> std::io::Result<Runtime> {
    let cores = std::thread::available_parallelism().map_or(ANSWERING.0, usize::from);
    Builder::new_multi_thread()
        .worker_threads(cores.clamp(ANSWERING.0, ANSWERING.1))
        .max_blocking_threads(BLOCKING)
        .thread_name("althar-runtime")
        .thread_stack_size(STACK)
        .enable_all()
        .build()
}

#[cfg(test)]
mod tests {
    use std::process::Stdio;
    use std::time::Duration;

    use tokio::io::AsyncReadExt as _;

    /// More agents at work than there are threads for what blocks: each a process whose output and errors are read as they
    /// come, and none come.
    #[test]
    fn many_quiet_agents_leave_threads_for_what_blocks() {
        let runtime = super::threads().unwrap();
        runtime.block_on(async {
            let mut processes = Vec::new();
            let mut heard = Vec::new();
            for _ in 0..12 {
                // Says nothing until what it is given ends, on every system.
                let started = tokio::process::Command::new("sort")
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped())
                    .kill_on_drop(true)
                    .spawn();
                let mut process = started.unwrap();
                let (mut out, mut err) = (process.stdout.take(), process.stderr.take());
                heard.push(async move {
                    let (mut said, mut wrong) = (Vec::new(), Vec::new());
                    let _ = tokio::join!(
                        out.as_mut().unwrap().read_to_end(&mut said),
                        err.as_mut().unwrap().read_to_end(&mut wrong),
                    );
                });
                processes.push(process);
            }
            let heard = futures_util::future::join_all(heard);
            tokio::pin!(heard);
            // Each reads by the time this is over, whichever thread it is on.
            let settled = tokio::time::timeout(Duration::from_millis(200), &mut heard).await;
            assert!(settled.is_err(), "one of them said something");
            let blocks = tokio::task::spawn_blocking(|| ());
            let done = tokio::time::timeout(Duration::from_secs(10), blocks).await;
            for process in &mut processes {
                drop(process.stdin.take());
            }
            heard.await;
            assert!(done.is_ok(), "every thread for what blocks is held");
        });
    }
}
