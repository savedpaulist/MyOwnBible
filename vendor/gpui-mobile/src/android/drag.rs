//! Resample the vertical pan at display time. Raw positions remain authoritative
//! for hit testing, drag recognition and release velocity.
#[derive(Default)]
pub(super) struct Drag {
    last: Option<(i64, f32)>,
    velocity: f32,
    filtered: Option<(i64, f32)>,
}

impl Drag {
    pub(super) fn sample(&mut self, time: i64, y: f32, vsync: i64) -> Option<f32> {
        let (last_time, last_y) = self.last.replace((time, y))?;
        let dt = (time - last_time) as f32 * 1e-6;
        let dy = y - last_y;
        if !(1.0..=32.0).contains(&dt) || dy.abs() < 0.05 || dy * self.velocity < 0. {
            self.velocity = 0.;
            self.filtered = None;
            return None;
        }
        let speed = dy / dt;
        let weight = if self.velocity == 0. {
            1.
        } else {
            dt / (dt + 12.)
        };
        self.velocity += weight * (speed - self.velocity);
        let age = (vsync - time) as f32 * 1e-6;
        if !(-16.0..=32.0).contains(&age) {
            self.filtered = None;
            return None;
        }
        // Aim for the same point in the input timeline on each refresh.
        // Allow a short interpolation delay and cap extrapolation to a tick.
        let target = y + self.velocity * (age - 4.).clamp(-dt, 8.);
        let mut next = target;
        if let Some((prev_tick, prev_y)) = self.filtered {
            let elapsed = (vsync - prev_tick) as f32 * 1e-6;
            if (1.0..=32.0).contains(&elapsed) {
                // Advance at the estimated speed, then ease out the residual
                // position error instead of replaying the input delivery jitter.
                let expected = prev_y + self.velocity * elapsed;
                let correction = 1. - (-elapsed / 16.).exp();
                next = expected + (target - expected) * correction;
            }
        }
        next = next.clamp(y - 8., y + 8.);
        self.filtered = Some((vsync, next));
        Some(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smooths_irregular_samples_at_reading_speed() {
        let mut drag = Drag::default();
        let mut last = None;
        for i in 1..40 {
            let tick = i * 8_333_333;
            let t = tick - if i % 2 == 0 { 3_000_000 } else { 0 };
            let raw = 1500. - t as f32 * 9e-7;
            if let Some(pos) = drag.sample(t, raw, tick) {
                assert!((pos - raw).abs() <= 8.);
                if i > 5 {
                    let step: f32 = last.unwrap() - pos;
                    assert!((step - 7.5).abs() < 0.5);
                }
                last = Some(pos);
            }
        }
    }

    #[test]
    fn late_packets_do_not_turn_into_alternating_short_and_long_steps() {
        let mut drag = Drag::default();
        let mut last = None;
        for i in 1..40 {
            let tick = i * 8_333_333;
            let time = tick - if i % 2 == 0 { 11_000_000 } else { 6_000_000 };
            let raw = 1500. - time as f32 * 9e-7;
            if let Some(pos) = drag.sample(time, raw, tick) {
                if let Some(prev) = last {
                    let step: f32 = prev - pos;
                    assert!((step - 7.5).abs() < 0.5);
                }
                last = Some(pos);
            }
        }
    }

    #[test]
    fn stops_and_reversals_do_not_coast() {
        let mut drag = Drag::default();
        for (i, y) in [10., 20., 30., 29., 29.].into_iter().enumerate() {
            let t = i as i64 * 8_000_000;
            assert_eq!(drag.sample(t, y, t).is_some(), matches!(i, 1 | 2));
        }
        assert_eq!(drag.sample(500_000_000, 55., 500_000_000), None);
    }
}
