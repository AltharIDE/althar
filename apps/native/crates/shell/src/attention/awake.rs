//! Keeps this computer awake while work runs (apps/desktop/src/main/attention/awake.ts). A sleeping computer stops
//! every agent, which looks like a hung run, so while any task runs or waits Althar holds the system from sleeping. The
//! display may still sleep. Only while the person wants it, and only on battery if they said so too. Released as soon as
//! nothing runs. Where the system says it can't hold, that is said beside the setting, until a hold later takes.

use std::sync::{Arc, Mutex};

/// What the system says of a hold: true as it holds, false (and why) where it can't, then or later.
pub type Said = Box<dyn Fn(bool, Option<String>) + Send + Sync>;

/// What lets a hold go.
pub type LetGo = Box<dyn FnOnce() + Send>;

pub trait Power: Send + Sync {
    /// Starts holding this computer awake; what lets it go. Where the system can say whether it holds, `said` hears it,
    /// never before this returns and never once it is let go.
    fn hold(&self, said: Said) -> LetGo;
    fn on_battery(&self) -> bool;
}

/// Whether the person wants it held, as kept.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Wants {
    pub keep_awake: bool,
    pub awake_on_battery: bool,
}

/// Holds this computer awake or lets it go as work, the person's choices and the power source change. `told` hears
/// whether the system refused the last hold, as that changes, and why: never while a lock of this is held.
#[derive(Clone)]
pub struct KeepingAwake {
    inner: Arc<Mutex<State>>,
    power: Arc<dyn Power>,
    told: Arc<dyn Fn(bool, Option<String>) + Send + Sync>,
}

struct State {
    /// The hold that stands, by the number it was asked with, and what lets it go.
    held: Option<(u64, LetGo)>,
    asked: u64,
    refused: bool,
    /// The system refused a hold while there was still reason to hold: asked again only once there's reason anew.
    gave_up: bool,
    working: bool,
    wants: Wants,
}

impl KeepingAwake {
    pub fn new(
        power: Arc<dyn Power>,
        told: impl Fn(bool, Option<String>) + Send + Sync + 'static,
    ) -> KeepingAwake {
        KeepingAwake {
            inner: Arc::new(Mutex::new(State {
                held: None,
                asked: 0,
                refused: false,
                gave_up: false,
                working: false,
                wants: Wants::default(),
            })),
            power,
            told: Arc::new(told),
        }
    }

    /// The runtime says whether work runs.
    pub fn working(&self, now: bool) {
        self.settle(|state| state.working = now);
    }

    /// The person's choices, as kept.
    pub fn wants(&self, now: Wants) {
        self.settle(|state| state.wants = now);
    }

    /// The computer went on battery or was plugged in; on Linux, the minute's look at it too.
    pub fn power_changed(&self) {
        self.settle(|_| {});
    }

    /// Whether this computer runs on its battery now.
    pub fn on_battery(&self) -> bool {
        self.power.on_battery()
    }

    /// Whether it holds now.
    pub fn holding(&self) -> bool {
        self.state().held.is_some()
    }

    /// Whether the system refused the last hold it was asked for.
    pub fn refused(&self) -> bool {
        self.state().refused
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn settle(&self, change: impl FnOnce(&mut State)) {
        let mut state = self.state();
        change(&mut state);
        // On battery is asked last: only while there is work to hold for.
        let hold = state.working
            && state.wants.keep_awake
            && (state.wants.awake_on_battery || !self.power.on_battery());
        if !hold {
            state.gave_up = false;
        }
        if hold && state.held.is_none() && !state.gave_up {
            state.asked += 1;
            let mine = state.asked;
            // Only what the system says of this hold, while it is the one that stands.
            let this = self.clone();
            let let_go = self
                .power
                .hold(Box::new(move |holds, why| this.heard(mine, holds, why)));
            state.held = Some((mine, let_go));
        }
        if !hold && let Some((_, let_go)) = state.held.take() {
            let_go();
        }
    }

    /// What the system said of the hold `mine`. A refused one is let go, and not asked for again until the hold is
    /// wanted anew (work starts again, the switch is turned back on, the computer is plugged back in): a desktop that
    /// takes a hold and then fails it would otherwise be asked, and say no, every minute.
    fn heard(&self, mine: u64, holds: bool, why: Option<String>) {
        let mut state = self.state();
        if state.held.as_ref().map(|(asked, _)| *asked) != Some(mine) {
            return;
        }
        if !holds {
            if let Some((_, let_go)) = state.held.take() {
                let_go();
            }
            state.gave_up = true;
        }
        if state.refused == !holds {
            return;
        }
        state.refused = !holds;
        drop(state);
        (self.told)(!holds, why);
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    use super::*;

    /// The system, as a test has it: what it holds, what each hold was told to say, and whether it's on battery.
    #[derive(Default)]
    struct FakePower {
        held: Arc<Mutex<HashSet<usize>>>,
        says: Mutex<Vec<Said>>,
        asked: AtomicUsize,
        battery_asked: AtomicUsize,
        on_battery: AtomicBool,
    }

    impl Power for FakePower {
        fn hold(&self, said: Said) -> LetGo {
            let id = self.asked.fetch_add(1, Ordering::SeqCst);
            self.held.lock().unwrap().insert(id);
            self.says.lock().unwrap().push(said);
            let held = self.held.clone();
            Box::new(move || {
                held.lock().unwrap().remove(&id);
            })
        }
        fn on_battery(&self) -> bool {
            self.battery_asked.fetch_add(1, Ordering::SeqCst);
            self.on_battery.load(Ordering::SeqCst)
        }
    }

    impl FakePower {
        fn held(&self) -> usize {
            self.held.lock().unwrap().len()
        }
        /// What the system says of the last hold asked for.
        fn say(&self, holds: bool) {
            let says = self.says.lock().unwrap();
            if let Some(said) = says.last() {
                said(holds, (!holds).then(|| "No portal".to_owned()));
            }
        }
        fn asked(&self) -> usize {
            self.asked.load(Ordering::SeqCst)
        }
    }

    const WANTED: Wants = Wants {
        keep_awake: true,
        awake_on_battery: false,
    };

    /// Whether it was refused, and why, each time it was told.
    type Told = Arc<Mutex<Vec<(bool, Option<String>)>>>;

    fn keeping(power: &Arc<FakePower>) -> (KeepingAwake, Told) {
        let told = Arc::new(Mutex::new(Vec::new()));
        let heard = told.clone();
        let awake = KeepingAwake::new(power.clone(), move |refused, why| {
            heard.lock().unwrap().push((refused, why))
        });
        (awake, told)
    }

    #[test]
    fn holds_while_work_runs_and_the_person_wants_it_once_and_lets_go_when_nothing_runs() {
        let power = Arc::new(FakePower::default());
        let (awake, _) = keeping(&power);
        awake.wants(WANTED);
        assert_eq!(power.held(), 0);
        awake.working(true);
        awake.working(true);
        assert_eq!(power.asked(), 1);
        assert!(awake.holding());
        awake.working(false);
        assert_eq!(power.held(), 0);
        assert!(!awake.holding());
    }

    #[test]
    fn lets_go_when_it_is_turned_off_while_work_runs_and_holds_again_when_turned_back_on() {
        let power = Arc::new(FakePower::default());
        let (awake, _) = keeping(&power);
        awake.wants(WANTED);
        awake.working(true);
        awake.wants(Wants::default());
        assert_eq!(power.held(), 0);
        awake.wants(WANTED);
        assert_eq!(power.held(), 1);
    }

    #[test]
    fn holds_on_battery_only_when_asked_to_following_the_power_source_as_it_changes() {
        let power = Arc::new(FakePower::default());
        power.on_battery.store(true, Ordering::SeqCst);
        let (awake, _) = keeping(&power);
        awake.wants(WANTED);
        awake.working(true);
        assert_eq!(power.held(), 0);
        power.on_battery.store(false, Ordering::SeqCst);
        awake.power_changed();
        assert_eq!(power.held(), 1);
        power.on_battery.store(true, Ordering::SeqCst);
        awake.power_changed();
        assert_eq!(power.held(), 0);
        awake.wants(Wants {
            keep_awake: true,
            awake_on_battery: true,
        });
        assert_eq!(power.held(), 1);
    }

    #[test]
    fn never_asks_the_power_source_while_there_is_nothing_to_hold_for() {
        let power = Arc::new(FakePower::default());
        let (awake, _) = keeping(&power);
        awake.wants(WANTED);
        awake.power_changed();
        assert_eq!(power.battery_asked.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn says_once_when_the_system_refuses_asks_again_only_once_wanted_anew_and_once_when_one_holds()
    {
        let power = Arc::new(FakePower::default());
        let (awake, told) = keeping(&power);
        awake.wants(WANTED);
        awake.working(true);
        power.say(false);
        assert_eq!(
            *told.lock().unwrap(),
            vec![(true, Some("No portal".to_owned()))]
        );
        assert_eq!(power.held(), 0);
        assert!(!awake.holding() && awake.refused());
        // The minute's look at the power source, and work still running, don't ask again.
        awake.power_changed();
        awake.working(true);
        assert_eq!(power.asked(), 1);
        // Work starting anew does; refused again, nothing more is said.
        awake.working(false);
        awake.working(true);
        assert_eq!(power.asked(), 2);
        power.say(false);
        assert_eq!(told.lock().unwrap().len(), 1);
        // So does the switch turned off and on again.
        awake.wants(Wants::default());
        awake.wants(WANTED);
        assert_eq!(power.asked(), 3);
        power.say(true);
        assert_eq!(told.lock().unwrap().last(), Some(&(false, None)));
        assert_eq!(told.lock().unwrap().len(), 2);
        assert!(awake.holding() && !awake.refused());
    }

    #[test]
    fn refused_after_it_held_lets_go_and_says_so_and_what_a_hold_let_go_says_is_not_heard() {
        let power = Arc::new(FakePower::default());
        let (awake, told) = keeping(&power);
        awake.wants(WANTED);
        awake.working(true);
        power.say(true);
        assert!(told.lock().unwrap().is_empty());
        power.say(false);
        assert_eq!(
            *told.lock().unwrap(),
            vec![(true, Some("No portal".to_owned()))]
        );
        assert_eq!(power.held(), 0);
        // Held again as work starts anew, and let go as it stops: its word, late, changes nothing.
        awake.working(false);
        awake.working(true);
        assert_eq!(power.asked(), 2);
        awake.working(false);
        power.say(true);
        assert!(awake.refused());
        assert_eq!(told.lock().unwrap().len(), 1);
    }
}
