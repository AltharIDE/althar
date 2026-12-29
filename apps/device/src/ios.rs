//! iPhone simulators, in a set of Althar's own (`simctl --set`). Apple's `simctl` makes, starts and deletes them, and
//! baguette, a program apart, reads their screens and presses for a person: the private frameworks of Apple's that takes
//! are its business, and a break in them stops one of its processes, not this.

use std::{
    cmp::Ordering,
    ffi::{OsStr, OsString},
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};

use serde::Deserialize;
use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines},
    process::{Child, ChildStdin, ChildStdout, Command},
    time::timeout,
};

use crate::{
    devices::{Found, Platform},
    program::{cannot_start, run},
    wire::{Act, Button, Error, Task},
};

/// What a simulator's name starts with, before its task's id.
const NAMED: &str = "althar-";
/// A first start took three minutes on the trial's small virtual Mac.
const BOOT: Duration = Duration::from_secs(300);
const STEP: Duration = Duration::from_secs(60);

pub struct Ios {
    set: PathBuf,
    simctl: OsString,
    baguette: OsString,
}

impl Ios {
    pub fn new(set: PathBuf) -> Self {
        Self::with(set, "xcrun".into(), "baguette".into())
    }

    /// With other programs in place of `xcrun` and `baguette`.
    pub fn with(set: PathBuf, simctl: OsString, baguette: OsString) -> Self {
        Self {
            set,
            simctl,
            baguette,
        }
    }

    async fn simctl<A: AsRef<OsStr>>(
        &self,
        args: impl IntoIterator<Item = A>,
        within: Duration,
    ) -> Result<String, Error> {
        let mut all: Vec<OsString> = vec!["simctl".into(), "--set".into(), self.set.clone().into()];
        all.extend(args.into_iter().map(|arg| arg.as_ref().to_owned()));
        run(&self.simctl, all, within).await
    }

    async fn state(&self, device: &str) -> Result<String, Error> {
        let sets: Sets = read(
            "simctl",
            &self.simctl(["list", "devices", "--json"], STEP).await?,
        )?;
        let one = sets
            .devices
            .into_values()
            .flatten()
            .find(|one| one.udid == device);
        Ok(one.map(|one| one.state).unwrap_or_default())
    }
}

#[derive(Deserialize)]
struct Sets {
    devices: std::collections::BTreeMap<String, Vec<Simulator>>,
}

#[derive(Deserialize)]
struct Simulator {
    udid: String,
    name: String,
    state: String,
}

#[derive(Deserialize)]
struct Runtimes {
    runtimes: Vec<Runtime>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Runtime {
    identifier: String,
    version: String,
    #[serde(default)]
    platform: String,
    is_available: bool,
    #[serde(default)]
    supported_device_types: Vec<Kind>,
}

#[derive(Deserialize)]
struct Kind {
    identifier: String,
    name: String,
}

fn read<'a, A: Deserialize<'a>>(program: &str, said: &'a str) -> Result<A, Error> {
    serde_json::from_str(said).map_err(|error| Error::Failed {
        program: program.into(),
        said: format!("it said what can't be read: {error}"),
    })
}

/// A dotted version's numbers, so 26.10 comes after 26.9.
fn numbers(version: &str) -> Vec<u32> {
    version
        .split('.')
        .map(|part| part.parse().unwrap_or(0))
        .collect()
}

/// Which iPhone a name says, `iPhone 17 Pro` as (17, true): the newest, and of those the Pro. None for one named otherwise.
fn phone(name: &str) -> Option<(u32, bool)> {
    let (number, rest) = name
        .strip_prefix("iPhone ")?
        .split_once(' ')
        .unwrap_or((name.strip_prefix("iPhone ")?, ""));
    matches!(rest, "" | "Pro").then_some((number.parse().ok()?, rest == "Pro"))
}

/// The newest iPhone the newest iOS installed runs.
fn newest(runtimes: Vec<Runtime>) -> Option<(String, String)> {
    let mut ios: Vec<Runtime> = runtimes
        .into_iter()
        .filter(|one| one.platform == "iOS" && one.is_available)
        .collect();
    ios.sort_by(|a, b| -> Ordering { numbers(&b.version).cmp(&numbers(&a.version)) });
    ios.into_iter().find_map(|runtime| {
        let kinds = runtime.supported_device_types.into_iter();
        let (_, kind) = kinds
            .filter_map(|kind| Some((phone(&kind.name)?, kind)))
            .max_by_key(|(which, _)| *which)?;
        Some((kind.identifier, runtime.identifier))
    })
}

/// A `baguette input` kept open: a line asked, a line answered. It goes with this.
pub struct Session {
    _child: Child,
    input: ChildStdin,
    output: Lines<BufReader<ChildStdout>>,
}

/// What baguette is asked for each act. A press on a named element is a finger's, as a press through accessibility can
/// reach what a finger can't, and every act but a look answers with the screen it left.
fn asked(act: &Act) -> Value {
    match act {
        Act::Look => json!({ "type": "describe_ui", "short": true }),
        Act::Tap { name } => {
            json!({ "type": "tap", "label": name, "touch": true, "then_describe_ui": true })
        }
        Act::Fill { name, text } => {
            json!({ "type": "fill", "label": name, "text": text, "then_describe_ui": true })
        }
        Act::TapAt { at, screen } => json!({
            "type": "tap", "x": at.x, "y": at.y,
            "width": screen.width, "height": screen.height, "then_describe_ui": true,
        }),
        Act::Swipe { from, to, screen } => json!({
            "type": "swipe", "startX": from.x, "startY": from.y, "endX": to.x, "endY": to.y,
            "width": screen.width, "height": screen.height, "then_describe_ui": true,
        }),
        Act::Press { button } => {
            let button = match button {
                Button::Home => "home",
                Button::Lock => "lock",
                Button::AppSwitcher => "app-switcher",
            };
            json!({ "type": "button", "button": button, "then_describe_ui": true })
        }
    }
}

impl Platform for Ios {
    type Session = Session;

    async fn list(&self) -> Result<Vec<Found>, Error> {
        let said = self.simctl(["list", "devices", "--json"], STEP).await?;
        let sets: Sets = read("simctl", &said)?;
        let mine = |one: Simulator| {
            let task = Task::try_from(one.name.strip_prefix(NAMED)?.to_owned()).ok()?;
            Some(Found {
                task,
                device: one.udid,
                running: one.state != "Shutdown",
            })
        };
        Ok(sets
            .devices
            .into_values()
            .flatten()
            .filter_map(mine)
            .collect())
    }

    async fn make(&self, task: &Task) -> Result<String, Error> {
        let said = self.simctl(["list", "runtimes", "--json"], STEP).await?;
        let (kind, runtime) =
            newest(read::<Runtimes>("simctl", &said)?.runtimes).ok_or(Error::NoPhone)?;
        let name = format!("{NAMED}{}", task.as_str());
        Ok(self
            .simctl(["create", &name, &kind, &runtime], STEP)
            .await?
            .trim()
            .to_owned())
    }

    async fn boot(&self, device: &str) -> Result<(), Error> {
        // Waits until it can be used, and starts it first where it is off.
        self.simctl(["bootstatus", device, "-b"], BOOT).await?;
        Ok(())
    }

    fn session(&self, device: &str) -> Result<Session, Error> {
        let mut child = Command::new(&self.baguette)
            .args([
                OsStr::new("input"),
                "--udid".as_ref(),
                device.as_ref(),
                "--device-set".as_ref(),
                self.set.as_ref(),
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|error| cannot_start(&self.baguette, &error))?;
        let (Some(input), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
            return Err(Error::Failed {
                program: "baguette".into(),
                said: "it has no pipes".into(),
            });
        };
        Ok(Session {
            _child: child,
            input,
            output: BufReader::new(output).lines(),
        })
    }

    async fn install(&self, device: &str, app: &Path) -> Result<(), Error> {
        self.simctl([OsStr::new("install"), device.as_ref(), app.as_ref()], BOOT)
            .await?;
        Ok(())
    }

    async fn open(&self, device: &str, app: &str) -> Result<Value, Error> {
        let args = [
            OsStr::new("launch"),
            "--udid".as_ref(),
            device.as_ref(),
            "--device-set".as_ref(),
            self.set.as_ref(),
            "--bundle-id".as_ref(),
            app.as_ref(),
            "--relaunch".as_ref(),
            "--then-describe-ui".as_ref(),
        ];
        read("baguette", &run(&self.baguette, args, STEP).await?)
    }

    async fn act(&self, session: &mut Session, act: &Act) -> Result<Value, Error> {
        let failed = |said: &str| Error::Failed {
            program: "baguette".into(),
            said: said.into(),
        };
        let mut line = asked(act).to_string();
        line.push('\n');
        let answered = async {
            session.input.write_all(line.as_bytes()).await?;
            session.input.flush().await?;
            session.output.next_line().await
        };
        let said = timeout(STEP, answered)
            .await
            .map_err(|_| Error::Slow {
                program: "baguette".into(),
                seconds: STEP.as_secs(),
            })?
            .map_err(|error| failed(&error.to_string()))?
            .ok_or_else(|| failed("it ended"))?;
        // A press that couldn't be made is an answer too, `ok` false with what the screen has instead: the lead reads it.
        read("baguette", &said)
    }

    async fn screenshot(&self, device: &str, to: &Path) -> Result<(), Error> {
        self.simctl(
            [
                OsStr::new("io"),
                device.as_ref(),
                "screenshot".as_ref(),
                to.as_ref(),
            ],
            STEP,
        )
        .await?;
        Ok(())
    }

    async fn shut_down(&self, device: &str) -> Result<(), Error> {
        match self.simctl(["shutdown", device], STEP).await {
            // It refuses one that is off already, which is what was wanted.
            Err(error)
                if self
                    .state(device)
                    .await
                    .is_ok_and(|state| state != "Shutdown" && !state.is_empty()) =>
            {
                Err(error)
            }
            _ => Ok(()),
        }
    }

    async fn delete(&self, device: &str) -> Result<(), Error> {
        self.simctl(["delete", device], STEP).await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn runtime(version: &str, platform: &str, is_available: bool, phones: &[&str]) -> Runtime {
        let kinds = phones.iter().map(|name| Kind {
            identifier: format!("type.{name}"),
            name: (*name).into(),
        });
        Runtime {
            identifier: format!("{platform}-{version}"),
            version: version.into(),
            platform: platform.into(),
            is_available,
            supported_device_types: kinds.collect(),
        }
    }

    #[test]
    fn picks_the_newest_phone_on_the_newest_ios_there_is() {
        let picked = newest(vec![
            runtime("26.9", "iOS", true, &["iPhone 17 Pro"]),
            runtime(
                "26.10",
                "iOS",
                true,
                &[
                    "iPhone 9",
                    "iPhone 17 Pro",
                    "iPhone 17",
                    "iPhone 17 Pro Max",
                    "iPhone Air",
                    "iPad Pro",
                ],
            ),
            runtime("27.0", "iOS", false, &["iPhone 18 Pro"]),
            runtime("30.0", "watchOS", true, &["Apple Watch"]),
        ]);
        assert_eq!(
            picked,
            Some(("type.iPhone 17 Pro".into(), "iOS-26.10".into()))
        );
        assert_eq!(
            newest(vec![runtime("26.0", "iOS", true, &["iPad Pro"])]),
            None
        );
    }

    #[test]
    fn asks_for_a_finger_and_the_screen_it_left() {
        let tapped = asked(&Act::Tap {
            name: "Add \"it\"\n".into(),
        });
        assert_eq!(
            tapped,
            json!({ "type": "tap", "label": "Add \"it\"\n", "touch": true, "then_describe_ui": true })
        );
        assert!(!tapped.to_string().contains('\n'));
        assert_eq!(
            asked(&Act::Press {
                button: Button::AppSwitcher
            })["button"],
            "app-switcher"
        );
    }
}
