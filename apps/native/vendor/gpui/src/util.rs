use crate::{BackgroundExecutor, Task};
use std::{
    future::Future,
    pin::Pin,
    sync::atomic::{AtomicUsize, Ordering::SeqCst},
    task,
    time::Duration,
};

/// A helper trait for building complex objects with imperative conditionals in a fluent style.
pub trait FluentBuilder {
    /// Imperatively modify self with the given closure.
    fn map<U>(self, f: impl FnOnce(Self) -> U) -> U
    where
        Self: Sized,
    {
        f(self)
    }

    /// Conditionally modify self with the given closure.
    fn when(self, condition: bool, then: impl FnOnce(Self) -> Self) -> Self
    where
        Self: Sized,
    {
        self.map(|this| if condition { then(this) } else { this })
    }

    /// Conditionally modify self with the given closure.
    fn when_else(
        self,
        condition: bool,
        then: impl FnOnce(Self) -> Self,
        else_fn: impl FnOnce(Self) -> Self,
    ) -> Self
    where
        Self: Sized,
    {
        self.map(|this| if condition { then(this) } else { else_fn(this) })
    }

    /// Conditionally unwrap and modify self with the given closure, if the given option is Some.
    fn when_some<T>(self, option: Option<T>, then: impl FnOnce(Self, T) -> Self) -> Self
    where
        Self: Sized,
    {
        self.map(|this| {
            if let Some(value) = option {
                then(this, value)
            } else {
                this
            }
        })
    }
    /// Conditionally unwrap and modify self with the given closure, if the given option is None.
    fn when_none<T>(self, option: &Option<T>, then: impl FnOnce(Self) -> Self) -> Self
    where
        Self: Sized,
    {
        self.map(|this| if option.is_some() { this } else { then(this) })
    }
}

/// Extensions for Future types that provide additional combinators and utilities.
pub trait FutureExt {
    /// Requires a Future to complete before the specified duration has elapsed.
    /// Similar to tokio::timeout.
    fn with_timeout(self, timeout: Duration, executor: &BackgroundExecutor) -> WithTimeout<Self>
    where
        Self: Sized;
}

impl<T: Future> FutureExt for T {
    fn with_timeout(self, timeout: Duration, executor: &BackgroundExecutor) -> WithTimeout<Self>
    where
        Self: Sized,
    {
        WithTimeout {
            future: self,
            timer: executor.timer(timeout),
        }
    }
}

#[pin_project::pin_project]
pub struct WithTimeout<T> {
    #[pin]
    future: T,
    #[pin]
    timer: Task<()>,
}

#[derive(Debug, thiserror::Error)]
#[error("Timed out before future resolved")]
/// Error returned by with_timeout when the timeout duration elapsed before the future resolved
pub struct Timeout;

impl<T: Future> Future for WithTimeout<T> {
    type Output = Result<T::Output, Timeout>;

    fn poll(self: Pin<&mut Self>, cx: &mut task::Context) -> task::Poll<Self::Output> {
        let this = self.project();

        if let task::Poll::Ready(output) = this.future.poll(cx) {
            task::Poll::Ready(Ok(output))
        } else if this.timer.poll(cx).is_ready() {
            task::Poll::Ready(Err(Timeout))
        } else {
            task::Poll::Pending
        }
    }
}

/// Increment the given atomic counter if it is not zero.
/// Return the new value of the counter.
pub(crate) fn atomic_incr_if_not_zero(counter: &AtomicUsize) -> usize {
    let mut loaded = counter.load(SeqCst);
    loop {
        if loaded == 0 {
            return 0;
        }
        match counter.compare_exchange_weak(loaded, loaded + 1, SeqCst, SeqCst) {
            Ok(x) => return x + 1,
            Err(actual) => loaded = actual,
        }
    }
}

/// Rounds to the nearest integer with 0.5 ties toward zero.
#[inline]
pub(crate) fn round_half_toward_zero(value: f32) -> f32 {
    (value.abs() - 0.5).ceil().copysign(value)
}

#[inline]
pub(crate) fn round_half_toward_zero_f64(value: f64) -> f64 {
    (value.abs() - 0.5).ceil().copysign(value)
}

#[inline]
pub(crate) fn round_to_device_pixel(logical: f32, scale_factor: f32) -> f32 {
    round_half_toward_zero(logical * scale_factor)
}

#[inline]
pub(crate) fn round_stroke_to_device_pixel(logical: f32, scale_factor: f32) -> f32 {
    if logical == 0.0 {
        0.0
    } else {
        round_to_device_pixel(logical.max(0.0), scale_factor).max(1.0)
    }
}

#[inline]
pub(crate) fn floor_to_device_pixel(logical: f32, scale_factor: f32) -> f32 {
    (logical * scale_factor).floor()
}

#[inline]
pub(crate) fn ceil_to_device_pixel(logical: f32, scale_factor: f32) -> f32 {
    (logical * scale_factor).ceil()
}

// Blink lays a page out in `LayoutUnit`s, 64ths of a pixel (layout_unit.h: `FixedPoint<6>`), of
// the device's pixels where the device scale is applied as a zoom, as it is for a real display's.
// These take a length in device pixels to one, and back to a whole pixel as Blink paints it.
//
// A value meant to be on that grid can be off it by float error, a LayoutUnit taken to logical
// pixels at a fractional scale factor and back: each reads it with a 64th of a LayoutUnit (a
// 4096th of a pixel) of slack, so it lands where Blink's integer arithmetic does.

/// LayoutUnits per pixel.
pub(crate) const LAYOUT_UNITS_PER_PIXEL: f32 = 64.;
const LAYOUT_UNIT_SLACK: f32 = 1. / 64.;

/// A length as a LayoutUnit, truncated toward zero, as Blink takes a CSS length or a float it
/// worked out (`FixedPoint(float value)`, layout_unit.h).
#[inline]
pub(crate) fn to_layout_unit(device: f32) -> f32 {
    let units = device * LAYOUT_UNITS_PER_PIXEL;
    (units + LAYOUT_UNIT_SLACK.copysign(units)).trunc() / LAYOUT_UNITS_PER_PIXEL
}

/// A length rounded up to a LayoutUnit, as Blink takes a shaped text's advance
/// (`LayoutUnit::FromFloatCeil`, by `ShapeResult::SnappedWidth`).
#[inline]
pub(crate) fn ceil_to_layout_unit(device: f32) -> f32 {
    (device * LAYOUT_UNITS_PER_PIXEL - LAYOUT_UNIT_SLACK).ceil() / LAYOUT_UNITS_PER_PIXEL
}

/// A length rounded to the nearest LayoutUnit (`LayoutUnit::FromFloatRound`).
#[inline]
pub(crate) fn round_to_layout_unit(device: f32) -> f32 {
    (device * LAYOUT_UNITS_PER_PIXEL).round() / LAYOUT_UNITS_PER_PIXEL
}

/// A LayoutUnit to the nearest whole pixel, a half up, as Blink snaps an edge as it paints
/// (`LayoutUnit::Round`: `ToInt() + ((Fraction().RawValue() + 32) >> 6)`). Read on the grid
/// first, so float error at a half can't turn it down.
#[inline]
pub(crate) fn snap_to_pixel(device: f32) -> f32 {
    (round_to_layout_unit(device) + 0.5).floor()
}

/// A border's width as Blink computes it: whole device pixels, rounded down, but never less
/// than one if it's more than none (`StyleBuilderConverter::ClampLineWidth`).
#[inline]
pub(crate) fn border_width_to_device_pixel(logical: f32, scale_factor: f32) -> f32 {
    let device = logical * scale_factor;
    if device <= 0. {
        0.
    } else if device < 1. {
        1.
    } else {
        (device + LAYOUT_UNIT_SLACK / LAYOUT_UNITS_PER_PIXEL).floor()
    }
}

#[cfg(test)]
mod tests {
    use crate::TestAppContext;

    use super::*;

    #[test]
    fn test_round_half_toward_zero() {
        // Midpoint ties go toward zero
        assert_eq!(round_half_toward_zero(0.5), 0.0);
        assert_eq!(round_half_toward_zero(1.5), 1.0);
        assert_eq!(round_half_toward_zero(2.5), 2.0);
        assert_eq!(round_half_toward_zero(-0.5), 0.0);
        assert_eq!(round_half_toward_zero(-1.5), -1.0);
        assert_eq!(round_half_toward_zero(-2.5), -2.0);

        // Non-midpoint values round to nearest
        assert_eq!(round_half_toward_zero(1.5001), 2.0);
        assert_eq!(round_half_toward_zero(1.4999), 1.0);
        assert_eq!(round_half_toward_zero(-1.5001), -2.0);
        assert_eq!(round_half_toward_zero(-1.4999), -1.0);

        // Integers are unchanged
        assert_eq!(round_half_toward_zero(0.0), 0.0);
        assert_eq!(round_half_toward_zero(3.0), 3.0);
        assert_eq!(round_half_toward_zero(-3.0), -3.0);
    }

    #[test]
    fn test_device_pixel_helpers() {
        // Snap uses half-toward-zero: 1.0 * 1.5 = 1.5 ties toward 1.0.
        assert_eq!(round_to_device_pixel(1.0, 1.5), 1.0);
        // Below the tie rounds down, above rounds up.
        assert_eq!(round_to_device_pixel(0.3, 2.0), 1.0);
        assert_eq!(round_to_device_pixel(1.4, 1.0), 1.0);
        assert_eq!(round_to_device_pixel(1.6, 1.0), 2.0);

        // Stroke uses snap, but clamps non-zero input up to at least 1dp.
        assert_eq!(round_stroke_to_device_pixel(0.0, 1.0), 0.0);
        assert_eq!(round_stroke_to_device_pixel(0.4, 1.0), 1.0);
        assert_eq!(round_stroke_to_device_pixel(0.5, 1.0), 1.0);
        assert_eq!(round_stroke_to_device_pixel(1.0, 1.5), 1.0);
        assert_eq!(round_stroke_to_device_pixel(1.6, 1.0), 2.0);

        // Cover's near edge floors, far edge ceils. Together they form a strict superset.
        assert_eq!(floor_to_device_pixel(0.3, 2.0), 0.0);
        assert_eq!(ceil_to_device_pixel(0.3, 2.0), 1.0);
        assert_eq!(floor_to_device_pixel(2.1, 1.0), 2.0);
        assert_eq!(ceil_to_device_pixel(2.1, 1.0), 3.0);

        // Integer device-pixel inputs are stable under all three.
        assert_eq!(round_to_device_pixel(2.0, 2.0), 4.0);
        assert_eq!(floor_to_device_pixel(2.0, 2.0), 4.0);
        assert_eq!(ceil_to_device_pixel(2.0, 2.0), 4.0);
    }

    #[test]
    fn test_layout_units() {
        // A CSS length is truncated toward zero to a 64th, as `LayoutUnit(float)` does.
        assert_eq!(to_layout_unit(10.4), 665. / 64.);
        assert_eq!(to_layout_unit(-10.4), -665. / 64.);
        assert_eq!(to_layout_unit(10.5), 10.5);
        // Centring halves a LayoutUnit, and Blink's integer division drops the half.
        assert_eq!(to_layout_unit(641. / 128.), 5.);
        assert_eq!(to_layout_unit(-641. / 128.), -5.);
        // A LayoutUnit taken through a fractional scale factor and back stays where it was.
        for units in [1, 63, 641, 2080, 6401] {
            let device = units as f32 / 64.;
            let back = (device / 1.5) * 1.5;
            assert_eq!(to_layout_unit(back), device);
            assert_eq!(ceil_to_layout_unit(back), device);
            assert_eq!(snap_to_pixel(back), (device + 0.5).floor());
        }
        // A text's advance is rounded up to a 64th.
        assert_eq!(ceil_to_layout_unit(10.001), 641. / 64.);
        assert_eq!(round_to_layout_unit(15.95), 1021. / 64.);

        // An edge snaps to the nearest pixel, a half up, as `LayoutUnit::Round` does.
        assert_eq!(snap_to_pixel(32.5), 33.);
        assert_eq!(snap_to_pixel(32.49), 32.);
        assert_eq!(snap_to_pixel(-0.5), 0.);
        assert_eq!(snap_to_pixel(-1.5), -1.);
        assert_eq!(snap_to_pixel(-0.6), -1.);

        // A border is whole device pixels, down, and at least one.
        assert_eq!(border_width_to_device_pixel(0., 1.), 0.);
        assert_eq!(border_width_to_device_pixel(0.4, 1.), 1.);
        assert_eq!(border_width_to_device_pixel(1.5, 1.), 1.);
        assert_eq!(border_width_to_device_pixel(1., 1.75), 1.);
        assert_eq!(border_width_to_device_pixel(2., 1.5), 3.);
    }

    #[test]
    fn test_round_half_toward_zero_f64() {
        assert_eq!(round_half_toward_zero_f64(0.5), 0.0);
        assert_eq!(round_half_toward_zero_f64(-0.5), 0.0);
        assert_eq!(round_half_toward_zero_f64(1.5), 1.0);
        assert_eq!(round_half_toward_zero_f64(-1.5), -1.0);
        assert_eq!(round_half_toward_zero_f64(2.5001), 3.0);
    }

    #[gpui::test]
    async fn test_with_timeout(cx: &mut TestAppContext) {
        Task::ready(())
            .with_timeout(Duration::from_secs(1), &cx.executor())
            .await
            .expect("Timeout should be noop");

        let long_duration = Duration::from_secs(6000);
        let short_duration = Duration::from_secs(1);
        cx.executor()
            .timer(long_duration)
            .with_timeout(short_duration, &cx.executor())
            .await
            .expect_err("timeout should have triggered");

        let fut = cx
            .executor()
            .timer(long_duration)
            .with_timeout(short_duration, &cx.executor());
        cx.executor().advance_clock(short_duration * 2);
        futures::FutureExt::now_or_never(fut)
            .unwrap_or_else(|| panic!("timeout should have triggered"))
            .expect_err("timeout");
    }
}
