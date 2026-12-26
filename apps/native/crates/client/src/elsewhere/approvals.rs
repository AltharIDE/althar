//! A workspace paired over HTTPS confirms with the person's security key, on a page it serves in their browser
//! (Electron's `withApprovalPage` in `main/workspaces/main.ts`, ADR-089): a key's setup, and each answer to a permission,
//! which is prepared with this device's proof and waits for what the person does there. One at a time for a workspace,
//! and given up as its connection goes.

use std::rc::Rc;

use althar_contract::transport::https::HttpsTarget;
use althar_contract::{AnswerPayload, ApiError};
use althar_words::words;
use futures_lite::future::{self, BoxedLocal};
use serde_json::{Value, json};

use super::cancel::Cancel;
use super::connections::Connections;
use super::ports::{ApprovalPage, Signer};
use crate::errors::Failed;

/// A permission's answer as the workspace's approval page takes it: what an older or newer payload adds is left out.
fn approval_of(answer: &AnswerPayload) -> Value {
    let mut action = json!({
        "commandId": answer.command_id, "attentionId": answer.attention_id, "decision": answer.decision,
    });
    if let Some(reason) = &answer.reason {
        action["reason"] = json!(reason);
    }
    if let Some(always) = &answer.always {
        action["always"] = json!(always);
    }
    action
}

fn failed(error: Box<ApiError>) -> String {
    Failed::of(error).words()
}

impl Connections {
    /// Sets a security key up for a workspace's permission answers, in the browser.
    pub fn enroll_approval_key(self: &Rc<Self>, id: &str) -> BoxedLocal<Result<(), String>> {
        let transports = self.options.transports.clone();
        self.approval(id, move |target, signer| {
            transports.enroll_approval_key(&target, signer)
        })
    }

    /// A permission's answer, confirmed in the browser: done once the person has.
    pub fn answer_permission(
        self: &Rc<Self>,
        id: &str,
        answer: &AnswerPayload,
    ) -> BoxedLocal<Result<(), String>> {
        let (transports, action) = (self.options.transports.clone(), approval_of(answer));
        self.approval(id, move |target, signer| {
            transports.approve_permission(&target, signer, action)
        })
    }

    fn approval(
        self: &Rc<Self>,
        id: &str,
        prepare: impl FnOnce(HttpsTarget, Signer) -> BoxedLocal<Result<ApprovalPage, Box<ApiError>>>
        + 'static,
    ) -> BoxedLocal<Result<(), String>> {
        let (this, id) = (self.clone(), id.to_owned());
        Box::pin(async move {
            let said = words().main.app.workspace_connections;
            let target = this.connected_https(&id).ok_or(said.open_paired)?;
            let abort = {
                let mut open = this.approvals.borrow_mut();
                if open.contains_key(&id) {
                    return Err(said.confirmation_open.to_owned());
                }
                let abort = Cancel::new();
                open.insert(id.clone(), abort.clone());
                abort
            };
            let confirming = async {
                let signer = this.options.keys.device(&id).await?;
                let page = prepare(target.clone(), signer).await.map_err(failed)?;
                if this.connected_https(&id).as_ref() != Some(&target) {
                    return Err(said.connection_changed.to_owned());
                }
                (this.options.open_page)(&page.url).await?;
                match page.wait {
                    Some(wait) => wait.await.map_err(failed),
                    None => Ok(()),
                }
            };
            let given_up = async {
                abort.cancelled().await;
                Err(said.connection_changed.to_owned())
            };
            let came = future::or(confirming, given_up).await;
            let mut open = this.approvals.borrow_mut();
            if open.get(&id).is_some_and(|now| now.same(&abort)) {
                open.remove(&id);
            }
            came
        })
    }

    /// Where a paired workspace is reached, while its connection is open.
    fn connected_https(&self, id: &str) -> Option<HttpsTarget> {
        let open = (self.options.workspaces.connected(id)).is_some_and(|link| link.is_open());
        let owner = (self.controller().owners_on(id).into_iter().next()).filter(|_| open)?;
        let on = self.controller().state(owner).current;
        on.workspace()?.https().cloned()
    }

    /// The workspace's connection went, or begins again: what waits in the browser for it is given up.
    pub(super) fn give_up_approval(&self, id: &str) {
        let open = self.approvals.borrow_mut().remove(id);
        if let Some(abort) = open {
            abort.cancel();
        }
    }
}
