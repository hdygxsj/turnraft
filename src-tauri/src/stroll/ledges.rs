//! Geometry only. Quartz and Tao both use the top left of the primary
//! display as origin. Convert Quartz points to the pet display's pixels.
use super::{Bounds, Point};

#[derive(Clone, Copy, Debug)]
struct Rect {
    id: i64,
    left: i32,
    right: i32,
    top: i32,
    bottom: i32,
}

#[cfg(target_os = "macos")]
fn windows(scale: f64) -> Vec<Rect> {
    use core_foundation::{
        base::{CFType, TCFType},
        dictionary::CFDictionary,
        number::CFNumber,
        string::CFString,
    };
    use core_graphics::{geometry::CGRect, window::*};
    let Some(info) = copy_window_info(
        kCGWindowListOptionOnScreenOnly | kCGWindowListExcludeDesktopElements,
        kCGNullWindowID,
    ) else {
        return Vec::new();
    };
    // SAFETY: Quartz returns a retained array of CFDictionary objects with
    // CFString keys and CF values. Keep the array alive during iteration.
    let (layer, alpha, bounds, number) = unsafe {
        (
            CFString::wrap_under_get_rule(kCGWindowLayer),
            CFString::wrap_under_get_rule(kCGWindowAlpha),
            CFString::wrap_under_get_rule(kCGWindowBounds),
            CFString::wrap_under_get_rule(kCGWindowNumber),
        )
    };
    let px = |p: f64| (p * scale).round() as i32;
    info.iter()
        .filter_map(|raw| {
            let entry =
                unsafe { CFDictionary::<CFString, CFType>::wrap_under_get_rule((*raw).cast()) };
            // Ordinary windows only. Ignore the always-on-top pet, menus, Dock, etc.
            if entry.find(&layer)?.downcast::<CFNumber>()?.to_i32()? != 0
                || entry.find(&alpha)?.downcast::<CFNumber>()?.to_f64()? <= 0.05
            {
                return None;
            }
            let r = CGRect::from_dict_representation(
                &entry.find(&bounds)?.downcast::<CFDictionary>()?,
            )?;
            if r.size.width < 40. || r.size.height < 24. {
                return None;
            }
            Some(Rect {
                id: entry.find(&number)?.downcast::<CFNumber>()?.to_i64()?,
                left: px(r.origin.x),
                right: px(r.origin.x + r.size.width),
                top: px(r.origin.y),
                bottom: px(r.origin.y + r.size.height),
            })
        })
        .collect()
}
#[cfg(not(target_os = "macos"))]
fn windows(_: f64) -> Vec<Rect> {
    Vec::new()
}

// Each span is expressed in pet window coordinates, not foot coordinates.
#[derive(Clone, Debug, PartialEq)]
struct Span {
    id: i64,
    first: i32,
    last: i32,
    y: i32,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Side {
    id: i64,
    pub edge: i32,
    pub dir: i32,
}
#[derive(Clone)]
pub(super) struct Ledges {
    spans: Vec<Span>,
    rects: Vec<Rect>,
    half: i32,
    height: i32,
}
impl Ledges {
    #[cfg(test)]
    pub(super) fn empty() -> Self {
        Self {
            spans: vec![],
            rects: vec![],
            half: 90,
            height: 162,
        }
    }
    pub fn scan(bounds: &Bounds, scale: f64) -> Self {
        Self::visible(
            windows(scale),
            bounds,
            (90. * scale).round() as i32,
            (162. * scale).round() as i32,
        )
    }
    fn visible(rects: Vec<Rect>, b: &Bounds, half: i32, height: i32) -> Self {
        let mut ledges = Vec::new();
        for (index, r) in rects.iter().enumerate() {
            let y = r.top - height;
            if !(b.y..b.bottom).contains(&y) {
                continue;
            }
            // Front-to-back order. Subtract sections covered by other windows.
            let mut pieces = vec![(r.left.max(b.x + half), r.right.min(b.right + half + 1))];
            for front in &rects[..index] {
                if front.top > r.top || front.bottom <= r.top {
                    continue;
                }
                let mut visible = Vec::new();
                for (a, z) in pieces {
                    if a < front.left {
                        visible.push((a, z.min(front.left)));
                    }
                    if z > front.right {
                        visible.push((a.max(front.right), z));
                    }
                }
                pieces = visible;
                if pieces.is_empty() {
                    break;
                }
            }
            for (a, z) in pieces {
                if z - a >= half / 3 {
                    ledges.push(Span {
                        id: r.id,
                        first: a - half,
                        last: z - half - 1,
                        y,
                    });
                }
            }
        }
        Self {
            spans: ledges,
            rects,
            half,
            height,
        }
    }
    // Retain the real window edges separately: a gap in a span caused by
    // occlusion is not a corner. All coordinates below are pet origins.
    fn sides(&self) -> impl Iterator<Item = Side> + '_ {
        self.rects.iter().flat_map(|r| {
            [
                Side {
                    id: r.id,
                    edge: r.left - self.half,
                    dir: -1,
                },
                Side {
                    id: r.id,
                    edge: r.right - self.half,
                    dir: 1,
                },
            ]
        })
    }

    // A top moving upwards through the feet can carry the pet. Compare IDs,
    // not just heights: opening a window or changing z-order isn't a lift.
    pub fn lift(&self, old: &Self, p: Point, floor: i32) -> Option<i32> {
        if self.height != old.height {
            return None;
        }
        let foot = p.x + self.half;
        self.spans
            .iter()
            .filter(|s| {
                if s.y >= p.y || !(s.first..=s.last).contains(&p.x) {
                    return false;
                }
                let Some(before) = old.rects.iter().find(|r| r.id == s.id) else {
                    return false;
                };
                let prior = before.top - self.height;
                // The bottom few points of a title bar can still be grabbed
                // when the rest of the window has been dragged off the screen.
                let tolerance = if p.y == floor { self.height / 4 } else { 1 };
                prior > s.y
                    && prior >= p.y - tolerance
                    && (before.left..before.right).contains(&foot)
                    && (prior >= floor
                        || old
                            .spans
                            .iter()
                            .any(|span| span.id == s.id && (span.first..=span.last).contains(&p.x)))
            })
            .map(|s| s.y)
            .min()
    }

    // A second window may interrupt a ledge in either stacking order. Catch
    // its near side only when walking towards it from a supported position.
    pub fn climb(&self, from: Point, to: Point, floor: i32) -> Option<(Side, Point)> {
        let dx = (to.x - from.x).signum();
        if dx == 0 || from.y >= floor || self.landing(from, floor, 1) > from.y + 1 {
            return None;
        }
        let reach = self.half / 4;
        self.sides()
            .filter(|side| {
                let gap = (from.x - side.edge) * side.dir;
                side.dir == -dx
                    && gap >= 0
                    && (to.x - side.edge) * side.dir <= reach
                    && self.spans.iter().any(|s| {
                        (s.y - from.y).abs() <= 1
                            && s.id != side.id
                            && (s.first..=s.last).contains(&from.x)
                            && (s.first..=s.last)
                                .contains(&(side.edge + if side.dir < 0 { -1 } else { 0 }))
                    })
            })
            .filter_map(|side| self.climb_end(side, from.y).map(|end| (side, end)))
            .min_by_key(|(side, _)| (from.x - side.edge).abs())
    }
    // Require an uninterrupted route up to an exposed top corner. The
    // lower support may meet the side but cannot cover the route above it.
    pub fn climb_end(&self, side: Side, y: i32) -> Option<Point> {
        let index = self.rects.iter().position(|r| r.id == side.id)?;
        let r = self.rects[index];
        let edge = if side.dir < 0 { r.left } else { r.right };
        let feet = y + self.height;
        if edge != side.edge + self.half || r.top >= feet - 1 || r.bottom < feet {
            return None;
        }
        let inside = edge + if side.dir < 0 { 0 } else { -1 };
        if self.rects[..index]
            .iter()
            .any(|f| f.left <= inside && inside < f.right && f.top < feet && f.bottom > r.top)
        {
            return None;
        }
        let corner = inside - self.half;
        let top = self
            .spans
            .iter()
            .find(|s| s.id == side.id && (s.first..=s.last).contains(&corner))?;
        let inset = (self.half / 3).min((top.last - top.first) / 2);
        Some(Point::new(corner - side.dir * inset, top.y))
    }
    // Only grab a corner that the pet actually crossed on this step.
    pub fn crossed(&self, from: Point, to: Point) -> Option<Side> {
        let dir = (to.x - from.x).signum();
        self.sides().find(|side| {
            let x = if dir < 0 { side.edge } else { side.edge - 1 };
            side.dir == dir
                && (from.x - x) * dir <= 0
                && (to.x - x) * dir > 0
                && self.spans.iter().any(|s| {
                    s.id == side.id
                        && (s.y - from.y).abs() <= 1
                        && (s.first..=s.last).contains(&from.x)
                        && (s.first..=s.last).contains(&x)
                })
        })
    }

    pub fn nearby(&self, p: Point, reach: i32) -> Option<Side> {
        self.sides()
            .filter(|s| {
                let gap = (p.x - s.edge) * s.dir;
                (0..=reach).contains(&gap) && self.until(*s, p.y).is_some()
            })
            .min_by_key(|s| (p.x - s.edge).abs())
    }

    // Find the end of the contiguous exposed portion of this side. Recheck
    // the window ID and position so a moved or closed window releases the pet.
    pub fn until(&self, side: Side, y: i32) -> Option<i32> {
        let index = self.rects.iter().position(|r| r.id == side.id)?;
        let r = self.rects[index];
        let edge = if side.dir < 0 { r.left } else { r.right };
        let feet = y + self.height;
        if edge != side.edge + self.half || feet < r.top - 1 || feet >= r.bottom {
            return None;
        }
        let mut end = r.bottom;
        for other in &self.rects[..index] {
            if other.left <= edge && other.right >= edge && other.bottom > feet {
                end = end.min(other.top);
            }
        }
        (end > feet).then_some(end - self.height)
    }
    pub fn landing(&self, p: Point, floor: i32, tolerance: i32) -> i32 {
        self.spans
            .iter()
            .filter(|s| (s.first..=s.last).contains(&p.x) && s.y >= p.y - tolerance)
            .map(|s| s.y)
            .min()
            .unwrap_or(floor)
    }
    pub fn intercept(
        &self,
        until: f64,
        crossing: impl Fn(i32) -> (f64, f64),
    ) -> Option<(f64, i32)> {
        self.spans
            .iter()
            .filter_map(|s| {
                let (time, x) = crossing(s.y);
                ((0.0..=until).contains(&time) && (s.first..=s.last).contains(&(x.round() as i32)))
                    .then_some((time, s.y))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
    }
    pub fn jump(&self, p: Point) -> Option<Point> {
        self.spans
            .iter()
            .filter(|s| s.y < p.y)
            .map(|s| {
                let inset = ((s.last - s.first) / 4).min(120);
                Point::new(p.x.clamp(s.first + inset, s.last - inset), s.y)
            })
            .min_by_key(|q| i64::from(q.x - p.x).pow(2) + i64::from(q.y - p.y).pow(2))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn toss_passes_up_through_windows_and_lands_on_visible_spans_only() {
        use crate::stroll::flight::Flight;
        let b = Bounds {
            x: -400,
            y: 30,
            right: 640,
            bottom: 680,
        };
        let scene = sample();
        let mut up = Flight::launch(Point::new(100, 200), 1., [0., -780.]).unwrap();
        assert!(!up.advance(0.36, &b, &scene));
        assert!(up.rising() && up.point().y < 78);
        assert!(up.advance(0.6, &b, &scene));
        assert_eq!(up.point(), Point::new(100, 78));
        // Use the horizontal position at impact, even within a skipped frame.
        for (x, vx, expected) in [
            (-100, 1100., Point::new(109, 78)),
            (-300, 900., Point::new(2, 158)),
        ] {
            let mut arc = Flight::launch(Point::new(x, 40), 1., [vx, 0.]).unwrap();
            assert!(arc.advance(1., &b, &scene));
            assert_eq!(arc.point(), expected);
        }
    }
    fn sample() -> Ledges {
        // Front window masks the middle of a wider one behind it.
        Ledges::visible(
            vec![
                Rect {
                    id: 400,
                    left: 100,
                    right: 400,
                    top: 240,
                    bottom: 520,
                },
                Rect {
                    id: 80,
                    left: -220,
                    right: 650,
                    top: 320,
                    bottom: 530,
                },
                Rect {
                    id: 310,
                    left: 10,
                    right: 720,
                    top: 550,
                    bottom: 720,
                },
            ],
            &Bounds {
                x: -400,
                y: 30,
                right: 640,
                bottom: 680,
            },
            90,
            162,
        )
    }
    #[test]
    fn falls_through_hidden_spans_then_stops_at_first_visible_top() {
        let l = sample();
        let land = |x, y| l.landing(Point::new(x, y), 680, 1);
        assert_eq!(land(100, 40), 78);
        assert_eq!(land(100, 90), 388);
        assert_eq!(land(100, 420), 680);
        assert_eq!(land(-190, 90), 158);
        assert_eq!(land(309, 78), 78);
        assert_eq!(land(310, 78), 158);
        assert_eq!(land(560, 158), 388);
        assert_eq!(land(630, 388), 680);
    }
    #[test]
    fn both_real_corners_slide_but_occlusion_and_disappearing_windows_do_not() {
        let mut l = sample();
        let left = l.crossed(Point::new(12, 78), Point::new(9, 78)).unwrap();
        let right = l.crossed(Point::new(309, 78), Point::new(312, 78)).unwrap();
        assert_eq!((left.edge, left.dir), (10, -1));
        assert_eq!((right.edge, right.dir), (310, 1));
        assert_eq!(l.until(left, 78), Some(358));
        assert_eq!(l.until(left, 358), None);
        assert_eq!(l.crossed(Point::new(9, 158), Point::new(12, 158)), None);
        assert_eq!(l.crossed(Point::new(8, 78), Point::new(5, 78)), None);
        assert_eq!(l.landing(Point::new(333, 90), 680, 1), 158);
        l.rects[0].right += 50;
        assert_eq!(l.until(right, 105), None);
        l.rects.clear();
        assert_eq!(l.until(left, 105), None);
    }
    #[test]
    fn drag_grabs_only_near_exposed_sides_and_stops_at_a_foreground_window() {
        let mut l = sample();
        let left = l.nearby(Point::new(-13, 180), 34).unwrap();
        assert_eq!(left.dir, -1);
        assert_eq!(l.nearby(Point::new(-25, 180), 34), None);
        assert_eq!(l.nearby(Point::new(15, 180), 34), None);
        assert_eq!(l.nearby(Point::new(5, 40), 34), None);
        l.rects.insert(
            0,
            Rect {
                id: 88,
                left: 30,
                right: 130,
                top: 380,
                bottom: 490,
            },
        );
        assert_eq!(l.until(left, 180), Some(218));
        assert_eq!(l.until(left, 230), None);
    }
    #[test]
    fn jump_aims_inside_visible_edge_and_requires_headroom() {
        let l = sample();
        let p = l.jump(Point::new(260, 680)).unwrap();
        assert_eq!(p.y, 388);
        assert_eq!(l.landing(p, 680, 1), 388);
        assert!(l.jump(Point::new(0, 78)).is_none());
        let top = Rect {
            id: 5,
            left: 0,
            right: 720,
            top: 31,
            bottom: 590,
        };
        let b = Bounds {
            x: 0,
            y: 30,
            right: 640,
            bottom: 680,
        };
        assert!(Ledges::visible(vec![top], &b, 90, 162).spans.is_empty());
    }
    fn layout(rects: Vec<Rect>) -> Ledges {
        Ledges::visible(
            rects,
            &Bounds {
                x: -400,
                y: 30,
                right: 640,
                bottom: 680,
            },
            90,
            162,
        )
    }
    fn window(id: i64, left: i32, right: i32, top: i32, bottom: i32) -> Rect {
        Rect {
            id,
            left,
            right,
            top,
            bottom,
        }
    }
    #[test]
    fn lift_follows_rising_support_and_catches_a_crossing_top() {
        let p = Point::new(100, 158);
        let before = layout(vec![window(1, 100, 420, 320, 520)]);
        let up = layout(vec![window(1, 100, 420, 250, 450)]);
        assert_eq!(up.lift(&before, p, 680), Some(88));
        assert_eq!(up.lift(&before, Point::new(100, 130), 680), Some(88));
        assert_eq!(up.lift(&before, Point::new(100, 220), 680), None);
        assert_eq!(up.lift(&up, p, 680), None);
        assert_eq!(before.lift(&up, Point::new(100, 88), 680), None);
        assert_eq!(
            up.lift(&layout(vec![window(2, 100, 420, 320, 520)]), p, 680),
            None
        );
        assert_eq!(up.lift(&before, Point::new(380, 158), 680), None);
        let covered = layout(vec![window(3, 100, 370, 170, 350), up.rects[0]]);
        assert_eq!(covered.lift(&before, p, 680), None);
        let low = layout(vec![window(1, 100, 420, 816, 1050)]);
        assert_eq!(up.lift(&low, Point::new(100, 680), 680), Some(88));
    }
    #[test]
    fn climb_up_a_staircase_in_both_directions_and_stacking_orders() {
        let l = sample();
        let (left, top) = l
            .climb(Point::new(-14, 158), Point::new(-11, 158), 680)
            .unwrap();
        assert_eq!((left.dir, left.edge, top), (-1, 10, Point::new(40, 78)));
        let (right, top) = l
            .climb(Point::new(334, 158), Point::new(331, 158), 680)
            .unwrap();
        assert_eq!((right.dir, right.edge, top), (1, 310, Point::new(279, 78)));
        assert!(l
            .climb(Point::new(334, 158), Point::new(337, 158), 680)
            .is_none());
        let stairs = layout(vec![
            window(3, 200, 600, 200, 430),
            window(2, 50, 500, 300, 500),
            window(1, -300, 400, 400, 660),
        ]);
        let (_, middle) = stairs
            .climb(Point::new(-64, 238), Point::new(-61, 238), 680)
            .unwrap();
        assert_eq!(middle, Point::new(-10, 138));
        let (_, high) = stairs
            .climb(Point::new(86, middle.y), Point::new(89, middle.y), 680)
            .unwrap();
        assert_eq!(high, Point::new(140, 38));
        let behind = layout(vec![l.rects[1], l.rects[0]]);
        assert!(behind
            .climb(Point::new(-14, 158), Point::new(-11, 158), 680)
            .is_some());
    }
    #[test]
    fn blocked_side_headroom_gaps_and_disappearing_targets_prevent_climbing() {
        let support = window(1, -150, 520, 360, 600);
        let higher = window(2, 100, 400, 200, 470);
        let scene = layout(vec![higher, support]);
        let p = Point::new(-13, 198);
        let to = Point::new(-10, 198);
        let (side, _) = scene.climb(p, to, 680).unwrap();
        for invalid in [
            vec![window(3, 50, 200, 248, 280), higher, support],
            vec![window(2, 100, 400, 120, 470), support],
            vec![window(2, 100, 400, 200, 346), support],
            vec![support],
        ] {
            let l = layout(invalid);
            assert_eq!(l.climb(p, to, 680), None);
            assert_eq!(l.climb_end(side, p.y), None);
        }
        assert!(layout(vec![window(2, 130, 430, 200, 470), support])
            .climb_end(side, p.y)
            .is_none());
        assert!(layout(vec![higher, window(1, -150, 89, 360, 600)])
            .climb(p, to, 680)
            .is_none());
    }
}
