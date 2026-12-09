//! Stairs that turn: a quarter turn (L) or a half turn (U) with winders.
//!
//! A turning stair is given by where it starts (the middle of the first
//! step's front edge), where it arrives (the middle of the last step's back
//! edge), its height, which way it turns, how wide it is and either how many
//! steps it has or how high one step should be. It runs along the axes of
//! its frame (the group's angle), so the corner is fixed by the two points
//! and the turn:
//!
//! - a quarter turn goes along one axis, then the other, the corner where
//!   the two runs meet;
//! - a half turn goes up one run, across, and back down the run beside it;
//!   the runs are as long as the steps need (`2 × rise + going ≈ 63 cm`), and
//!   the distance between the two points across sets the gap between them.
//!
//! The steps are cut along the walking line in the middle of the stair, all
//! with the same going. Around the corners they are winders: narrow at the
//! inner edge, wide at the outer one, turning gradually.
//!
//! The stair is a group: the box and [`TurnStair`] on it, one massive block
//! per step inside. [`build`] makes it; change the spec and build again.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::furniture::{Furniture, SolidShape};
use crate::geometry::Point2;
use crate::ids::FurnitureId;

/// Catalog id of a turning stair group.
pub const CATALOG: &str = "stairs-turn";
/// Catalog id of one of its steps.
pub const STEP_CATALOG: &str = "stair-step";

/// Which way a stair turns, walking up it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Turn {
    Left,
    #[default]
    Right,
}

/// How far a stair turns.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TurnKind {
    /// 90°: an L.
    #[default]
    Quarter,
    /// 180°: a U.
    Half,
}

/// How the steps are counted: a number of risers, or the height of one
/// (rounded to the count that divides the height evenly).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Steps {
    Count(u32),
    Rise(f64),
}

impl Default for Steps {
    fn default() -> Self {
        Self::Rise(18.0)
    }
}

/// What a turning stair is made from. Its height is the group's height.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct TurnStair {
    /// Middle of the first step's front edge, in the group's frame: cm from
    /// its centre, x along its width, y along its depth.
    pub bottom: [f64; 2],
    /// Middle of the last step's back edge, in the group's frame.
    pub top: [f64; 2],
    #[serde(default)]
    pub turn: Turn,
    #[serde(default)]
    pub kind: TurnKind,
    /// Clear width of the flight, cm.
    pub width: f64,
    #[serde(default)]
    pub steps: Steps,
}

/// Why a stair cannot be laid out.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum StairError {
    /// The width is outside 30–400 cm.
    Width(f64),
    /// Lower than 20 cm.
    Height(f64),
    /// A quarter turn needs the top this far off the bottom along both axes;
    /// it is `along_x` and `along_y`.
    QuarterTooClose {
        least: f64,
        along_x: f64,
        along_y: f64,
    },
    /// A half turn needs the two points at least the width apart across.
    HalfTooNarrow { width: f64, across: f64 },
    /// The steps did not fit around the turn.
    Turn,
}

impl std::fmt::Display for StairError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match *self {
            Self::Width(w) => write!(f, "width {w:.0} cm: give 30 to 400 cm"),
            Self::Height(h) => write!(f, "height {h:.0} cm: a stair needs at least 20 cm"),
            Self::QuarterTooClose {
                least,
                along_x,
                along_y,
            } => write!(
                f,
                "for a quarter turn the top must be at least {least:.0} cm off the bottom along both axes; it is {along_x:.0} and {along_y:.0}"
            ),
            Self::HalfTooNarrow { width, across } => write!(
                f,
                "for a half turn the two points must be at least the width ({width:.0} cm) apart across; they are {across:.0} cm"
            ),
            Self::Turn => f.write_str("the steps could not be laid out around this turn"),
        }
    }
}

impl std::error::Error for StairError {}

/// A stair laid out on the plan.
#[derive(Debug, Clone, PartialEq)]
pub struct StairLayout {
    /// Each step's tread on the plan, bottom first.
    pub treads: Vec<Vec<Point2>>,
    /// Height of one riser, cm.
    pub rise: f64,
    /// Going on the walking line, cm.
    pub going: f64,
    /// Walking line, bottom to top.
    pub walking: Vec<Point2>,
    /// Outline of the whole flight.
    pub outline: Vec<Point2>,
    /// Narrowest going at the inner edge, cm.
    pub narrowest: f64,
}

impl StairLayout {
    /// `2 × rise + going`, the stride a step asks for; 59–65 cm is comfortable.
    pub fn stride(&self) -> f64 {
        2.0f64.mul_add(self.rise, self.going)
    }
}

/// How much the winders tighten at the inner edge: the slope of the inner
/// position against the walking line in the middle of the turn.
const TIGHTEN: f64 = 0.5;
/// The stride a half turn is laid out for, cm.
const STRIDE: f64 = 63.0;

fn sub(a: Point2, b: Point2) -> (f64, f64) {
    (a.x - b.x, a.y - b.y)
}

fn add(p: Point2, d: (f64, f64), k: f64) -> Point2 {
    Point2::new(d.0.mul_add(k, p.x), d.1.mul_add(k, p.y))
}

fn dot(a: (f64, f64), b: (f64, f64)) -> f64 {
    a.0.mul_add(b.0, a.1 * b.1)
}

/// Positive when `b` turns right of `a` (clockwise, plan y down).
fn cross(a: (f64, f64), b: (f64, f64)) -> f64 {
    a.0.mul_add(b.1, -(a.1 * b.0))
}

fn unit(d: (f64, f64)) -> (f64, f64) {
    let n = d.0.hypot(d.1).max(1e-12);
    (d.0 / n, d.1 / n)
}

/// A polyline measured along its length.
struct Path {
    points: Vec<Point2>,
    /// Length up to each point.
    at: Vec<f64>,
}

impl Path {
    fn new(points: Vec<Point2>) -> Self {
        let mut at = vec![0.0];
        for pair in points.windows(2) {
            at.push(at[at.len() - 1] + pair[0].distance(pair[1]));
        }
        Self { points, at }
    }

    fn length(&self) -> f64 {
        self.at[self.at.len() - 1]
    }

    /// The segment `s` falls on: the last one starting at or before it.
    fn segment(&self, s: f64) -> usize {
        let last = self.points.len() - 2;
        (0..=last)
            .rev()
            .find(|&j| self.at[j] <= s + 1e-9 && self.at[j + 1] > self.at[j] + 1e-9)
            .unwrap_or(0)
    }

    fn dir(&self, j: usize) -> (f64, f64) {
        unit(sub(self.points[j + 1], self.points[j]))
    }

    fn point(&self, s: f64) -> Point2 {
        let j = self.segment(s);
        add(self.points[j], self.dir(j), s - self.at[j])
    }

    /// Points strictly between lengths `a` and `b`, in the order walked
    /// from `a` to `b`.
    fn between(&self, a: f64, b: f64) -> Vec<Point2> {
        let (lo, hi) = (a.min(b), a.max(b));
        let mut inside: Vec<Point2> = self
            .points
            .iter()
            .zip(&self.at)
            .filter(|(_, s)| **s > lo + 1e-6 && **s < hi - 1e-6)
            .map(|(p, _)| *p)
            .collect();
        if a > b {
            inside.reverse();
        }
        inside
    }
}

/// `line` moved `offset` cm sideways: to the right of the way it runs for a
/// positive offset. Its corners are square, so each new corner is the old
/// one moved along both normals.
fn offset(line: &[Point2], offset: f64) -> Vec<Point2> {
    let right = |a: Point2, b: Point2| {
        let d = unit(sub(b, a));
        (-d.1, d.0)
    };
    let n = line.len();
    (0..n)
        .map(|i| {
            let before = (i > 0).then(|| right(line[i - 1], line[i]));
            let after = (i + 1 < n).then(|| right(line[i], line[i + 1]));
            let shift = match (before, after) {
                (Some(a), Some(b)) => (a.0 + b.0, a.1 + b.1),
                (Some(a), None) | (None, Some(a)) => a,
                (None, None) => (0.0, 0.0),
            };
            add(line[i], shift, offset)
        })
        .collect()
}

/// Odd and monotone on −1..1, ends at ±1 with slope 1, slope `m` in the
/// middle: spreads positions out where `m > 1`, packs them where `m < 1`.
fn ease(u: f64, m: f64) -> f64 {
    let k = 1.0 - m;
    m * u + 2.0 * k * u.powi(3) - k * u.powi(5)
}

/// The number of risers for a height.
pub fn risers(steps: Steps, height: f64) -> u32 {
    let n = match steps {
        Steps::Count(n) => f64::from(n),
        Steps::Rise(r) if r > 1.0 => (height / r).round(),
        Steps::Rise(_) => (height / 18.0).round(),
    };
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let n = n.clamp(2.0, 200.0) as u32;
    n
}

/// Lays a turning stair out on the plan from its two points (plan cm), the
/// frame angle (degrees, clockwise) and its height. Errors say what to
/// change.
#[allow(clippy::too_many_lines)]
pub fn layout(
    bottom: Point2,
    top: Point2,
    angle: f64,
    height: f64,
    spec: &TurnStair,
) -> Result<StairLayout, StairError> {
    let w = spec.width;
    if !(30.0..=400.0).contains(&w) {
        return Err(StairError::Width(w));
    }
    if height < 20.0 {
        return Err(StairError::Height(height));
    }
    let n = risers(spec.steps, height);
    let rise = height / f64::from(n);
    let (sin, cos) = angle.to_radians().sin_cos();
    let ex = (cos, sin);
    let ey = (-sin, cos);
    let d = sub(top, bottom);
    let (u, v) = (dot(d, ex), dot(d, ey));
    let right = spec.turn == Turn::Right;
    let sign = |x: f64| if x < 0.0 { -1.0 } else { 1.0 };
    let walking: Vec<Point2> = match spec.kind {
        TurnKind::Quarter => {
            let short = w / 2.0 + 10.0;
            if u.abs() < short || v.abs() < short {
                return Err(StairError::QuarterTooClose {
                    least: short,
                    along_x: u.abs(),
                    along_y: v.abs(),
                });
            }
            // Along x first turns right when x and y go the same way.
            let x_first = (sign(u) * sign(v) > 0.0) == right;
            let corner = if x_first {
                add(bottom, ex, u)
            } else {
                add(bottom, ey, v)
            };
            vec![bottom, corner, top]
        }
        TurnKind::Half => {
            // Across is the axis the points are furthest apart on.
            let (across, run, a) = if u.abs() >= v.abs() {
                ((ex.0 * sign(u), ex.1 * sign(u)), ey, u.abs())
            } else {
                ((ey.0 * sign(v), ey.1 * sign(v)), ex, v.abs())
            };
            if a < w - 0.5 {
                return Err(StairError::HalfTooNarrow {
                    width: w,
                    across: a,
                });
            }
            let up = if (cross(run, across) > 0.0) == right {
                run
            } else {
                (-run.0, -run.1)
            };
            let delta = dot(d, up);
            let going = STRIDE - 2.0 * rise;
            let total = f64::from(n) * going.clamp(18.0, 40.0);
            let mut first = (total + delta - a) / 2.0;
            let least = w / 2.0;
            first = first.max(least).max(least + delta);
            let c1 = add(bottom, up, first);
            let c2 = add(c1, across, a);
            vec![bottom, c1, c2, top]
        }
    };
    let side = if right { 1.0 } else { -1.0 };
    let walk = Path::new(walking.clone());
    let inner = Path::new(offset(&walking, side * w / 2.0));
    let outer = Path::new(offset(&walking, -side * w / 2.0));
    let length = walk.length();
    let going = length / f64::from(n);

    // The turn: from a little before the first corner to a little after the
    // last one, as far as the runs allow.
    let corners = (walk.at[1], walk.at[walk.at.len() - 2]);
    let reach = (w * 1.2)
        .min(corners.0)
        .min(length - corners.1)
        .max(w / 2.0);
    let zone = (corners.0 - reach, corners.1 + reach);
    // Where the square line through the walking line at `s` meets the inner
    // edge, measured along it.
    let square = |s: f64| {
        let j = walk.segment(s);
        let p = walk.point(s);
        inner.at[j] + dot(sub(p, inner.points[j]), walk.dir(j))
    };
    let (ea, eb) = (square(zone.0), square(zone.1));
    let inner_at = |s: f64| {
        if s <= zone.0 || s >= zone.1 {
            square(s).clamp(0.0, inner.length())
        } else {
            let mid = f64::midpoint(zone.0, zone.1);
            let half = (zone.1 - zone.0) / 2.0;
            let t = ease((s - mid) / half, TIGHTEN);
            f64::midpoint(ea, eb) + (eb - ea) / 2.0 * t
        }
    };
    // Each step edge: from the inner edge through the walking line to the
    // outer edge.
    let mut edges: Vec<(f64, Point2, f64, Point2)> = Vec::new();
    for i in 0..=n {
        let s = f64::from(i) * going;
        if i == 0 || i == n {
            let (e, o) = if i == 0 {
                (0.0, 0.0)
            } else {
                (inner.length(), outer.length())
            };
            edges.push((e, inner.point(e), o, outer.point(o)));
            continue;
        }
        let e = inner_at(s);
        let from = inner.point(e);
        let through = walk.point(s);
        let dir = unit(sub(through, from));
        let past = from.distance(through);
        let mut best: Option<(f64, f64)> = None;
        for j in 0..outer.points.len() - 1 {
            let (a, b) = (outer.points[j], outer.points[j + 1]);
            let seg = sub(b, a);
            let den = cross(dir, seg);
            if den.abs() < 1e-9 {
                continue;
            }
            let rel = sub(a, from);
            let t = cross(rel, seg) / den;
            let k = cross(rel, dir) / den;
            if (-1e-6..=1.0 + 1e-6).contains(&k)
                && t > past - 1e-6
                && best.is_none_or(|(bt, _)| t < bt)
            {
                best = Some((t, outer.at[j] + k * (outer.at[j + 1] - outer.at[j])));
            }
        }
        let Some((t, o)) = best else {
            return Err(StairError::Turn);
        };
        edges.push((e, from, o, add(from, dir, t)));
    }

    let mut treads = Vec::new();
    let mut narrowest = f64::MAX;
    for pair in edges.windows(2) {
        let ((e0, i0, o0, p0), (e1, i1, o1, p1)) = (pair[0], pair[1]);
        let mut ring = vec![i0];
        ring.extend(inner.between(e0, e1));
        ring.push(i1);
        ring.push(p1);
        ring.extend(outer.between(o1, o0));
        ring.push(p0);
        ring.dedup_by(|a, b| a.distance(*b) < 0.05);
        if ring.len() > 3 && ring[0].distance(ring[ring.len() - 1]) < 0.05 {
            ring.pop();
        }
        narrowest = narrowest.min(e1 - e0);
        treads.push(ring);
    }
    let mut outline = inner.points.clone();
    outline.extend(outer.points.iter().rev());
    outline.dedup_by(|a, b| a.distance(*b) < 0.05);
    Ok(StairLayout {
        treads,
        rise,
        going,
        walking,
        outline,
        narrowest,
    })
}

/// The two points of a stair group on the plan.
pub fn points(group: &Furniture, spec: &TurnStair) -> (Point2, Point2) {
    (
        group.to_plan((spec.bottom[0], spec.bottom[1])),
        group.to_plan((spec.top[0], spec.top[1])),
    )
}

/// Lays out the stair a group holds.
pub fn layout_of(group: &Furniture) -> Option<Result<StairLayout, StairError>> {
    let spec = group.stair.as_ref()?;
    let (bottom, top) = points(group, spec);
    Some(layout(bottom, top, group.angle, group.height, spec))
}

/// Builds the stair group: its box around the flight (turned by `angle`),
/// the spec in its frame and one massive step per riser. `next_id` hands
/// out ids for the group (first) and its steps.
pub fn build(
    bottom: Point2,
    top: Point2,
    angle: f64,
    height: f64,
    spec: TurnStair,
    template: &Furniture,
    next_id: &mut dyn FnMut() -> FurnitureId,
) -> Result<Furniture, StairError> {
    let plan = layout(bottom, top, angle, height, &spec)?;
    let frame = Furniture {
        angle,
        ..Furniture::default()
    };
    let local: Vec<(f64, f64)> = plan.outline.iter().map(|p| frame.to_local(*p)).collect();
    let (lo, hi) = local.iter().fold(
        ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN)),
        |(lo, hi), p| {
            (
                (lo.0.min(p.0), lo.1.min(p.1)),
                (hi.0.max(p.0), hi.1.max(p.1)),
            )
        },
    );
    let mut group = Furniture {
        id: next_id(),
        catalog: CATALOG.into(),
        angle,
        width: hi.0 - lo.0,
        depth: hi.1 - lo.1,
        height,
        children: Vec::new(),
        stair: None,
        ..template.clone()
    };
    if group.name.trim().is_empty() {
        group.name = match spec.kind {
            TurnKind::Quarter => "Escada em L".into(),
            TurnKind::Half => "Escada em U".into(),
        };
    }
    group.position = frame.to_plan((f64::midpoint(lo.0, hi.0), f64::midpoint(lo.1, hi.1)));
    let to_frame = |p: Point2| {
        let (x, y) = group.to_local(p);
        [x, y]
    };
    group.stair = Some(TurnStair {
        bottom: to_frame(bottom),
        top: to_frame(top),
        ..spec
    });
    for (i, tread) in plan.treads.iter().enumerate() {
        let (lo, hi) = tread.iter().fold(
            (
                Point2::new(f64::MAX, f64::MAX),
                Point2::new(f64::MIN, f64::MIN),
            ),
            |(lo, hi), p| {
                (
                    Point2::new(lo.x.min(p.x), lo.y.min(p.y)),
                    Point2::new(hi.x.max(p.x), hi.y.max(p.y)),
                )
            },
        );
        let center = Point2::new(f64::midpoint(lo.x, hi.x), f64::midpoint(lo.y, hi.y));
        #[allow(clippy::cast_precision_loss)]
        let top = plan.rise * (i + 1) as f64;
        group.children.push(Furniture {
            id: next_id(),
            catalog: STEP_CATALOG.into(),
            name: format!("{}", i + 1),
            position: center,
            elevation: template.elevation,
            width: (hi.x - lo.x).max(0.1),
            depth: (hi.y - lo.y).max(0.1),
            height: top,
            level: template.level,
            color: template.color,
            texture: template.texture.clone(),
            shape: Some(SolidShape::Outline(
                tread
                    .iter()
                    .map(|p| [p.x - center.x, p.y - center.y])
                    .collect(),
            )),
            ..Furniture::default()
        });
    }
    Ok(group)
}

/// Builds a stair group again after its spec, height or place changed,
/// keeping its id, name, level and look.
pub fn rebuild(
    group: &Furniture,
    spec: TurnStair,
    next_id: &mut dyn FnMut() -> FurnitureId,
) -> Result<Furniture, StairError> {
    let (bottom, top) = points(group, &spec);
    let id = group.id;
    let mut first = true;
    let mut ids = || {
        if std::mem::take(&mut first) {
            id
        } else {
            next_id()
        }
    };
    build(
        bottom,
        top,
        group.angle,
        group.height,
        spec,
        group,
        &mut ids,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(kind: TurnKind, turn: Turn) -> TurnStair {
        TurnStair {
            bottom: [0.0, 0.0],
            top: [0.0, 0.0],
            turn,
            kind,
            width: 90.0,
            steps: Steps::Rise(18.0),
        }
    }

    fn area(ring: &[Point2]) -> f64 {
        crate::polygon_area(ring)
    }

    #[test]
    fn risers_come_from_a_count_or_a_rise() {
        assert_eq!(risers(Steps::Count(15), 270.0), 15);
        assert_eq!(risers(Steps::Rise(18.0), 270.0), 15);
        assert_eq!(risers(Steps::Rise(17.5), 280.0), 16);
        assert_eq!(risers(Steps::Count(0), 270.0), 2);
    }

    #[test]
    fn a_quarter_turn_takes_the_corner_its_turn_asks_for() {
        // Up the plan (−y), then right (+x) is a right turn.
        let (b, t) = (Point2::new(0.0, 0.0), Point2::new(250.0, -300.0));
        let right = layout(b, t, 0.0, 270.0, &spec(TurnKind::Quarter, Turn::Right)).unwrap();
        assert!(
            right.walking[1].distance(Point2::new(0.0, -300.0)) < 1e-6,
            "{:?}",
            right.walking
        );
        let left = layout(b, t, 0.0, 270.0, &spec(TurnKind::Quarter, Turn::Left)).unwrap();
        assert!(
            left.walking[1].distance(Point2::new(250.0, 0.0)) < 1e-6,
            "{:?}",
            left.walking
        );
    }

    #[test]
    fn every_step_has_the_same_going_and_the_treads_fill_the_flight() {
        let (b, t) = (Point2::new(0.0, 0.0), Point2::new(250.0, -300.0));
        let plan = layout(b, t, 0.0, 270.0, &spec(TurnKind::Quarter, Turn::Right)).unwrap();
        assert_eq!(plan.treads.len(), 15);
        assert!((plan.rise - 18.0).abs() < 1e-9);
        // Walking line 300 + 250 = 550 cm over 15 goings.
        assert!((plan.going - 550.0 / 15.0).abs() < 1e-6, "{}", plan.going);
        let flight = area(&plan.outline);
        let treads: f64 = plan.treads.iter().map(|r| area(r)).sum();
        assert!((flight - treads).abs() < 1.0, "{flight} vs {treads}");
        // L of two 90 cm runs: 345 × 90 + 205 × 90 − overlap... just check plausible.
        assert!(
            plan.treads.iter().all(|r| area(r) > 100.0),
            "no sliver step"
        );
        assert!(plan.narrowest > 3.0, "{}", plan.narrowest);
    }

    #[test]
    fn winders_are_narrow_inside_and_straight_steps_are_square() {
        let (b, t) = (Point2::new(0.0, 0.0), Point2::new(300.0, -400.0));
        let plan = layout(b, t, 0.0, 280.0, &spec(TurnKind::Quarter, Turn::Right)).unwrap();
        // The first step is a plain rectangle across the run.
        let first = &plan.treads[0];
        assert_eq!(first.len(), 4, "{first:?}");
        assert!(
            first.iter().all(|p| (p.x.abs() - 45.0).abs() < 1e-6),
            "{first:?}"
        );
        // Some step in the turn is much narrower inside than on the walking line.
        assert!(
            plan.narrowest < plan.going * 0.6,
            "{} {}",
            plan.narrowest,
            plan.going
        );
    }

    #[test]
    fn a_half_turn_comes_back_beside_itself() {
        // Two runs side by side 100 cm apart: 90 wide, a 10 cm gap.
        let (b, t) = (Point2::new(0.0, 0.0), Point2::new(100.0, 0.0));
        let plan = layout(b, t, 0.0, 270.0, &spec(TurnKind::Half, Turn::Right)).unwrap();
        assert_eq!(plan.walking.len(), 4);
        // Right turn from going up (−y): across is +x.
        assert!(
            plan.walking[1].y < -40.0 && plan.walking[1].x.abs() < 1e-6,
            "{:?}",
            plan.walking
        );
        assert!((plan.walking[2].x - 100.0).abs() < 1e-6);
        assert!((plan.stride() - 63.0).abs() < 1.5, "{}", plan.stride());
        let left = layout(b, t, 0.0, 270.0, &spec(TurnKind::Half, Turn::Left)).unwrap();
        assert!(
            left.walking[1].y > 40.0,
            "a left turn climbs the other way: {:?}",
            left.walking
        );
        let flight = area(&plan.outline);
        let treads: f64 = plan.treads.iter().map(|r| area(r)).sum();
        assert!((flight - treads).abs() < 1.0, "{flight} vs {treads}");
    }

    #[test]
    fn impossible_stairs_say_why() {
        let b = Point2::new(0.0, 0.0);
        let err = layout(
            b,
            Point2::new(10.0, -300.0),
            0.0,
            270.0,
            &spec(TurnKind::Quarter, Turn::Right),
        )
        .unwrap_err();
        assert!(err.to_string().contains("quarter turn"), "{err}");
        let err = layout(
            b,
            Point2::new(60.0, 0.0),
            0.0,
            270.0,
            &spec(TurnKind::Half, Turn::Right),
        )
        .unwrap_err();
        assert!(matches!(err, StairError::HalfTooNarrow { .. }), "{err}");
    }

    #[test]
    fn a_built_stair_is_a_group_of_massive_steps_that_rebuilds_after_a_move() {
        let mut next = 100;
        let mut ids = || {
            next += 1;
            FurnitureId(next)
        };
        let (b, t) = (Point2::new(0.0, 0.0), Point2::new(250.0, -300.0));
        let group = build(
            b,
            t,
            0.0,
            270.0,
            spec(TurnKind::Quarter, Turn::Right),
            &Furniture::default(),
            &mut ids,
        )
        .unwrap();
        assert_eq!(group.catalog, CATALOG);
        assert!(group.is_stairs());
        assert_eq!(group.children.len(), 15);
        let last = &group.children[14];
        assert!((last.height - 270.0).abs() < 1e-6);
        assert!(last.plan_outline().is_some());
        let spec = group.stair.unwrap();
        let (b2, t2) = points(&group, &spec);
        assert!(b2.distance(b) < 1e-6 && t2.distance(t) < 1e-6);

        let mut moved = group.clone();
        moved.translate(100.0, 50.0);
        let again = rebuild(
            &moved,
            TurnStair {
                width: 100.0,
                ..spec
            },
            &mut ids,
        )
        .unwrap();
        assert_eq!(again.id, group.id);
        let (b3, _) = points(&again, &again.stair.unwrap());
        assert!(b3.distance(Point2::new(100.0, 50.0)) < 1e-6, "{b3:?}");
    }
}
