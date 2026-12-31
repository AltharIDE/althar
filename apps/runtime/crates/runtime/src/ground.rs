//! What a runtime stands on: its clock and the randomness of its ids. The computer's, in every build people use; a clock
//! that is moved by hand and ids by a seed, where a harness holds it (`testing`).

use std::ffi::OsString;
use std::sync::Arc;

use althar_domain::{OsRandom, Random};
use althar_kit::clock::{Clock, SharedClock, SystemClock};
use althar_kit::machine::reading::read_pressure;
use althar_kit::machine::size::Size;
use althar_rt_place::connections::connectivity::Connectivity;
use althar_rt_place::worktrees::on_disk;
use althar_rt_workflow::busy::ReadsPressure;

use crate::reach::Accounts;
#[cfg(feature = "testing")]
use crate::testing::{
    TEST_CONTROL, is_faked,
    specs::pressure_in,
    stand::{MACHINE, Stand, StandError, machine_in},
};

/// Why there is no ground to start on.
#[derive(Debug, thiserror::Error)]
pub enum GroundError {
    /// The harness's start doesn't read.
    #[cfg(feature = "testing")]
    #[error(transparent)]
    Stand(#[from] StandError),
}

/// The clock and the randomness a runtime is started on.
pub struct Ground {
    /// What time it is, and every sleep of the runtime's.
    pub clock: SharedClock,
    /// What its ids are random by.
    pub random: Box<dyn Random + Send>,
    /// The computer it is on, as how many agents work at once is worked out from it.
    pub machine: Size,
    /// How that computer says how hard it works, as fewer agents start while it is short: none on a harness's, which is never
    /// the one running it.
    pub pressure: Option<ReadsPressure>,
    /// Whether it is online, as the app says.
    pub connectivity: Connectivity,
    /// Whether the person's Althar account is on, as the environment says, then the app.
    pub accounts: Accounts,
    /// What moves both, where a harness holds the runtime.
    #[cfg(feature = "testing")]
    pub stand: Option<Stand>,
}

impl Ground {
    /// The computer's own.
    pub fn computer() -> Self {
        Self {
            clock: SystemClock::shared(),
            random: Box::new(OsRandom),
            machine: Size::here(),
            pressure: Some(Arc::new(|| {
                Box::pin(on_disk(|| read_pressure(SystemClock.now_millis())))
            })),
            connectivity: Connectivity::default(),
            accounts: Accounts::default(),
            #[cfg(feature = "testing")]
            stand: None,
        }
    }

    /// The computer's own; or, in a build with the test hooks, what the environment says a harness holds it on, or the machine
    /// and the pressure an end-to-end spec names, never those of the computer running it.
    #[cfg_attr(not(feature = "testing"), allow(unused_variables))]
    pub fn read(variable: impl Fn(&str) -> Option<OsString>) -> Result<Self, GroundError> {
        #[cfg(feature = "testing")]
        if let Some(start) = variable(TEST_CONTROL).filter(|start| !start.is_empty()) {
            let machine = variable(MACHINE).map(|named| named.to_string_lossy().into_owned());
            return Ok(Ground {
                machine: machine_in(machine.as_deref()),
                ..Stand::of(&start.to_string_lossy())?
            });
        }
        #[cfg(feature = "testing")]
        {
            let text = |name: &str| variable(name).and_then(|value| value.into_string().ok());
            if is_faked(&text) {
                return Ok(Ground {
                    machine: machine_in(text(MACHINE).as_deref()),
                    pressure: pressure_in(text("ALTHAR_FAKE_PRESSURE").as_deref()),
                    ..Self::computer()
                });
            }
        }
        Ok(Self::computer())
    }
}
