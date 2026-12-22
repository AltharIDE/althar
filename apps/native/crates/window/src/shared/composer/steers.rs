//! Whether what the person sends while an agent works steers it, rather than waits its turn, as their setting has it
//! (`useSendMidTurn`): what a composer's Enter does, and what its field says.

use althar_client::Workspace;
use althar_client::reads::cache::Watch;
use althar_client::reads::keys;
use althar_contract::{AppSettings, AppSettingsSendMidTurn};

use crate::model::Scope;

pub struct Steers(Watch<AppSettings>);

impl Steers {
    pub fn new(workspace: &Workspace, scope: &Scope) -> Steers {
        let told = scope.clone();
        let reads = workspace.reads();
        Steers(reads.watch(&keys::settings(), false, move || told.changed()))
    }

    /// Its conversation shows, or no longer does.
    pub fn set_shown(&self, shown: bool) {
        self.0.set_shown(shown);
    }

    /// Whether it does now; not before the settings are read.
    pub fn now(&self) -> bool {
        (self.0.data())
            .is_some_and(|settings| settings.send_mid_turn == Some(AppSettingsSendMidTurn::Steer))
    }
}
