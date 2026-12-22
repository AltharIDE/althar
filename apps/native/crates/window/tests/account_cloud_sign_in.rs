//! Signing in to the person's Althar account by a code (`useCloudSignIn`): the sign-in on show is the one asked after.

mod support;

use std::cell::Cell;

use althar_window::shared::account::cloud_sign_in::CloudSignIn;
use serde_json::json;

use support::opened;

#[test]
fn signing_in_again_while_a_code_shows_asks_after_the_new_sign_in() {
    let opened = opened();
    let code = json!({
        "state": "code",
        "code": "ABCD-1234",
        "page": "althar.test/code",
        "link": "https://althar.test/code",
        "expiresAt": "2099-01-01T00:00:00.000Z",
    });
    let (started, shown) = (Cell::new(0), code.clone());
    opened.calls.answer("StartCloudSignIn", move |_| {
        started.set(started.get() + 1);
        Ok(json!({ "flowId": format!("flow_{}", started.get()), "state": shown }))
    });
    opened
        .calls
        .answer("GetCloudSignIn", move |_| Ok(code.clone()));
    opened.calls.accept("CancelCloudSignIn");
    let sign_in = CloudSignIn::new(opened.workspace.clone(), &opened.scope, false);

    sign_in.sign_in();
    opened.runtime.run();
    opened.runtime.adjust(1_500);
    // Again, before the first one's next round.
    sign_in.sign_in();
    opened.runtime.run();
    let before = opened.calls.made_of("GetCloudSignIn").len();
    assert_eq!(before, 1);
    for _ in 0..3 {
        opened.runtime.adjust(1_000);
    }
    let asked: Vec<_> = opened.calls.made_of("GetCloudSignIn")[before..]
        .iter()
        .map(|asked| asked["flowId"].clone())
        .collect();
    assert_eq!(asked, ["flow_2", "flow_2", "flow_2"]);
}
