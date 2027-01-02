//! The agents the person connects themselves (`agentCatalog.test.tsx`): a change shows from the press and an older read
//! never undoes it; one the workspace didn't keep goes back, with why; and what is under way is read again.

mod support;

use std::cell::RefCell;
use std::rc::Rc;

use althar_contract::{AcpConnection, AcpSavedConnectionState, ErrorCode};
use althar_window::features::settings::agent_catalog::AgentCatalogModel;
use althar_window::features::start::model::StartModel;
use serde_json::{Value, json};

use support::{Opened, opened};

fn connection(id: &str) -> Value {
    json!({
        "id": id, "name": "Kestrel", "command": "kestrel", "args": ["acp"], "env": {}, "mode": "default",
        "readerMode": "default", "modeOption": "mode", "modelOption": "model", "effortOption": null, "held": {},
        "registryId": null, "registryVersion": null,
    })
}

fn catalog(revision: u32, connections: Value) -> Value {
    json!({
        "items": [], "connections": connections, "refreshing": false, "problem": null, "revision": revision,
    })
}

fn saved(id: &str, state: &str) -> Value {
    json!({ "connection": connection(id), "state": state, "reason": null, "version": null })
}

/// The catalog on a workspace that says what `says` holds.
fn on(says: &Rc<RefCell<Value>>) -> (Opened, Rc<AgentCatalogModel>) {
    let on = opened();
    let read = says.clone();
    on.calls
        .answer("GetAgentCatalog", move |_| Ok(read.borrow().clone()));
    let start = StartModel::new(on.workspace.clone(), &on.scope, true, false);
    let model = AgentCatalogModel::new(start, &on.scope).unwrap();
    on.runtime.run();
    model.look();
    (on, model)
}

fn states(model: &AgentCatalogModel) -> Vec<(String, AcpSavedConnectionState)> {
    (model.connections().into_iter())
        .map(|one| (one.connection.id, one.state))
        .collect()
}

#[test]
fn holds_a_saved_command_until_a_read_at_its_revision() {
    let says = Rc::new(RefCell::new(catalog(1, json!([]))));
    let (on, model) = on(&says);
    on.calls.answer("SaveAcpConnection", |_| Ok(json!(3)));
    let closed = Rc::new(RefCell::new(false));
    let closes = closed.clone();
    let made: AcpConnection = serde_json::from_value(connection("k")).unwrap();
    model.save(made, move || *closes.borrow_mut() = true);
    assert!(model.saving());
    assert_eq!(
        states(&model),
        [("k".into(), AcpSavedConnectionState::Unchecked)]
    );
    on.runtime.run();
    model.look();
    // Kept at 3, while the workspace still reads at 1: it stays, and is read again.
    assert!(*closed.borrow() && !model.saving());
    assert_eq!(states(&model).len(), 1);
    *says.borrow_mut() = catalog(3, json!([saved("k", "ready")]));
    on.runtime.adjust(1_100);
    model.look();
    assert_eq!(
        states(&model),
        [("k".into(), AcpSavedConnectionState::Ready)]
    );
    // An older read that comes late undoes nothing.
    *says.borrow_mut() = catalog(2, json!([]));
    model.set_shown(true);
    model.refresh();
    on.runtime.run();
    model.look();
    assert_eq!(
        states(&model),
        [("k".into(), AcpSavedConnectionState::Ready)]
    );
}

#[test]
fn takes_one_out_at_once_and_puts_it_back_where_that_wasnt_kept() {
    let says = Rc::new(RefCell::new(catalog(1, json!([saved("k", "ready")]))));
    let (on, model) = on(&says);
    on.calls.refuse(
        "RemoveAcpConnection",
        ErrorCode::NotFound(Default::default()),
    );
    model.remove("k");
    assert!(states(&model).is_empty());
    on.runtime.run();
    assert_eq!(states(&model).len(), 1);
    assert!(model.error().is_some());
}

#[test]
fn shows_a_check_from_its_press_and_reads_again_while_it_goes_on() {
    let says = Rc::new(RefCell::new(catalog(1, json!([saved("k", "failed")]))));
    let (on, model) = on(&says);
    on.calls.answer("CheckAcpConnection", |_| Ok(json!(2)));
    model.check("k");
    assert_eq!(
        states(&model),
        [("k".into(), AcpSavedConnectionState::Checking)]
    );
    *says.borrow_mut() = catalog(2, json!([saved("k", "checking")]));
    on.runtime.run();
    model.look();
    let read = on.calls.made_of("GetAgentCatalog").len();
    on.runtime.adjust(1_100);
    assert_eq!(on.calls.made_of("GetAgentCatalog").len(), read + 1);
    *says.borrow_mut() = catalog(3, json!([saved("k", "ready")]));
    on.runtime.adjust(1_100);
    model.look();
    let read = on.calls.made_of("GetAgentCatalog").len();
    on.runtime.adjust(3_000);
    assert_eq!(on.calls.made_of("GetAgentCatalog").len(), read);
}

#[test]
fn a_command_being_saved_is_so_until_its_own_answer() {
    let says = Rc::new(RefCell::new(catalog(1, json!([saved("k", "ready")]))));
    let (on, model) = on(&says);
    on.calls.answer("SaveAcpConnection", |_| Ok(json!(3)));
    on.calls.answer("CheckAcpConnection", |_| Ok(json!(2)));
    on.calls.hold("SaveAcpConnection");
    model.check("k");
    let made: AcpConnection = serde_json::from_value(connection("j")).unwrap();
    model.save(made, || {});
    on.runtime.run();
    assert!(model.saving());
    assert!(on.calls.let_go("SaveAcpConnection"));
    on.runtime.run();
    assert!(!model.saving());
}
