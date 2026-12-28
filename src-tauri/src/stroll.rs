//! Move the actual transparent window in physical coordinates. A new mode,
//! pointer interaction or notification invalidates the active walk.
mod flight;
mod ledges;
use flight::{Flight, GRAVITY};
use serde_json::json;
use std::{
    sync::atomic::{AtomicU64, AtomicU8, Ordering::SeqCst},
    time::{Duration, Instant},
};
use tauri::{Monitor, PhysicalPosition, WebviewWindow};

const ROAM: u8 = 1;
const STAY: u8 = 2;
const FLOOR: u8 = 3;
// Only geometry is held, and only between samples on the same screen.
static LAST: std::sync::Mutex<Option<(Bounds, ledges::Ledges)>> = std::sync::Mutex::new(None);
static MODE: AtomicU8 = AtomicU8::new(0);
static EPOCH: AtomicU64 = AtomicU64::new(0);

pub fn stop() {
    EPOCH.fetch_add(1, SeqCst);
}
pub fn mode(name: &str) {
    MODE.store(
        match name {
            "free" => ROAM,
            "floor" => FLOOR,
            "stay" => STAY,
            _ => 0,
        },
        SeqCst,
    );
    stop();
    *LAST.lock().unwrap() = None;
}
pub fn remember(main: &WebviewWindow, p: PhysicalPosition<i32>) {
    if MODE.load(SeqCst) == STAY {
        let _ = main.eval(format!("window.petPosition?.({},{})", p.x, p.y));
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Bounds {
    x: i32,
    y: i32,
    right: i32,
    bottom: i32,
}
impl Bounds {
    fn screen(m: &Monitor, pet: &WebviewWindow) -> Result<Self, String> {
        let area = m.work_area();
        let size = pet.outer_size().map_err(|e| e.to_string())?;
        let (x, y) = (area.position.x, area.position.y);
        Ok(Self {
            x,
            y,
            right: x + area.size.width.saturating_sub(size.width) as i32,
            bottom: y + area.size.height.saturating_sub(size.height) as i32,
        })
    }
    fn clamp(&self, x: i32, y: i32) -> PhysicalPosition<i32> {
        PhysicalPosition::new(x.clamp(self.x, self.right), y.clamp(self.y, self.bottom))
    }
    // Reach the edge before reversing. Never interpolate from a stale height
    // (e.g. when the Dock changes size between two walks).
    fn along_floor(&self, x: i32, dx: i32) -> PhysicalPosition<i32> {
        let x = x.clamp(self.x, self.right);
        let step = if (x == self.x && dx < 0) || (x == self.right && dx > 0) {
            -dx
        } else {
            dx
        };
        self.clamp(x + step, self.bottom)
    }
    fn destination(&self, p: PhysicalPosition<i32>, dx: i32, dy: i32) -> PhysicalPosition<i32> {
        let reflect = |n: i32, d: i32, min: i32, max: i32| {
            if (min..=max).contains(&(n + d)) {
                n + d
            } else {
                n - d
            }
        };
        self.clamp(
            reflect(p.x, dx, self.x, self.right),
            reflect(p.y, dy, self.y, self.bottom),
        )
    }
}
pub fn restore(pet: &WebviewWindow, (x, y): (i32, i32)) -> Result<bool, String> {
    for screen in pet.available_monitors().map_err(|e| e.to_string())? {
        let area = screen.work_area();
        let (l, t) = (area.position.x, area.position.y);
        if (l..l + area.size.width as i32).contains(&x)
            && (t..t + area.size.height as i32).contains(&y)
        {
            pet.set_position(Bounds::screen(&screen, pet)?.clamp(x, y))
                .map_err(|e| e.to_string())?;
            return Ok(true);
        }
    }
    Ok(false)
}

pub fn ground(pet: &WebviewWindow, main: &WebviewWindow, visible: bool) -> Result<(), String> {
    let reference = if visible { pet } else { main };
    let screen = reference
        .current_monitor()
        .map_err(|e| e.to_string())?
        .or(pet.primary_monitor().map_err(|e| e.to_string())?)
        .ok_or("No screen")?;
    let bounds = Bounds::screen(&screen, pet)?;
    let x = if visible {
        pet.outer_position().map_err(|e| e.to_string())?.x
    } else {
        bounds.right - (25. * screen.scale_factor()).round() as i32
    };
    pet.set_position(bounds.clamp(x, bounds.bottom))
        .map_err(|e| e.to_string())
}

// AppKit can take over pointer events until the native drag ends. Start
// sampling before entering its drag loop and discard cancelled gestures.
pub async fn drag(pet: &WebviewWindow, throwable: bool) -> Result<Option<[f64; 2]>, String> {
    #[cfg(target_os = "macos")]
    if throwable {
        let tracker = tauri::async_runtime::spawn_blocking(flight::track(EPOCH.load(SeqCst)));
        if let Err(error) = pet.start_dragging() {
            stop();
            return Err(error.to_string());
        }
        return tracker.await.map(Some).map_err(|e| e.to_string());
    }
    #[cfg(not(target_os = "macos"))]
    let _ = throwable;
    pet.start_dragging().map_err(|e| e.to_string())?;
    Ok(None)
}

pub enum Motion {
    Walk(f64, f64, u64),
    Settle {
        instant: bool,
        released: bool,
        velocity: [f64; 2],
    },
    Jump(bool),
}

struct Trip {
    pet: WebviewWindow,
    bounds: Bounds,
    scale: f64,
    epoch: u64,
    mode: u8,
}
type Point = PhysicalPosition<i32>;
type Response = Result<serde_json::Value, String>;

// Accelerate for a third of a second, then slide at a steady speed.
// Return both distance and velocity in logical points for a continuous release.
fn slide_motion(t: f64) -> (f64, f64) {
    let speed = 150.;
    let ramp = t.min(1. / 3.);
    let velocity = speed * ramp * 3.;
    (velocity * (t - 0.5 * ramp), velocity)
}
fn fall_y(start: i32, end: i32, scale: f64, seconds: f64, velocity: f64) -> i32 {
    (start + (scale * seconds * (velocity + 0.5 * GRAVITY * seconds)).round() as i32).min(end)
}
// Reach, pull in short strokes, then step onto the horizontal surface.
fn climb_point(start: Point, grip: Point, end: Point, duration: f64, t: f64) -> Point {
    let ease = |f: f64| f * f * (3. - 2. * f);
    let mix = |a: i32, b: i32, f: f64| a + (f64::from(b - a) * f).round() as i32;
    let x = if t < 0.14 {
        mix(start.x, grip.x, ease(t / 0.14))
    } else {
        mix(
            grip.x,
            end.x,
            ease(((t - 0.14 - duration) / 0.24).clamp(0., 1.)),
        )
    };
    let progress = ((t - 0.14) / duration).clamp(0., 1.);
    let strokes = (duration / 0.42).round().max(1.);
    let phase = strokes * progress;
    let rise = (phase.floor() + ease(phase.fract())) / strokes;
    Point::new(x, mix(start.y, end.y, rise))
}
impl Trip {
    fn observe(&self, p: Point) -> (ledges::Ledges, Option<i32>) {
        let now = ledges::Ledges::scan(&self.bounds, self.scale);
        let mut last = LAST.lock().unwrap();
        if !self.valid() {
            return (now, None);
        }
        let rise = last
            .as_ref()
            .filter(|(bounds, _)| bounds == &self.bounds)
            .and_then(|(_, prev)| now.lift(prev, p, self.bounds.bottom));
        *last = Some((self.bounds, now.clone()));
        (now, rise)
    }

    fn valid(&self) -> bool {
        MODE.load(SeqCst) == self.mode && EPOCH.load(SeqCst) == self.epoch
    }
    fn place(&self, p: Point) -> Result<(), String> {
        if self.valid() {
            self.pet.set_position(p).map_err(|e| e.to_string())?;
        }
        Ok(())
    }
    fn result(&self, p: Point) -> Response {
        Ok(
            json!({"perched":p.y<self.bounds.bottom,"watchFloor":cfg!(target_os="macos") && self.mode==FLOOR}),
        )
    }
    fn land(&self, p: Point, instant: bool, velocity: f64) -> Response {
        let b = &self.bounds;
        let (scene, up) = self.observe(p);
        if let Some(y) = up {
            self.place(b.clamp(p.x, y))?;
            return Ok(json!({"perched":true,"lifted":true,"watchFloor":true}));
        }
        let mut end = scene.landing(p, b.bottom, 1);
        if end <= p.y || instant {
            let target = b.clamp(p.x, end);
            if p != target {
                self.place(target)?;
            }
            return self.result(target);
        }
        if !self.valid() {
            return Ok(json!(false));
        }
        let _ = self.pet.eval("window.airborne?.('fall')");
        let clock = Instant::now();
        let mut checked = clock;
        let mut pos = p;
        while self.valid() {
            if checked.elapsed() >= Duration::from_millis(100) {
                let (scene, up) = self.observe(pos);
                end = up.unwrap_or_else(|| scene.landing(pos, b.bottom, 0));
                checked = Instant::now();
            }
            pos.y = fall_y(
                p.y,
                end,
                self.scale,
                clock.elapsed().as_secs_f64(),
                velocity,
            );
            self.place(pos)?;
            if pos.y == end {
                break;
            }
            std::thread::sleep(Duration::from_millis(16));
        }
        self.result(pos)
    }
    fn toss(&self, mut flight: Flight) -> Response {
        let b = &self.bounds;
        let (mut scene, _) = self.observe(flight.point());
        let mut last = Instant::now();
        let mut checked = last;
        let mut rising = flight.rising();
        if !self.valid() {
            return Ok(json!(false));
        }
        let _ = self.pet.eval(if rising {
            "window.airborne?.('toss')"
        } else {
            "window.airborne?.('fall')"
        });
        while self.valid() {
            if checked.elapsed() >= Duration::from_millis(70) {
                let p = flight.point();
                let (next, lift) = self.observe(p);
                if let Some(y) = lift.filter(|_| !flight.rising()) {
                    let end = b.clamp(p.x, y);
                    self.place(end)?;
                    return self.result(end);
                }
                scene = next;
                checked = Instant::now();
            }
            let now = Instant::now();
            let landed = flight.advance((now - last).as_secs_f64(), b, &scene);
            last = now;
            if rising && !flight.rising() {
                rising = false;
                let _ = self.pet.eval("window.airborne?.('fall')");
            }
            let pos = flight.point();
            self.place(pos)?;
            if landed {
                return self.result(pos);
            }
            std::thread::sleep(Duration::from_millis(16));
        }
        Ok(json!(false))
    }
    fn slide(&self, start: Point, side: ledges::Side, mut surfaces: ledges::Ledges) -> Response {
        let b = &self.bounds;
        // Ease the pet's centre outside the corner so the hands meet the edge.
        let grip = b
            .clamp(
                side.edge + side.dir * (23. * self.scale).round() as i32,
                start.y,
            )
            .x;
        if !self.valid() {
            return Ok(json!(false));
        }
        if (grip - side.edge) * side.dir < 1 || surfaces.until(side, start.y).is_none() {
            return self.land(start, false, 0.);
        }
        let phase = if side.dir < 0 {
            "slide-left"
        } else {
            "slide-right"
        };
        let _ = self.pet.eval(format!("window.airborne?.('{phase}')"));
        let clock = Instant::now();
        let mut checked = clock;
        let mut pos = start;
        let mut velocity = 0.;
        while self.valid() {
            if checked.elapsed() >= Duration::from_millis(100) {
                surfaces = ledges::Ledges::scan(b, self.scale);
                checked = Instant::now();
            }
            let Some(bottom) = surfaces.until(side, pos.y) else {
                break;
            };
            let t = clock.elapsed().as_secs_f64();
            let blend = 1. - (1. - t / 0.22).max(0.).powi(3);
            pos.x = start.x + (f64::from(grip - start.x) * blend).round() as i32;
            let limit = bottom.min(surfaces.landing(pos, b.bottom, 1));
            let (distance, speed) = slide_motion(t);
            velocity = speed;
            pos.y = (start.y + (distance * self.scale).round() as i32).min(limit);
            self.place(pos)?;
            if pos.y >= limit {
                break;
            }
            std::thread::sleep(Duration::from_millis(16));
        }
        if !self.valid() {
            return Ok(json!(false));
        }
        self.land(pos, false, velocity)
    }
    fn climb(&self, start: Point, side: ledges::Side, end: Point) -> Response {
        let b = &self.bounds;
        let grip = b.clamp(
            side.edge + side.dir * (23. * self.scale).round() as i32,
            start.y,
        );
        let phase = if side.dir < 0 {
            "climb-left"
        } else {
            "climb-right"
        };
        if !self.valid() {
            return Ok(json!(false));
        }
        let _ = self.pet.eval(format!("window.airborne?.('{phase}')"));
        let clock = Instant::now();
        let mut checked = clock;
        let mut pos = start;
        let duration = (f64::from(start.y - end.y) / self.scale / 135.).max(0.22);
        while self.valid() {
            if checked.elapsed() >= Duration::from_millis(70) {
                let now = ledges::Ledges::scan(b, self.scale);
                if now.climb_end(side, start.y) != Some(end) {
                    return self.land(pos, false, 0.);
                }
                checked = Instant::now();
            }
            let t = clock.elapsed().as_secs_f64();
            pos = climb_point(start, grip, end, duration, t);
            self.place(b.clamp(pos.x, pos.y))?;
            if t >= duration + 0.38 {
                break;
            }
            std::thread::sleep(Duration::from_millis(16));
        }
        if !self.valid() {
            return Ok(json!(false));
        }
        self.land(end, false, 0.)
    }
    fn jump(&self, start: Point, instant: bool) -> Response {
        let b = &self.bounds;
        let Some(end) = ledges::Ledges::scan(b, self.scale).jump(start) else {
            return Ok(json!({"unavailable":true,"perched":start.y<b.bottom}));
        };
        if !self.valid() {
            return Ok(json!(false));
        }
        if instant {
            self.place(end)?;
            return self.result(end);
        }
        let _ = self.pet.eval("window.airborne?.('jump')");
        let apex = b.y.max(end.y - (38. * self.scale) as i32);
        let up = (f64::from(start.y - apex) / (0.5 * GRAVITY * self.scale)).sqrt();
        let down = (f64::from(end.y - apex) / (0.5 * GRAVITY * self.scale)).sqrt();
        let clock = Instant::now();
        while self.valid() {
            let t = clock.elapsed().as_secs_f64().min(up + down);
            let x = start.x + (f64::from(end.x - start.x) * t / (up + down)).round() as i32;
            let y = apex + (0.5 * GRAVITY * self.scale * (t - up).powi(2)).round() as i32;
            self.place(b.clamp(x, y))?;
            if t >= up + down {
                break;
            }
            std::thread::sleep(Duration::from_millis(16));
        }
        self.land(end, false, 0.)
    }
    fn walk(&self, start: Point, dx: f64, dy: f64, bonus: u64) -> Response {
        let b = &self.bounds;
        let dx = (dx.clamp(-420., 420.) * self.scale) as i32;
        let floor = self.mode == FLOOR;
        let end = if floor {
            let mut goal = b.along_floor(start.x, dx);
            goal.y = start.y;
            goal
        } else {
            b.destination(start, dx, (dy.clamp(-210., 210.) * self.scale) as i32)
        };
        let (x, y) = (f64::from(end.x - start.x), f64::from(end.y - start.y));
        let speed = 90. * (1. + bonus as f64 / 100.);
        let seconds = (x.hypot(y) / self.scale / speed).clamp(0.5, 6.);
        let mut previous = start;
        let mut surfaces = floor.then(|| {
            let (scene, up) = self.observe(start);
            if let Some(y) = up {
                previous.y = y
            }
            scene
        });
        if !self.valid() {
            return Ok(json!(false));
        }
        self.pet
            .eval(format!(
                "window.gait?.({},{})",
                x < 0.,
                floor && previous.y < b.bottom
            ))
            .map_err(|e| e.to_string())?;
        let clock = Instant::now();
        let mut checked = clock;
        while self.valid() {
            let t = (clock.elapsed().as_secs_f64() / seconds).min(1.);
            let f = if floor { t } else { t * t * (3. - 2. * t) };
            let mut p = b.clamp(
                start.x + (x * f).round() as i32,
                start.y + (y * f).round() as i32,
            );
            if let Some(platforms) = surfaces.as_mut() {
                if checked.elapsed() >= Duration::from_millis(65) {
                    let (now, up) = self.observe(previous);
                    *platforms = now;
                    if let Some(y) = up {
                        previous.y = y;
                    }
                    checked = Instant::now();
                }
                p.y = previous.y;
                if let Some((side, top)) = platforms.climb(previous, p, b.bottom) {
                    return self.climb(previous, side, top);
                }
                if platforms.landing(p, b.bottom, 1) > p.y + 1 {
                    if let Some(side) = platforms.crossed(previous, p) {
                        return self.slide(p, side, ledges::Ledges::scan(b, self.scale));
                    }
                    return self.land(p, false, 0.);
                }
            }
            self.place(p)?;
            previous = p;
            if t >= 1. {
                break;
            }
            std::thread::sleep(Duration::from_millis(33));
        }
        self.result(previous)
    }
}

pub async fn motion(pet: WebviewWindow, action: Motion) -> Response {
    let mode = MODE.load(SeqCst);
    if mode != FLOOR && !(mode == ROAM && matches!(action, Motion::Walk(..))) {
        return Ok(json!(false));
    }
    let epoch = EPOCH.fetch_add(1, SeqCst) + 1;
    super::work(move || {
        if !pet.is_visible().unwrap_or(false) {
            return Ok(json!(false));
        }
        let screen = pet
            .current_monitor()
            .map_err(|e| e.to_string())?
            .ok_or("No screen")?;
        let scale = screen.scale_factor();
        let bounds = Bounds::screen(&screen, &pet)?;
        let current = pet.outer_position().map_err(|e| e.to_string())?;
        let start = bounds.clamp(current.x, current.y);
        let trip = Trip {
            pet,
            bounds,
            scale,
            epoch,
            mode,
        };
        if start != current {
            trip.place(start)?;
        }
        match action {
            Motion::Walk(dx, dy, bonus) => trip.walk(start, dx, dy, bonus),
            Motion::Settle {
                instant,
                released,
                velocity,
            } => {
                if released && !instant {
                    if let Some(flight) = Flight::launch(start, scale, velocity) {
                        return trip.toss(flight);
                    }
                }
                if released && !instant && start.y < trip.bounds.bottom {
                    let surfaces = ledges::Ledges::scan(&trip.bounds, scale);
                    if surfaces.landing(start, trip.bounds.bottom, 1) > start.y + 1 {
                        if let Some(side) = surfaces.nearby(start, (34. * scale).round() as i32) {
                            return trip.slide(start, side, surfaces);
                        }
                    }
                }
                trip.land(start, instant, 0.)
            }
            Motion::Jump(instant) => trip.jump(start, instant),
        }
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gravity_accelerates_and_clamps_to_the_landing() {
        assert_eq!(fall_y(-100, 500, 2., 0., 0.), -100);
        assert_eq!(fall_y(-100, 500, 2., 0.1, 0.), -79);
        assert_eq!(fall_y(-100, 500, 2., 0.2, 0.), -16);
        assert_eq!(fall_y(-100, 500, 2., 1., 0.), 500);
    }
    #[test]
    fn slide_limits_speed_and_preserves_momentum_on_release() {
        assert_eq!(slide_motion(0.), (0., 0.));
        assert!(slide_motion(0.2).1 < 150.);
        let (distance, v) = slide_motion(1.);
        assert_eq!((distance, v), (125., 150.));
        assert_eq!(slide_motion(2.).0 - distance, 150.);
        assert!(fall_y(0, 500, 1., 0.1, v) > fall_y(0, 500, 1., 0.1, 0.));
        assert_eq!(fall_y(0, 20, 1., 0.1, v), 20);
    }
    #[test]
    fn floor_follows_work_area_and_turns_only_at_edges() {
        let mut b = Bounds {
            x: -2880,
            y: -1260,
            right: -360,
            bottom: -134,
        };
        assert_eq!(b.along_floor(-380, 600), PhysicalPosition::new(-360, -134));
        assert_eq!(b.along_floor(-360, 600), PhysicalPosition::new(-960, -134));
        b.bottom = -250;
        assert_eq!(
            b.along_floor(-2700, -400),
            PhysicalPosition::new(-2880, -250)
        );
        assert_eq!(
            b.along_floor(-2880, -400),
            PhysicalPosition::new(-2480, -250)
        );
        b.right = b.x;
        assert_eq!(b.along_floor(20, 600), PhysicalPosition::new(-2880, -250));
    }
    #[test]
    fn steps_turn_at_edges_and_fit_negative_origin_displays() {
        let b = Bounds {
            x: -1440,
            y: -600,
            right: -180,
            bottom: 100,
        };
        assert_eq!(
            b.destination(PhysicalPosition::new(-200, 90), 360, 100),
            PhysicalPosition::new(-560, -10)
        );
        assert_eq!(
            b.destination(PhysicalPosition::new(-1440, -600), -200, -70),
            PhysicalPosition::new(-1240, -530)
        );
        assert_eq!(b.clamp(12, 800), PhysicalPosition::new(-180, 100));
    }

    #[test]
    fn climbing_pulls_vertically_before_stepping_onto_the_ledge() {
        let (start, grip, end) = (
            Point::new(-12, 420),
            Point::new(-13, 420),
            Point::new(40, 60),
        );
        let frame = |t| climb_point(start, grip, end, 2.5, t);
        assert_eq!(frame(0.), start);
        assert_eq!(frame(0.14), grip);
        assert_eq!(frame(1.).x, grip.x);
        let mut previous = start;
        for i in 1..=300 {
            let p = frame(f64::from(i) / 100.);
            assert!(p.y <= previous.y && p.y >= end.y);
            if p.y > end.y {
                assert!(p.x <= start.x);
            }
            previous = p;
        }
        assert_eq!(previous, end);
    }
}
