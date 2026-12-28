//! Sample in AppKit points (positive y upwards); integrate in Tao pixels
//! (positive y downwards). Only release velocity leaves the sampler.
use super::{ledges::Ledges, Bounds, Point};
pub(super) const GRAVITY: f64 = 2100.;

#[cfg(any(target_os = "macos", test))]
#[derive(Default)]
struct Gesture {
    samples: std::collections::VecDeque<(f64, f64, f64)>,
}
#[cfg(any(target_os = "macos", test))]
impl Gesture {
    fn push(&mut self, seconds: f64, x: f64, y: f64) {
        self.samples.push_back((seconds, x, -y));
        while self.samples.front().is_some_and(|s| seconds - s.0 > 0.072) {
            self.samples.pop_front();
        }
    }
    fn release(&self) -> [f64; 2] {
        let Some(&(end, x, y)) = self.samples.back() else {
            return [0.; 2];
        };
        // Ignore a flick followed by a pause, and sub-pixel hand tremor.
        if end - self.samples[0].0 < 0.006
            || !self
                .samples
                .iter()
                .rev()
                .take_while(|s| end - s.0 <= 0.036)
                .any(|s| (s.1 - x).hypot(s.2 - y) > 3.)
        {
            return [0.; 2];
        }
        // Follow the last stroke if the hand reversed before release. Discard
        // older samples once they retreat from the stroke by more than jitter.
        let (_, ax, ay) = *self
            .samples
            .iter()
            .rev()
            .take_while(|s| end - s.0 <= 0.036)
            .last()
            .unwrap();
        let (dx, dy) = (x - ax, y - ay);
        let mut furthest = 0.0_f64;
        let mut start = self.samples.len() - 1;
        for (index, &(_, px, py)) in self.samples.iter().enumerate().rev() {
            let distance = (x - px) * dx + (y - py) * dy;
            if distance + 3. * dx.hypot(dy) < furthest {
                break;
            }
            furthest = furthest.max(distance);
            start = index;
        }
        if end - self.samples[start].0 < 0.006 {
            return [0.; 2];
        }
        // Regression against elapsed time avoids amplifying jitter between
        // consecutive mouse updates (they often repeat on a 60 Hz display).
        let mean = self.samples.range(start..).map(|s| s.0).sum::<f64>()
            / (self.samples.len() - start) as f64;
        let (mut xx, mut yy, mut tt) = (0., 0., 0.);
        for &(t, px, py) in self.samples.range(start..) {
            let dt = t - mean;
            xx += dt * (px - x);
            yy += dt * (py - y);
            tt += dt * dt;
        }
        [xx / tt, yy / tt]
    }
}

#[cfg(target_os = "macos")]
pub(super) fn track(epoch: u64) -> impl FnOnce() -> [f64; 2] {
    use objc2_app_kit::NSEvent;
    use std::time::{Duration, Instant};
    let mut gesture = Gesture::default();
    let clock = Instant::now();
    let initial = NSEvent::mouseLocation();
    gesture.push(0., initial.x, initial.y);
    move || {
        while super::EPOCH.load(super::SeqCst) == epoch {
            let down = NSEvent::pressedMouseButtons() & 1 != 0;
            let p = NSEvent::mouseLocation();
            gesture.push(clock.elapsed().as_secs_f64(), p.x, p.y);
            if !down {
                return gesture.release();
            }
            std::thread::sleep(Duration::from_millis(8));
        }
        [0.; 2]
    }
}

pub(super) struct Flight {
    x: f64,
    y: f64,
    vx: f64,
    vy: f64,
    scale: f64,
}
impl Flight {
    pub(super) fn launch(p: Point, scale: f64, [vx, vy]: [f64; 2]) -> Option<Self> {
        let speed = vx.hypot(vy);
        if !speed.is_finite() || speed < 140. {
            return None;
        }
        // Cap magnitude rather than the individual components to preserve aim.
        let gain = scale * (1650. / speed).min(1.);
        Some(Self {
            x: f64::from(p.x),
            y: f64::from(p.y),
            vx: vx * gain,
            vy: vy * gain,
            scale,
        })
    }
    pub(super) fn point(&self) -> Point {
        Point::new(self.x.round() as i32, self.y.round() as i32)
    }
    pub(super) fn rising(&self) -> bool {
        self.vy < 0.
    }
    // Exact constant-acceleration motion between contacts. Split the interval
    // at side walls and the ceiling, so a slow frame can't skip a ledge.
    pub(super) fn advance(&mut self, mut dt: f64, b: &Bounds, scene: &Ledges) -> bool {
        let g = GRAVITY * self.scale;
        let floor = f64::from(b.bottom);
        let ceiling = f64::from(b.y);
        let left = f64::from(b.x);
        let right = f64::from(b.right);
        if left == right {
            self.vx = 0.;
        }
        while dt > 0. {
            if self.y >= floor && self.vy >= 0. {
                self.y = floor;
                // Sliding friction after a diagonal landing or a horizontal flick.
                let speed = self.vx.abs();
                let friction = 3100. * self.scale;
                let t = dt.min(speed / friction);
                self.x += (speed - 0.5 * friction * t) * t * self.vx.signum();
                self.vx = (speed - friction * t).max(0.) * self.vx.signum();
                if self.x < left || self.x > right {
                    self.x = self.x.clamp(left, right);
                    self.vx *= -0.38;
                }
                return self.vx.abs() < 12. * self.scale;
            }
            let wall = if self.vx > 0. {
                (right - self.x) / self.vx
            } else if self.vx < 0. {
                (left - self.x) / self.vx
            } else {
                f64::INFINITY
            };
            let d = self.vy * self.vy - 2. * g * (self.y - ceiling);
            let roof = if self.vy < 0. && d >= 0. {
                (-self.vy - d.sqrt()) / g
            } else {
                f64::INFINITY
            };
            let t = dt.min(wall).min(roof).max(0.);
            let at = |height: f64| {
                let disc = self.vy * self.vy + 2. * g * (height - self.y);
                if disc < 0. {
                    f64::INFINITY
                } else {
                    (-self.vy + disc.sqrt()) / g
                }
            };
            // Only the descending root counts. A throw can pass up through
            // a window and land on the same window on the way down.
            let ground = at(floor);
            if let Some((time, y)) = scene.intercept(t.min(ground), |y| {
                let time = at(f64::from(y));
                (time, self.x + self.vx * time)
            }) {
                self.x += self.vx * time;
                self.y = f64::from(y);
                return true;
            }
            let step = t.min(ground);
            self.x = (self.x + self.vx * step).clamp(left, right);
            self.y = (self.y + step * (self.vy + 0.5 * g * step)).clamp(ceiling, floor);
            self.vy += g * step;
            dt -= step;
            if step == ground {
                self.y = floor;
                self.vy = 0.;
                self.vx *= 0.62;
            }
            if step == roof {
                self.y = ceiling;
                self.vy = self.vy.abs() * 0.24;
            }
            if step == wall {
                self.vx *= -0.45;
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const SCREEN: Bounds = Bounds {
        x: 0,
        y: 0,
        right: 1200,
        bottom: 800,
    };

    #[test]
    fn release_uses_the_last_stroke_and_forgets_a_paused_flick() {
        let mut g = Gesture::default();
        for i in 0..=10 {
            let t = i as f64 * 0.008;
            g.push(t, 500. * t, 1000. * t);
        }
        let [vx, vy] = g.release();
        assert!((vx - 500.).abs() < 1e-6 && (vy + 1000.).abs() < 1e-6);
        for i in 1..=4 {
            let t = i as f64 * 0.008;
            g.push(0.08 + t, 40., 80. - 700. * t);
        }
        let [vx, vy] = g.release();
        assert!(vx.abs() < 1e-6 && (vy - 700.).abs() < 1e-6);
        for i in 1..=6 {
            g.push(0.112 + i as f64 * 0.008, 40. + (i % 2) as f64, 57.6);
        }
        assert_eq!(g.release(), [0.; 2]);
    }
    #[test]
    fn ignores_slow_releases_and_caps_speed_without_changing_angle() {
        let start = Point::new(200, 500);
        assert!(Flight::launch(start, 1., [70., -80.]).is_none());
        let f = Flight::launch(start, 1., [-3000., -4000.]).unwrap();
        assert!((f.vx + 990.).abs() < 1e-6 && (f.vy + 1320.).abs() < 1e-6);
    }
    #[test]
    fn arc_matches_the_apex_and_return_height_across_frame_rates_and_scales() {
        let scene = Ledges::empty();
        for scale in [1, 2] {
            let b = Bounds {
                right: 1200 * scale,
                bottom: 800 * scale,
                ..SCREEN
            };
            let launch = || {
                Flight::launch(
                    Point::new(200 * scale, 500 * scale),
                    scale as f64,
                    [400., -840.],
                )
                .unwrap()
            };
            let mut f = launch();
            assert!(!f.advance(0.2, &b, &scene));
            assert!(f.rising());
            assert_eq!(f.point(), Point::new(280 * scale, 374 * scale));
            assert!(!f.advance(0.2, &b, &scene));
            assert_eq!(f.point(), Point::new(360 * scale, 332 * scale));
            assert!(!f.advance(0.4, &b, &scene));
            assert!(!f.rising());
            assert_eq!(f.point(), Point::new(520 * scale, 500 * scale));
            let mut frames = launch();
            for _ in 0..48 {
                assert!(!frames.advance(1. / 60., &b, &scene));
            }
            assert_eq!(frames.point(), f.point());
        }
    }
    #[test]
    fn toss_from_floor_returns_and_slides_to_rest_within_bounds() {
        let scene = Ledges::empty();
        let mut f = Flight::launch(Point::new(200, 800), 1., [400., -840.]).unwrap();
        assert!(!f.advance(0.4, &SCREEN, &scene));
        assert_eq!(f.point(), Point::new(360, 632));
        assert!(f.advance(1., &SCREEN, &scene));
        assert_eq!(f.point(), Point::new(530, 800));
        let mut corner = Flight::launch(Point::new(1200, 0), 1., [800., -600.]).unwrap();
        assert!(!corner.advance(0.1, &SCREEN, &scene));
        assert!(corner.point().x < 1200 && corner.point().y > 0 && !corner.rising());
        assert!(corner.advance(2., &SCREEN, &scene));
        assert_eq!(corner.point().y, 800);
    }
}
