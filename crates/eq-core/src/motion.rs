//! How a shown value follows the value the user set: on a spring, with a little overshoot.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spring {
    pub x: f32,
    pub v: f32,
    pub target: f32,
}

/// Stiffness and damping taken from the mock-up the owner approved: quick, with about 7 % overshoot.
const STIFFNESS: f32 = 170.0;
const DAMPING: f32 = 17.0;
/// A frame longer than this is treated as this long, so a window that was hidden does not fling the value.
const MAX_DT: f32 = 0.032;
const REST: f32 = 0.001;

impl Spring {
    pub fn at(x: f32) -> Spring {
        Spring { x, v: 0.0, target: x }
    }

    pub fn step(&mut self, dt: f32) {
        if self.settled() {
            return;
        }
        let dt = dt.clamp(0.0, MAX_DT);
        self.v += (STIFFNESS * (self.target - self.x) - DAMPING * self.v) * dt;
        self.x += self.v * dt;
        if (self.target - self.x).abs() < REST && self.v.abs() < REST {
            self.jump();
        }
    }

    /// Whether it has arrived; while it has not, the window keeps asking for frames.
    pub fn settled(&self) -> bool {
        self.x == self.target && self.v == 0.0
    }

    /// Straight to the target, for people who asked Windows for less motion.
    pub fn jump(&mut self) {
        self.x = self.target;
        self.v = 0.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_spring_arrives_and_says_so() {
        let mut s = Spring::at(0.0);
        s.target = 6.0;
        let mut over = 0.0f32;
        for _ in 0..600 {
            s.step(1.0 / 120.0);
            over = over.max(s.x);
        }
        assert!(s.settled() && (s.x - 6.0).abs() < 0.01 && over > 6.0 && over < 7.0, "{s:?} {over}");
    }

    #[test]
    fn a_spring_at_rest_stays_settled() {
        let mut s = Spring::at(3.0);
        assert!(s.settled());
        s.step(0.016);
        assert_eq!(s, Spring { x: 3.0, v: 0.0, target: 3.0 });
    }

    #[test]
    fn a_long_frame_does_not_throw_it_off() {
        let mut s = Spring::at(0.0);
        s.target = 1.0;
        for _ in 0..40 {
            s.step(5.0); // a window that was hidden for five seconds
        }
        assert!(s.x.is_finite() && (s.x - 1.0).abs() < 0.2, "{s:?}");
    }

    #[test]
    fn jumping_is_for_reduced_motion() {
        let mut s = Spring::at(0.0);
        s.target = 9.0;
        s.jump();
        assert!(s.settled() && s.x == 9.0);
    }
}
