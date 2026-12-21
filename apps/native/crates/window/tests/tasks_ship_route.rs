//! Ship's route as the runtime says it and as the kit draws it: the same three lengths and four stops.
//!
//! Not ported: the two `useShipRoute` cases (a default shown at once, an older refusal ignored), which belong to the
//! settings' tasks feature.

use althar_contract::{ShipFar as Far, ShipRoute, ShipStop as Stop};
use althar_window::shared::tasks::{KitRoute, ShipFar, ShipStop, kit_route, kit_stop, route_of};

#[test]
fn preserves_the_selected_review_and_destination_through_the_runtime_and_kit_vocabulary() {
    for (far, kit) in [
        (Far::Push, ShipFar::Push),
        (Far::Ready, ShipFar::Ready),
        (Far::Merge, ShipFar::Merge),
    ] {
        for review in [true, false] {
            let route = ShipRoute {
                review,
                far,
                extra: Default::default(),
            };
            assert_eq!(kit_route(&route), KitRoute { review, far: kit });
            assert_eq!(route_of(KitRoute { review, far: kit }), route);
        }
    }
    for (stop, kit) in [
        (Stop::Review, ShipStop::Review),
        (Stop::Push, ShipStop::Push),
        (Stop::Ready, ShipStop::Ready),
        (Stop::Merge, ShipStop::Merge),
    ] {
        assert_eq!(kit_stop(stop), kit);
    }
}
