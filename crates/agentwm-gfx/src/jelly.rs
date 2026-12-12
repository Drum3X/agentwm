//! How glass shapes move: like soft jelly. Each shape follows its target on a slightly bouncy
//! spring and has a body that lags behind its own movement, so it stretches when it speeds up,
//! squashes when it stops and wobbles a little after. A shape running into another of its group
//! passes part of that jolt on, so the one it melts into wobbles too.
//!
//! Springs are given as SwiftUI gives them, by response (seconds per swing) and damping
//! fraction (1 does not bounce, lower bounces more).

use crate::sdf::Rect;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spring {
    pub response: f32,
    pub damping: f32,
}

impl Spring {
    fn accel(&self, offset: f32, velocity: f32) -> f32 {
        let w = std::f32::consts::TAU / self.response.max(1e-3);
        -w * w * offset - 2.0 * self.damping * w * velocity
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Feel {
    /// How shapes travel to their places.
    pub travel: Spring,
    /// How their bodies wobble.
    pub wobble: Spring,
    /// How much a shape's body lags behind its speeding up and slowing down.
    pub softness: f32,
    /// How much of a jolt passes to the shape it runs into.
    pub pass_on: f32,
    /// How shapes appear and go.
    pub presence: Spring,
    /// How fast the necks between shapes thin and part once they stop.
    pub merge: Spring,
    /// How fast light from within fades.
    pub glow: Spring,
}

impl Default for Feel {
    fn default() -> Feel {
        Feel {
            travel: Spring {
                response: 1.0,
                damping: 0.8,
            },
            wobble: Spring {
                response: 0.26,
                damping: 0.32,
            },
            softness: 0.000012,
            pass_on: 2.4,
            presence: Spring {
                response: 0.35,
                damping: 0.85,
            },
            merge: Spring {
                response: 0.85,
                damping: 1.0,
            },
            glow: Spring {
                response: 0.32,
                damping: 1.0,
            },
        }
    }
}

/// The largest stretch of a body, as a share of its size.
const MAX_STRETCH: f32 = 0.28;
/// Simulation step; longer frames are cut into steps this long.
const STEP: f32 = 1.0 / 240.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Body {
    /// Where its rectangle is, [x, y, w, h], and how fast each moves.
    pub at: [f32; 4],
    pub velocity: [f32; 4],
    pub target: [f32; 4],
    /// Stretch along x and y (0 is none), and how fast it changes.
    pub stretch: [f32; 2],
    pub stretch_velocity: [f32; 2],
}

impl Body {
    pub fn new(rect: [f32; 4]) -> Body {
        Body {
            at: rect,
            velocity: [0.0; 4],
            target: rect,
            stretch: [0.0; 2],
            stretch_velocity: [0.0; 2],
        }
    }

    pub fn jump(&mut self, rect: [f32; 4]) {
        *self = Body::new(rect);
    }

    /// The rectangle as drawn: where it is, stretched about its middle, its area kept.
    pub fn drawn(&self) -> Rect {
        let [x, y, w, h] = self.at;
        let sx = 1.0 + self.stretch[0].clamp(-MAX_STRETCH, MAX_STRETCH);
        let sy = 1.0 + self.stretch[1].clamp(-MAX_STRETCH, MAX_STRETCH);
        let (sw, sh) = (sx / sy.sqrt(), sy / sx.sqrt());
        let (dw, dh) = (w.max(0.0) * sw, h.max(0.0) * sh);
        Rect::new(x + (w - dw) / 2.0, y + (h - dh) / 2.0, dw, dh)
    }

    /// How far it still has to go, in pixels.
    pub fn remaining(&self) -> f32 {
        (0..4)
            .map(|i| (self.at[i] - self.target[i]).abs())
            .fold(0.0, f32::max)
    }

    pub fn at_rest(&self) -> bool {
        self.remaining() < 0.1
            && self.velocity.iter().all(|v| v.abs() < 1.0)
            && self.stretch.iter().all(|s| s.abs() < 0.002)
            && self.stretch_velocity.iter().all(|v| v.abs() < 0.02)
    }
}

/// Moves a group of bodies on by `dt` seconds. The first body is the one the others leave and
/// come back to: jolts of the others reach it while they are close to it.
pub fn step(bodies: &mut [Body], feel: &Feel, dt: f32) {
    let mut left = dt.clamp(0.0, 0.25);
    while left > 0.0 {
        let h = left.min(STEP);
        left -= h;
        let mut jolts = vec![[0.0f32; 2]; bodies.len()];
        for (i, b) in bodies.iter_mut().enumerate() {
            let (vx0, vy0) = (
                b.velocity[0] + b.velocity[2] / 2.0,
                b.velocity[1] + b.velocity[3] / 2.0,
            );
            for k in 0..4 {
                let a = feel.travel.accel(b.at[k] - b.target[k], b.velocity[k]);
                b.velocity[k] += a * h;
                b.at[k] += b.velocity[k] * h;
            }

            let (vx1, vy1) = (
                b.velocity[0] + b.velocity[2] / 2.0,
                b.velocity[1] + b.velocity[3] / 2.0,
            );
            let accel = [(vx1 - vx0) / h, (vy1 - vy0) / h];
            jolts[i] = accel;
        }
        // A body near the first passes its jolt on.
        if let Some(first) = bodies.first().map(|b| b.drawn().grown(8.0)) {
            let mut passed = [0.0f32; 2];
            for (b, j) in bodies.iter().zip(&jolts).skip(1) {
                let r = b.drawn();
                let near = r.x < first.x + first.w
                    && first.x < r.x + r.w
                    && r.y < first.y + first.h
                    && first.y < r.y + r.h;
                if near {
                    let share = (r.w * r.h) / (first.w * first.h).max(1.0);
                    passed[0] += j[0] * feel.pass_on * share.min(1.0);
                    passed[1] += j[1] * feel.pass_on * share.min(1.0);
                }
            }
            jolts[0][0] += passed[0];
            jolts[0][1] += passed[1];
        }
        for (b, j) in bodies.iter_mut().zip(&jolts) {
            for (axis, &jolt) in j.iter().enumerate() {
                // Speeding up stretches the body along the way it goes, slowing down squashes
                // it; then it wobbles back.
                let drive =
                    jolt.abs() * feel.softness * if same_way(b, axis, jolt) { 1.0 } else { -1.8 };
                let a = feel
                    .wobble
                    .accel(b.stretch[axis] - drive, b.stretch_velocity[axis]);
                b.stretch_velocity[axis] += a * h;
                b.stretch[axis] += b.stretch_velocity[axis] * h;
                b.stretch[axis] = b.stretch[axis].clamp(-MAX_STRETCH, MAX_STRETCH);
            }
        }
    }
}

/// Whether the jolt on `axis` speeds the body up in the way it moves (stretch) rather than
/// slowing it (squash).
fn same_way(b: &Body, axis: usize, jolt: f32) -> bool {
    let v = b.velocity[axis] + b.velocity[axis + 2] / 2.0;
    v == 0.0 || (v > 0.0) == (jolt > 0.0)
}

/// A value that springs from 0 to 1 and back, for glass appearing and going.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Presence {
    pub value: f32,
    pub velocity: f32,
    pub target: f32,
}

impl Presence {
    pub fn new(value: f32) -> Presence {
        Presence {
            value,
            velocity: 0.0,
            target: value,
        }
    }

    pub fn step(&mut self, spring: &Spring, dt: f32) {
        let mut left = dt.clamp(0.0, 0.25);
        while left > 0.0 {
            let h = left.min(STEP);
            left -= h;
            self.velocity += spring.accel(self.value - self.target, self.velocity) * h;
            self.value += self.velocity * h;
        }
        if (self.value - self.target).abs() < 1e-3 && self.velocity.abs() < 1e-2 {
            self.value = self.target;
            self.velocity = 0.0;
        }
    }

    pub fn at_rest(&self) -> bool {
        self.value == self.target && self.velocity == 0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(bodies: &mut [Body], seconds: f32, mut each: impl FnMut(&[Body])) {
        let dt = 1.0 / 120.0;
        let mut t = 0.0;
        while t < seconds {
            step(bodies, &Feel::default(), dt);
            each(bodies);
            t += dt;
        }
    }

    #[test]
    fn a_shape_springs_to_its_place_past_it_a_little_and_settles() {
        let mut b = [Body::new([0.0, 0.0, 100.0, 40.0])];
        b[0].target = [0.0, 200.0, 100.0, 40.0];
        let mut furthest: f32 = 0.0;
        run(&mut b, 3.0, |b| furthest = furthest.max(b[0].at[1]));
        assert!(furthest > 201.5, "no bounce past its place: {furthest}");
        assert!(furthest < 240.0, "bounces too far: {furthest}");
        assert!(b[0].at_rest(), "not settled: {:?}", b[0]);
        assert!((b[0].at[1] - 200.0).abs() < 0.1);
    }

    #[test]
    fn a_moving_shape_stretches_along_its_way_then_squashes_and_settles() {
        let mut b = [Body::new([0.0, 0.0, 100.0, 40.0])];
        b[0].target = [0.0, 300.0, 100.0, 40.0];
        let (mut stretched, mut squashed) = (0.0f32, 0.0f32);
        let mut sign_changes = 0;
        let mut last = 0.0f32;
        run(&mut b, 3.0, |b| {
            let s = b[0].stretch[1];
            stretched = stretched.max(s);
            squashed = squashed.min(s);
            if s.abs() > 0.004 && last.abs() > 0.004 && s.signum() != last.signum() {
                sign_changes += 1;
            }
            if s.abs() > 0.004 {
                last = s;
            }
        });
        assert!(stretched > 0.05, "never stretched: {stretched}");
        assert!(squashed < -0.05, "never squashed: {squashed}");
        assert!(sign_changes >= 1, "never swung from stretch to squash");
        assert!(b[0].at_rest(), "still wobbling");
        let r = b[0].drawn();
        assert!(
            (r.w - 100.0).abs() < 0.5 && (r.h - 40.0).abs() < 0.5,
            "{r:?}"
        );
    }

    #[test]
    fn stretching_keeps_the_area_and_the_middle() {
        let mut b = Body::new([10.0, 20.0, 100.0, 40.0]);
        b.stretch = [0.2, -0.1];
        let r = b.drawn();
        assert!(
            ((r.w * r.h) - 4000.0).abs() < 4000.0 * 0.12,
            "area {}",
            r.w * r.h
        );
        assert!((r.x + r.w / 2.0 - 60.0).abs() < 1e-3);
        assert!((r.y + r.h / 2.0 - 40.0).abs() < 1e-3);
        assert!(r.w > 100.0 && r.h < 40.0);
    }

    #[test]
    fn a_shape_coming_back_makes_the_one_it_melts_into_wobble() {
        let island = Body::new([100.0, 0.0, 200.0, 40.0]);
        let mut popup = Body::new([100.0, 120.0, 200.0, 120.0]);
        popup.target = [140.0, 4.0, 120.0, 32.0];
        let mut bodies = [island, popup];
        let mut most: f32 = 0.0;
        run(&mut bodies, 2.0, |b| {
            most = most.max(b[0].stretch[0].abs().max(b[0].stretch[1].abs()))
        });
        assert!(most > 0.02, "the island did not wobble: {most}");
        let mut alone = [island];
        let mut still: f32 = 0.0;
        run(&mut alone, 2.0, |b| {
            still = still.max(b[0].stretch[1].abs())
        });
        assert_eq!(still, 0.0, "an island alone wobbled");
    }

    #[test]
    fn presence_springs_in_and_out() {
        let mut p = Presence::new(0.0);
        p.target = 1.0;
        let s = Feel::default().presence;
        for _ in 0..240 {
            p.step(&s, 1.0 / 120.0);
        }
        assert!(p.at_rest() && p.value == 1.0);
    }
}
