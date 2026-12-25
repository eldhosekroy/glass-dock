//! All movement in the dock: springs, the magnifying wave under the cursor and
//! the launch bounce. Pure maths, so it is the same at any refresh rate.

use std::f32::consts::PI;

/// How a spring feels: `speed` in radians per second, `damping` 1 = no overshoot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Feel {
    pub speed: f32,
    pub damping: f32,
}

/// Follows quickly without overshooting.
pub const SNAPPY: Feel = Feel { speed: 26.0, damping: 1.0 };
/// Settles with a barely visible overshoot, like the dock on a Mac.
pub const FLUID: Feel = Feel { speed: 17.0, damping: 0.82 };
/// Slower and softer, for things that appear and leave.
pub const SOFT: Feel = Feel { speed: 12.0, damping: 0.9 };
/// Follows the cursor closely; only hides the steps between two mouse events.
pub const TRACK: Feel = Feel { speed: 70.0, damping: 1.0 };

/// A value that moves to its target like a weight on a spring. The exact
/// solution is used, so it never becomes unstable after a slow frame.
#[derive(Clone, Copy, Debug)]
pub struct Spring {
    pub at: f32,
    pub to: f32,
    velocity: f32,
    feel: Feel,
}

impl Spring {
    pub const fn new(at: f32, feel: Feel) -> Spring {
        Spring { at, to: at, velocity: 0.0, feel }
    }

    /// Goes there at once.
    pub fn jump(&mut self, to: f32) {
        (self.at, self.to, self.velocity) = (to, to, 0.0);
    }

    /// Moves the value without changing where it is heading.
    pub fn nudge(&mut self, by: f32) {
        self.at += by;
    }

    pub fn moving(&self) -> bool {
        self.at != self.to || self.velocity != 0.0
    }

    /// Advances by `dt` seconds. `rest` is a distance too small to see.
    pub fn step(&mut self, dt: f32, rest: f32) {
        if !self.moving() {
            return;
        }
        let Feel { speed: w, damping: z } = self.feel;
        let (x, v) = (self.at - self.to, self.velocity);
        let decay = (-z * w * dt).exp();
        let (nx, nv) = if z < 1.0 {
            let wd = w * (1.0 - z * z).sqrt();
            let (sin, cos) = (wd * dt).sin_cos();
            let b = (v + z * w * x) / wd;
            let nx = decay * (x * cos + b * sin);
            (nx, decay * wd * (b * cos - x * sin) - z * w * nx)
        } else {
            let b = v + w * x;
            (decay * (x + b * dt), decay * (v - w * b * dt))
        };
        if nx.abs() < rest && nv.abs() < rest * w {
            (self.at, self.velocity) = (self.to, 0.0);
        } else {
            (self.at, self.velocity) = (self.to + nx, nv);
        }
    }
}

/// The wave that enlarges icons near the cursor.
///
/// It is a mapping from where things rest to where they are drawn. The point
/// under the cursor maps to itself, so the icon you aim at never slips away, and
/// neighbours are pushed aside by exactly the room the wave needs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wave {
    pub center: f32,
    /// Half the width of the wave.
    pub reach: f32,
    /// How much larger things get at the centre: 0 = not at all, 1 = twice.
    pub gain: f32,
}

impl Wave {
    /// Size at a resting position, 1 = normal.
    pub fn scale(&self, x: f32) -> f32 {
        let u = x - self.center;
        if u.abs() >= self.reach {
            return 1.0;
        }
        let c = (PI * u / (2.0 * self.reach)).cos();
        1.0 + self.gain * c * c
    }

    /// Where a resting position is drawn (the integral of `scale`).
    pub fn map(&self, x: f32) -> f32 {
        let u = (x - self.center).clamp(-self.reach, self.reach);
        x + self.gain * (u / 2.0 + self.reach / (2.0 * PI) * (PI * u / self.reach).sin())
    }
}

/// Seconds for one hop.
pub const HOP: f32 = 0.62;

/// Height of a launching icon, 0..1. It hops until `stop`, rounded up to a whole
/// hop so that it always lands. `None` once it is back on the dock.
pub fn bounce(t: f32, stop: f32) -> Option<f32> {
    let hops = (stop / HOP).ceil().max(1.0);
    if t >= hops * HOP {
        return None;
    }
    let p = (t / HOP).fract();
    Some(4.0 * p * (1.0 - p))
}

/// Eases 0..1 in and out.
pub fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(feel: Feel, fps: f32, seconds: f32) -> (Spring, f32) {
        let mut s = Spring::new(0.0, feel);
        s.to = 100.0;
        let mut highest = 0.0f32;
        for _ in 0..(fps * seconds) as usize {
            s.step(1.0 / fps, 0.05);
            highest = highest.max(s.at);
        }
        (s, highest)
    }

    #[test]
    fn springs_arrive_and_stop() {
        for feel in [SNAPPY, FLUID, SOFT, TRACK] {
            let (s, highest) = run(feel, 60.0, 1.5);
            assert_eq!(s.at, 100.0);
            assert!(!s.moving());
            assert!(highest < 103.0, "{feel:?} overshoots to {highest}");
        }
    }

    #[test]
    fn springs_look_the_same_at_any_refresh_rate() {
        for feel in [SNAPPY, FLUID, SOFT] {
            let slow = run(feel, 60.0, 0.1).0.at;
            let fast = run(feel, 240.0, 0.1).0.at;
            assert!((slow - fast).abs() < 0.05, "{feel:?}: {slow} and {fast}");
        }
    }

    #[test]
    fn a_long_pause_cannot_break_a_spring() {
        let mut s = Spring::new(0.0, FLUID);
        s.to = 1.0;
        s.step(30.0, 0.001);
        assert_eq!(s.at, 1.0);
    }

    #[test]
    fn the_wave_keeps_the_cursor_still_and_never_overlaps() {
        let wave = Wave { center: 340.0, reach: 150.0, gain: 0.8 };
        assert_eq!(wave.map(340.0), 340.0);
        assert!((wave.scale(340.0) - 1.8).abs() < 1e-5);
        let mut last = wave.map(0.0);
        for x in 1..800 {
            let at = wave.map(x as f32);
            // The step between neighbours is the local size, never less than 1.
            assert!(at - last > 0.999, "at {x}");
            assert!((at - last - wave.scale(x as f32 - 0.5)).abs() < 0.01);
            last = at;
        }
    }

    #[test]
    fn the_wave_always_needs_the_same_room() {
        let width = |c| {
            let wave = Wave { center: c, reach: 150.0, gain: 0.8 };
            wave.map(1000.0) - wave.map(0.0)
        };
        assert!((width(300.0) - width(512.3)).abs() < 1e-2);
        assert!((width(300.0) - 1120.0).abs() < 1e-2);
    }

    #[test]
    fn bouncing_always_lands() {
        assert_eq!(bounce(0.0, 1.0), Some(0.0));
        assert!((bounce(HOP / 2.0, 1.0).unwrap() - 1.0).abs() < 1e-5);
        assert!(bounce(1.1, 1.0).is_some()); // stopped in mid-air: finishes the hop
        assert_eq!(bounce(2.0 * HOP, 1.0), None);
        assert_eq!(bounce(HOP * 1.01, 0.0), None);
    }
}
