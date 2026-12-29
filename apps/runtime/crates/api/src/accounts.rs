//! An agent's accounts, of the `accounts` area (packages/runtime/src/api/accounts.ts): adding, naming, ordering, signing in
//! and out, and removing them; what their plans have left; and the warning that a sign-in ends.

use althar_agents::registry::SignInWay;
use althar_rt_place::agents::accounts::ending::Stage;
use althar_rt_place::agents::accounts::signing_in::Stands;
use althar_rt_place::agents::accounts::{Accounts, Add};
use althar_rt_place::projects::grants::GrantKind;
use althar_rt_store::ActError;
use althar_wire::generated::{
    AccountSignInState, AccountSignInStateBrowser, AccountSignInStateDevice,
    AccountSignInStateDone, AccountSignInStateFailed, AccountStatus, AddAccountPayload,
    AgentStatusWay, CancelAccountSignInPayload, DismissSignInEndingPayload, FindAccountsPayload,
    FindAccountsSuccess, FoundAccount, GetAccountSignInPayload, GetPlanUsagePayload,
    OrderAccountsPayload, PasteAccountSignInCodePayload, PlanUsage, RemoveAccountPayload,
    RenameAccountPayload, SignInAccountPayload, SignInAccountSuccess, SignInEndingStage,
    SignOutAccountPayload, StartAccountSignInPayload, StartAccountSignInSuccess,
};
use althar_wire::server::Answered;

use crate::Asked;
use crate::commanded::Commanded;
use crate::errors::act_failed;

/// The accounts as a command changes them: what it writes names who asked and the command.
fn accounts<P>(asked: &Commanded<P>) -> Accounts {
    asked.services.agents.accounts.caused(asked.cause())
}

/// `AddAccount`.
pub async fn add_account(asked: Commanded<AddAccountPayload>) -> Answered<AccountStatus> {
    let failed = asked.failed();
    let added = async {
        let given = &asked.payload;
        let folder = match &given.grant {
            Some(grant) => Some(asked.services.folders.grants.path(grant).await?),
            None => None,
        };
        let add = Add {
            agent_id: given.agent_id.clone(),
            name: given.name.clone(),
            folder,
        };
        let account = accounts(&asked).add(add).await?;
        Ok(asked.services.agents.account_status(&account, true).await)
    };
    added.await.map_err(failed)
}

/// `RenameAccount`.
pub async fn rename_account(asked: Commanded<RenameAccountPayload>) -> Answered<()> {
    let given = &asked.payload;
    let accounts = accounts(&asked);
    let renamed = accounts.rename(&given.account_id, &given.name).await;
    renamed.map_err(asked.failed())
}

/// `RemoveAccount`: removed, it offers its agent's models no more.
pub async fn remove_account(asked: Commanded<RemoveAccountPayload>) -> Answered<()> {
    let given = &asked.payload;
    let accounts = accounts(&asked);
    let removed = accounts.remove(&given.account_id, given.anyway == Some(true));
    removed.await.map_err(asked.failed())?;
    asked
        .services
        .agents
        .models
        .forget_account(&given.account_id);
    Ok(())
}

/// `SignOutAccount`.
pub async fn sign_out_account(asked: Commanded<SignOutAccountPayload>) -> Answered<()> {
    let agents = &asked.services.agents;
    let account_id = &asked.payload.account_id;
    let signed_out = async {
        accounts(&asked).sign_out(account_id).await?;
        // Signed out, it offers its agent's models no more, and every screen says so: checked again, its plan with it.
        agents.models.forget_account(account_id);
        let account = agents.accounts.get(account_id).await?;
        agents.sign_ins.account(&account, true).await;
        agents.plan_usage.retell().await;
        Ok(())
    };
    signed_out.await.map_err(asked.failed())
}

/// `OrderAccounts`.
pub async fn order_accounts(asked: Commanded<OrderAccountsPayload>) -> Answered<()> {
    let given = &asked.payload;
    let accounts = accounts(&asked);
    let ordered = accounts.order(&given.agent_id, given.account_ids.clone());
    ordered.await.map_err(asked.failed())
}

/// `FindAccounts`: those other tools keep here, each folder granted to be added.
pub async fn find_accounts(
    (services, caller, payload): Asked<FindAccountsPayload>,
) -> Answered<FindAccountsSuccess> {
    let looked = async {
        let mut found = Vec::new();
        for place in services.agents.accounts.found(&payload.agent_id).await? {
            let grant = services
                .folders
                .grants
                .allow(&place.path, GrantKind::Chosen);
            found.push(FoundAccount {
                grant: grant.await?,
                name: place.name,
                path: place.path,
                tool: place.tool,
                extra: Default::default(),
            });
        }
        Ok::<_, ActError>(found)
    };
    let found = looked.await.map_err(act_failed(caller.rules.tag))?;
    Ok(FindAccountsSuccess {
        found,
        extra: Default::default(),
    })
}

/// `SignInAccount`: the line that signs it in, opened where the app can, in Terminal; elsewhere the person runs it.
pub async fn sign_in_account(
    asked: Commanded<SignInAccountPayload>,
) -> Answered<SignInAccountSuccess> {
    let agents = &asked.services.agents;
    let account_id = &asked.payload.account_id;
    let host = asked.payload.host.as_deref();
    let line = async {
        // The agent whose models a sign-in to another host has asked afresh, read before it signs in, as an account removed
        // meanwhile leaves nothing to forget once it has.
        let hosted = match host {
            Some(_) => Some(agents.accounts.get(account_id).await?.agent_id),
            None => None,
        };
        let line = accounts(&asked).login(account_id, host).await?;
        match hosted {
            // Signed in to another host, it is another sign-in, whose models are asked afresh.
            Some(agent_id) => agents.models.forget(&agent_id),
            // Signed in again in Terminal, it may be someone else's sign-in, offered other models: asked afresh, and again as
            // its sign-in is checked for a while, as Althar can't see the sign-in end there.
            None => agents.models.signing_in(account_id),
        }
        Ok(line)
    };
    let line = line.await.map_err(asked.failed())?;
    let opened = match &asked.services.open_terminal {
        Some(open) => open(line.clone()).await,
        None => false,
    };
    Ok(SignInAccountSuccess {
        line,
        opened,
        extra: Default::default(),
    })
}

fn state_view(stands: Stands) -> AccountSignInState {
    match stands {
        Stands::Starting => AccountSignInState::Starting(Default::default()),
        Stands::Browser {
            link,
            paste,
            refused,
        } => AccountSignInState::Browser(AccountSignInStateBrowser {
            link,
            paste,
            refused,
            ..Default::default()
        }),
        Stands::Device {
            code,
            page,
            expires_at,
        } => AccountSignInState::Device(AccountSignInStateDevice {
            code,
            page,
            expires_at,
            ..Default::default()
        }),
        Stands::Done { who, plan } => AccountSignInState::Done(AccountSignInStateDone {
            who,
            plan,
            ..Default::default()
        }),
        Stands::Failed(message) => AccountSignInState::Failed(AccountSignInStateFailed {
            message,
            ..Default::default()
        }),
    }
}

/// `StartAccountSignIn`.
pub async fn start_account_sign_in(
    asked: Commanded<StartAccountSignInPayload>,
) -> Answered<StartAccountSignInSuccess> {
    let given = &asked.payload;
    let way = match given.way {
        AgentStatusWay::Browser => SignInWay::Browser,
        AgentStatusWay::Device => SignInWay::Device,
    };
    let signing_in = &asked.services.agents.signing_in;
    let started = signing_in.start(&given.account_id, way, given.host.as_deref());
    let (flow_id, stands) = started.await.map_err(asked.failed())?;
    Ok(StartAccountSignInSuccess {
        flow_id,
        state: state_view(stands),
        extra: Default::default(),
    })
}

/// `GetAccountSignIn`.
pub async fn get_account_sign_in(
    (services, _, payload): Asked<GetAccountSignInPayload>,
) -> Answered<AccountSignInState> {
    Ok(state_view(services.agents.signing_in.get(&payload.flow_id)))
}

/// `PasteAccountSignInCode`.
pub async fn paste_account_sign_in_code(
    asked: Commanded<PasteAccountSignInCodePayload>,
) -> Answered<()> {
    let given = &asked.payload;
    let signing_in = &asked.services.agents.signing_in;
    signing_in.paste(&given.flow_id, &given.code);
    Ok(())
}

/// `CancelAccountSignIn`.
pub async fn cancel_account_sign_in(asked: Commanded<CancelAccountSignInPayload>) -> Answered<()> {
    asked
        .services
        .agents
        .signing_in
        .cancel(&asked.payload.flow_id);
    Ok(())
}

/// `GetPlanUsage`.
pub async fn get_plan_usage(
    (services, caller, payload): Asked<GetPlanUsagePayload>,
) -> Answered<PlanUsage> {
    let now = services
        .agents
        .plan_usage
        .now(payload.refresh == Some(true));
    now.await.map_err(act_failed(caller.rules.tag))
}

/// `DismissSignInEnding`.
pub async fn dismiss_sign_in_ending(asked: Commanded<DismissSignInEndingPayload>) -> Answered<()> {
    let given = &asked.payload;
    let stage = match given.stage {
        SignInEndingStage::Soon => Stage::Soon,
        SignInEndingStage::Last => Stage::Last,
        SignInEndingStage::Ended => Stage::Ended,
    };
    let plan_usage = &asked.services.agents.plan_usage;
    let dismissed = plan_usage.dismiss(&given.account_id, &given.ends_at, stage);
    dismissed.await.map_err(asked.failed())
}
