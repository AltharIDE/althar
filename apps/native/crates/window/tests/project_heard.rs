//! What a project's snapshot takes of what happens now, between two reads of it.

use althar_client::reads::{Place, Touching, touches};
use althar_contract::{CoordinatorSnapshot, HeardLiveLaneEvent, Launch};
use althar_window::shared::conversation::model::Head;
use serde_json::json;

fn launches_of(project_id: &str, launches: &[Launch]) -> HeardLiveLaneEvent {
    let said = json!({ "_tag": "Launches", "projectId": project_id, "launches": launches });
    serde_json::from_value(said).expect("what it runs")
}

#[test]
fn has_its_launches_as_they_are_said_and_no_other_projects() {
    let mut head = CoordinatorSnapshot::default();
    head.project.id = "proj_1".to_owned();
    let running = Launch {
        id: "run_1".to_owned(),
        url: Some("http://localhost:5173/".to_owned()),
        ..Launch::default()
    };
    let now = std::slice::from_ref(&running);
    let next = head
        .heard(&launches_of("proj_1", now))
        .expect("its own launches");
    assert_eq!(next.launches, now);
    assert!(head.heard(&launches_of("proj_2", now)).is_none());
}

#[test]
fn is_read_again_as_its_project_or_what_is_connected_moves() {
    let mut head = CoordinatorSnapshot::default();
    head.project.id = "proj_1".to_owned();
    let moves = |kind: &str, id: &str, project: Option<&str>| {
        let places = touches(&Touching::new(kind, id, None, project));
        places.iter().any(|place: &Place| head.stands_at(place))
    };
    assert!(moves("project", "proj_1", Some("proj_1")));
    assert!(moves("connection", "con_1", None));
    assert!(!moves("project", "proj_2", Some("proj_2")));
}
