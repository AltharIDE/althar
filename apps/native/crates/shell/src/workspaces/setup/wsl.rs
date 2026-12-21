//! The steps of a setup that are a distro's, as `setup.ts` has them beside a server's: wsl.exe run in the run (where it
//! never reached the distro's sh, WSL's own trouble said by its code), the bootstrap protocol through it, the distro
//! made ready before it's looked over (started and kept running while Althar is open, systemd there, the user's manager
//! lingering, `althar` made where the default is root), and systemd turned on in `/etc/wsl.conf` as the person asked.
//!
//! What each script and each wsl.exe command line is lives in `wsl::wsl_setup`.

use std::time::Duration;

use althar_client::elsewhere::model::SetupTarget;
use althar_contract::transport::wsl::WslTarget;
use althar_words::words;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;

use super::drive::Run;
use super::steps::{Event, Fail, Step, events_in, last_words};
use crate::workspaces::run::{Ran, RunOptions};
use crate::workspaces::wsl::wsl_setup::{
    with_systemd, wsl_bootstrap, wsl_copy_in, wsl_login, wsl_root, wsl_trouble_of,
};

impl Run {
    /// wsl.exe, run in this run: where it never reached the distro's sh, WSL's own trouble, by its code.
    pub(super) fn wsl(
        &self,
        args: &[String],
        input: Option<String>,
        timeout: Duration,
        line: Option<&mut (dyn FnMut(&str) + Send)>,
    ) -> Step<Ran> {
        if !self.system().has_wsl() {
            return Err(Fail::stopped("WslNotInstalled", 0));
        }
        let mut options = RunOptions::new(self.cancel.clone(), timeout);
        options.input = input;
        options.line = line;
        let ran = self.system().wsl(args, options);
        self.check_cancel()?;
        if ran.code != Some(0) && events_in(&ran.stdout).is_empty() {
            let stderr = ran.stderr.replace('\0', "");
            if let Some(said) = last_words(&stderr) {
                self.say(said);
            }
            if let Some(trouble) = wsl_trouble_of(&ran.stderr, &ran.stdout) {
                return Err(Fail::stopped(trouble, 0));
            }
        }
        Ok(ran)
    }

    /// ssh.sh's operation as the distro's user, through wsl.exe.
    pub(super) fn wsl_operation(
        &self,
        target: &WslTarget,
        operation: &str,
        args: &[String],
        timeout: Duration,
        event: Option<&mut (dyn FnMut(&Event) + Send)>,
    ) -> Step<(Ran, Vec<Event>)> {
        let piped = wsl_bootstrap(target, operation, args).map_err(Fail::Other)?;
        let mut forward = event.map(|event| {
            move |line: &str| {
                for one in events_in(line) {
                    event(&one);
                }
            }
        });
        let ran = self.wsl(
            &piped.args,
            Some(piped.input),
            timeout,
            forward
                .as_mut()
                .map(|forward| forward as &mut (dyn FnMut(&str) + Send)),
        )?;
        let events = events_in(&ran.stdout);
        // Its sh ended before the script said anything: it was stopped under it, or never ran.
        if ran.code != Some(0) && events.is_empty() {
            if self.dropped_before() {
                return Err(Fail::Dropped);
            }
            return Err(Fail::stopped("WslWontStart", 0));
        }
        Ok((ran, events))
    }

    /// The archive copied into the distro through /mnt.
    pub(super) fn wsl_copy(&self, target: &WslTarget, file: &str, to: &str) -> Step<Ran> {
        let args = wsl_copy_in(target, file, to).map_err(Fail::Other)?;
        self.wsl(&args, None, Duration::from_secs(15 * 60), None)
    }

    /// In a distro, before it's looked over: started and kept running while Althar is open, systemd there, and the user's
    /// manager lingering, so the workspace runs while the distro does; `althar` made where the default is root.
    pub(super) fn prepare(&self, target: &WslTarget) -> Step<()> {
        let said = &words().main.app.setup;
        let reach = format!(
            "$ wsl --distribution {}{}",
            target.distro,
            target
                .user
                .as_ref()
                .map_or(String::new(), |user| format!(" --user {user}"))
        );
        if self.setup().log.last() != Some(&reach) {
            self.say(reach);
        }
        self.system().keep(&target.distro);
        // A distro started cold takes a while, its systemd with it.
        let args = wsl_login(target).map_err(Fail::Other)?;
        let who = self.wsl(&args, None, Duration::from_secs(120), None)?;
        let lines: Vec<&str> = who
            .stdout
            .trim()
            .split('\n')
            .map(|line| line.trim())
            .collect();
        let (login, uid) = (lines.first(), lines.get(1));
        let (Some(login), Some(uid)) = (login, uid) else {
            return Err(Fail::stopped("WslWontStart", 0));
        };
        if who.code != Some(0) || uid.is_empty() || !uid.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(Fail::stopped("WslWontStart", 0));
        }
        self.advance(1);
        self.reached();
        let root = *uid == "0";
        if root {
            self.say(said.wsl.account);
        }
        let piped = wsl_root(
            target,
            "prepare",
            &[if root { "root" } else { login }.to_owned()],
        )
        .map_err(Fail::Other)?;
        let ran = self.wsl(
            &piped.args,
            Some(piped.input),
            Duration::from_secs(60),
            None,
        )?;
        let events = events_in(&ran.stdout);
        if let Some(failed) = events.iter().find(|one| one.failed()) {
            return Err(Fail::stopped(
                failed.str("code").unwrap_or("NoUserManager"),
                1,
            ));
        }
        let ready = events.iter().find(|one| one.is("look", "done"));
        let Some(ready_login) = ready.and_then(|ready| ready.str("login")) else {
            return Err(Fail::stopped(
                if ran.code == Some(0) {
                    "NoUserManager"
                } else {
                    "WslWontStart"
                },
                1,
            ));
        };
        if ready_login != *login {
            let own = WslTarget {
                distro: target.distro.clone(),
                user: Some(ready_login.to_owned()),
            };
            self.set(|setup| {
                setup.target = SetupTarget::Wsl(own);
                setup.made_user = true;
            });
            self.say(format!(
                "$ wsl --distribution {} --user {ready_login}  {}",
                target.distro, said.as_althar
            ));
        }
        self.say(said.wsl.linger(ready_login));
        Ok(())
    }

    /// systemd turned on in the distro's /etc/wsl.conf, and the distro started again with it, as the person asked.
    pub(super) fn turn_on_systemd(&self, target: &WslTarget) -> Step<()> {
        self.say(words().main.app.setup.wsl.systemd(&target.distro));
        let read = wsl_root(target, "wsl-conf", &[]).map_err(Fail::Other)?;
        let conf = self.wsl(&read.args, Some(read.input), Duration::from_secs(120), None)?;
        if conf.code != Some(0) {
            return Err(Fail::stopped("WslWontStart", 1));
        }
        let written = wsl_root(
            target,
            "systemd",
            &[STANDARD.encode(with_systemd(&conf.stdout))],
        )
        .map_err(Fail::Other)?;
        let ran = self.wsl(
            &written.args,
            Some(written.input),
            Duration::from_secs(60),
            None,
        )?;
        let events = events_in(&ran.stdout);
        if let Some(failed) = events.iter().find(|one| one.failed()) {
            return Err(Fail::stopped(failed.str("code").unwrap_or("NoSystemd"), 1));
        }
        if !events.iter().any(|one| one.is("setup", "done")) {
            return Err(Fail::stopped("NoSystemd", 1));
        }
        self.say(format!("$ wsl --terminate {}", target.distro));
        // Its keeper goes with the distro: let go first, so prepare's keep starts one for the distro started again.
        self.system().let_go(&target.distro);
        self.wsl(
            &["--terminate".to_owned(), target.distro.clone()],
            None,
            Duration::from_secs(60),
            None,
        )?;
        self.set(|setup| setup.systemd = Some(true));
        Ok(())
    }
}
