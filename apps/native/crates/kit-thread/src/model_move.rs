//! `thread/ModelMove`: Auto moving a task's lead to a lighter model, in its thread: from and to which model, and the
//! way back for this task. Its words after the line are the new model's; once the person keeps the heavier one, one
//! line says so, with Undo.

use std::rc::Rc;

use althar_kit::{clock, css::El, primitives::LinkButton};
use althar_words::dates::{self, Day};
use althar_words::words;
use gpui_kit::{App, ElementId, IntoElement, RenderOnce, SharedString, Window};

use crate::{
    althar_line::AltharLine,
    part::{IntoEl, lazy},
};

type Then = Rc<dyn Fn(&mut Window, &mut App)>;

/// A week and a day, in seconds: a reset within them is said by its weekday.
const WEEK_ISH: i64 = 6 * 24 * 60 * 60;

/// When a plan resets, as the line says it: the weekday where it is within the week, else the day and month. `iso` is
/// an ISO time, with its offset or, without one, as the person's own clock says it; nothing where the plan doesn't
/// say or says it past reading.
pub fn reset_day(iso: Option<&str>) -> String {
    let Some(iso) = iso else {
        return String::new();
    };
    let zone = clock::zone();
    let now = clock::now();
    // A time with an offset is an instant, seen in the person's zone; one without is already the person's own.
    let (at, instant) = match iso.parse() {
        Ok(instant) => (zone.to_datetime(instant), Some(instant)),
        Err(_) => match civil_parts(iso) {
            // Built on a civil time already in hand, which keeps the date types out of this crate's names.
            Some([year, month, day, hour, minute, second]) => match zone
                .to_datetime(now)
                .with()
                .year(year as i16)
                .month(month as i8)
                .day(day as i8)
                .hour(hour as i8)
                .minute(minute as i8)
                .second(second as i8)
                .subsec_nanosecond(0)
                .build()
            {
                Ok(at) => (at, None),
                Err(_) => return String::new(),
            },
            None => return String::new(),
        },
    };
    let seconds = match instant {
        Some(instant) => instant.as_second(),
        None => match zone.to_timestamp(at) {
            Ok(instant) => instant.as_second(),
            Err(_) => return String::new(),
        },
    };
    let soon = seconds - now.as_second() < WEEK_ISH;
    let what = if soon {
        Day::LongWeekday
    } else {
        Day::LongMonth
    };
    dates::day(at.date(), what)
}

/// A time with no offset, read as `[year, month, day, hour, minute, second]`.
fn civil_parts(iso: &str) -> Option<[u32; 6]> {
    let (date, time) = iso.split_once('T')?;
    let mut date = date.split('-');
    let mut time = time.split(':');
    let parts = [
        date.next()?,
        date.next()?,
        date.next()?,
        time.next()?,
        time.next().unwrap_or("0"),
        time.next().unwrap_or("0").split('.').next()?,
    ];
    if date.next().is_some() {
        return None;
    }
    let mut read = [0; 6];
    for (part, slot) in parts.into_iter().zip(&mut read) {
        *slot = part.parse().ok()?;
    }
    Some(read)
}

/// Auto's line: the move, why, and the way back; or, kept, one line and Undo.
#[derive(IntoElement)]
pub struct ModelMove {
    id: ElementId,
    from: SharedString,
    to: SharedString,
    plan: SharedString,
    percent: f64,
    window: SharedString,
    resets_at: Option<SharedString>,
    kept: bool,
    on_keep: Option<Then>,
    on_undo: Option<Then>,
    busy: bool,
}

impl ModelMove {
    /// The model it moved `from`, and `to`, as people know them; `plan` is the plan's own name, `percent` the share of
    /// it used (0 to 100) over `window`, which resets at `resets_at`, an ISO time.
    pub fn new(
        id: impl Into<ElementId>,
        from: impl Into<SharedString>,
        to: impl Into<SharedString>,
        plan: impl Into<SharedString>,
        percent: f64,
        window: impl Into<SharedString>,
    ) -> ModelMove {
        ModelMove {
            id: id.into(),
            from: from.into(),
            to: to.into(),
            plan: plan.into(),
            percent,
            window: window.into(),
            resets_at: None,
            kept: false,
            on_keep: None,
            on_undo: None,
            busy: false,
        }
    }

    pub fn resets_at(mut self, resets_at: Option<impl Into<SharedString>>) -> ModelMove {
        self.resets_at = resets_at.map(Into::into);
        self
    }

    /// The person kept the heavier model for this task.
    pub fn kept(mut self, kept: bool) -> ModelMove {
        self.kept = kept;
        self
    }

    pub fn on_keep(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> ModelMove {
        self.on_keep = Some(Rc::new(on));
        self
    }

    pub fn on_undo(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> ModelMove {
        self.on_undo = Some(Rc::new(on));
        self
    }

    pub fn busy(mut self, busy: bool) -> ModelMove {
        self.busy = busy;
        self
    }
}

impl RenderOnce for ModelMove {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.into_el(window, cx)
    }
}

impl IntoEl for ModelMove {
    fn into_el(self, window: &mut Window, cx: &mut App) -> El {
        let t = words().kit.thread.model_move;
        let id = self.id;
        let busy = self.busy;
        let (said, action) = match (self.kept, self.on_undo, self.on_keep) {
            (true, on_undo, _) => (
                t.back(&self.from),
                on_undo.map(|on| (t.undo.to_owned(), on)),
            ),
            (false, _, on_keep) => (
                t.moved(
                    &self.to,
                    self.percent,
                    &self.plan,
                    &self.window,
                    &reset_day(self.resets_at.as_deref()),
                ),
                on_keep.map(|on| (t.keep(&self.from), on)),
            ),
        };
        // Keep and Undo are two buttons, which a change from one to the other doesn't carry over.
        let link: ElementId = (id.clone(), if self.kept { "undo" } else { "keep" }).into();
        AltharLine::new(id, move |words| {
            let words = words.text(format!("{said} "));
            match action {
                Some((label, on)) => words.inline(lazy(move |_, _| {
                    LinkButton::new(link, label)
                        .disabled(busy)
                        .on_click(move |_, window, cx| on(window, cx))
                })),
                None => words,
            }
        })
        .into_el(window, cx)
    }
}

#[cfg(test)]
mod tests {
    use althar_kit::clock;

    use super::{civil_parts, reset_day};

    /// The kit's clock is one for the process: the tests that fix it take turns.
    static CLOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// Reads `iso` as now, in UTC, for as long as the guard it gives back is held.
    fn now_is(iso: &str) -> std::sync::MutexGuard<'static, ()> {
        let turn = CLOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        clock::fix(iso.parse().unwrap(), clock::zone());
        turn
    }

    #[test]
    fn a_reset_within_the_week_is_said_by_its_weekday_and_a_later_one_by_its_day() {
        althar_words::dates::write_in("en-US");
        // 2026-12-10 is a Thursday: the 12th is a Saturday, and the 20th is past the week.
        let _turn = now_is("2026-12-10T12:00:00Z");
        // Without an offset it is the person's own clock, whatever their zone is.
        assert_eq!(reset_day(Some("2026-12-12T09:00:00")), "Saturday");
        assert_eq!(reset_day(Some("2026-12-20T09:00:00")), "December 20");
        clock::unfix();
    }

    #[test]
    fn a_reset_that_has_passed_is_said_by_its_weekday_as_the_web_says_it() {
        let _turn = now_is("2026-12-10T12:00:00Z");
        assert_eq!(reset_day(Some("2026-11-12T09:00:00")), "Thursday");
        clock::unfix();
    }

    #[test]
    fn nothing_is_said_where_the_plan_gives_no_time_or_one_that_can_t_be_read() {
        assert_eq!(reset_day(None), "");
        assert_eq!(reset_day(Some("soon")), "");
        assert_eq!(
            civil_parts("2026-11-12T09:00"),
            Some([2026, 11, 12, 9, 0, 0])
        );
        assert_eq!(civil_parts("2026-11-12"), None);
    }
}
