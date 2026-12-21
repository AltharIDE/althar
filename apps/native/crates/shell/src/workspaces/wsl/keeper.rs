//! WSL stops a distro soon after the last `wsl.exe` process in it ends, its services and all: a workspace's tasks with
//! it. So while Althar is open, a distro with a workspace Althar set up or opened in this run is kept running by one
//! quiet process of Althar's in it, ended as Althar quits or the workspace is forgotten. A distro is only ever started
//! by the person's own action (setting it up, opening its workspace); one already running is kept as Althar starts.

use std::collections::HashMap;
use std::io;
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;

use super::arguments::{
    WslTarget, system_program, wsl_command_arguments, wsl_environment, wsl_program,
};
use super::bridge::quietly;

/// A keeper's process.
pub trait Kept {
    /// Still running: a keeper whose distro was stopped under it (`wsl --terminate`) is gone, and a new one is started.
    fn alive(&self) -> bool;
    fn stop(&self);
}

/// `wsl.exe`, sleeping in the distro until stopped: its process tree goes with it.
pub struct NativeKeeper {
    child: Mutex<Child>,
}

impl NativeKeeper {
    pub fn start(distro: &str) -> io::Result<NativeKeeper> {
        let env = |name: &str| std::env::var_os(name);
        let arguments = wsl_command_arguments(
            &WslTarget::distro(distro),
            &["/bin/sh", "-c", "exec sleep 2147483647"],
            false,
        )
        .map_err(io::Error::other)?;
        let mut command = Command::new(wsl_program(&env));
        command
            .args(arguments)
            .env_clear()
            .envs(wsl_environment(&env))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        quietly(&mut command);
        Ok(NativeKeeper {
            child: Mutex::new(command.spawn()?),
        })
    }
}

impl Kept for NativeKeeper {
    fn alive(&self) -> bool {
        let mut child = self.child.lock().unwrap_or_else(|held| held.into_inner());
        matches!(child.try_wait(), Ok(None))
    }

    fn stop(&self) {
        let mut child = self.child.lock().unwrap_or_else(|held| held.into_inner());
        if !matches!(child.try_wait(), Ok(None)) {
            return;
        }
        // The wsl.exe and whatever it started, as setup stops a program it ran.
        let env = |name: &str| std::env::var_os(name);
        let mut kill = Command::new(system_program("taskkill.exe", &env));
        kill.args(["/PID", &child.id().to_string(), "/T", "/F"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        quietly(&mut kill);
        if kill.status().is_err() {
            let _ = child.kill();
        }
        let _ = child.wait();
    }
}

/// How a keeper is started for a distro.
type Start = Box<dyn Fn(&str) -> io::Result<Box<dyn Kept>>>;

/// One keeper a distro, at most: started on the person's action, gone when it ends (`wsl --shutdown`), as Althar quits,
/// or as asked.
pub struct WslKeepers {
    start: Start,
    kept: HashMap<String, Box<dyn Kept>>,
    stopping: bool,
}

impl WslKeepers {
    /// Keepers that are `wsl.exe` itself.
    pub fn native() -> WslKeepers {
        WslKeepers::starting(|distro| Ok(Box::new(NativeKeeper::start(distro)?) as Box<dyn Kept>))
    }

    /// Keepers started as given: a test's.
    pub fn starting(start: impl Fn(&str) -> io::Result<Box<dyn Kept>> + 'static) -> WslKeepers {
        WslKeepers {
            start: Box::new(start),
            kept: HashMap::new(),
            stopping: false,
        }
    }

    pub fn keep(&mut self, distro: &str) {
        if self.stopping || self.keeps(distro) {
            return;
        }
        // Without it the distro still runs while a window or a setup is in it.
        if let Ok(one) = (self.start)(distro) {
            self.kept.insert(distro.to_owned(), one);
        }
    }

    pub fn release(&mut self, distro: &str) {
        if let Some(one) = self.kept.remove(distro) {
            one.stop();
        }
    }

    pub fn keeps(&self, distro: &str) -> bool {
        self.kept.get(distro).is_some_and(|one| one.alive())
    }

    pub fn stop(&mut self) {
        self.stopping = true;
        for (_, one) in self.kept.drain() {
            one.stop();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    use super::*;

    #[derive(Default)]
    struct One {
        distro: String,
        ended: Cell<bool>,
        stopped: Cell<bool>,
    }

    struct Fake(Rc<One>);

    impl Kept for Fake {
        fn alive(&self) -> bool {
            !self.0.ended.get()
        }
        fn stop(&self) {
            self.0.stopped.set(true);
            self.0.ended.set(true);
        }
    }

    #[test]
    fn keeps_one_keeper_a_distro_starts_another_where_its_distro_stopped_under_it_and_stops_them_all_as_althar_quits()
     {
        let started: Rc<RefCell<Vec<Rc<One>>>> = Rc::default();
        let mut keepers = {
            let started = started.clone();
            WslKeepers::starting(move |distro| {
                let one = Rc::new(One {
                    distro: distro.to_owned(),
                    ..One::default()
                });
                started.borrow_mut().push(one.clone());
                Ok(Box::new(Fake(one)) as Box<dyn Kept>)
            })
        };
        let distros = |started: &RefCell<Vec<Rc<One>>>| -> Vec<String> {
            started
                .borrow()
                .iter()
                .map(|one| one.distro.clone())
                .collect()
        };
        keepers.keep("Ubuntu");
        keepers.keep("Ubuntu");
        assert_eq!(distros(&started), ["Ubuntu"]);
        assert!(keepers.keeps("Ubuntu"));
        // `wsl --terminate` ends it: the next keep starts another.
        started.borrow()[0].ended.set(true);
        assert!(!keepers.keeps("Ubuntu"));
        keepers.keep("Ubuntu");
        keepers.keep("Debian");
        assert_eq!(distros(&started), ["Ubuntu", "Ubuntu", "Debian"]);
        // Forgotten: its keeper goes, the other stays.
        keepers.release("Debian");
        assert!(started.borrow()[2].stopped.get());
        assert!(keepers.keeps("Ubuntu"));
        keepers.stop();
        assert!(started.borrow()[1].stopped.get());
        // Quitting: nothing new is kept.
        keepers.keep("Ubuntu");
        assert_eq!(started.borrow().len(), 3);
    }
}
