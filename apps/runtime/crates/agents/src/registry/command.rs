//! How a program is started, as the registry says it and as it is run.

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::programs::packages::package_from;
use crate::system::Variables;

/// The Node a bundled adapter runs on, in the data.
const NODE: &str = "<node>";

/// A command as the registry says it: `<node>` is the Node the app ships, and an argument that starts with a package's
/// name in angle brackets is a file of that adapter's.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Said {
    command: String,
    args: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    env: Option<Variables>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    inherit_env: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    private_temp: Option<bool>,
}

/// What the adapters that ship with Althar run on, and where they are: both the host's, as only it knows what it ships.
#[derive(Clone, Debug)]
pub struct Adapters {
    node: String,
    packages: PathBuf,
}

impl Adapters {
    /// `node`, the Node the app ships; `packages`, a folder the adapters' packages are found from, as Node finds one: in
    /// the `node_modules` there or above it.
    pub fn new(node: impl Into<String>, packages: impl Into<PathBuf>) -> Self {
        Self {
            node: node.into(),
            packages: packages.into(),
        }
    }

    /// The Node they run on.
    pub fn node(&self) -> &str {
        &self.node
    }

    /// Where their packages are found from.
    pub fn packages(&self) -> &Path {
        &self.packages
    }
}

/// Why an agent has no command to start.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NoLaunch {
    /// Althar runs it itself.
    #[error("{0} runs inside Althar; it has no external command.")]
    Inside(String),
    /// Its adapter isn't where Althar's packages are.
    #[error("Cannot find package '{0}'")]
    NoPackage(String),
    /// A folder it is held to couldn't be made.
    #[error("Althar couldn't make a folder it starts with: {0}")]
    Folder(String),
}

impl Said {
    /// A command of the person's own.
    pub(super) fn of(command: &str, args: &[String], env: &Variables) -> Self {
        Self {
            command: command.to_owned(),
            args: args.to_vec(),
            env: (!env.is_empty()).then(|| env.clone()),
            inherit_env: None,
            private_temp: None,
        }
    }

    /// The command, for an agent with no adapter among those Althar ships.
    pub fn plain(&self) -> LaunchSpec {
        LaunchSpec {
            command: self.command.clone(),
            args: self.args.clone(),
            env: self.env.clone().unwrap_or_default(),
            inherit_env: self.inherit_env.clone().unwrap_or_default(),
            private_temp: self.private_temp == Some(true),
            verbatim: false,
            on_device: None,
        }
    }

    /// The command as it is run here.
    pub fn at(&self, adapters: &Adapters) -> Result<LaunchSpec, NoLaunch> {
        let mut spec = self.plain();
        if spec.command == NODE {
            spec.command = adapters.node().to_owned();
        }
        for arg in &mut spec.args {
            let named = arg.strip_prefix('<').and_then(|rest| rest.split_once(">/"));
            if let Some((package, file)) = named {
                let folder = package_from(&adapters.packages, package)
                    .ok_or_else(|| NoLaunch::NoPackage(package.to_owned()))?;
                let file: PathBuf = file.split('/').collect();
                *arg = folder.join(file).to_string_lossy().into_owned();
            }
        }
        Ok(spec)
    }
}

/// Where a process starts: its folder, and the environment put together for it.
#[derive(Clone, Debug, Default)]
pub struct StartsIn {
    /// Its folder.
    pub cwd: Option<String>,
    /// Its environment.
    pub env: Variables,
}

/// A launch that happens out on the device rather than here: the person's own command, installed outside a sandbox that
/// can't see it (a Flatpak's home). It is given the folder and the environment put together for the process, and what
/// comes back is what is run.
#[derive(Clone)]
pub struct OutOnDevice(Arc<dyn Fn(&StartsIn) -> LaunchSpec + Send + Sync>);

impl OutOnDevice {
    /// One that runs what `make` gives.
    pub fn new(make: impl Fn(&StartsIn) -> LaunchSpec + Send + Sync + 'static) -> Self {
        Self(Arc::new(make))
    }

    /// What is run here to run it there.
    pub fn at(&self, starts: &StartsIn) -> LaunchSpec {
        (self.0)(starts)
    }
}

impl fmt::Debug for OutOnDevice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("OutOnDevice")
    }
}

/// The same one: two made alike are two.
impl PartialEq for OutOnDevice {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// How to start a process: a command, its arguments, extra environment, and which of Althar's own environment variables it
/// may inherit beyond the common ones (`processes::environment`). One printed says no argument: a launch out on the
/// device carries its environment in them.
#[derive(Clone, Default, PartialEq)]
pub struct LaunchSpec {
    /// The program.
    pub command: String,
    /// Its arguments.
    pub args: Vec<String>,
    /// What its environment is given.
    pub env: Variables,
    /// The names of what it inherits of Althar's beyond the common ones.
    pub inherit_env: Vec<String>,
    /// A temporary folder of its own (`TMPDIR`, `TEMP`, `TMP`), removed once it has stopped: for an agent that unpacks
    /// itself there each time it starts, which a stopped one would leave behind.
    pub private_temp: bool,
    /// On Windows, its arguments as they are, unquoted, as cmd.exe takes a line (`/s /c "…"`). Elsewhere it changes
    /// nothing.
    pub verbatim: bool,
    /// Where this command isn't here but out on the device (a Flatpak): how it is run there instead.
    pub on_device: Option<OutOnDevice>,
}

impl fmt::Debug for LaunchSpec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LaunchSpec")
            .field("command", &self.command)
            .field("args", &format_args!("{} of them", self.args.len()))
            .field("env", &self.env)
            .finish_non_exhaustive()
    }
}

impl LaunchSpec {
    /// A command with its arguments and nothing else.
    pub fn new<A: Into<String>>(
        command: impl Into<String>,
        args: impl IntoIterator<Item = A>,
    ) -> Self {
        Self {
            command: command.into(),
            args: args.into_iter().map(Into::into).collect(),
            ..Self::default()
        }
    }
}
