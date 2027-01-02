//! Pairing a workspace by its code (Electron's `main/workspaces/main.ts`, the controller's `pair`): the code read and
//! checked, a key made for it and sealed before anything is sent, so a lost answer retries with the same key, the
//! code exchanged for this device's place on the workspace, and the workspace saved by the key's id. Neither the code
//! nor the key ever reaches a window.

use std::rc::Rc;

use althar_contract::transport::https::decode_pairing_code;
use althar_contract::transport::pairing::pairing_hash;
use althar_words::words;
use futures_lite::FutureExt as _;

use super::controller::Pair;
use super::model::{Reach, RemoteWorkspace};
use super::ports::{Keys, Transports};
use super::store::saved_workspace;
use crate::errors::Failed;

/// What pairing needs: where keys are kept, what reaches the workspace, the saved ids a key may not be let go for, this
/// computer's name as the workspace will list the device, and now, in milliseconds since the epoch.
pub struct Pairing {
    pub keys: Rc<dyn Keys>,
    pub transports: Rc<dyn Transports>,
    pub used: Rc<dyn Fn() -> Result<Vec<String>, String>>,
    pub computer_name: String,
    pub now: Rc<dyn Fn() -> i64>,
}

/// The controller's way of pairing, made of what it needs.
pub fn pairer(pairing: Pairing) -> Pair {
    let pairing = Rc::new(pairing);
    Rc::new(move |value: String, name: String, cancel| {
        let pairing = pairing.clone();
        Box::pin(async move {
            let said = words().main.app.workspace_connections;
            let code =
                decode_pairing_code(value.trim()).map_err(|error| Failed::of(error).words())?;
            if code.expires_at <= (pairing.now)() {
                return Err(said.code_expired.to_owned());
            }
            let used = (pairing.used)()?;
            if cancel.is_cancelled() {
                return Err(said.pairing_cancelled.to_owned());
            }
            let pending = pairing
                .keys
                .pending(&pairing_hash(&code), code.expires_at, used)
                .await?;
            let exchanging = pairing.transports.pair(
                &code,
                &pending.public_key,
                pending.signer.clone(),
                &pairing.computer_name,
            );
            let target = async { exchanging.await.map_err(|error| Failed::of(error).words()) }
                .or(async {
                    cancel.cancelled().await;
                    Err(said.pairing_cancelled.to_owned())
                })
                .await?;
            saved_workspace(&RemoteWorkspace {
                id: pending.id,
                name,
                workspace_id: code.workspace_id,
                reach: Reach::Https { https: target },
            })
        })
    })
}
