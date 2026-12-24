//! A workspace being set up over SSH, or in a distro in WSL (`althar_shell::workspaces::setup`): one for the whole app,
//! as Electron's main ran it (`main/workspaces/main.ts`). Its run is on threads of its own; what it says comes to the
//! window's thread, where whoever shows it hears it. The person's window is made the owner of a workspace it sets up
//! over SSH, by the same OpenSSH its connection runs.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use althar_client::elsewhere::model::{SetupAction, SetupTarget, WorkspaceSetup, WslLook};
use althar_contract::API_VERSION;
use althar_contract::transport::ssh::{self, SshTarget};
use althar_shell::services::Services;
use althar_shell::workspaces::owner::WorkspaceOwners;
use althar_shell::workspaces::release::find_release;
use althar_shell::workspaces::run::{Cancel, run_program};
use althar_shell::workspaces::setup::Setups;
use althar_shell::workspaces::setup::system::NativeSetup;
use althar_shell::workspaces::wsl::distros::{look_at_wsl, native_run};
use althar_shell::workspaces::wsl::keeper::WslKeepers;
use futures_lite::future::{BoxedLocal, FutureExt as _};
use gpui_kit::{App, AsyncApp, Task};

use crate::keys::OwnerAsks;
use crate::workers::Source;

/// Whoever shows the setup, while they stand.
type Hearers = Rc<RefCell<Vec<Weak<dyn Fn()>>>>;

/// The OpenSSH a workspace's connection runs; `tools` is another folder's, in a build from source.
pub fn ssh_program(tools: Option<&Path>) -> PathBuf {
    let tool = tools.map(|tools| tools.join(if cfg!(windows) { "ssh.exe" } else { "ssh" }));
    ssh::ssh_program(tool.as_deref(), &ssh::process_environment())
}

/// Makes the person's window the owner of a workspace set up or updated from here, by the ssh its connection runs.
pub fn claims(
    ssh: PathBuf,
    owners: OwnerAsks,
    name: String,
    services: Arc<Services>,
) -> impl Fn(&SshTarget, &str, &Cancel) + Send + Sync {
    move |target, workspace_id, cancel| {
        let log = |line: &str| services.log().warn(line, &[]);
        WorkspaceOwners {
            credentials: &owners,
            run: &|args, options| run_program(&ssh, args, options),
            name: name.clone(),
            log: &log,
        }
        .claim(target, workspace_id, cancel);
    }
}

/// How long a look at WSL stands for the next.
const LOOKED: Duration = Duration::from_secs(5);

/// When WSL was looked at last, and what was seen.
type Seen = Arc<Mutex<Option<(Instant, WslLook)>>>;

pub struct AppSetups {
    setups: Arc<Setups>,
    seen: Seen,
    /// The setup as last said.
    now: Rc<RefCell<Option<WorkspaceSetup>>>,
    hears: Hearers,
    cx: AsyncApp,
    _telling: Task<()>,
}

impl AppSetups {
    /// Opens on the setup the profile kept, where one was under way. `tools` is another folder's OpenSSH, in a build
    /// from source; `name` this computer's, as a workspace lists its owner's device; `keepers` what keeps a distro
    /// running, on Windows.
    pub fn new(
        profile: PathBuf,
        tools: Option<PathBuf>,
        owners: OwnerAsks,
        name: String,
        services: Arc<Services>,
        keepers: Option<Arc<WslKeepers>>,
        cx: &App,
    ) -> Rc<AppSetups> {
        let source = Source::here();
        let ssh = ssh_program(tools.as_deref());
        let claim = Box::new(claims(ssh, owners, name, services));
        let system = NativeSetup::new(
            profile,
            Box::new(move |arch, cancel| {
                source.with(|source| find_release(arch, source, cancel, Some(API_VERSION)))
            }),
            tools,
            Some(claim),
            keepers,
        );
        let (tell, told) = async_channel::unbounded::<Option<WorkspaceSetup>>();
        let setups = Setups::new(Arc::new(system), move |setup| {
            let _ = tell.try_send(setup.cloned());
        });
        let now: Rc<RefCell<Option<WorkspaceSetup>>> = Rc::default();
        let hears: Hearers = Rc::default();
        let (keeps, telling) = (now.clone(), hears.clone());
        let _telling = cx.spawn(async move |cx| {
            while let Ok(setup) = told.recv().await {
                *keeps.borrow_mut() = setup;
                let told: Vec<Rc<dyn Fn()>> = {
                    let mut hears = telling.borrow_mut();
                    hears.retain(|one| one.strong_count() > 0);
                    hears.iter().filter_map(Weak::upgrade).collect()
                };
                for one in told {
                    one();
                }
                // The window's chip, which reads it as it draws, says it as it stands now.
                cx.update(|cx| cx.refresh_windows());
            }
        });
        Rc::new(AppSetups {
            seen: Seen::default(),
            setups: Arc::new(setups),
            now,
            hears,
            cx: cx.to_async(),
            _telling,
        })
    }

    pub fn now(&self) -> Option<WorkspaceSetup> {
        self.now.borrow().clone()
    }

    pub fn hear(&self, told: Weak<dyn Fn()>) {
        self.hears.borrow_mut().push(told);
    }

    pub fn start(&self, target: SetupTarget) -> Result<(), String> {
        self.setups.start(target)
    }

    /// Done off the window's thread: trusting a key waits while it is kept.
    pub fn act(&self, action: SetupAction) {
        let setups = self.setups.clone();
        self.cx
            .background_executor()
            .spawn(async move { setups.act(action) })
            .detach();
    }

    /// WSL as it is on this PC, looked at a few seconds apart at most, or afresh; none where this isn't Windows.
    pub fn wsl(&self, fresh: bool) -> Option<BoxedLocal<Result<WslLook, String>>> {
        cfg!(windows).then(|| {
            let seen = self.seen.clone();
            let looking = self.cx.background_executor().spawn(async move {
                // A look asked for meanwhile is this one.
                let mut seen = seen.lock().unwrap_or_else(PoisonError::into_inner);
                if let Some((at, look)) = seen.as_ref()
                    && !fresh
                    && at.elapsed() < LOOKED
                {
                    return Ok(look.clone());
                }
                let env = althar_shell::environment();
                let look = look_at_wsl(&native_run, &Cancel::new(), &env, true);
                *seen = Some((Instant::now(), look.clone()));
                Ok(look)
            });
            looking.boxed_local()
        })
    }

    /// The app quits: what runs is let go, to be carried on from where it stopped.
    pub fn stop(&self) {
        self.setups.stop();
    }
}
