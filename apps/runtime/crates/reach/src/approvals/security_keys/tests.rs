//! What a proof is taken for is the TypeScript's to say (`securityKeyVectors.test.ts`, packages/runtime/tests/api/clients).

use serde_json::Value;

use super::*;

const DEVICE: &str = "dev_33333333333333333333333333333333";
const WORKSPACE: &str = "home_11111111111111111111111111111111";

fn vectors() -> Value {
    serde_json::from_str(include_str!("../../../tests/vectors/securityKeys.json")).unwrap()
}

fn text<'a>(value: &'a Value, name: &str) -> &'a str {
    value[name].as_str().unwrap()
}

fn origin() -> Url {
    Url::parse("https://my-home.example:6771").unwrap()
}

fn identity(device_id: &str) -> ClientIdentity {
    ClientIdentity {
        workspace_id: WORKSPACE.to_owned(),
        actor_id: format!("act_{}", "2".repeat(32)),
        device_id: device_id.to_owned(),
        role: ClientRole::Socket,
        extra: Default::default(),
    }
}

fn action() -> Action {
    Action {
        command_id: format!("cmd_{}", "4".repeat(32)),
        attention_id: "ask_a".to_owned(),
        allow: true,
        reason: None,
        always: None,
    }
}

fn plain(title: &str) -> Shown {
    Shown {
        title: title.to_owned(),
        command: None,
        remembered: None,
        under: false,
    }
}

fn credential(device_id: &str, credential_id: &str) -> Credential {
    Credential {
        device_id: device_id.to_owned(),
        credential_id: credential_id.to_owned(),
        public_key: "a2V5".to_owned(),
    }
}

fn device(number: usize) -> String {
    format!("dev_{number:032x}")
}

/// Keys for this many devices.
fn keys_of(count: usize) -> SecurityKeys {
    let id = |number: usize| base64url(format!("key-{number}").as_bytes());
    let each = (0..count).map(|number| credential(&device(number), &id(number)));
    SecurityKeys::new(WORKSPACE, &origin(), each.collect()).unwrap()
}

fn base64url(bytes: &[u8]) -> String {
    crate::encoded::base64url(bytes)
}

#[test]
fn proofs_are_taken_as_the_typescript_takes_them() {
    let vectors = vectors();
    assert_eq!(
        text(&vectors, "origin"),
        origin().origin().ascii_serialization()
    );
    let mut taken = 0;
    for case in vectors["confirming"].as_array().unwrap() {
        let name = text(case, "name");
        let given = Credential {
            device_id: DEVICE.to_owned(),
            credential_id: text(case, "credentialId").to_owned(),
            public_key: text(case, "publicKey").to_owned(),
        };
        let keys = SecurityKeys::new(WORKSPACE, &origin(), vec![given]).unwrap();
        for (number, given) in case["proofs"].as_array().unwrap().iter().enumerate() {
            let code = keys.asks(&identity(DEVICE), action(), plain("Run it"), 0);
            let code = code.unwrap();
            keys.held().waiting.get_mut(&code).unwrap().challenge =
                text(given, "challenge").to_owned();
            let confirmed = keys.proved(&code, &given["proof"], 1).is_some();
            assert_eq!(
                json!(confirmed),
                case["confirmed"][number],
                "{name}, {number}"
            );
            taken += usize::from(confirmed);
            // Whatever came of it, it isn't confirmed again.
            assert!(keys.proved(&code, &given["proof"], 1).is_none(), "{name}");
            keys.held().waiting.clear();
        }
    }
    assert!(taken > 10, "{taken}");
}

#[test]
fn new_keys_are_taken_as_the_typescript_takes_them() {
    let mut taken = 0;
    for case in vectors()["registering"].as_array().unwrap() {
        let name = text(case, "name");
        let keys = SecurityKeys::new(WORKSPACE, &origin(), Vec::new()).unwrap();
        let code = keys.registers(&identity(DEVICE), "Desktop", 0).unwrap();
        keys.held().registering.get_mut(&code).unwrap().challenge =
            text(case, "challenge").to_owned();
        let made = keys.finished(&code, &case["proof"], 1);
        let made = made.map(|(_, manifest)| manifest["credentials"][0].clone());
        let made = made.map_or(
            Value::Null,
            |key| json!({ "credentialId": key["credentialId"], "publicKey": key["publicKey"] }),
        );
        assert_eq!(made, case["registered"], "{name}");
        taken += usize::from(!made.is_null());
        assert!(keys.finished(&code, &case["proof"], 1).is_none(), "{name}");
    }
    assert!(taken > 5, "{taken}");
}

#[test]
fn a_key_of_another_device_isnt_offered_again() {
    let vectors = vectors();
    let case = &vectors["registering"][0];
    let id = text(&case["registered"], "credentialId");
    for (installed, takes) in [(device(7), false), (DEVICE.to_owned(), true)] {
        let held = vec![credential(&installed, id)];
        let keys = SecurityKeys::new(WORKSPACE, &origin(), held).unwrap();
        let code = keys.registers(&identity(DEVICE), "Desktop", 0).unwrap();
        keys.held().registering.get_mut(&code).unwrap().challenge =
            text(case, "challenge").to_owned();
        let made = keys.finished(&code, &case["proof"], 1);
        assert_eq!(made.is_some(), takes);
        if let Some((_, manifest)) = made {
            assert_eq!(manifest["homeId"], WORKSPACE);
            assert_eq!(manifest["origin"], "https://my-home.example:6771");
            assert_eq!(manifest["credentials"][0]["deviceId"], DEVICE);
        }
    }
}

#[test]
fn keys_are_for_an_https_name_and_one_a_device() {
    let one = || credential(DEVICE, "a2V5");
    let at = |address: &str, keys| {
        SecurityKeys::new(WORKSPACE, &Url::parse(address).unwrap(), keys).is_some()
    };
    let home = "https://my-home.example";
    assert!(at(home, vec![one()]));
    for address in [
        "http://my-home.example",
        "https://127.0.0.1",
        "https://[::1]",
    ] {
        assert!(!at(address, vec![one()]), "{address}");
    }
    assert!(!at(home, vec![one(), one()]));
    assert!(!at(home, vec![one(), credential(&device(1), "a2V5")]));
    assert!(!at(home, vec![one(), credential(DEVICE, "a2V6")]));
    // Said another way than the one.
    let mut other = one();
    other.public_key = "AB".to_owned();
    assert!(!at(home, vec![other]));
}

#[test]
fn only_so_many_decisions_wait() {
    let keys = keys_of(17);
    let ask = |number: usize, now| {
        keys.asks(
            &identity(&device(number)),
            action(),
            plain("Run\u{202e} now"),
            now,
        )
    };
    let strange = ClientIdentity {
        workspace_id: format!("home_{}", "6".repeat(32)),
        ..identity(&device(0))
    };
    assert!(keys.asks(&strange, action(), plain("Run"), 0).is_none());
    let window = ClientIdentity {
        role: ClientRole::Window,
        ..identity(&device(0))
    };
    assert!(keys.asks(&window, action(), plain("Run"), 0).is_none());
    assert!(
        keys.asks(&identity(DEVICE), action(), plain("Run"), 0)
            .is_none()
    );
    let first = ask(0, 0).unwrap();
    assert_eq!(first.len(), 43);
    let (_, view) = keys.viewed(&first, 1).unwrap();
    assert_eq!(view["title"], "Run\\u{202e} now");
    assert_eq!(view["publicKey"]["timeout"], 89_999);
    assert_eq!(view["publicKey"]["rpId"], "my-home.example");
    for _ in 1..4 {
        ask(0, 0).unwrap();
    }
    assert!(ask(0, 0).is_none());
    for number in 1..16 {
        for _ in 0..4 {
            ask(number, 0).unwrap();
        }
    }
    assert!(ask(16, 0).is_none());
    assert!(keys.viewed(&first, 90_000).is_none());
    assert!(ask(0, 90_000).is_some());
}

#[test]
fn a_device_registers_one_key_at_a_time() {
    let keys = keys_of(0);
    let window = ClientIdentity {
        role: ClientRole::Window,
        ..identity(DEVICE)
    };
    assert!(keys.registers(&window, "This window", 0).is_none());
    let replaced = keys.registers(&identity(DEVICE), "Desktop", 0).unwrap();
    let current = keys.registers(&identity(DEVICE), "Desktop", 1).unwrap();
    assert!(keys.offered(&replaced, 1).is_none());
    assert!(keys.offered(&current, 300_000).is_some());
    assert!(keys.offered(&current, 300_001).is_none());
    for number in 1..32 {
        assert!(
            keys.registers(&identity(&device(number)), "One", 1)
                .is_some()
        );
    }
    assert!(keys.registers(&identity(&device(99)), "One", 1).is_none());
    assert!(
        keys.registers(&identity(&device(99)), "One", 300_001)
            .is_some()
    );
}

#[test]
fn an_answer_reads_as_the_contract_has_it() {
    let whole = json!({
        "commandId": format!("cmd_{}", "4".repeat(32)), "attentionId": "ask_a", "decision": "reject",
        "reason": "Not now", "always": "prefix", "more": 1,
    });
    let read = Action::read(&whole).unwrap();
    assert!(!read.allow && read.always == Some(Always::Prefix));
    for (name, value) in [
        ("commandId", json!("cmd_1")),
        ("attentionId", json!("")),
        ("attentionId", json!("a".repeat(129))),
        ("decision", json!("maybe")),
        ("reason", Value::Null),
        ("reason", json!("a".repeat(1001))),
        ("always", json!("ever")),
        ("always", Value::Null),
    ] {
        let mut other = whole.clone();
        other[name] = value;
        assert_eq!(Action::read(&other), None, "{name}");
    }
}
