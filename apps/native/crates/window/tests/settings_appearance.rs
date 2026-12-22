//! Where Althar shows in other apps (`edgePlace.test.tsx`): what the computer has says where, a choice shows from its
//! press, and one that couldn't be kept goes back to the last that was.

mod support;

use std::rc::Rc;

use althar_window::features::settings::edge_place::{EdgePlaceModel, Spot};
use althar_window::host::{EdgePlace, EdgeRoom, FakeHost, Platform};

use support::opened;

fn room(notch: bool, tray: bool) -> EdgeRoom {
    EdgeRoom { notch, tray }
}

#[test]
fn shows_wherever_the_system_has_room() {
    use EdgePlace::{Island, Menu};
    let spots = [
        (Platform::Mac, room(true, true), Island, Spot::Island),
        (Platform::Mac, room(true, true), Menu, Spot::MenuBesideNotch),
        (Platform::Mac, room(false, true), Island, Spot::MenuBar),
        (
            Platform::Windows,
            room(false, true),
            Island,
            Spot::WindowsTray,
        ),
        (Platform::Linux, room(false, true), Menu, Spot::LinuxTray),
        (
            Platform::Linux,
            room(false, false),
            Island,
            Spot::WindowOnly,
        ),
    ];
    for (platform, room, place, spot) in spots {
        assert_eq!(Spot::of(platform, room, place), spot);
        assert_eq!(spot.choosing(), platform == Platform::Mac && room.notch);
    }
}

#[test]
fn shows_a_choice_from_its_press_and_goes_back_where_it_wasnt_kept() {
    let on = opened();
    let host = FakeHost {
        platform: Platform::Mac,
        ..FakeHost::default()
    };
    host.edge.set(Some((room(true, true), EdgePlace::Island)));
    let (mut says, answers): (Vec<_>, Vec<_>) = (0..3).map(|_| async_channel::bounded(1)).unzip();
    *host.edge_kept.borrow_mut() = answers;
    let model = EdgePlaceModel::new(Rc::new(host.clone()), &on.scope);
    assert_eq!(model.spot(), Some(Spot::Island));

    model.choose(EdgePlace::Menu);
    assert_eq!(model.spot(), Some(Spot::MenuBesideNotch));
    // What the computer says while it is being kept is from before it.
    model.look();
    assert_eq!(model.spot(), Some(Spot::MenuBesideNotch));
    says.remove(0).try_send(true).unwrap();
    on.runtime.run();
    assert_eq!(
        (model.spot(), model.failed()),
        (Some(Spot::MenuBesideNotch), false)
    );

    // A choice already replaced fails quietly; the latest goes back to the last kept, and says so.
    model.choose(EdgePlace::Island);
    model.choose(EdgePlace::Island);
    says.remove(0).try_send(false).unwrap();
    on.runtime.run();
    assert_eq!((model.spot(), model.failed()), (Some(Spot::Island), false));
    says.remove(0).try_send(false).unwrap();
    on.runtime.run();
    assert_eq!(
        (model.spot(), model.failed()),
        (Some(Spot::MenuBesideNotch), true)
    );
}
