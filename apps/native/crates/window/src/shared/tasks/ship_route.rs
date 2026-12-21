//! Ship's route as the runtime says it and as the kit draws it (`shared/tasks/shipRoute.ts`): the same three lengths and
//! four stops, one in words, the other as the kit's vocabulary.

use althar_contract::{ShipFar as Far, ShipRoute as Route, ShipStop as Stop};

/// How far a Ship goes, as the kit says it.
// kit: foundations/ShipFar once althar_kit is a dependency of the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShipFar {
    Push,
    Ready,
    Merge,
}

/// A stop on a Ship's route, as the kit says it.
// kit: foundations/ShipStop once althar_kit is a dependency of the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShipStop {
    Review,
    Push,
    Ready,
    Merge,
}

/// A route as the kit draws it (`ShipRoute` of `@althar/ui/outputs`).
// kit: outputs/ShipRoute once ported.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KitRoute {
    pub review: bool,
    pub far: ShipFar,
}

pub fn kit_far(far: Far) -> ShipFar {
    match far {
        Far::Push => ShipFar::Push,
        Far::Ready => ShipFar::Ready,
        Far::Merge => ShipFar::Merge,
    }
}

pub fn far_of(far: ShipFar) -> Far {
    match far {
        ShipFar::Push => Far::Push,
        ShipFar::Ready => Far::Ready,
        ShipFar::Merge => Far::Merge,
    }
}

pub fn kit_route(route: &Route) -> KitRoute {
    KitRoute {
        review: route.review,
        far: kit_far(route.far),
    }
}

pub fn route_of(route: KitRoute) -> Route {
    Route {
        review: route.review,
        far: far_of(route.far),
        extra: Default::default(),
    }
}

pub fn kit_stop(stop: Stop) -> ShipStop {
    match stop {
        Stop::Review => ShipStop::Review,
        Stop::Push => ShipStop::Push,
        Stop::Ready => ShipStop::Ready,
        Stop::Merge => ShipStop::Merge,
    }
}
