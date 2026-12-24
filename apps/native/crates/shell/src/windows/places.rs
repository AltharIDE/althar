//! Which of Althar's windows take turns in one place (apps/desktop/src/main/windows/windowPlaces.ts): a workspace the
//! person moves to another doesn't open a window beside the first. The workspace's own window takes its place and the
//! one it replaced is parked, still connected, its tabs and drafts as they were, until the person comes back to it. A
//! place is the windows that take turns in it, one shown at a time; closing the one shown closes them all.
//!
//! This is the bookkeeping alone: the window shown, those parked behind it, and those coming (opened there, not drawn
//! yet), which take the place once they have, where no later pick overtook them. `takePlace` of the Electron app, which
//! copies bounds, maximizes and leaves full screen, has no counterpart: the native app has one OS window per place that draws
//! whichever window is shown (`althar_window::views::Frame`, since GPUI can't hide, show or move an OS window once it is
//! open), so taking a place is the Frame showing another view, with no bounds to copy or full screen to leave.

/// The windows that share a place.
struct Place<W> {
    /// The windows in it, in the order each was last shown there.
    windows: Vec<W>,
    /// The window coming that the place waits on, the person's latest pick there: none once another was shown.
    next: Option<W>,
}

/// Which windows share a place, and how each stands there: the one shown; those parked behind it; and those coming,
/// opened there and not drawn yet, which take the place once they have, where none was picked there after them.
pub struct WindowPlaces<W> {
    places: Vec<Place<W>>,
    /// Each window's place, as an index in `places`.
    place_of: Vec<(W, usize)>,
    parked: Vec<W>,
    coming: Vec<W>,
}

impl<W> Default for WindowPlaces<W> {
    fn default() -> Self {
        WindowPlaces {
            places: Vec::new(),
            place_of: Vec::new(),
            parked: Vec::new(),
            coming: Vec::new(),
        }
    }
}

/// Adds to a set kept as a list: a window already in it keeps its spot.
fn insert<W: PartialEq>(set: &mut Vec<W>, window: W) {
    if !set.contains(&window) {
        set.push(window);
    }
}

/// Takes out of a set kept as a list; whether it was there.
fn remove<W: PartialEq>(set: &mut Vec<W>, window: &W) -> bool {
    match set.iter().position(|one| one == window) {
        Some(at) => {
            set.remove(at);
            true
        }
        None => false,
    }
}

impl<W: Clone + PartialEq> WindowPlaces<W> {
    /// No window in any place yet.
    pub fn new() -> Self {
        Self::default()
    }

    fn place_index(&self, window: &W) -> Option<usize> {
        self.place_of
            .iter()
            .find(|(one, _)| one == window)
            .map(|(_, at)| *at)
    }

    fn leave(&mut self, window: &W) {
        let Some(at) = self.place_index(window) else {
            return;
        };
        if let Some(place) = self.places.get_mut(at) {
            remove(&mut place.windows, window);
            if place.next.as_ref() == Some(window) {
                place.next = None;
            }
        }
        self.place_of.retain(|(one, _)| one != window);
    }

    /// Puts a window in `beside`'s place, or one of its own: last in its order, or (`first`) first, as one never shown
    /// there.
    fn join(&mut self, window: &W, beside: Option<&W>, first: bool) -> usize {
        self.leave(window);
        let found = beside.and_then(|one| self.place_index(one));
        let at = match found {
            Some(at) => at,
            None => {
                let mut windows = Vec::new();
                if let Some(one) = beside {
                    windows.push(one.clone());
                }
                self.places.push(Place {
                    windows,
                    next: None,
                });
                let at = self.places.len() - 1;
                if let Some(one) = beside {
                    self.place_of.retain(|(other, _)| other != one);
                    self.place_of.push((one.clone(), at));
                }
                at
            }
        };
        if let Some(place) = self.places.get_mut(at) {
            let rest = if first {
                std::mem::take(&mut place.windows)
            } else {
                Vec::new()
            };
            insert(&mut place.windows, window.clone());
            for one in rest {
                insert(&mut place.windows, one);
            }
        }
        self.place_of.push((window.clone(), at));
        at
    }

    fn shown_in(&self, place: Option<usize>, but: &W) -> Option<W> {
        let place = self.places.get(place?)?;
        place
            .windows
            .iter()
            .find(|one| *one != but && self.is_shown(one))
            .cloned()
    }

    /// A window of its own place, or (`beside`) one coming in another's, the latest pick there, until it has drawn.
    pub fn add(&mut self, window: &W, beside: Option<&W>) {
        let at = self.join(window, beside, true);
        if beside.is_none() {
            return;
        }
        insert(&mut self.coming, window.clone());
        if let Some(place) = self.places.get_mut(at) {
            place.next = Some(window.clone());
        }
    }

    /// A window coming, asked for again: the latest pick in the place `from` is in, or its own where none is said.
    pub fn ask(&mut self, window: &W, from: Option<&W>) {
        if !self.coming.contains(window) {
            return;
        }
        let at = match from {
            Some(one) if one != window => Some(self.join(window, Some(one), true)),
            _ => self.place_index(window),
        };
        if let Some(place) = at.and_then(|at| self.places.get_mut(at)) {
            place.next = Some(window.clone());
        }
    }

    /// A window coming has drawn. Where it's still the latest pick in its place, the window shown there, whose place it
    /// takes; where a later pick overtook it, it's parked behind that, drawn and connected; none in a place alone.
    pub fn ready(&mut self, window: &W) -> Option<W> {
        if !remove(&mut self.coming, window) {
            return None;
        }
        let at = self.place_index(window);
        let shown = self.shown_in(at, window);
        if let Some(place) = at.and_then(|at| self.places.get_mut(at))
            && place.next.as_ref() == Some(window)
        {
            place.next = None;
            return shown;
        }
        if shown.is_some() {
            insert(&mut self.parked, window.clone());
        }
        None
    }

    /// It has the place it shares, shown: the one shown there before is parked, and a window coming there is overtaken.
    pub fn shown(&mut self, window: &W, from: Option<&W>) {
        if let Some(one) = from
            && one != window
        {
            self.join(window, Some(one), false);
            insert(&mut self.parked, one.clone());
        }
        remove(&mut self.parked, window);
        remove(&mut self.coming, window);
        let Some(at) = self.place_index(window) else {
            return;
        };
        if let Some(place) = self.places.get_mut(at) {
            place.next = None;
            // Last shown, last in its place's order.
            remove(&mut place.windows, window);
            place.windows.push(window.clone());
        }
    }

    /// The person's latest pick from a window kept it where it is, or brought forward a window shown elsewhere: the
    /// window coming in its place is overtaken, and waits parked once drawn.
    pub fn overtake(&mut self, window: &W) {
        if let Some(place) = self
            .place_index(window)
            .and_then(|at| self.places.get_mut(at))
        {
            place.next = None;
        }
    }

    /// It goes to a place of its own, as a workspace opened in a window apart does: shown there, or once it has drawn.
    pub fn apart(&mut self, window: &W) {
        self.join(window, None, false);
        remove(&mut self.parked, window);
        remove(&mut self.coming, window);
    }

    /// Parked behind the window shown in its place.
    pub fn is_parked(&self, window: &W) -> bool {
        self.parked.contains(window)
    }

    /// Opened beside another and not drawn yet.
    pub fn is_coming(&self, window: &W) -> bool {
        self.coming.contains(window)
    }

    /// Neither parked nor coming: the window shown in its place.
    pub fn is_shown(&self, window: &W) -> bool {
        !self.is_parked(window) && !self.is_coming(window)
    }

    /// The window parked behind one, shown there most lately: what going back from it shows.
    pub fn behind(&self, window: &W) -> Option<W> {
        let place = self.places.get(self.place_index(window)?)?;
        place
            .windows
            .iter()
            .rev()
            .find(|one| *one != window && self.is_parked(one))
            .cloned()
    }

    /// The window shown in the place `window` is parked or coming in, where there is one.
    pub fn shown_by(&self, window: &W) -> Option<W> {
        self.shown_in(self.place_index(window), window)
    }

    /// Whether two windows share a place.
    pub fn together(&self, one: &W, other: &W) -> bool {
        self.place_index(one)
            .and_then(|at| self.places.get(at))
            .is_some_and(|place| place.windows.contains(other))
    }

    /// It closed. Where it was the one shown, the windows parked or coming behind it are said, for them to close with
    /// it: the window the person closed was all of them.
    pub fn gone(&mut self, window: &W) -> Vec<W> {
        let at = self.place_index(window);
        let was_shown = at.is_some() && self.is_shown(window);
        let others: Vec<W> = at
            .and_then(|at| self.places.get(at))
            .map(|place| {
                place
                    .windows
                    .iter()
                    .filter(|one| *one != window)
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        self.leave(window);
        remove(&mut self.parked, window);
        remove(&mut self.coming, window);
        if was_shown { others } else { Vec::new() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOCAL: &str = "local";
    const STUDIO: &str = "studio";
    const CLOUD: &str = "cloud";
    const APART: &str = "apart";

    fn places() -> WindowPlaces<&'static str> {
        WindowPlaces::new()
    }

    #[test]
    fn has_a_window_opened_beside_another_coming_neither_shown_nor_parked_until_it_has_drawn_and_takes_the_place()
     {
        let mut places = places();
        places.add(&LOCAL, None);
        places.add(&STUDIO, Some(&LOCAL));
        assert!(places.is_coming(&STUDIO));
        assert!(!places.is_parked(&STUDIO));
        assert!(!places.is_shown(&STUDIO));
        assert!(places.is_shown(&LOCAL));
        assert_eq!(places.shown_by(&STUDIO), Some(LOCAL));
        assert_eq!(places.behind(&LOCAL), None);
        assert_eq!(places.ready(&STUDIO), Some(LOCAL));
        places.shown(&STUDIO, Some(&LOCAL));
        assert!(places.is_shown(&STUDIO));
        assert!(places.is_parked(&LOCAL));
        assert_eq!(places.shown_by(&LOCAL), Some(STUDIO));
        assert!(places.together(&LOCAL, &STUDIO));
    }

    #[test]
    fn still_has_a_window_picked_again_as_it_draws_take_the_place_once_drawn() {
        let mut places = places();
        places.add(&LOCAL, None);
        places.add(&STUDIO, Some(&LOCAL));
        places.ask(&STUDIO, Some(&LOCAL));
        assert!(places.is_coming(&STUDIO));
        assert_eq!(places.ready(&STUDIO), Some(LOCAL));
    }

    #[test]
    fn parks_a_window_still_drawing_once_drawn_where_a_later_pick_overtook_it_the_later_taking_the_place()
     {
        let mut places = places();
        places.add(&LOCAL, None);
        places.add(&STUDIO, Some(&LOCAL));
        places.add(&CLOUD, Some(&LOCAL));
        assert_eq!(places.ready(&STUDIO), None);
        assert!(places.is_parked(&STUDIO));
        assert_eq!(places.ready(&CLOUD), Some(LOCAL));
        places.shown(&CLOUD, Some(&LOCAL));
        // Back from the cloud goes to This Mac, where the person was, not studio, which they never saw.
        assert_eq!(places.behind(&CLOUD), Some(LOCAL));
    }

    #[test]
    fn parks_a_window_overtaken_that_draws_after_the_later_pick_has_taken_the_place() {
        let mut places = places();
        places.add(&LOCAL, None);
        places.add(&STUDIO, Some(&LOCAL));
        places.add(&CLOUD, Some(&LOCAL));
        assert_eq!(places.ready(&CLOUD), Some(LOCAL));
        places.shown(&CLOUD, Some(&LOCAL));
        assert_eq!(places.ready(&STUDIO), None);
        assert!(places.is_parked(&STUDIO));
        assert_eq!(places.shown_by(&STUDIO), Some(CLOUD));
        assert_eq!(places.behind(&CLOUD), Some(LOCAL));
    }

    #[test]
    fn parks_a_window_still_drawing_once_drawn_where_the_person_went_to_a_parked_one_first() {
        let mut places = places();
        places.add(&LOCAL, None);
        places.add(&CLOUD, Some(&LOCAL));
        places.ready(&CLOUD);
        places.shown(&CLOUD, Some(&LOCAL));
        places.shown(&LOCAL, Some(&CLOUD));
        places.add(&STUDIO, Some(&LOCAL));
        places.shown(&CLOUD, Some(&LOCAL));
        assert_eq!(places.ready(&STUDIO), None);
        assert!(places.is_parked(&STUDIO));
        assert_eq!(places.shown_by(&STUDIO), Some(CLOUD));
    }

    #[test]
    fn parks_a_window_still_drawing_once_drawn_where_a_later_pick_brought_forward_a_window_shown_elsewhere()
     {
        let mut places = places();
        places.add(&LOCAL, None);
        places.add(&CLOUD, None);
        places.add(&STUDIO, Some(&LOCAL));
        // The person picks the cloud, shown beside: This Mac's window stays as it is, and studio waits behind it.
        places.overtake(&LOCAL);
        assert_eq!(places.ready(&STUDIO), None);
        assert!(places.is_parked(&STUDIO));
        assert!(places.is_shown(&LOCAL));
        assert_eq!(places.shown_by(&STUDIO), Some(LOCAL));
        // Picked again later, from its menu, it comes out from behind as any parked window does.
        assert_eq!(places.behind(&LOCAL), Some(STUDIO));
    }

    #[test]
    fn has_a_window_still_drawing_that_was_asked_for_apart_show_on_its_own_once_drawn() {
        let mut places = places();
        places.add(&LOCAL, None);
        places.add(&STUDIO, Some(&LOCAL));
        places.apart(&STUDIO);
        assert!(!places.is_coming(&STUDIO));
        assert_eq!(places.ready(&STUDIO), None);
        assert!(places.is_shown(&STUDIO));
        assert!(!places.together(&LOCAL, &STUDIO));
    }

    #[test]
    fn has_a_window_still_drawing_asked_for_from_another_window_take_that_ones_place_instead() {
        let mut places = places();
        places.add(&LOCAL, None);
        places.add(&STUDIO, Some(&LOCAL));
        places.add(&APART, None);
        places.ask(&STUDIO, Some(&APART));
        assert!(!places.together(&STUDIO, &LOCAL));
        assert_eq!(places.ready(&STUDIO), Some(APART));
    }

    #[test]
    fn closes_a_window_still_drawing_with_the_window_shown_in_its_place() {
        let mut places = places();
        places.add(&LOCAL, None);
        places.add(&STUDIO, Some(&LOCAL));
        assert_eq!(places.gone(&STUDIO), Vec::<&str>::new());
        places.add(&STUDIO, Some(&LOCAL));
        assert_eq!(places.gone(&LOCAL), vec![STUDIO]);
    }

    #[test]
    fn asks_nothing_of_a_window_that_isnt_coming() {
        let mut places = places();
        places.add(&LOCAL, None);
        places.add(&APART, None);
        places.ask(&APART, Some(&LOCAL));
        assert!(!places.together(&APART, &LOCAL));
        assert_eq!(places.ready(&APART), None);
        assert!(places.is_shown(&APART));
    }

    #[test]
    fn moves_a_window_parked_in_one_place_to_another_its_asked_into() {
        let mut places = places();
        places.add(&LOCAL, None);
        places.add(&STUDIO, Some(&LOCAL));
        places.shown(&STUDIO, Some(&LOCAL));
        // Another window on the screen, apart: the person asks for This Mac there.
        places.add(&CLOUD, None);
        places.shown(&LOCAL, Some(&CLOUD));
        assert!(places.together(&LOCAL, &CLOUD));
        assert!(!places.together(&LOCAL, &STUDIO));
        assert!(places.is_parked(&CLOUD));
        assert_eq!(places.shown_by(&CLOUD), Some(LOCAL));
        // What it left still has its own window shown.
        assert!(!places.is_parked(&STUDIO));
    }

    #[test]
    fn says_the_windows_parked_behind_one_the_person_closed_which_go_with_it_and_none_for_a_parked_one_that_closed()
     {
        let mut places = places();
        places.add(&LOCAL, None);
        places.add(&STUDIO, Some(&LOCAL));
        places.shown(&STUDIO, Some(&LOCAL));
        places.add(&CLOUD, Some(&STUDIO));
        places.shown(&CLOUD, Some(&STUDIO));
        assert_eq!(places.gone(&STUDIO), Vec::<&str>::new());
        assert_eq!(places.gone(&CLOUD), vec![LOCAL]);
        assert!(places.is_parked(&LOCAL));
        assert_eq!(places.gone(&LOCAL), Vec::<&str>::new());
    }

    #[test]
    fn takes_a_window_out_to_a_place_of_its_own_shown_as_one_opened_apart() {
        let mut places = places();
        places.add(&LOCAL, None);
        places.add(&STUDIO, Some(&LOCAL));
        places.shown(&STUDIO, Some(&LOCAL));
        places.apart(&LOCAL);
        assert!(!places.is_parked(&LOCAL));
        assert!(!places.together(&LOCAL, &STUDIO));
        assert_eq!(places.shown_by(&LOCAL), None);
        assert_eq!(places.gone(&STUDIO), Vec::<&str>::new());
    }

    #[test]
    fn goes_back_to_the_window_shown_there_most_lately_and_to_none_where_nothing_is_parked_behind()
    {
        let mut places = places();
        places.add(&LOCAL, None);
        places.add(&STUDIO, Some(&LOCAL));
        places.shown(&STUDIO, Some(&LOCAL));
        places.add(&CLOUD, Some(&STUDIO));
        places.shown(&CLOUD, Some(&STUDIO));
        assert_eq!(places.behind(&CLOUD), Some(STUDIO));
        // Back to This Mac from the cloud: then studio is behind it, shown after it.
        places.shown(&LOCAL, Some(&CLOUD));
        assert_eq!(places.behind(&LOCAL), Some(CLOUD));
        places.add(&APART, None);
        assert_eq!(places.behind(&APART), None);
    }

    #[test]
    fn has_a_window_shown_in_itself_where_it_takes_the_place_it_already_has() {
        let mut places = places();
        places.add(&LOCAL, None);
        places.shown(&LOCAL, Some(&LOCAL));
        assert!(!places.is_parked(&LOCAL));
        assert_eq!(places.gone(&LOCAL), Vec::<&str>::new());
    }
}
