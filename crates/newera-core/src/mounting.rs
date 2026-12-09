//! Where a wall-mounted point can go: into the masonry, never into glass.
//!
//! An outlet, a switch, a network or water point is set in a box inside the
//! wall. A glass wall has nothing to set it in, and neither has the span of
//! a door or a window at the height it takes — an outlet under a window sill
//! is fine, one on the pane is not.

use crate::furniture::{Furniture, OpeningKind};
use crate::geometry::Point2;
use crate::home::Home;
use crate::materials::WallFamily;
use crate::say;
use crate::text::Text;

/// How far off a wall's centerline a point still sits in it, beyond half
/// its thickness, cm.
const IN_WALL: f64 = 12.0;

/// What a point is fixed to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mount {
    /// Set into a wall: outlets, switches, panels, wall lights, water points.
    Wall,
    /// Fixed to the ceiling: lighting points, Wi-Fi, presence sensors.
    Ceiling,
    /// Set into the floor: drains and trap boxes.
    Floor,
    /// Set into furniture: outlet towers in a countertop, a desk box.
    Furniture,
}

/// What an outlet set into furniture takes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BuiltIn {
    /// Hole or cutout width, mm.
    pub hole_mm: f64,
    /// Body under the top, cm (0: set into a panel).
    pub below_cm: f64,
    /// A cord with a plug to an outlet (else wired to the circuit).
    pub plug: bool,
    /// Also goes in a desk or table, not only a fixed piece.
    pub desk: bool,
}

/// The built-in outlets of the catalog: NEO Avant/Renna 60 mm towers with a
/// plug, Caixa Tomada automatic 85 mm wired ones, a Häfele-type 100 mm tower,
/// a desk box (cutout 120 × 335 mm) and a 35 mm furniture outlet.
pub fn built_in_spec(catalog: &str) -> Option<BuiltIn> {
    Some(match catalog {
        "outlet-tower" => BuiltIn {
            hole_mm: 60.0,
            below_cm: 30.0,
            plug: true,
            desk: false,
        },
        "outlet-tower-auto" => BuiltIn {
            hole_mm: 85.0,
            below_cm: 30.0,
            plug: false,
            desk: false,
        },
        "outlet-tower-4" => BuiltIn {
            hole_mm: 100.0,
            below_cm: 36.0,
            plug: true,
            desk: false,
        },
        "desk-outlet-box" => BuiltIn {
            hole_mm: 120.0,
            below_cm: 8.0,
            plug: false,
            desk: true,
        },
        "furniture-outlet" => BuiltIn {
            hole_mm: 35.0,
            below_cm: 0.0,
            plug: false,
            desk: true,
        },
        _ => return None,
    })
}

/// The piece a built-in outlet is set into: the one under it whose top it
/// sits on, or whose panel it is in.
pub fn host_of<'a>(view: &'a Home, piece: &Furniture) -> Option<&'a Furniture> {
    let spec = built_in_spec(&piece.catalog)?;
    view.furniture
        .iter()
        .flat_map(Furniture::flatten)
        .filter(|f| {
            f.id != piece.id && f.opening.is_none() && f.discipline.is_none() && !f.is_group()
        })
        .filter(|f| spec.desk || !movable(f) || f.properties.contains_key("joinery:part"))
        .filter(|f| f.width.min(f.depth) >= 20.0)
        .filter(|f| {
            let mut near = (*f).clone();
            near.width += 2.0;
            near.depth += 2.0;
            if !near.contains(piece.position) {
                return false;
            }
            let (_, top) = f.height_range();
            if spec.below_cm > 0.0 {
                (top - piece.elevation).abs() <= 3.0
            } else {
                piece.elevation >= f.elevation - 1.0 && piece.elevation <= top
            }
        })
        .max_by(|a, b| a.height_range().1.total_cmp(&b.height_range().1))
}

/// The highest top a built-in outlet is set into, cm: a bar counter is
/// ~110; above that it is a cabinet side, a shelf or trim.
const MAX_TOP: f64 = 130.0;

/// How far from a wall a point asked for `at` is still taken into it, cm.
const SNAP: f64 = 60.0;
/// How far under the ceiling a ceiling point may hang, cm.
const UNDER_CEILING: f64 = 30.0;

/// What a catalog piece is fixed to, if it is a fixed point.
pub fn mount_of(catalog: &str) -> Option<Mount> {
    if wall_mounted(catalog) {
        Some(Mount::Wall)
    } else if matches!(
        catalog,
        "light-ceiling" | "downlight" | "led-panel" | "wifi-point" | "presence-sensor"
    ) {
        Some(Mount::Ceiling)
    } else if built_in_spec(catalog).is_some() {
        Some(Mount::Furniture)
    } else if crate::plumbing::drain_spec(catalog).is_some() || catalog == "rain-drain" {
        Some(Mount::Floor)
    } else {
        None
    }
}

/// Hangs from the ceiling on a cord: its top is the canopy, its bottom the
/// shade. Every other ceiling piece sits flush.
fn hangs(catalog: &str) -> bool {
    catalog == "pendant"
}

/// Whether a piece is fixed to the ceiling: flush (spots, panels, points)
/// or hung (pendants). Its top belongs on the ceiling, always.
pub fn on_ceiling(piece: &Furniture) -> bool {
    !piece.is_group()
        && piece.opening.is_none()
        && (hangs(&piece.catalog) || mount_of(&piece.catalog) == Some(Mount::Ceiling))
}

/// How far a flush piece may be set into the ceiling slab, cm: a recessed
/// spot's flange sits 0.6 cm into it by design, and is not "above" it.
pub const RECESS: f64 = 1.0;

/// Shortest cord and shade a pendant is drawn with, cm.
const MIN_DROP: f64 = 15.0;

/// The ceiling over a piece, cm above its storey's floor: the same surface
/// the 3D draws and `above_ceiling` checks — flat, sloping under a gable
/// or cut by a roof — taken at its lowest over the piece's footprint, so a
/// panel on a slope does not poke through at its high corner. Falls back to
/// the nearest wall's top when its room draws no ceiling.
pub fn ceiling_over(home: &Home, piece: &Furniture) -> Option<f64> {
    ceiling_over_cached(home, piece, &mut Surfaces::new())
}

/// Ceiling surfaces already worked out, per room: one room's is the same
/// for every spot in it.
type Surfaces = std::collections::HashMap<crate::ids::RoomId, Vec<crate::CeilingTriangle>>;

fn ceiling_over_cached(home: &Home, piece: &Furniture, surfaces: &mut Surfaces) -> Option<f64> {
    let level = home.resolve_level(piece.level);
    let at = piece.position;
    let mut probes = vec![at];
    probes.extend(piece.footprint());
    let room = home.rooms.iter().find(|r| {
        home.resolve_level(r.level) == level
            && r.points.len() >= 3
            && crate::electrical::inside(&r.points, at)
    });
    let lowest = room.and_then(|room| {
        let surface = surfaces
            .entry(room.id)
            .or_insert_with(|| crate::room_ceiling(home, room));
        probes
            .iter()
            .filter_map(|p| {
                surface
                    .iter()
                    .filter(|t| crate::electrical::inside_room(&t.points, *p, 0.5))
                    .map(|t| t.height_at(*p))
                    .reduce(f64::min)
            })
            .reduce(f64::min)
    });
    lowest.or_else(|| ceiling_at(&home.level_view(level), at))
}

/// Ceiling pieces whose top has left the ceiling, set back onto it: after
/// a move into a room with another ceiling, a new storey height, a wall
/// raised, or a size typed by hand. `before` is each one's `(elevation,
/// height)` before the edit, to keep what the edit meant.
///
/// A flush piece moves up or down to it. A pendant keeps its canopy on
/// the ceiling and its shade where it was — the height that matters over a
/// table — so the cord takes the difference; only when the edit changed its
/// height alone does it keep that drop and move instead.
pub fn ceilings_following(
    home: &Home,
    before: &[(crate::ids::FurnitureId, (f64, f64))],
) -> Vec<Furniture> {
    let mut surfaces = Surfaces::new();
    home.furniture
        .iter()
        .filter(|f| on_ceiling(f))
        .filter_map(|f| {
            let ceiling = ceiling_over_cached(home, f, &mut surfaces)?;
            // On it, or recessed into the slab by a flange's depth (a spot's
            // top sits 0.6 cm into it by design).
            let top = f.elevation + f.height - ceiling;
            if ceiling <= 0.0 || (-0.5..=RECESS).contains(&top) {
                return None;
            }
            let mut fixed = f.clone();
            if hangs(&f.catalog) {
                let was = before
                    .iter()
                    .find(|(id, _)| *id == f.id)
                    .map(|(_, was)| was);
                let resized = was.is_some_and(|(elev, h)| {
                    (elev - f.elevation).abs() < 1e-9 && (h - f.height).abs() > 1e-9
                });
                let drop = if resized {
                    f.height
                } else {
                    ceiling - f.elevation
                };
                fixed.height = drop.max(MIN_DROP).min(ceiling);
            } else {
                fixed.height = f.height.min(ceiling);
            }
            fixed.elevation = ceiling - fixed.height;
            Some(fixed)
        })
        .collect()
}

/// `(elevation, height)` of every ceiling piece, to hand back to
/// [`ceilings_following`] after an edit.
pub fn ceiling_pieces(home: &Home) -> Vec<(crate::ids::FurnitureId, (f64, f64))> {
    home.furniture
        .iter()
        .filter(|f| on_ceiling(f))
        .map(|f| (f.id, (f.elevation, f.height)))
        .collect()
}

/// The ceiling over a plan point, cm above the floor: the top of the nearest
/// wall, which is the slab it holds.
fn ceiling_at(view: &Home, at: Point2) -> Option<f64> {
    view.walls
        .iter()
        .filter(|w| !w.is_arc())
        .min_by(|a, b| {
            distance_to_segment(at, a.start, a.end)
                .total_cmp(&distance_to_segment(at, b.start, b.end))
        })
        .map(|w| w.height.max(w.height_at_end.unwrap_or(w.height)))
}

fn in_a_room(view: &Home, at: Point2) -> bool {
    view.rooms
        .iter()
        .any(|r| r.points.len() >= 3 && crate::electrical::inside(&r.points, at))
}

/// The storey a piece is judged on: its own (`None` is the lowest one, as
/// for every stored element). A piece about to be placed says its storey
/// before it is judged.
fn storey_of(home: &Home, piece: &Furniture) -> Option<crate::LevelId> {
    home.resolve_level(piece.level)
}

/// Seats a fixed point where it is fixed: a wall point onto the face of the
/// nearest wall, its back to it; a ceiling point at the ceiling height.
/// Refuses one that has no structure to be fixed to.
pub fn seat(home: &Home, piece: &mut Furniture) -> Result<(), String> {
    let Some(mount) = mount_of(&piece.catalog) else {
        return Ok(());
    };
    let view = home.level_view(storey_of(home, piece));
    match mount {
        Mount::Wall => {
            let (wall, dist) = view
                .walls
                .iter()
                .filter(|w| !w.is_arc())
                .map(|w| (w, distance_to_segment(piece.position, w.start, w.end)))
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .ok_or_else(|| {
                    format!(
                        "{} precisa de uma parede, e não há paredes neste pavimento",
                        piece.name
                    )
                })?;
            if dist > wall.thickness / 2.0 + SNAP && built_into(&view, piece).is_some() {
                return Ok(());
            }
            if dist > wall.thickness / 2.0 + SNAP {
                return Err(format!(
                    "{} fica embutido em parede, e a parede mais próxima ({}) está a {} cm: dê at junto a uma parede ou wall=<id>",
                    piece.name,
                    wall.id,
                    (dist - wall.thickness / 2.0).round()
                ));
            }
            let (a, b) = (wall.start, wall.end);
            let len = a.distance(b).max(1e-9);
            let (ux, uy) = ((b.x - a.x) / len, (b.y - a.y) / len);
            let t = ((piece.position.x - a.x) * ux + (piece.position.y - a.y) * uy).clamp(0.0, len);
            let foot = Point2::new(a.x + ux * t, a.y + uy * t);
            // The face on the side the point was asked, or the room's side.
            let side = (piece.position.x - foot.x) * -uy + (piece.position.y - foot.y) * ux;
            let mut n = (-uy, ux);
            if side < 0.0
                || (side.abs() < 1e-6
                    && !in_a_room(
                        &view,
                        Point2::new(foot.x + n.0 * wall.thickness, foot.y + n.1 * wall.thickness),
                    ))
            {
                n = (uy, -ux);
            }
            let off = wall.thickness / 2.0 + piece.depth / 2.0;
            piece.position = Point2::new(foot.x + n.0 * off, foot.y + n.1 * off);
            // Its front faces the room: local +y along the normal.
            piece.angle = (-n.0).atan2(n.1).to_degrees();
            Ok(())
        }
        Mount::Furniture => {
            // Onto the top of the piece under it (or into its panel).
            let Some(spec) = built_in_spec(&piece.catalog) else {
                return Ok(());
            };
            let host = view
                .furniture
                .iter()
                .flat_map(Furniture::flatten)
                .filter(|f| {
                    f.id != piece.id
                        && f.opening.is_none()
                        && f.discipline.is_none()
                        && !f.is_group()
                })
                .filter(|f| spec.desk || !movable(f) || f.properties.contains_key("joinery:part"))
                .filter(|f| f.width.min(f.depth) >= 20.0 && f.contains(piece.position))
                // A top one works at, not the trim under the ceiling above it.
                .filter(|f| f.height_range().1 <= MAX_TOP)
                .max_by(|a, b| a.height_range().1.total_cmp(&b.height_range().1))
                .ok_or_else(|| {
                    format!(
                        "{} vai embutida {}: não há um sob {:?}",
                        piece.name,
                        if spec.desk {
                            "numa bancada, móvel fixo ou mesa"
                        } else {
                            "numa bancada, ilha ou móvel fixo"
                        },
                        [piece.position.x.round(), piece.position.y.round()]
                    )
                })?;
            if spec.below_cm > 0.0 {
                piece.elevation = host.height_range().1;
            }
            Ok(())
        }
        Mount::Floor => {
            // Flush with the finished floor.
            piece.elevation = 0.0;
            match blocked(home, piece) {
                Some(why) => Err(why.to_string()),
                None => Ok(()),
            }
        }
        Mount::Ceiling => {
            if !in_a_room(&view, piece.position) {
                return Err(format!(
                    "{} vai no teto de um cômodo, e {:?} não está dentro de nenhum",
                    piece.name,
                    [piece.position.x.round(), piece.position.y.round()]
                ));
            }
            if let Some(ceiling) = ceiling_over(home, piece) {
                piece.height = piece.height.min(ceiling);
                piece.elevation = ceiling - piece.height;
            }
            Ok(())
        }
    }
}

/// The top of a counter standing against the wall in front of a wall point
/// set lower than it: where the point belongs, above the top, instead of
/// hidden in the cabinet.
pub fn counter_in_front(home: &Home, piece: &Furniture) -> Option<f64> {
    if !matches!(
        piece.catalog.as_str(),
        "outlet-low" | "outlet-mid" | "network-outlet" | "data-outlet" | "tv-outlet"
    ) {
        return None;
    }
    let view = home.level_view(storey_of(home, piece));
    view.furniture
        .iter()
        .flat_map(Furniture::flatten)
        .filter(|f| {
            f.id != piece.id && f.opening.is_none() && f.discipline.is_none() && !f.is_group()
        })
        .filter(|f| {
            let (_, top) = f.height_range();
            (75.0..=110.0).contains(&top) && f.depth >= 40.0 && !movable(f)
        })
        .filter(|f| {
            let mut near = (*f).clone();
            near.depth += 2.0 * IN_WALL;
            near.width += 2.0;
            near.contains(piece.position) && piece.elevation < f.height_range().1
        })
        .map(|f| f.height_range().1)
        .reduce(f64::max)
}

/// Whether a catalog piece is set into a wall.
pub fn wall_mounted(catalog: &str) -> bool {
    matches!(
        catalog,
        "outlet-low"
            | "outlet-mid"
            | "outlet-high"
            | "switch"
            | "switch-double"
            | "switch-3way"
            | "network-outlet"
            | "data-outlet"
            | "tv-outlet"
            | "doorbell"
            | "electrical-panel"
            | "telecom-panel"
            | "light-wall"
            | "ac-point"
            | "shower-point"
            | "smart-switch"
            | "dimmer"
            | "smart-lock"
            | "cold-water"
            | "hot-water"
            | "gas-point"
            | "valve"
            | "vent-grille"
    )
}

fn distance_to_segment(p: Point2, a: Point2, b: Point2) -> f64 {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let len2 = (dx * dx + dy * dy).max(1e-9);
    let t = (((p.x - a.x) * dx + (p.y - a.y) * dy) / len2).clamp(0.0, 1.0);
    Point2::new(a.x + t * dx, a.y + t * dy).distance(p)
}

/// Why `piece` cannot be set where it stands, if it cannot: in a glass wall,
/// or in the span of a door, a window or an open passage at its height.
/// Pieces not set into walls, or standing in no wall, are never refused.
pub fn blocked(home: &Home, piece: &Furniture) -> Option<Text> {
    let view = home.level_view(storey_of(home, piece));
    if mount_of(&piece.catalog) == Some(Mount::Floor) {
        return floor_blocked(&view, piece);
    }
    if mount_of(&piece.catalog) == Some(Mount::Furniture) {
        return host_of(&view, piece).is_none().then(|| {
            say!("{} {} está solta: vai embutida no tampo de uma bancada, ilha ou móvel (ou numa mesa, a caixa de mesa).", piece.name, piece.id)
        });
    }
    if mount_of(&piece.catalog) == Some(Mount::Ceiling) {
        if !in_a_room(&view, piece.position) {
            return Some(say!(
                "{} {} vai no teto e está fora de qualquer cômodo.",
                piece.name,
                piece.id
            ));
        }
        let top = piece.elevation + piece.height;
        return ceiling_over(home, piece)
            .filter(|c| top < c - UNDER_CEILING || top > c + 5.0)
            .map(|c| {
                say!(
                    "{} {} está a {} cm do chão, solto no ar: vai fixado no teto, a {} cm.",
                    piece.name,
                    piece.id,
                    top.round(),
                    c.round()
                )
            });
    }
    if !wall_mounted(&piece.catalog) {
        return None;
    }
    if let Some(why) = off_structure(&view, piece) {
        return Some(why);
    }
    let wall = view
        .walls
        .iter()
        .filter(|w| !w.is_arc())
        .map(|w| (w, distance_to_segment(piece.position, w.start, w.end)))
        .filter(|(w, d)| *d <= w.thickness / 2.0 + IN_WALL)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(w, _)| w);
    let (lo, hi) = (piece.elevation, piece.elevation + piece.height);
    let Some(wall) = wall else {
        // Not in a wall: said by the caller unless a glass piece explains it.
        // In no wall: set on a glass piece (a shower screen, a railing, a
        // see-through partition) at its height is set on nothing.
        return view
            .furniture
            .iter()
            .flat_map(Furniture::flatten)
            .filter(|f| f.id != piece.id && !f.is_opening())
            .filter(|f| {
                (matches!(f.catalog.as_str(), "shower-glass" | "glass-railing")
                    || crate::annotations::fold(&f.name).contains("vidro"))
                    || f.opacity.is_some_and(|o| o < 0.6)
                    || crate::guard::guard_of(f).is_some()
            })
            .find(|f| {
                let mut near = (*f).clone();
                near.width += 2.0 * IN_WALL;
                near.depth += 2.0 * IN_WALL;
                near.contains(piece.position) && lo < f.elevation + f.height && hi > f.elevation
            })
            .map(|f| {
                if let Some(guard) = crate::guard::guard_of(f) {
                    say!(
                        "{} {} está no {} ({} {}): guarda-corpo e fechamento de sacada não recebem caixa nem ponto; leve-o a uma parede de alvenaria da sacada.",
                        piece.name,
                        piece.id,
                        guard.said(),
                        f.name,
                        f.id
                    )
                } else {
                    say!(
                        "{} {} está sobre o vidro de {} ({}): não há onde embutir a caixa; leve-o a uma parede.",
                        piece.name,
                        piece.id,
                        f.name,
                        f.id
                    )
                }
            });
    };
    let family = wall
        .wall_type
        .as_deref()
        .and_then(crate::materials::wall_type)
        .map(|t| t.family);
    if family == Some(WallFamily::Glass) {
        return Some(say!(
            "{} {} está numa parede de vidro ({}): não há onde embutir a caixa; leve-o a uma parede de alvenaria ou drywall.",
            piece.name,
            piece.id,
            wall.id
        ));
    }
    let in_span = view
        .furniture
        .iter()
        .flat_map(Furniture::flatten)
        .filter(|f| f.id != piece.id)
        .find_map(|f| {
            let kind = f.opening.as_ref()?.kind;
            let mut span = f.clone();
            span.depth = span.depth.max(wall.thickness + 2.0 * IN_WALL);
            // The frame and its trim take the first centimetres beside the
            // span, and below a window its sill: the box keeps clear of both.
            span.width += 2.0 * (JAMB_CLEAR + piece.width / 2.0);
            let top = if kind == OpeningKind::Passage {
                f64::MAX
            } else {
                f.elevation + f.height + SILL_CLEAR
            };
            let overlaps = lo < top && hi > f.elevation - SILL_CLEAR;
            (span.contains(piece.position) && overlaps).then(|| {
                let inside = {
                    let mut bare = f.clone();
                    bare.depth = span.depth;
                    bare.contains(piece.position) && lo < f.elevation + f.height && hi > f.elevation
                };
                let what = match (kind, inside) {
                    (OpeningKind::Door, true) => say!("no vão da porta"),
                    (OpeningKind::Window, true) => say!("sobre o vidro da janela"),
                    (OpeningKind::Passage, true) => say!("no vão aberto"),
                    (OpeningKind::Door | OpeningKind::Passage, false) => {
                        say!("colado ao batente da porta")
                    }
                    (OpeningKind::Window, false) => {
                        say!("colado ao batente ou ao peitoril da janela")
                    }
                };
                say!("{} {} está {} {} ({}): a caixa fica a pelo menos {} cm do vão, fora do batente e do alizar; mova-o para o lado ou abaixo do peitoril.", piece.name, piece.id, what, f.name, f.id, JAMB_CLEAR.round())
            })
        });
    if in_span.is_some() {
        return in_span;
    }
    in_appliance(&view, piece)
}

/// How far a wall point's box keeps from a door or window span, cm: the frame
/// and its trim (alizar, 5–7 cm) and the room to fit the plate beside them.
pub const JAMB_CLEAR: f64 = 10.0;
/// How far above or below a window's span a point keeps, cm: the sill.
const SILL_CLEAR: f64 = 5.0;

/// A point inside an appliance's body at its height: behind the fridge's
/// shell, under the machine — no hand reaches it, and the plug has no room.
fn in_appliance(view: &Home, piece: &Furniture) -> Option<Text> {
    let (lo, hi) = (piece.elevation, piece.elevation + piece.height);
    view.furniture
        .iter()
        .flat_map(Furniture::flatten)
        .filter(|f| f.id != piece.id && f.discipline.is_none() && f.opening.is_none() && is_appliance(f))
        .find(|f| {
            let (flo, fhi) = f.height_range();
            f.contains(piece.position) && lo < fhi && hi > flo
        })
        .map(|f| {
            say!("{} {} está dentro de {} ({}): tomada de eletrodoméstico vai ao lado dele ou acima do seu topo ({} cm), onde a mão alcança.", piece.name, piece.id, f.name, f.id, f.height_range().1.round())
        })
}

/// Property a piece declares itself fixed (`true`: a countertop, a cabinet)
/// or free-standing (`false`) with, when its name does not say.
pub const FIXED_KEY: &str = "piece:fixed";

/// Words that make a piece fixed joinery even when its name also names the
/// appliance it serves: "Bancada contínua junto à geladeira", "Tampo sobre
/// lava e seca".
const FIXED_WORDS: [&str; 13] = [
    "bancada",
    "tampo",
    "peninsula",
    "gabinete",
    "balcao",
    "marcenaria",
    "armario",
    "nicho",
    "prateleira",
    "aereo",
    "arremate",
    "gavet",
    "separador",
];

/// What a piece declares or its name says it is: `Some(true)` fixed
/// joinery, `Some(false)` declared free-standing, `None` when neither.
fn declared_fixed(f: &Furniture) -> Option<bool> {
    match f.properties.get(FIXED_KEY).map(String::as_str) {
        Some("true") => return Some(true),
        Some("false") => return Some(false),
        _ => {}
    }
    let name = crate::annotations::fold(&f.name);
    (f.properties.contains_key("joinery:part") || FIXED_WORDS.iter().any(|w| name.contains(w)))
        .then_some(true)
}

/// Whether a piece is an appliance, by its catalog or its name.
pub fn is_appliance(f: &Furniture) -> bool {
    if declared_fixed(f) == Some(true) {
        return false;
    }
    let name = crate::annotations::fold(&f.name);
    matches!(
        f.catalog.as_str(),
        "fridge"
            | "washer"
            | "dryer"
            | "dishwasher"
            | "oven"
            | "microwave"
            | "stove"
            | "hood"
            | "tv"
    ) || [
        "geladeira",
        "refrigerador",
        "freezer",
        "adega",
        "maquina de lavar",
        "lava e seca",
        "lava-e-seca",
        "lava-louca",
        "lava louca",
        "secadora",
        "forno",
        "micro-ondas",
        "microondas",
        "fogao",
        "cooktop",
        "coifa",
        "depurador",
        "televis",
    ]
    .iter()
    .any(|w| name.starts_with(w) || name.contains(&format!(" {w}")))
}

/// Where along its wall a refused point can go: the nearest place, within
/// 1,5 m either way, that no opening, appliance or glass refuses.
pub fn nearest_free(home: &Home, piece: &Furniture) -> Option<Point2> {
    let view = home.level_view(storey_of(home, piece));
    let wall = in_wall(&view, piece)?;
    let (a, b) = (wall.start, wall.end);
    let len = a.distance(b).max(1e-9);
    let (ux, uy) = ((b.x - a.x) / len, (b.y - a.y) / len);
    (1..=30).flat_map(|k| [k, -k]).find_map(|k| {
        let step = f64::from(k) * 5.0;
        let mut moved = piece.clone();
        moved.position = Point2::new(piece.position.x + ux * step, piece.position.y + uy * step);
        let t = (moved.position.x - a.x) * ux + (moved.position.y - a.y) * uy;
        ((0.0..=len).contains(&t) && blocked(home, &moved).is_none()).then_some(moved.position)
    })
}

fn in_wall<'a>(view: &'a Home, piece: &Furniture) -> Option<&'a crate::elements::Wall> {
    view.walls
        .iter()
        .filter(|w| !w.is_arc())
        .map(|w| (w, distance_to_segment(piece.position, w.start, w.end)))
        .filter(|(w, d)| *d <= w.thickness / 2.0 + IN_WALL)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(w, _)| w)
}

/// A drain set where no floor takes it: outside every room, inside a wall,
/// or in a door's span.
fn floor_blocked(view: &Home, piece: &Furniture) -> Option<Text> {
    if !in_a_room(view, piece.position) {
        return Some(say!(
            "{} {} vai no piso de um cômodo e está fora de todos.",
            piece.name,
            piece.id
        ));
    }
    if let Some(w) = view
        .walls
        .iter()
        .filter(|w| !w.is_arc())
        .find(|w| distance_to_segment(piece.position, w.start, w.end) < w.thickness / 2.0)
    {
        return Some(say!(
            "{} {} está dentro da parede {}: o ralo vai no piso, fora dela.",
            piece.name,
            piece.id,
            w.id
        ));
    }
    view.furniture
        .iter()
        .flat_map(Furniture::flatten)
        .filter(|f| f.opening.is_some())
        .find(|f| {
            let mut span = (*f).clone();
            span.depth += 10.0;
            span.contains(piece.position)
        })
        .map(|f| {
            say!(
                "{} {} está no vão de {} ({}): a soleira não leva ralo; ponha-o dentro do cômodo.",
                piece.name,
                piece.id,
                f.name,
                f.id
            )
        })
}

/// A wall point standing in no wall and on no glass either: loose in a room.
fn off_structure(view: &Home, piece: &Furniture) -> Option<Text> {
    if in_wall(view, piece).is_some() {
        return None;
    }
    let glass_near = view.furniture.iter().flat_map(Furniture::flatten).any(|f| {
        ((matches!(f.catalog.as_str(), "shower-glass" | "glass-railing")
            || crate::annotations::fold(&f.name).contains("vidro"))
            || f.opacity.is_some_and(|o| o < 0.6)
            || crate::guard::guard_of(f).is_some())
            && {
                let mut near = f.clone();
                near.width += 2.0 * IN_WALL;
                near.depth += 2.0 * IN_WALL;
                near.contains(piece.position)
            }
    });
    (!glass_near && built_into(view, piece).is_none()).then(|| {
        say!("{} {} está solto no meio do cômodo: vai embutido numa parede, ou no móvel fixo de uma ilha ou bancada.", piece.name, piece.id)
    })
}

/// A fixed piece a point may be set into instead of a wall: a counter, an
/// island or a cabinet it stands inside of — where an island's sink takes
/// its water from the floor and its outlet on the side. Appliances, seats,
/// beds and tables are not structure.
fn built_into<'a>(view: &'a Home, piece: &Furniture) -> Option<&'a Furniture> {
    view.furniture
        .iter()
        .flat_map(Furniture::flatten)
        // A joinery group counts as the cabinet it is: its parts are thin
        // panels, and the point under its sink is inside the whole.
        .filter(|f| f.id != piece.id && f.opening.is_none() && f.discipline.is_none())
        .filter(|f| f.height >= 60.0 && f.width.min(f.depth) >= 30.0 && !movable(f))
        .find(|f| {
            let mut near = (*f).clone();
            near.width += 20.0;
            near.depth += 20.0;
            near.contains(piece.position)
        })
}

/// Pieces that stand free and are no structure to fix a point to.
fn movable(f: &Furniture) -> bool {
    if let Some(fixed) = declared_fixed(f) {
        return !fixed;
    }
    let name = crate::annotations::fold(&f.name);
    [
        "geladeira",
        "refrigerador",
        "maquina",
        "lava",
        "secadora",
        "forno",
        "micro",
        "fogao",
        "cooktop",
        "tv",
        "televis",
        "cama",
        "sofa",
        "poltrona",
        "cadeira",
        "mesa",
        "banco",
        "puff",
        "berco",
        "tapete",
    ]
    .iter()
    .any(|w| {
        // Whole words, so "lavanderia" is no "lava" and "bancada" no "banco".
        name.split(|c: char| !c.is_alphanumeric()).any(|t| {
            t == *w || t.strip_suffix('s') == Some(w) || (w.len() >= 5 && t.starts_with(w))
        })
    }) || matches!(
        f.catalog.as_str(),
        "fridge"
            | "washer"
            | "dryer"
            | "dishwasher"
            | "oven"
            | "microwave"
            | "stove"
            | "tv"
            | "bed-single"
            | "bed-double"
            | "bed-queen"
            | "bed-king"
            | "sofa-2"
            | "sofa-3"
            | "sofa-l"
            | "win"
            | "ares"
            | "armchair"
            | "chair"
            | "stool"
            | "crib"
            | "coffee-table"
            | "side-table"
            | "dining-table-4"
            | "dining-table-6"
            | "round-table"
            | "dining-set-4"
            | "dining-set-6"
            | "desk"
            | "office-chair"
    )
}

/// Why a wall point in its wall is in the way, if so: behind the leaf of a
/// hinged door on its hinge side. A point behind furniture or set into it is
/// not a defect; a drain under a piece standing on the floor is, since it
/// cannot be cleaned.
pub fn hidden(home: &Home, piece: &Furniture) -> Option<Text> {
    let view = home.level_view(storey_of(home, piece));
    if mount_of(&piece.catalog) == Some(Mount::Floor) {
        // Under a piece standing on the floor it cannot be cleaned: a
        // shower's or a tub's own drain is where it belongs.
        return view
            .furniture
            .iter()
            .flat_map(Furniture::flatten)
            .filter(|f| {
                f.id != piece.id
                    && !f.is_group()
                    && f.opening.is_none()
                    && f.discipline.is_none()
                    && f.elevation < 5.0
                    && f.height >= 10.0
            })
            .filter(|f| {
                let name = crate::annotations::fold(&f.name);
                !matches!(
                    f.catalog.as_str(),
                    "shower" | "shower-glass" | "bathtub" | "rug"
                ) && !["box", "chuveiro", "banheira", "tapete", "ducha"]
                    .iter()
                    .any(|w| name.contains(w))
            })
            .find(|f| f.contains(piece.position))
            .map(|f| {
                say!(
                    "{} {} fica embaixo de {} ({}): sem acesso para limpar e desentupir.",
                    piece.name,
                    piece.id,
                    f.name,
                    f.id
                )
            });
    }
    if !wall_mounted(&piece.catalog) {
        return None;
    }
    in_wall(&view, piece)?;
    let lo = piece.elevation;
    for f in view
        .furniture
        .iter()
        .flat_map(Furniture::flatten)
        .filter(|f| f.id != piece.id)
    {
        if let Some(opening) = f.opening.as_ref()
            && opening.kind == OpeningKind::Door
            && !opening.sliding
            && opening.leaves < 2
        {
            let (x, y) = f.to_local(piece.position);
            let half = f.width / 2.0;
            let beyond = if opening.hinge_right {
                x - half
            } else {
                -half - x
            };
            if beyond > 0.0
                && beyond <= f.width
                && y.abs() <= f.depth / 2.0 + IN_WALL
                && lo < f.elevation + f.height
            {
                return Some(say!(
                    "{} {} fica atrás da folha aberta de {} ({}): ponha-o do lado da maçaneta.",
                    piece.name,
                    piece.id,
                    f.name,
                    f.id
                ));
            }
        }
        // Behind or inside furniture is fine: an outlet behind a sofa, set
        // into a cabinet or a countertop is a technique, not a defect.
    }
    None
}

/// A face-mounted point on a wall elevation: outlet, switch, wall light,
/// water point, or an imported box sitting on the wall.
#[derive(Debug, Clone, PartialEq)]
pub struct WallFixture {
    pub furniture: crate::ids::FurnitureId,
    /// Center along the wall from its start, cm.
    pub along: f64,
    /// Bottom above the floor, cm.
    pub elevation: f64,
    pub width: f64,
    pub height: f64,
    pub name: String,
    pub catalog: String,
    /// Which face it is on: `1` left of the wall's start→end (the side
    /// `(-dy, dx)` points to), `-1` right.
    pub side: i8,
}

fn is_lamp(piece: &Furniture) -> bool {
    crate::electrical::point_kind(piece) == crate::electrical::PointKind::Lighting
}

/// A panel radiator or convector: hung on a wall, its pipes come out of it.
pub fn is_radiator(catalog: &str) -> bool {
    catalog.starts_with("radiator") || catalog.starts_with("convector")
}

/// Whether a piece belongs on a wall elevation (not a door, a cabinet, or
/// something standing in the room, nor a lamp hanging from the ceiling).
fn is_wall_fixture(piece: &Furniture) -> bool {
    if !piece.visible || piece.is_opening() || piece.is_group() || on_ceiling(piece) {
        return false;
    }
    // A helper smaller than any box on a wall: where a lamp's light leaves,
    // a marker. Nothing an installer fits.
    if piece.width.max(piece.height) < 2.0 {
        return false;
    }
    if is_lamp(piece) || is_radiator(&piece.catalog) {
        return true;
    }
    if matches!(
        mount_of(&piece.catalog),
        Some(Mount::Ceiling | Mount::Floor | Mount::Furniture)
    ) {
        return false;
    }
    if wall_mounted(&piece.catalog) {
        return true;
    }
    if crate::electrical::discipline_of(piece) == Some(crate::style::Discipline::Electrical) {
        return true;
    }
    // Imported Schuko, sconces, and the like: a shallow box on the face.
    piece.catalog == "imported" && piece.depth <= 15.0 && piece.height <= 80.0
}

/// Pieces set on each wall, in `walls` order. A point is given to the
/// nearest wall it sits in or on, so a corner socket is not drawn twice; a
/// lamp in the middle of a room is on no wall. `base` is the level an
/// element without one stands on ([`crate::Home::base_level`]).
pub fn wall_fixtures(
    walls: &[crate::elements::Wall],
    furniture: &[Furniture],
    base: Option<crate::ids::LevelId>,
) -> Vec<Vec<WallFixture>> {
    let mut out = vec![Vec::new(); walls.len()];
    for piece in furniture.iter().flat_map(Furniture::flatten) {
        if !is_wall_fixture(piece) {
            continue;
        }
        let Some((i, along, side)) = walls
            .iter()
            .enumerate()
            .filter(|(_, w)| !w.is_arc() && w.level.or(base) == piece.level.or(base))
            .filter_map(|(i, w)| {
                let len = w.start.distance(w.end);
                if len < 1e-9 {
                    return None;
                }
                let dist = distance_to_segment(piece.position, w.start, w.end);
                if dist > w.thickness / 2.0 + IN_WALL {
                    return None;
                }
                let dir = ((w.end.x - w.start.x) / len, (w.end.y - w.start.y) / len);
                let (rx, ry) = (piece.position.x - w.start.x, piece.position.y - w.start.y);
                let along = (rx * dir.0 + ry * dir.1).clamp(0.0, len);
                // Signed offset toward the left normal (-dy, dx); a point on
                // the centre line goes by the way its front looks.
                let offset = -rx * dir.1 + ry * dir.0;
                let lean = if offset.abs() > 0.5 {
                    offset
                } else {
                    let front = crate::front::front_vector(piece.angle);
                    -front.x * dir.1 + front.y * dir.0
                };
                Some((i, along, if lean < 0.0 { -1 } else { 1 }, dist))
            })
            .min_by(|a, b| a.3.total_cmp(&b.3))
            .map(|(i, along, side, _)| (i, along, side))
        else {
            continue;
        };
        out[i].push(WallFixture {
            furniture: piece.id,
            along,
            elevation: piece.elevation,
            width: piece.width.max(1.0),
            height: piece.height.max(1.0),
            name: piece.name.clone(),
            catalog: piece.catalog.clone(),
            side,
        });
    }
    for list in &mut out {
        list.sort_by(|a, b| {
            a.along
                .total_cmp(&b.along)
                .then(a.elevation.total_cmp(&b.elevation))
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::elements::Wall;
    use crate::furniture::Opening;
    use crate::ids::{FurnitureId, WallId};

    fn outlet(elevation: f64, at: (f64, f64)) -> Furniture {
        Furniture {
            id: FurnitureId(10),
            catalog: "outlet-low".into(),
            name: "Tomada".into(),
            position: Point2::new(at.0, at.1),
            elevation,
            width: 10.0,
            depth: 4.0,
            height: 10.0,
            ..Furniture::default()
        }
    }

    fn top(id: u64, name: &str, catalog: &str, x: f64) -> Furniture {
        Furniture {
            id: FurnitureId(id),
            catalog: catalog.into(),
            name: name.into(),
            position: Point2::new(x, 300.0),
            width: 190.0,
            depth: 65.0,
            height: 91.0,
            ..Furniture::default()
        }
    }

    #[test]
    fn a_countertop_named_after_the_appliance_beside_it_hosts_a_tower() {
        let mut home = Home::default();
        home.furniture = vec![
            top(1, "Bancada contínua junto à geladeira", "box", 500.0),
            top(
                2,
                "Tampo contínuo sobre lava e seca até fachada",
                "box",
                800.0,
            ),
            top(
                3,
                "Península — pedra sobre lava-louças 60,5 cm",
                "box",
                1100.0,
            ),
            top(4, "Geladeira Electrolux", "box", 1400.0),
            top(5, "LG WD18GNTS6BA — Lava e Seca 18 kg", "box", 1700.0),
            top(6, "Forno", "oven", 2000.0),
            top(7, "Lavanderia — gavetões de roupas e cestos", "box", 2300.0),
            top(8, "Máquina de lavar", "box", 2600.0),
            top(9, "Cooktop Brastemp BDS62AE — 4 bocas", "box", 2900.0),
            top(10, "Gavetões de panelas sob cooktop", "box", 3200.0),
        ];
        let tower = |x: f64| Furniture {
            catalog: "outlet-tower-auto".into(),
            name: "Torre".into(),
            position: Point2::new(x, 300.0),
            elevation: 91.0,
            width: 10.0,
            depth: 10.0,
            height: 5.0,
            ..Furniture::default()
        };
        for (x, host) in [
            (510.0, 1),
            (810.0, 2),
            (1110.0, 3),
            (2310.0, 7),
            (3210.0, 10),
        ] {
            assert_eq!(
                host_of(&home, &tower(x)).map(|f| f.id),
                Some(FurnitureId(host)),
                "{x}"
            );
        }
        for x in [1410.0, 1710.0, 2010.0, 2610.0, 2910.0] {
            assert!(host_of(&home, &tower(x)).is_none(), "{x}");
        }
        assert!(!is_appliance(&home.furniture[0]));
        assert!(!is_appliance(&home.furniture[2]));
        assert!(is_appliance(&home.furniture[3]));
        assert!(is_appliance(&home.furniture[4]));
        assert!(is_appliance(&home.furniture[5]));

        // Declared, when the name does not say.
        home.furniture[3]
            .properties
            .insert(FIXED_KEY.into(), "true".into());
        home.furniture[0]
            .properties
            .insert(FIXED_KEY.into(), "false".into());
        assert_eq!(
            host_of(&home, &tower(1410.0)).map(|f| f.id),
            Some(FurnitureId(4))
        );
        assert!(host_of(&home, &tower(510.0)).is_none());
    }

    #[test]
    fn a_stored_point_is_judged_on_its_own_storey_whichever_is_shown() {
        use crate::elements::Level;
        use crate::ids::LevelId;
        let mut home = Home::default();
        home.levels = vec![
            Level {
                id: LevelId(1),
                elevation: 0.0,
                height: 280.0,
                ..Level::default()
            },
            Level {
                id: LevelId(2),
                elevation: 292.0,
                height: 280.0,
                elevation_index: 1,
                ..Level::default()
            },
        ];
        // A ground-floor wall and its outlet, stored without a storey: the lowest.
        home.walls.push(Wall::new(
            WallId(1),
            Point2::new(0.0, 0.0),
            Point2::new(400.0, 0.0),
        ));
        let point = outlet(30.0, (300.0, 9.5));
        assert!(blocked(&home, &point).is_none(), "on its wall");
        home.selected_level = Some(LevelId(2));
        assert!(
            blocked(&home, &point).is_none(),
            "still on its wall upstairs shown"
        );
    }

    #[test]
    fn a_point_on_glass_or_in_an_opening_span_is_refused_and_under_a_sill_is_not() {
        let mut home = Home::default();
        home.walls.push(Wall::new(
            WallId(1),
            Point2::new(0.0, 0.0),
            Point2::new(400.0, 0.0),
        ));
        let mut window = Furniture {
            id: FurnitureId(20),
            catalog: "window".into(),
            name: "Janela".into(),
            position: Point2::new(100.0, 0.0),
            elevation: 110.0,
            width: 120.0,
            depth: 15.0,
            height: 100.0,
            ..Furniture::default()
        };
        window.opening = Some(Opening {
            kind: OpeningKind::Window,
            ..Opening::default()
        });
        let mut door = Furniture {
            id: FurnitureId(21),
            catalog: "door".into(),
            name: "Porta".into(),
            position: Point2::new(300.0, 0.0),
            width: 80.0,
            depth: 15.0,
            height: 210.0,
            ..Furniture::default()
        };
        door.opening = Some(Opening::default());
        home.furniture = vec![window, door];

        assert!(
            blocked(&home, &outlet(130.0, (100.0, 3.0))).is_some(),
            "on the pane"
        );
        assert!(
            blocked(&home, &outlet(30.0, (100.0, 3.0))).is_none(),
            "under the sill"
        );
        assert!(
            blocked(&home, &outlet(30.0, (300.0, 3.0))).is_some(),
            "in the door"
        );
        assert!(
            blocked(&home, &outlet(30.0, (200.0, 3.0))).is_none(),
            "on the wall between"
        );
        let loose = blocked(&home, &outlet(30.0, (200.0, 150.0))).expect("in no wall at all");
        assert!(loose.contains("solto"), "{loose}");

        // A glass wall takes nothing.
        home.walls[0].apply_type(
            crate::materials::WALL_TYPES
                .iter()
                .find(|t| t.family == WallFamily::Glass)
                .unwrap(),
        );
        let why = blocked(&home, &outlet(30.0, (200.0, 3.0))).unwrap();
        assert!(why.contains("vidro"), "{why}");
        // A glass railing standing free takes nothing either.
        let mut open = Home::default();
        open.furniture.push(Furniture {
            id: FurnitureId(30),
            catalog: "glass-railing".into(),
            name: "Guarda-corpo".into(),
            position: Point2::new(0.0, 0.0),
            width: 200.0,
            depth: 2.0,
            height: 110.0,
            ..Furniture::default()
        });
        assert!(blocked(&open, &outlet(30.0, (50.0, 4.0))).is_some());
        assert!(
            blocked(&open, &outlet(30.0, (50.0, 80.0)))
                .unwrap()
                .contains("solto")
        );
        // A ceiling light is not set into walls.
        let mut light = outlet(270.0, (200.0, 3.0));
        light.catalog = "light-ceiling".into();
        assert!(
            !blocked(&home, &light).unwrap_or_default().contains("vidro"),
            "a ceiling light is not set in the wall"
        );
    }

    #[test]
    fn points_are_seated_on_their_structure_and_hidden_ones_are_said() {
        use crate::elements::Room;
        let mut home = Home::default();
        let corners = [(0.0, 0.0), (400.0, 0.0), (400.0, 300.0), (0.0, 300.0)];
        for k in 0..4 {
            let (a, b) = (corners[k], corners[(k + 1) % 4]);
            let mut w = Wall::new(
                WallId(k as u64 + 1),
                Point2::new(a.0, a.1),
                Point2::new(b.0, b.1),
            );
            w.height = 270.0;
            home.walls.push(w);
        }
        home.rooms.push(Room::new(
            crate::ids::RoomId(9),
            "Sala",
            corners.iter().map(|c| Point2::new(c.0, c.1)).collect(),
        ));
        // An outlet asked 30 cm off the wall goes onto its face, back to it.
        let mut o = outlet(30.0, (150.0, 30.0));
        seat(&home, &mut o).unwrap();
        assert!(
            (o.position.y - (7.5 + 2.0)).abs() < 1e-6 && (o.position.x - 150.0).abs() < 1e-6,
            "{:?}",
            o.position
        );
        assert!(blocked(&home, &o).is_none());
        // One asked in the middle of the room is refused.
        let mut middle = outlet(30.0, (200.0, 150.0));
        assert!(
            seat(&home, &mut middle)
                .unwrap_err()
                .contains("parede mais próxima")
        );
        // An island counter is structure: a water point inside it stays.
        let mut island = home.clone();
        island.furniture.push(Furniture {
            id: FurnitureId(60),
            catalog: "imported".into(),
            name: "Ilha".into(),
            position: Point2::new(200.0, 150.0),
            width: 120.0,
            depth: 60.0,
            height: 90.0,
            ..Furniture::default()
        });
        let mut water = outlet(60.0, (200.0, 150.0));
        water.catalog = "cold-water".into();
        seat(&island, &mut water).unwrap();
        assert!(blocked(&island, &water).is_none());
        // A joinery cabinet drawn as a group of thin panels holds it too.
        let mut grouped = home.clone();
        let panel = |id: u64, x: f64| Furniture {
            id: FurnitureId(id),
            catalog: "imported".into(),
            name: "Gaveteiro pia: lateral".into(),
            position: Point2::new(x, 150.0),
            width: 2.0,
            depth: 58.0,
            height: 87.0,
            ..Furniture::default()
        };
        grouped.furniture.push(Furniture {
            id: FurnitureId(61),
            catalog: "group".into(),
            name: "Pia: dois gavetões".into(),
            position: Point2::new(200.0, 150.0),
            width: 70.0,
            depth: 59.0,
            height: 87.0,
            children: vec![panel(62, 166.0), panel(63, 234.0)],
            ..Furniture::default()
        });
        assert!(
            blocked(&grouped, &water).is_none(),
            "the point under the sink is in the cabinet"
        );
        island.furniture[0].name = "Mesa de jantar".into();
        assert!(
            blocked(&island, &water).unwrap().contains("solto"),
            "a table is no structure"
        );
        // A Wi-Fi point goes up to the ceiling; one left at 1 m is loose.
        let mut ap = outlet(100.0, (200.0, 150.0));
        ap.catalog = "wifi-point".into();
        ap.height = 4.0;
        assert!(blocked(&home, &ap).unwrap().contains("solto no ar"));
        seat(&home, &mut ap).unwrap();
        // Onto the ceiling the 3D draws — the room's flat one, at the storey
        // height — not the top of walls built taller than it.
        assert!((ap.elevation - 246.0).abs() < 1e-6 && blocked(&home, &ap).is_none());
        let mut taller = home.clone();
        taller.wall_height = 270.0;
        let mut up = ap.clone();
        seat(&taller, &mut up).unwrap();
        assert!((up.elevation - 266.0).abs() < 1e-6, "{}", up.elevation);
        let mut outside = ap.clone();
        outside.position = Point2::new(600.0, 150.0);
        assert!(seat(&home, &mut outside).is_err());

        // Behind a wardrobe or set into it: a technique, not a defect.
        home.furniture.push(Furniture {
            id: FurnitureId(50),
            catalog: "imported".into(),
            name: "Armário".into(),
            position: Point2::new(150.0, 7.5 + 30.0),
            width: 120.0,
            depth: 60.0,
            height: 220.0,
            ..Furniture::default()
        });
        assert!(hidden(&home, &o).is_none());
        assert!(blocked(&home, &o).is_none());

        // check_layout: the outlet in the cabinet is served; a loose one is loose.
        let mut outlet_piece = o.clone();
        outlet_piece.discipline = Some(crate::style::Discipline::Electrical);
        home.furniture.push(outlet_piece);
        let mut floating = outlet(30.0, (200.0, 150.0));
        floating.id = FurnitureId(70);
        floating.discipline = Some(crate::style::Discipline::Electrical);
        home.furniture.push(floating);
        let issues = crate::analysis::check_layout(&home);
        assert!(
            issues.iter().any(|i| matches!(
                i,
                crate::analysis::Issue::Overlap {
                    kind: crate::analysis::Overlap::Served,
                    ..
                }
            )),
            "{issues:?}"
        );
        assert!(
            issues.iter().any(|i| matches!(i, crate::analysis::Issue::Loose { piece, .. } if *piece == FurnitureId(70))),
            "{issues:?}"
        );
        assert!(!issues.iter().any(|i| matches!(i, crate::analysis::Issue::Loose { piece, .. } if *piece == FurnitureId(10))));
    }

    #[test]
    fn a_point_keeps_clear_of_door_frames_window_sills_and_appliances() {
        let mut home = Home::default();
        home.walls.push(Wall::new(
            WallId(1),
            Point2::new(0.0, 0.0),
            Point2::new(600.0, 0.0),
        ));
        let mut door = Furniture {
            id: FurnitureId(21),
            catalog: "door".into(),
            name: "Porta".into(),
            position: Point2::new(300.0, 0.0),
            width: 80.0,
            depth: 15.0,
            height: 210.0,
            ..Furniture::default()
        };
        door.opening = Some(Opening::default());
        let mut window = Furniture {
            id: FurnitureId(22),
            catalog: "window".into(),
            name: "Janela".into(),
            position: Point2::new(100.0, 0.0),
            elevation: 110.0,
            width: 120.0,
            depth: 15.0,
            height: 100.0,
            ..Furniture::default()
        };
        window.opening = Some(Opening {
            kind: OpeningKind::Window,
            ..Opening::default()
        });
        home.furniture = vec![door, window];
        // The door's edge is at 260: a box at 256 sits on its frame.
        let framed = blocked(&home, &outlet(30.0, (253.0, 3.0))).unwrap();
        assert!(framed.contains("batente da porta"), "{framed}");
        assert!(
            blocked(&home, &outlet(30.0, (240.0, 3.0))).is_none(),
            "15 cm from the span"
        );
        // Under the sill at 110: a box at 100–110 is on the sill; at 30, fine.
        assert!(
            blocked(&home, &outlet(100.0, (100.0, 3.0)))
                .unwrap()
                .contains("peitoril")
        );
        assert!(blocked(&home, &outlet(30.0, (100.0, 3.0))).is_none());
        // The nearest free place along the wall.
        let free = nearest_free(&home, &outlet(30.0, (300.0, 3.0))).unwrap();
        assert!((free.x - 300.0).abs() >= 55.0, "{free:?}");
        assert!(blocked(&home, &outlet(30.0, (free.x, free.y))).is_none());

        // Inside a washing machine standing against the wall: no.
        home.furniture.push(Furniture {
            id: FurnitureId(23),
            catalog: "washer".into(),
            name: "Máquina de lavar".into(),
            position: Point2::new(450.0, 30.0),
            width: 60.0,
            depth: 60.0,
            height: 85.0,
            ..Furniture::default()
        });
        let inside = blocked(&home, &outlet(30.0, (450.0, 3.0))).unwrap();
        assert!(inside.contains("dentro de Máquina de lavar"), "{inside}");
        assert!(
            blocked(&home, &outlet(110.0, (450.0, 3.0))).is_none(),
            "above it"
        );
    }

    #[test]
    fn wall_fixtures_take_outlets_and_imported_face_pieces() {
        let wall = Wall::new(WallId(1), Point2::new(0.0, 0.0), Point2::new(400.0, 0.0));
        let mut low = outlet(30.0, (100.0, 7.5));
        low.id = FurnitureId(1);
        let lamp = Furniture {
            id: FurnitureId(2),
            catalog: "imported".into(),
            name: "Wandlampe".into(),
            position: Point2::new(250.0, 5.0),
            elevation: 90.0,
            width: 10.0,
            depth: 10.0,
            height: 10.0,
            ..Furniture::default()
        };
        let mut ceiling = outlet(244.0, (150.0, 80.0));
        ceiling.id = FurnitureId(3);
        ceiling.catalog = "light-ceiling".into();
        ceiling.name = "Pendente".into();
        let sofa = Furniture {
            id: FurnitureId(4),
            catalog: "sofa-3".into(),
            name: "Sofá".into(),
            position: Point2::new(200.0, 120.0),
            width: 200.0,
            depth: 90.0,
            height: 80.0,
            ..Furniture::default()
        };
        let other = Wall::new(
            WallId(2),
            Point2::new(0.0, 200.0),
            Point2::new(400.0, 200.0),
        );
        let lists = wall_fixtures(&[wall, other], &[low, lamp, ceiling, sofa], None);
        assert_eq!(lists[0].len(), 2, "{:?}", lists[0]);
        assert!(
            lists[0]
                .iter()
                .any(|f| f.name == "Tomada" && (f.along - 100.0).abs() < 0.1)
        );
        assert!(
            lists[0]
                .iter()
                .any(|f| f.name == "Wandlampe" && (f.along - 250.0).abs() < 0.1)
        );
        assert!(
            lists.iter().flatten().all(|f| f.name != "Pendente"),
            "a ceiling lamp is on no wall: {lists:?}"
        );
        assert!(lists[0].iter().all(|f| f.side == 1), "{:?}", lists[0]);
        assert!(lists[1].is_empty(), "nothing sits on the far wall");
    }
}
