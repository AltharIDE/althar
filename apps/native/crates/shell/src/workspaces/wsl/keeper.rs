//! Keeping a distro running while Althar is open, as Electron's `wsl/keeper.ts` does. WSL stops a distro soon after the
//! last wsl.exe process in it ends, its services and all: a workspace's tasks with it. So while Althar is open, a distro
//! with a workspace Althar set up or opened in this run is kept running by one quiet process of Althar's in it, ended as
//! Althar quits or the workspace is forgotten. A distro is only ever started by the person's own action (setting it up,
//! opening its workspace); one already running is kept as Althar starts.
//!
//! Starting a keeper is a function given in ([`StartKeeper`]) so a test fakes it; [`native_keeper`] is wsl.exe waiting in
//! the distro, its tree stopped with `run::stop`.

use std::collections::HashMap;
use std::process::{ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex};

use althar_contract::transport::wsl::{
    WslTarget, wsl_command_arguments, wsl_environment, wsl_program,
};

/// A keeper's own: whether it runs, stopping it, and what to do as it ends.
pub trait Kept: Send + Sync {
    /// Still running: a keeper whose distro was stopped under it (`wsl --terminate`) is gone, and a new one is started.
    fn alive(&self) -> bool;
    fn stop(&self);
    /// Called once as it ends; at once where it already has.
    fn ended(&self, listener: Box<dyn FnOnce() + Send>);
}

pub type StartKeeper = Box<dyn Fn(&str) -> Result<Arc<dyn Kept>, String> + Send + Sync>;

#[derive(Default)]
struct Shared {
    done: bool,
    listeners: Vec<Box<dyn FnOnce() + Send>>,
}

struct Native {
    pid: u32,
    shared: Arc<Mutex<Shared>>,
    /// Its input, which ends with Althar however Althar ends, and it with that.
    _input: Option<ChildStdin>,
}

impl Kept for Native {
    fn alive(&self) -> bool {
        !self.shared.lock().unwrap_or_else(|p| p.into_inner()).done
    }

    fn stop(&self) {
        if self.alive() {
            // The wsl.exe and whatever it started, as setup stops a program it ran.
            crate::workspaces::run::stop(self.pid);
        }
    }

    fn ended(&self, listener: Box<dyn FnOnce() + Send>) {
        let mut shared = self.shared.lock().unwrap_or_else(|p| p.into_inner());
        if shared.done {
            drop(shared);
            listener();
        } else {
            shared.listeners.push(listener);
        }
    }
}

/// wsl.exe, waiting in the distro until stopped, its process tree going with it, or until Althar is gone, crashed or not.
pub fn native_keeper() -> StartKeeper {
    Box::new(|distro| {
        let target = WslTarget {
            distro: distro.to_owned(),
            user: None,
        };
        let arguments =
            wsl_command_arguments(&target, &["/bin/sh", "-c", "exec cat >/dev/null"], false)
                .map_err(|error| error.message)?;
        let environment = crate::environment();
        let mut command = Command::new(wsl_program(None, &environment));
        command
            .args(arguments)
            .env_clear()
            .envs(wsl_environment(&environment));
        keeper(command)
    })
}

/// Starts a program that waits on its input.
fn keeper(mut command: Command) -> Result<Arc<dyn Kept>, String> {
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt as _;
        command.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        command.creation_flags(0x0800_0000);
    }
    let mut child = command.spawn().map_err(|error| error.to_string())?;
    let (pid, input) = (child.id(), child.stdin.take());
    let shared = Arc::new(Mutex::new(Shared::default()));
    let waiting = shared.clone();
    std::thread::spawn(move || {
        let _ = child.wait();
        let listeners = {
            let mut shared = waiting.lock().unwrap_or_else(|p| p.into_inner());
            shared.done = true;
            std::mem::take(&mut shared.listeners)
        };
        for listener in listeners {
            listener();
        }
    });
    Ok(Arc::new(Native {
        pid,
        shared,
        _input: input,
    }))
}

#[derive(Default)]
struct State {
    kept: HashMap<String, Arc<dyn Kept>>,
    stopping: bool,
}

/// One keeper a distro, at most: started on the person's action, gone when it ends (`wsl --shutdown`), as Althar quits,
/// or as asked.
pub struct WslKeepers {
    start: StartKeeper,
    state: Arc<Mutex<State>>,
}

impl WslKeepers {
    pub fn new(start: StartKeeper) -> WslKeepers {
        WslKeepers {
            start,
            state: Arc::default(),
        }
    }

    pub fn keep(&self, distro: &str) {
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        if state.stopping || state.kept.get(distro).is_some_and(|one| one.alive()) {
            return;
        }
        // Without it the distro still runs while a window or a setup is in it.
        let Ok(one) = (self.start)(distro) else {
            return;
        };
        state.kept.insert(distro.to_owned(), one.clone());
        drop(state);
        let (map, name, mine) = (self.state.clone(), distro.to_owned(), one.clone());
        one.ended(Box::new(move || {
            let mut state = map.lock().unwrap_or_else(|p| p.into_inner());
            if state
                .kept
                .get(&name)
                .is_some_and(|now| Arc::ptr_eq(now, &mine))
            {
                state.kept.remove(&name);
            }
        }));
    }

    pub fn release(&self, distro: &str) {
        let one = self
            .state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .kept
            .remove(distro);
        if let Some(one) = one {
            one.stop();
        }
    }

    pub fn keeps(&self, distro: &str) -> bool {
        let state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        state.kept.get(distro).is_some_and(|one| one.alive())
    }

    pub fn stop(&self) {
        let all: Vec<_> = {
            let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
            state.stopping = true;
            state.kept.drain().map(|(_, one)| one).collect()
        };
        for one in all {
            one.stop();
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn goes_with_the_althar_that_keeps_it_though_nothing_stops_it() {
        // Its input ends as the process that holds it does; here, as what holds it is dropped.
        let mut waits = Command::new("cat");
        waits.arg("-");
        let kept = keeper(waits).unwrap();
        let (tell, told) = std::sync::mpsc::channel();
        kept.ended(Box::new(move || tell.send(()).unwrap()));
        assert!(kept.alive());
        drop(kept);
        told.recv_timeout(std::time::Duration::from_secs(10))
            .unwrap();
    }
}
