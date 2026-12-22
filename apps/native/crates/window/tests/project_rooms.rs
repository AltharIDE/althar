//! What a link into a project opens it on.

use althar_window::features::project::rooms::Room;

#[test]
fn an_address_names_each_room_and_no_other() {
    for room in Room::ALL {
        assert_eq!(Room::named(room.as_str()), Some(room));
    }
    assert_eq!(Room::named("kitchen"), None);
}
