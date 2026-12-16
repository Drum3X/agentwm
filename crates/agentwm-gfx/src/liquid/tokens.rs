//! The springs and the numbers the look lives in, as Liquid Glass UI has them
//! (src/components/liquid-glass/engine.ts of github.com/bilalgursen/liquid-glass at ce60ac1, MIT).
//! Taken as they are: the project's one rule is not to tune them.

/// A spring's place and speed.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Spring {
    pub x: f32,
    pub v: f32,
}

/// How a spring moves: its angular frequency and damping ratio.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Motion {
    pub omega: f32,
    pub zeta: f32,
}

impl Spring {
    pub fn at(x: f32) -> Spring {
        Spring { x, v: 0.0 }
    }

    /// Moves it `dt` seconds toward `target` (`stepSpring`); false once it has settled there.
    pub fn step(&mut self, target: f32, Motion { omega, zeta }: Motion, dt: f32) -> bool {
        let d = self.x - target;
        if zeta > 0.9995 {
            let b = self.v + omega * d;
            let e = (-omega * dt).exp();
            self.x = target + (d + b * dt) * e;
            self.v = (self.v - omega * b * dt) * e;
        } else {
            let wd = omega * (1.0 - zeta * zeta).sqrt();
            let b = (self.v + zeta * omega * d) / wd;
            let e = (-zeta * omega * dt).exp();
            let (sin, cos) = (wd * dt).sin_cos();
            let x = (d * cos + b * sin) * e;
            self.x = target + x;
            self.v = e * wd * (b * cos - d * sin) - zeta * omega * x;
        }
        let scale = target.abs().max(1.0);
        let settled = (self.x - target).abs() < 5e-4 * scale && self.v.abs() < 0.005 * scale;
        if settled {
            self.x = target;
            self.v = 0.0;
        }
        !settled
    }
}

/// Every spring the kit uses (`SPRINGS`).
pub mod springs {
    use super::Motion;
    pub const PRESS: Motion = Motion {
        omega: 16.0,
        zeta: 0.6,
    };
    pub const HOVER_X: Motion = Motion {
        omega: 17.0,
        zeta: 0.42,
    };
    pub const HOVER_Y: Motion = Motion {
        omega: 12.0,
        zeta: 0.34,
    };
    pub const DROPLET_OUT: Motion = Motion {
        omega: 5.0,
        zeta: 0.72,
    };
    pub const DROPLET_IN: Motion = Motion {
        omega: 13.0,
        zeta: 0.7,
    };
    pub const BUD_BODY: Motion = Motion {
        omega: 9.0,
        zeta: 0.6,
    };
    pub const BUD_OUT: Motion = Motion {
        omega: 10.8,
        zeta: 0.75,
    };
    pub const BUD_IN: Motion = Motion {
        omega: 31.46,
        zeta: 1.0,
    };
    pub const SLIDE: Motion = Motion {
        omega: 14.0,
        zeta: 0.75,
    };
    pub const DRAG: Motion = Motion {
        omega: 40.0,
        zeta: 0.999,
    };
}

/// How clear glass mirrors what surrounds it along its rim (`MIRROR`).
pub mod mirror {
    pub const LINE: f32 = 1.0;
    pub const BAND: f32 = 0.7;
    pub const DEPTH: f32 = 0.58;
    pub const FALL: f32 = 1.0;
    pub const SOFT: f32 = 1.0;
    pub const GAIN: f32 = 1.8;
    pub const DIM: f32 = 0.65;
    pub const UNDER: f32 = 0.08;
    pub const UNDER_FULL: f32 = 0.24;
    pub const REACH: f32 = 0.55;
    pub const REACH_MIN: f32 = 24.0;
    pub const REACH_MAX: f32 = 96.0;
    pub const NEAR: f32 = 0.25;
    pub const MID: f32 = 0.35;
    pub const FAR: f32 = 0.4;
    pub const BOUNCE: f32 = 0.6;
    pub const TINT: f32 = 1.0;
}

/// The light of a press (`LIGHT`).
pub mod light {
    pub const STRENGTH: f32 = 0.3;
    pub const STRENGTH_DARK: f32 = 0.16;
    pub const SIZE: f32 = 0.9;
    pub const SIZE_MIN: f32 = 36.0;
    pub const SIZE_MAX: f32 = 180.0;
    pub const RISE: f32 = 0.24;
    pub const RISE_BOUNCE: f32 = 0.2;
    pub const FADE: f32 = 0.42;
}

/// The height the shading is designed for, in design units (`DESIGN_HEIGHT`).
pub const DESIGN_HEIGHT: f32 = 120.0;

/// Evaluates CSS `cubic-bezier(x1, y1, x2, y2)` at progress `x` in `0..=1`.
pub fn cubic_bezier(x1: f32, y1: f32, x2: f32, y2: f32, x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    if x <= 0.0 || x >= 1.0 {
        return x;
    }
    let cx = 3.0 * x1;
    let bx = 3.0 * (x2 - x1) - cx;
    let ax = 1.0 - cx - bx;
    let cy = 3.0 * y1;
    let by = 3.0 * (y2 - y1) - cy;
    let ay = 1.0 - cy - by;

    let sample_x = |t: f32| ((ax * t + bx) * t + cx) * t;
    let sample_dx = |t: f32| (3.0 * ax * t + 2.0 * bx) * t + cx;
    let sample_y = |t: f32| ((ay * t + by) * t + cy) * t;

    let mut lo = 0.0f32;
    let mut hi = 1.0f32;
    let mut t = x;
    for _ in 0..8 {
        let err = sample_x(t) - x;
        if err.abs() < 1e-6 {
            return sample_y(t);
        }
        if err < 0.0 {
            lo = t;
        } else {
            hi = t;
        }
        let d = sample_dx(t);
        let next = if d.abs() > 1e-6 {
            t - err / d
        } else {
            0.5 * (lo + hi)
        };
        t = if next > lo && next < hi {
            next
        } else {
            0.5 * (lo + hi)
        };
    }
    sample_y(t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_spring_overshoots_once_and_settles_on_its_target() {
        let mut s = Spring::at(0.0);
        let mut most: f32 = 0.0;
        let mut frames = 0;
        while s.step(1.0, springs::PRESS, 1.0 / 60.0) {
            most = most.max(s.x);
            frames += 1;
            assert!(frames < 600, "it never settled");
        }
        assert_eq!(s, Spring::at(1.0));
        // ζ 0.6: about 9.5 % past the target.
        assert!((1.08..1.11).contains(&most), "{most}");
    }

    #[test]
    fn a_critically_damped_spring_never_passes_its_target() {
        let mut s = Spring::at(0.0);
        while s.step(10.0, springs::BUD_IN, 1.0 / 120.0) {
            assert!(s.x <= 10.0 + 1e-4, "{}", s.x);
        }
        assert_eq!(s.x, 10.0);
    }
}
