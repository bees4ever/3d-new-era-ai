//! Installation sheets: one wall face seen from the room in front of it,
//! the way a kitchen planner draws them. Furniture against the wall stays
//! in the background in thin grey; outlets, switches, wall lights and water
//! points are drawn with their installation symbols, named in callouts and
//! measured from the left corner and from the floor.
//!
//! Sheet coordinates are cm: x along the face as seen from the room (left
//! corner at 0), y down the sheet with the floor at 0. Sizes of text,
//! symbols and dimension marks are given in paper points and turned into cm
//! with `k`, the drawing cm one paper point stands for at the sheet's scale.

use std::collections::HashSet;

use newera_core::electrical::{PointKind, inside_room, point_kind};
use newera_core::mounting::{WallFixture, on_ceiling, wall_fixtures};
use newera_core::{Furniture, FurnitureId, Home, LengthUnit, Point2, Wall, WallCut};

use crate::scene::{Align, Color, EM_TO_HEIGHT, Primitive, Scene, Size, TextLook};

/// Every word an installation sheet prints, so the app can hand them over
/// in the language the window speaks. English by default.
#[derive(Debug, Clone, PartialEq)]
pub struct SheetWords {
    pub socket: String,
    pub double_socket: String,
    pub switch: String,
    pub light: String,
    pub network: String,
    pub tv: String,
    pub cooker: String,
    pub appliance: String,
    pub cold: String,
    pub hot: String,
    pub waste: String,
    pub water: String,
    pub other: String,
    pub radiator: String,
    /// Letters printed beside the symbols.
    pub cooker_letter: String,
    pub appliance_letter: String,
    pub cold_letter: String,
    pub hot_letter: String,
    pub waste_letter: String,
    /// `{}` is the room the face is seen from.
    pub seen_from: String,
    /// Title block: `Scale 1:25`, `Scale approx. 1:23`.
    pub scale: String,
    pub approx: String,
}

impl Default for SheetWords {
    fn default() -> Self {
        Self {
            socket: "Socket".into(),
            double_socket: "Double socket".into(),
            switch: "Switch".into(),
            light: "Wall light".into(),
            network: "Network point".into(),
            tv: "TV point".into(),
            cooker: "Cooker connection".into(),
            appliance: "Appliance connection".into(),
            cold: "Cold water".into(),
            hot: "Hot water".into(),
            waste: "Waste water".into(),
            water: "Water connection".into(),
            other: "Other point".into(),
            radiator: "Radiator".into(),
            cooker_letter: "C".into(),
            appliance_letter: "E".into(),
            cold_letter: "CW".into(),
            hot_letter: "HW".into(),
            waste_letter: "WW".into(),
            seen_from: "seen from {}".into(),
            scale: "Scale".into(),
            approx: "approx.".into(),
        }
    }
}

/// One side of a wall, as seen from the room in front of it.
#[derive(Debug, Clone, PartialEq)]
pub struct WallFace {
    /// Index into `home.walls`.
    pub wall: usize,
    /// `1`: the side left of start→end, `-1`: the right one.
    pub side: i8,
    /// Rooms on this side; empty for a wall standing in no room.
    pub rooms: Vec<String>,
}

const ELECTRIC: Color = Color::rgb(205, 30, 30);
const WATER: Color = Color::rgb(30, 70, 205);
const INK: Color = Color::rgb(30, 30, 36);
const FURNITURE: Color = Color::rgb(170, 172, 178);
const HEAT: Color = Color::rgb(215, 105, 20);
const PAPER: Color = Color::rgb(255, 255, 255);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum Kind {
    Socket,
    DoubleSocket,
    Switch,
    Light,
    Network,
    Tv,
    Cooker,
    Appliance,
    Cold,
    Hot,
    Waste,
    Water,
    Radiator,
    Other,
}

impl Kind {
    fn color(self) -> Color {
        match self {
            Self::Cold | Self::Hot | Self::Waste | Self::Water => WATER,
            Self::Radiator => HEAT,
            _ => ELECTRIC,
        }
    }

    fn label(self, words: &SheetWords) -> &str {
        match self {
            Self::Socket => &words.socket,
            Self::DoubleSocket => &words.double_socket,
            Self::Switch => &words.switch,
            Self::Light => &words.light,
            Self::Network => &words.network,
            Self::Tv => &words.tv,
            Self::Cooker => &words.cooker,
            Self::Appliance => &words.appliance,
            Self::Cold => &words.cold,
            Self::Hot => &words.hot,
            Self::Waste => &words.waste,
            Self::Water => &words.water,
            Self::Radiator => &words.radiator,
            Self::Other => &words.other,
        }
    }

    fn letter(self, words: &SheetWords) -> &str {
        match self {
            Self::Cooker => &words.cooker_letter,
            Self::Appliance => &words.appliance_letter,
            Self::Cold => &words.cold_letter,
            Self::Hot => &words.hot_letter,
            Self::Waste => &words.waste_letter,
            Self::Network => "RJ45",
            Self::Tv => "TV",
            _ => "",
        }
    }
}

fn kind_by_name(name: &str) -> Option<Kind> {
    let n = name.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| n.contains(w));
    Some(
        if has(&["steckdose", "socket", "outlet", "tomada", "schuko"]) {
            Kind::Socket
        } else if has(&["herd", "cooker", "cooktop", "fogão", "fogao"]) {
            Kind::Cooker
        } else if has(&[
            "geräteanschluss",
            "geraeteanschluss",
            "anschlussdose",
            "zuleitung",
            "appliance",
        ]) {
            Kind::Appliance
        } else if has(&["heizk", "radiator", "radiador", "konvektor", "convector"]) {
            Kind::Radiator
        } else if has(&["kaltwasser", "cold water", "água fria", "agua fria"]) {
            Kind::Cold
        } else if has(&["warmwasser", "hot water", "água quente", "agua quente"]) {
            Kind::Hot
        } else if has(&["abwasser", "sewer", "waste", "esgoto"]) {
            Kind::Waste
        } else if has(&["wasser", "water", "água", "agua"]) {
            Kind::Water
        } else if has(&["schalter", "switch", "interruptor"]) {
            Kind::Switch
        } else if has(&["leuchte", "lamp", "light", "luz", "lumin"]) {
            Kind::Light
        } else if has(&["rj45", "netzwerk", "network", "daten", "rede"]) {
            Kind::Network
        } else {
            return None;
        },
    )
}

fn kind_of(fix: &WallFixture, piece: Option<&Furniture>) -> Kind {
    let kind = match fix.catalog.as_str() {
        "cold-water" => Some(Kind::Cold),
        "hot-water" => Some(Kind::Hot),
        "sewer" | "drain" => Some(Kind::Waste),
        c if newera_core::mounting::is_radiator(c) => Some(Kind::Radiator),
        _ => piece.and_then(|p| match point_kind(p) {
            PointKind::Lighting => Some(Kind::Light),
            PointKind::Outlet => Some(Kind::Socket),
            PointKind::Dedicated => Some(Kind::Appliance),
            PointKind::Switch | PointKind::Automation => Some(Kind::Switch),
            PointKind::Network => Some(Kind::Network),
            PointKind::Tv => Some(Kind::Tv),
            _ => None,
        }),
    };
    let kind = kind
        .or_else(|| kind_by_name(&fix.name))
        .unwrap_or(Kind::Other);
    let n = fix.name.to_lowercase();
    if kind == Kind::Socket && ["doppel", "double", "dupla"].iter().any(|w| n.contains(w)) {
        Kind::DoubleSocket
    } else {
        kind
    }
}

/// A point as drawn: pieces side by side with the same name (the two halves
/// of a double socket) become one.
#[derive(Debug, Clone)]
struct Mark {
    kind: Kind,
    /// Sockets in the frame.
    count: usize,
    x: f64,
    /// Centre height above the floor.
    h: f64,
    name: String,
    /// Drawn at its size (a radiator), width and height in cm.
    size: Option<(f64, f64)>,
}

fn unit(wall: &Wall) -> Option<(f64, f64, f64)> {
    let len = wall.start.distance(wall.end);
    (len > 1e-9).then(|| {
        (
            (wall.end.x - wall.start.x) / len,
            (wall.end.y - wall.start.y) / len,
            len,
        )
    })
}

fn rooms_on_side(home: &Home, wall: &Wall, side: i8) -> Vec<String> {
    let Some((dx, dy, _)) = unit(wall) else {
        return Vec::new();
    };
    let mid = wall.point_at(0.5);
    let off = (wall.thickness / 2.0 + 8.0) * f64::from(side);
    let probe = Point2::new(mid.x - dy * off, mid.y + dx * off);
    home.rooms
        .iter()
        .filter(|r| home.on_level(r.level, wall.level) && r.points.len() >= 3)
        .filter(|r| inside_room(&r.points, probe, 0.0))
        .map(|r| r.name.clone())
        .filter(|n| !n.is_empty())
        .collect()
}

/// A name as the sheet shows it: without notes for the editor that name
/// other elements, like `Schuko (Optik zu f987)` → `Schuko`.
fn plain_name(name: &str) -> String {
    let is_id = |word: &str| {
        let digits = word.trim_start_matches(|c: char| c.is_ascii_lowercase());
        let prefix = word.len() - digits.len();
        (1..=2).contains(&prefix)
            && !digits.is_empty()
            && digits.chars().all(|c| c.is_ascii_digit())
    };
    let mut out = String::new();
    let mut rest = name;
    while let Some(open) = rest.find('(') {
        let Some(close) = rest[open..].find(')').map(|c| open + c) else {
            break;
        };
        let inside = &rest[open + 1..close];
        out.push_str(&rest[..open]);
        if !inside
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(is_id)
        {
            out.push_str(&rest[open..=close]);
        }
        rest = &rest[close + 1..];
    }
    out.push_str(rest);
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The faces worth a sheet among `walls`: every side of a wall a room is
/// on; a wall in no room only when something is on it, or when no wall here
/// is in a room at all.
pub fn wall_faces(home: &Home, walls: &[Wall]) -> Vec<WallFace> {
    let fixtures = wall_fixtures(&home.walls, &home.furniture, home.base_level());
    let cuts = home.wall_cuts();
    let mut faces = Vec::new();
    let mut bare = Vec::new();
    for wall in walls.iter().filter(|w| !w.is_arc()) {
        let Some(index) = home.walls.iter().position(|w| w.id == wall.id) else {
            continue;
        };
        let mut any = false;
        for side in [1, -1] {
            let rooms = rooms_on_side(home, wall, side);
            if !rooms.is_empty() {
                any = true;
                faces.push(WallFace {
                    wall: index,
                    side,
                    rooms,
                });
            }
        }
        if !any {
            let busy = !fixtures[index].is_empty() || !cuts[index].is_empty();
            bare.push((
                busy,
                WallFace {
                    wall: index,
                    side: 1,
                    rooms: Vec::new(),
                },
            ));
        }
    }
    let keep_all = faces.is_empty();
    faces.extend(
        bare.into_iter()
            .filter(|(busy, _)| *busy || keep_all)
            .map(|(_, f)| f),
    );
    faces.sort_by_key(|f| f.wall);
    faces
}

/// Title-block line of a face: `Home / Kitchen / w12`.
pub fn face_title(home: &Home, face: &WallFace, project: &str) -> String {
    let wall = &home.walls[face.wall];
    if face.rooms.is_empty() {
        format!("{project} / {}", wall.id)
    } else {
        format!("{project} / {} / {}", face.rooms.join(" / "), wall.id)
    }
}

struct Sheet<'a> {
    scene: Scene,
    k: f64,
    words: &'a SheetWords,
}

impl Sheet<'_> {
    fn pt(&self, pt: f64) -> f64 {
        pt * self.k
    }

    fn line(&mut self, points: Vec<Point2>, color: Color, pt: f64) {
        let width = Size::Cm(self.pt(pt));
        self.scene.items.push(crate::scene::Item {
            owner: None,
            primitive: Primitive::Line {
                points,
                closed: false,
                color,
                width,
            },
        });
    }

    fn closed(&mut self, points: Vec<Point2>, color: Color, pt: f64, fill: Option<Color>) {
        if let Some(fill) = fill {
            let triangles = newera_core::triangulate(&points);
            self.scene.items.push(crate::scene::Item {
                owner: None,
                primitive: Primitive::Fill {
                    points: points.clone(),
                    triangles,
                    color: fill,
                    texture: None,
                },
            });
        }
        let width = Size::Cm(self.pt(pt));
        self.scene.items.push(crate::scene::Item {
            owner: None,
            primitive: Primitive::Line {
                points,
                closed: true,
                color,
                width,
            },
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn rect(
        &mut self,
        x0: f64,
        y0: f64,
        x1: f64,
        y1: f64,
        color: Color,
        pt: f64,
        fill: Option<Color>,
    ) {
        self.closed(
            vec![
                Point2::new(x0, y0),
                Point2::new(x1, y0),
                Point2::new(x1, y1),
                Point2::new(x0, y1),
            ],
            color,
            pt,
            fill,
        );
    }

    fn dashed(&mut self, a: Point2, b: Point2, color: Color) {
        let len = a.distance(b);
        let (dash, gap) = (self.pt(3.0), self.pt(2.0));
        if len < 1e-6 {
            return;
        }
        let (ux, uy) = ((b.x - a.x) / len, (b.y - a.y) / len);
        let mut t = 0.0;
        while t < len {
            let e = (t + dash).min(len);
            self.line(
                vec![
                    Point2::new(a.x + ux * t, a.y + uy * t),
                    Point2::new(a.x + ux * e, a.y + uy * e),
                ],
                color,
                0.35,
            );
            t = e + gap;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn text(
        &mut self,
        text: impl Into<String>,
        at: Point2,
        pt: f64,
        color: Color,
        align: Align,
        angle: f64,
        bold: bool,
    ) {
        let size = Size::Cm(self.pt(pt) * EM_TO_HEIGHT);
        self.scene.items.push(crate::scene::Item {
            owner: None,
            primitive: Primitive::Text {
                text: text.into(),
                position: at,
                size,
                color,
                align,
                angle,
                look: TextLook {
                    bold,
                    ..TextLook::default()
                },
            },
        });
    }

    /// Rough width of a line of text, cm.
    fn text_width(&self, text: &str, pt: f64) -> f64 {
        #[allow(clippy::cast_precision_loss)]
        let n = text.chars().count() as f64;
        n * self.pt(pt) * 0.55
    }

    fn circle(&mut self, c: Point2, r: f64, color: Color) {
        let points = (0..24)
            .map(|i| {
                let a = f64::from(i) / 24.0 * std::f64::consts::TAU;
                Point2::new(c.x + r * a.cos(), c.y + r * a.sin())
            })
            .collect();
        self.closed(points, color, 0.7, Some(PAPER));
    }

    /// A dimension from `a` to `b` with its line `offset` cm to the left of
    /// a→b (y down), ticks and the length written over it.
    fn dim(&mut self, a: Point2, b: Point2, offset: f64) {
        let length = a.distance(b);
        if length < 0.5 {
            return;
        }
        let dir = ((b.x - a.x) / length, (b.y - a.y) / length);
        let normal = (dir.1, -dir.0);
        let at = |p: Point2, d: f64| Point2::new(p.x + normal.0 * d, p.y + normal.1 * d);
        let (a2, b2) = (at(a, offset), at(b, offset));
        let over = self.pt(2.0) * offset.signum();
        for p in [a, b] {
            self.line(
                vec![at(p, self.pt(1.5) * offset.signum()), at(p, offset + over)],
                INK,
                0.3,
            );
        }
        self.line(vec![a2, b2], INK, 0.4);
        let tick = self.pt(2.2);
        let diag = (
            (dir.0 + normal.0) * std::f64::consts::FRAC_1_SQRT_2 * tick,
            (dir.1 + normal.1) * std::f64::consts::FRAC_1_SQRT_2 * tick,
        );
        for p in [a2, b2] {
            self.line(
                vec![
                    Point2::new(p.x - diag.0, p.y - diag.1),
                    Point2::new(p.x + diag.0, p.y + diag.1),
                ],
                INK,
                0.8,
            );
        }
        let mut angle = dir.1.atan2(dir.0).to_degrees();
        if angle > 90.0 {
            angle -= 180.0;
        } else if angle <= -90.0 {
            angle += 180.0;
        }
        let mid = Point2::new(a2.x.midpoint(b2.x), a2.y.midpoint(b2.y));
        // Above the line as read: up for a horizontal one, left for a
        // vertical one read from the right.
        let lift = self.pt(1.0);
        let up = if angle.abs() < 45.0 {
            (0.0, -lift)
        } else {
            (-lift, 0.0)
        };
        self.text(
            LengthUnit::Centimeter.format_dimension(length),
            Point2::new(mid.x + up.0, mid.y + up.1),
            7.0,
            INK,
            Align::Above,
            angle,
            false,
        );
    }

    /// Symbol size, cm.
    fn symbol(&self) -> f64 {
        self.pt(9.0)
    }

    /// Draws the installation symbol of `kind` centred on `c`.
    /// A radiator at its size around `c`: its outline and the fins.
    fn radiator(&mut self, c: Point2, w: f64, h: f64) {
        let (x0, x1, y0, y1) = (c.x - w / 2.0, c.x + w / 2.0, c.y - h / 2.0, c.y + h / 2.0);
        self.rect(x0, y0, x1, y1, HEAT, 0.8, Some(PAPER));
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let fins = ((w / 8.0).round() as usize).clamp(2, 40);
        for i in 1..fins {
            #[allow(clippy::cast_precision_loss)]
            let x = x0 + w * i as f64 / fins as f64;
            self.line(
                vec![Point2::new(x, y0 + h * 0.12), Point2::new(x, y1 - h * 0.12)],
                HEAT,
                0.4,
            );
        }
    }

    fn mark(&mut self, kind: Kind, count: usize, c: Point2) {
        let s = self.symbol();
        let color = kind.color();
        match kind {
            Kind::Radiator => {
                let (w, h) = (s * 0.9, s * 0.5);
                self.rect(
                    c.x - w / 2.0,
                    c.y - h / 2.0,
                    c.x + w / 2.0,
                    c.y + h / 2.0,
                    color,
                    0.8,
                    Some(PAPER),
                );
                for f in [-0.25, 0.0, 0.25] {
                    self.line(
                        vec![
                            Point2::new(c.x + w * f, c.y - h * 0.35),
                            Point2::new(c.x + w * f, c.y + h * 0.35),
                        ],
                        color,
                        0.4,
                    );
                }
            }
            Kind::Socket | Kind::DoubleSocket => {
                let n = if kind == Kind::DoubleSocket {
                    count.max(2)
                } else {
                    count.max(1)
                };
                let r = s * 0.4;
                #[allow(clippy::cast_precision_loss)]
                let first = c.x - (n as f64 - 1.0) * r;
                for i in 0..n {
                    #[allow(clippy::cast_precision_loss)]
                    let cx = first + i as f64 * 2.0 * r;
                    let cy = c.y + r * 0.5;
                    let arc = (0..=12)
                        .map(|j| {
                            let a = std::f64::consts::PI * f64::from(j) / 12.0;
                            Point2::new(cx - r * a.cos(), cy - r * a.sin())
                        })
                        .collect();
                    self.line(arc, color, 0.8);
                    self.line(
                        vec![Point2::new(cx, cy - r), Point2::new(cx, cy - r * 1.9)],
                        color,
                        0.8,
                    );
                }
                if n > 1 {
                    self.text(
                        n.to_string(),
                        Point2::new(c.x, c.y - r * 2.0),
                        6.0,
                        color,
                        Align::Above,
                        0.0,
                        false,
                    );
                }
            }
            Kind::Switch => {
                let r = s * 0.22;
                self.circle(c, r, color);
                let d = std::f64::consts::FRAC_1_SQRT_2;
                let (a, b) = (
                    Point2::new(c.x + r * d, c.y - r * d),
                    Point2::new(c.x + (r + s * 0.55) * d, c.y - (r + s * 0.55) * d),
                );
                self.line(vec![a, b], color, 0.8);
                self.line(
                    vec![b, Point2::new(b.x + s * 0.18 * d, b.y + s * 0.18 * d)],
                    color,
                    0.8,
                );
            }
            Kind::Light => {
                let r = s * 0.42;
                self.circle(c, r, color);
                let d = r * std::f64::consts::FRAC_1_SQRT_2;
                self.line(
                    vec![Point2::new(c.x - d, c.y - d), Point2::new(c.x + d, c.y + d)],
                    color,
                    0.7,
                );
                self.line(
                    vec![Point2::new(c.x - d, c.y + d), Point2::new(c.x + d, c.y - d)],
                    color,
                    0.7,
                );
            }
            Kind::Cold | Kind::Hot | Kind::Waste | Kind::Water | Kind::Appliance => {
                let r = s * 0.3;
                self.circle(c, r, color);
                let e = r * 1.45;
                self.line(
                    vec![Point2::new(c.x - e, c.y), Point2::new(c.x + e, c.y)],
                    color,
                    0.7,
                );
                self.line(
                    vec![Point2::new(c.x, c.y - e), Point2::new(c.x, c.y + e)],
                    color,
                    0.7,
                );
            }
            Kind::Cooker => {
                let (w, h) = (s * 0.7, s * 0.35);
                self.rect(
                    c.x - w / 2.0,
                    c.y - h / 2.0,
                    c.x + w / 2.0,
                    c.y + h / 2.0,
                    color,
                    0.8,
                    Some(PAPER),
                );
                self.line(
                    vec![
                        Point2::new(c.x, c.y - h / 2.0),
                        Point2::new(c.x, c.y - h / 2.0 - s * 0.35),
                    ],
                    color,
                    0.8,
                );
            }
            Kind::Network | Kind::Tv => {
                let w = s * 0.4;
                self.closed(
                    vec![
                        Point2::new(c.x - w, c.y - w * 0.8),
                        Point2::new(c.x + w, c.y - w * 0.8),
                        Point2::new(c.x, c.y + w * 0.8),
                    ],
                    color,
                    0.8,
                    Some(PAPER),
                );
            }
            Kind::Other => {
                let w = s * 0.25;
                self.rect(c.x - w, c.y - w, c.x + w, c.y + w, color, 0.8, Some(PAPER));
            }
        }
        let letter = kind.letter(self.words).to_owned();
        if !letter.is_empty() {
            self.text(
                letter,
                Point2::new(c.x + s * 0.5, c.y - s * 0.15),
                6.0,
                color,
                Align::BaselineLeft,
                0.0,
                false,
            );
        }
    }
}

/// Draws one face at the scale `k` (drawing cm per paper point).
#[allow(clippy::too_many_lines)]
pub fn face_scene(home: &Home, face: &WallFace, k: f64, words: &SheetWords) -> Scene {
    let wall = &home.walls[face.wall];
    let mut sheet = Sheet {
        scene: Scene::default(),
        k,
        words,
    };
    let Some((dx, dy, len)) = unit(wall) else {
        return sheet.scene;
    };
    let flip = face.side < 0;
    let x_of = |along: f64| if flip { len - along } else { along };
    let (mut h0, mut h1) = (
        wall.height.max(1.0),
        wall.height_at_end.unwrap_or(wall.height).max(1.0),
    );
    if flip {
        std::mem::swap(&mut h0, &mut h1);
    }
    let band = h0.max(h1);
    let side = f64::from(face.side);
    // Distance of a plan point in front of this face (into the room), and
    // where it falls along the face.
    let depth = |p: Point2| {
        let (rx, ry) = (p.x - wall.start.x, p.y - wall.start.y);
        (-rx * dy + ry * dx) * side - wall.thickness / 2.0
    };
    let along = |p: Point2| x_of((p.x - wall.start.x) * dx + (p.y - wall.start.y) * dy);

    let all_fixtures = wall_fixtures(&home.walls, &home.furniture, home.base_level());
    let fixtures: Vec<&WallFixture> = all_fixtures[face.wall]
        .iter()
        .filter(|f| face.rooms.is_empty() || f.side == face.side)
        .collect();
    let fixture_ids: HashSet<FurnitureId> =
        all_fixtures.iter().flatten().map(|f| f.furniture).collect();

    // Furniture against the face, in thin grey, nearest the viewer last.
    let mut boxes: Vec<(f64, f64, f64, f64, f64)> = Vec::new();
    for root in home
        .furniture
        .iter()
        .filter(|f| f.visible && home.on_level(f.level, wall.level) && !f.is_opening())
    {
        if fixture_ids.contains(&root.id) || on_ceiling(root) || root.elevation >= band - 1.0 {
            continue;
        }
        let ds: Vec<f64> = root.footprint().iter().map(|&p| depth(p)).collect();
        let (near, far) = ds
            .iter()
            .fold((f64::MAX, f64::MIN), |(a, b), &d| (a.min(d), b.max(d)));
        if near > 30.0 || far < 1.0 {
            continue;
        }
        for leaf in root.flatten().into_iter().filter(|f| {
            !f.is_group() && f.visible && !fixture_ids.contains(&f.id) && !on_ceiling(f)
        }) {
            let corners = leaf.footprint();
            let xs: Vec<f64> = corners.iter().map(|&p| along(p)).collect();
            let (x0, x1) = xs
                .iter()
                .fold((f64::MAX, f64::MIN), |(a, b), &x| (a.min(x), b.max(x)));
            let (x0, x1) = (x0.max(0.0), x1.min(len));
            let key = corners.iter().map(|&p| depth(p)).fold(f64::MAX, f64::min);
            if x1 - x0 < 0.5 || leaf.height <= 0.0 || key < -2.0 {
                continue;
            }
            let top = (leaf.elevation + leaf.height).min(band);
            boxes.push((key, x0, x1, leaf.elevation.max(0.0), top));
        }
    }
    boxes.sort_by(|a, b| a.0.total_cmp(&b.0));

    // The wall: white face, openings cut out, furniture in front.
    sheet.closed(
        vec![
            Point2::new(0.0, -h0),
            Point2::new(len, -h1),
            Point2::new(len, 0.0),
            Point2::new(0.0, 0.0),
        ],
        INK,
        1.0,
        Some(PAPER),
    );
    let cuts: Vec<WallCut> = home.wall_cuts()[face.wall]
        .iter()
        .map(|c| {
            let (a, b) = (x_of(c.from), x_of(c.to));
            WallCut {
                from: a.min(b),
                to: a.max(b),
                ..*c
            }
        })
        .collect();
    for cut in &cuts {
        sheet.rect(
            cut.from,
            -cut.top,
            cut.to,
            -cut.bottom,
            INK,
            0.6,
            Some(PAPER),
        );
    }
    for &(_, x0, x1, bottom, top) in &boxes {
        sheet.rect(x0, -top, x1, -bottom, FURNITURE, 0.35, Some(PAPER));
    }
    for cut in &cuts {
        let name = home
            .furniture
            .iter()
            .flat_map(Furniture::flatten)
            .find(|f| f.id == cut.furniture)
            .map_or("", |f| f.name.as_str());
        sheet.text(
            format!(
                "{name}\n{}x{} cm",
                LengthUnit::Centimeter.format_dimension(cut.to - cut.from),
                LengthUnit::Centimeter.format_dimension(cut.top - cut.bottom)
            ),
            Point2::new(cut.from.midpoint(cut.to), -cut.bottom.midpoint(cut.top)),
            7.0,
            FURNITURE,
            Align::Center,
            0.0,
            false,
        );
    }

    // Points, side by side halves joined.
    let mut sorted: Vec<(&WallFixture, Kind)> = fixtures
        .iter()
        .map(|f| {
            let piece = home
                .furniture
                .iter()
                .flat_map(Furniture::flatten)
                .find(|p| p.id == f.furniture);
            (*f, kind_of(f, piece))
        })
        .collect();
    sorted.sort_by(|a, b| x_of(a.0.along).total_cmp(&x_of(b.0.along)));
    let mut marks: Vec<(Mark, f64)> = Vec::new();
    for (fix, kind) in sorted {
        // Whole centimetres: what an installer measures.
        let (x, h) = (
            x_of(fix.along).round(),
            (fix.elevation + fix.height / 2.0).round(),
        );
        if let Some((last, last_x)) = marks.last_mut()
            && matches!(kind, Kind::Socket | Kind::DoubleSocket)
            && last.kind == kind
            && last.name == plain_name(&fix.name)
            && (last.h - h).abs() < 1.0
            && x - *last_x <= fix.width.max(8.0) + 4.0
        {
            #[allow(clippy::cast_precision_loss)]
            let n = last.count as f64;
            last.x = (last.x * n + x) / (n + 1.0);
            last.count += 1;
            *last_x = x;
            continue;
        }
        marks.push((
            Mark {
                kind,
                count: 1,
                x,
                h,
                name: plain_name(&fix.name),
                size: (kind == Kind::Radiator).then_some((fix.width, fix.height)),
            },
            x,
        ));
    }
    let marks: Vec<Mark> = marks.into_iter().map(|(m, _)| m).collect();

    // Dimensions: every point from the left corner below the floor, every
    // height from the floor to the right of the wall, dashed lines to them.
    let row = sheet.pt(9.0);
    let gap = sheet.pt(10.0);
    let mut xs: Vec<f64> = marks.iter().map(|m| m.x).filter(|&x| x > 0.5).collect();
    xs.sort_by(f64::total_cmp);
    xs.dedup_by(|a, b| (*a - *b).abs() < 0.5);
    let mut hs: Vec<f64> = marks.iter().map(|m| m.h).collect();
    hs.sort_by(f64::total_cmp);
    hs.dedup_by(|a, b| (*a - *b).abs() < 0.5);
    for m in &marks {
        sheet.dashed(Point2::new(m.x, -m.h), Point2::new(m.x, 0.0), INK);
        sheet.dashed(Point2::new(m.x, -m.h), Point2::new(len, -m.h), INK);
    }
    #[allow(clippy::cast_precision_loss)]
    for (i, &x) in xs.iter().enumerate() {
        sheet.dim(
            Point2::new(0.0, 0.0),
            Point2::new(x, 0.0),
            -(gap + i as f64 * row),
        );
    }
    #[allow(clippy::cast_precision_loss)]
    let bottom = -(gap + xs.len() as f64 * row);
    sheet.dim(Point2::new(0.0, 0.0), Point2::new(len, 0.0), bottom);
    #[allow(clippy::cast_precision_loss)]
    for (i, &h) in hs.iter().enumerate() {
        sheet.dim(
            Point2::new(len, 0.0),
            Point2::new(len, -h),
            -(gap + i as f64 * row),
        );
    }
    #[allow(clippy::cast_precision_loss)]
    sheet.dim(
        Point2::new(len, 0.0),
        Point2::new(len, -h1),
        -(gap + hs.len() as f64 * row),
    );
    // Openings: a chain over the wall and their heights on the left.
    let mut top = -band;
    if cuts.is_empty() {
        sheet.dim(Point2::new(0.0, 0.0), Point2::new(0.0, -h0), gap);
    } else {
        let mut stations: Vec<f64> = vec![0.0, len];
        stations.extend(cuts.iter().flat_map(|c| [c.from, c.to]));
        stations.sort_by(f64::total_cmp);
        stations.dedup_by(|a, b| (*a - *b).abs() < 0.5);
        for pair in stations.windows(2) {
            sheet.dim(
                Point2::new(pair[0], -band),
                Point2::new(pair[1], -band),
                gap,
            );
        }
        top -= gap + row;
        let mut heights: Vec<f64> = vec![0.0, h0];
        heights.extend(cuts.iter().flat_map(|c| [c.bottom, c.top]));
        heights.sort_by(f64::total_cmp);
        heights.dedup_by(|a, b| (*a - *b).abs() < 0.5);
        for pair in heights.windows(2) {
            sheet.dim(Point2::new(0.0, -pair[0]), Point2::new(0.0, -pair[1]), gap);
        }
    }

    for m in &marks {
        match m.size {
            Some((w, h)) => sheet.radiator(Point2::new(m.x, -m.h), w, h),
            None => sheet.mark(m.kind, m.count, Point2::new(m.x, -m.h)),
        }
    }

    // Callouts above the wall: one box per name and spot, leaders to each
    // of its points, rows stacked upward where they do not fit side by side.
    let mut labels: Vec<(String, Vec<Point2>)> = Vec::new();
    for m in marks.iter().filter(|m| !m.name.trim().is_empty()) {
        let target = Point2::new(m.x, -m.h - sheet.symbol() * 0.6);
        // Points of one name share a box only when they are close together.
        let reach = sheet.text_width(&m.name, 7.0);
        match labels
            .iter_mut()
            .find(|(n, t)| *n == m.name && t.iter().all(|p| (p.x - target.x).abs() <= reach))
        {
            Some((_, targets)) => targets.push(target),
            None => labels.push((m.name.clone(), vec![target])),
        }
    }
    let pad = sheet.pt(2.0);
    let box_h = sheet.pt(7.0) * 1.25 + 2.0 * pad;
    let row_gap = sheet.pt(3.0);
    let base = top - sheet.pt(8.0);
    // Placed boxes (row, left, right) and leaders (row, x from, x to): a box
    // goes to the lowest row where it neither covers a leader coming down
    // from above nor has its own leaders run through a box below.
    let mut boxes: Vec<(usize, f64, f64)> = Vec::new();
    let mut leaders: Vec<(usize, f64, f64)> = Vec::new();
    let mut placed: Vec<(usize, f64, f64)> = Vec::new();
    let space = sheet.pt(4.0);
    let overlaps =
        |a0: f64, a1: f64, b0: f64, b1: f64| a0 < b1 + space / 2.0 && b0 < a1 + space / 2.0;
    for (name, targets) in &labels {
        #[allow(clippy::cast_precision_loss)]
        let cx = targets.iter().map(|p| p.x).sum::<f64>() / targets.len() as f64;
        let w = sheet.text_width(name, 7.0) + 2.0 * pad;
        let want = cx - w / 2.0;
        let rows = boxes.iter().map(|b| b.0 + 1).max().unwrap_or(0);
        let lines = |left: f64| -> Vec<(f64, f64)> {
            targets
                .iter()
                .map(|t| {
                    let from = t.x.clamp(left + pad, left + w - pad);
                    (from.min(t.x), from.max(t.x))
                })
                .collect()
        };
        let mut choice = None;
        for r in 0..rows {
            let end = boxes
                .iter()
                .filter(|b| b.0 == r)
                .map(|b| b.2 + space)
                .fold(f64::MIN, f64::max);
            let left = want.max(end);
            if left - want > (2.5 * w).max(sheet.pt(60.0)) {
                continue;
            }
            let covers_leader = leaders
                .iter()
                .any(|l| l.0 > r && overlaps(left, left + w, l.1, l.2));
            let crosses_box = lines(left)
                .iter()
                .any(|&(l0, l1)| boxes.iter().any(|b| b.0 < r && overlaps(l0, l1, b.1, b.2)));
            if !covers_leader && !crosses_box {
                choice = Some((r, left));
                break;
            }
        }
        let (r, left) = choice.unwrap_or((rows, want));
        boxes.push((r, left, left + w));
        leaders.extend(lines(left).into_iter().map(|(a, b)| (r, a, b)));
        placed.push((r, left, w));
    }
    for ((_, targets), &(r, left, w)) in labels.iter().zip(&placed) {
        #[allow(clippy::cast_precision_loss)]
        let y1 = base - r as f64 * (box_h + row_gap);
        for t in targets {
            let from = Point2::new(t.x.clamp(left + pad, left + w - pad), y1);
            sheet.line(vec![from, *t], INK, 0.35);
            sheet.circle(*t, sheet.pt(0.6), INK);
        }
    }
    for ((name, _), &(r, left, w)) in labels.iter().zip(&placed) {
        #[allow(clippy::cast_precision_loss)]
        let y1 = base - r as f64 * (box_h + row_gap);
        sheet.rect(left, y1 - box_h, left + w, y1, INK, 0.5, Some(PAPER));
        sheet.text(
            name.clone(),
            Point2::new(left + pad, y1 - pad - sheet.pt(1.0)),
            7.0,
            INK,
            Align::BaselineLeft,
            0.0,
            false,
        );
    }
    let rows = boxes.iter().map(|b| b.0 + 1).max().unwrap_or(0);
    #[allow(clippy::cast_precision_loss)]
    let above = base - rows as f64 * (box_h + row_gap);

    // Heading over everything.
    let cm = |v: f64| LengthUnit::Centimeter.format_dimension(v);
    let mut heading = if face.rooms.is_empty() {
        format!("{}  {}x{} cm", wall.id, cm(len), cm(band))
    } else {
        format!(
            "{} / {}  {}x{} cm",
            face.rooms.join(" / "),
            wall.id,
            cm(len),
            cm(band)
        )
    };
    if let Some(kind) = wall.wall_type.as_deref().filter(|s| !s.is_empty()) {
        heading.push_str("  ");
        heading.push_str(kind);
    }
    let y = above - sheet.pt(6.0);
    let after = sheet.text_width(&heading, 13.0) * 1.05 + sheet.pt(10.0);
    sheet.text(
        heading,
        Point2::new(0.0, y),
        13.0,
        INK,
        Align::BaselineLeft,
        0.0,
        true,
    );
    if let Some(room) = face.rooms.first() {
        let seen = words.seen_from.replace("{}", room);
        sheet.text(
            seen,
            Point2::new(after, y),
            8.0,
            FURNITURE,
            Align::BaselineLeft,
            0.0,
            false,
        );
    }

    // Legend of the symbols on this sheet, under the dimensions.
    let mut kinds: Vec<Kind> = marks.iter().map(|m| m.kind).collect();
    kinds.sort();
    kinds.dedup();
    let mut x = 0.0;
    let mut y = -bottom + sheet.pt(16.0);
    let step = sheet.pt(12.0);
    let limit = len.max(sheet.pt(200.0));
    for kind in kinds {
        let label = kind.label(words).to_owned();
        // A symbol with a tag beside it (RJ45, TV, letters) needs the room.
        let tag = kind.letter(words);
        let lead = sheet.symbol() * 1.6
            + if tag.is_empty() {
                0.0
            } else {
                sheet.text_width(tag, 7.0) + sheet.pt(2.0)
            };
        let w = lead + sheet.text_width(&label, 7.0) + sheet.pt(10.0);
        if x > 0.0 && x + w > limit {
            x = 0.0;
            y += step;
        }
        let count = if kind == Kind::DoubleSocket { 2 } else { 1 };
        sheet.mark(kind, count, Point2::new(x + sheet.symbol() * 0.5, y));
        sheet.text(
            label,
            Point2::new(x + lead, y + sheet.pt(2.5)),
            7.0,
            INK,
            Align::BaselineLeft,
            0.0,
            false,
        );
        x += w;
    }
    sheet.scene
}

/// Every face of `walls` stacked down one sheet, at a scale near 1:28.
pub(crate) fn faces_stacked(home: &Home, walls: &[Wall], words: &SheetWords) -> Scene {
    let mut scene = Scene::default();
    let mut y = 0.0;
    for face in wall_faces(home, walls) {
        let one = face_scene(home, &face, 1.0, words);
        let Some((min, max)) = one.bounds() else {
            continue;
        };
        let dy = y - min.y;
        scene.items.extend(one.items.into_iter().map(|mut item| {
            shift(&mut item.primitive, dy);
            item
        }));
        y += max.y - min.y + 60.0;
    }
    scene
}

fn shift(p: &mut Primitive, dy: f64) {
    match p {
        Primitive::Fill { points, .. } | Primitive::Line { points, .. } => {
            for q in points {
                q.y += dy;
            }
        }
        Primitive::Text { position, .. } => position.y += dy,
        Primitive::Image { min, max, .. } => {
            min.y += dy;
            max.y += dy;
        }
    }
}

#[cfg(test)]
mod tests {
    use newera_core::{Room, WallId};

    #[test]
    fn notes_naming_other_elements_leave_the_sheet() {
        use super::plain_name;
        assert_eq!(
            plain_name("SCHUKO-Steckdose reinweiß (Optik zu f987)"),
            "SCHUKO-Steckdose reinweiß"
        );
        assert_eq!(
            plain_name("Lichtaustritt unten (f990)"),
            "Lichtaustritt unten"
        );
        assert_eq!(
            plain_name("Steckdose mitte (1,10 m)"),
            "Steckdose mitte (1,10 m)"
        );
        assert_eq!(plain_name("Wandleuchte (Up/Down)"), "Wandleuchte (Up/Down)");
    }

    use super::*;

    fn texts(scene: &Scene) -> Vec<String> {
        scene
            .items
            .iter()
            .filter_map(|i| match &i.primitive {
                Primitive::Text { text, .. } => Some(text.clone()),
                _ => None,
            })
            .collect()
    }

    fn piece(id: u64, catalog: &str, name: &str, at: (f64, f64), elevation: f64) -> Furniture {
        Furniture {
            id: FurnitureId(id),
            catalog: catalog.into(),
            name: name.into(),
            position: Point2::new(at.0, at.1),
            elevation,
            width: 8.0,
            depth: 2.0,
            height: 8.0,
            ..Furniture::default()
        }
    }

    /// Two rooms on either side of the wall `w1` from (0,0) to (400,0):
    /// Kitchen below it (y > 0, its left side), Hall above.
    fn two_rooms() -> Home {
        let mut home = Home::default();
        home.walls.push(Wall::new(
            WallId(1),
            Point2::new(0.0, 0.0),
            Point2::new(400.0, 0.0),
        ));
        let square = |y0: f64, y1: f64| {
            vec![
                Point2::new(0.0, y0),
                Point2::new(400.0, y0),
                Point2::new(400.0, y1),
                Point2::new(0.0, y1),
            ]
        };
        let id = home.new_room_id();
        home.rooms
            .push(Room::new(id, "Kitchen", square(0.0, 300.0)));
        let id = home.new_room_id();
        home.rooms.push(Room::new(id, "Hall", square(-300.0, 0.0)));
        home
    }

    #[test]
    fn each_side_of_a_wall_shows_only_its_own_points() {
        let mut home = two_rooms();
        home.furniture
            .push(piece(10, "imported", "Steckdose Herd", (100.0, 8.5), 30.0));
        home.furniture.push(piece(
            11,
            "switch",
            "Lichtschalter Flur",
            (300.0, -8.5),
            105.0,
        ));
        let faces = wall_faces(&home, &home.walls);
        assert_eq!(faces.len(), 2, "{faces:?}");
        let kitchen = faces.iter().find(|f| f.rooms == ["Kitchen"]).unwrap();
        let hall = faces.iter().find(|f| f.rooms == ["Hall"]).unwrap();
        let words = SheetWords::default();
        let k = texts(&face_scene(&home, kitchen, 1.0, &words));
        let h = texts(&face_scene(&home, hall, 1.0, &words));
        assert!(k.iter().any(|t| t == "Steckdose Herd"), "{k:?}");
        assert!(!k.iter().any(|t| t == "Lichtschalter Flur"), "{k:?}");
        assert!(h.iter().any(|t| t == "Lichtschalter Flur"), "{h:?}");
        assert!(!h.iter().any(|t| t == "Steckdose Herd"), "{h:?}");
        // From the kitchen (below the wall, looking up the plan) the wall
        // runs left to right; from the hall, right to left: 300 from the
        // start is 100 from the left there.
        assert!(k.iter().any(|t| t == "100"), "{k:?}");
        assert!(h.iter().any(|t| t == "100"), "{h:?}");
        assert!(
            k.iter().any(|t| t == "Socket"),
            "a socket for the cooker: {k:?}"
        );
        assert!(h.iter().any(|t| t == "109"), "{h:?}");
        assert!(k.iter().any(|t| t == "seen from Kitchen"), "{k:?}");
    }

    #[test]
    fn a_radiator_behind_a_wardrobe_is_drawn_as_a_point_at_its_size() {
        let mut home = two_rooms();
        let mut radiator = piece(10, "radiator-120", "Heizkörper", (150.0, 12.5), 15.0);
        (radiator.width, radiator.depth, radiator.height) = (120.0, 10.0, 50.0);
        let mut wardrobe = piece(11, "wardrobe", "Schrank", (150.0, 45.0), 0.0);
        (wardrobe.width, wardrobe.depth, wardrobe.height) = (200.0, 60.0, 220.0);
        home.furniture.extend([radiator, wardrobe]);
        let face = wall_faces(&home, &home.walls)
            .into_iter()
            .find(|f| f.rooms == ["Kitchen"])
            .unwrap();
        let scene = face_scene(&home, &face, 1.0, &SheetWords::default());
        let t = texts(&scene);
        assert!(t.iter().any(|t| t == "Heizkörper"), "callout: {t:?}");
        assert!(t.iter().any(|t| t == "Radiator"), "legend: {t:?}");
        assert!(t.iter().any(|t| t == "40"), "centre height: {t:?}");
        // Its outline, drawn over the wardrobe: the last item in its colour
        // comes after every grey one.
        let last = |c: Color| {
            scene.items.iter().rposition(|i| match &i.primitive {
                Primitive::Line { color, .. } => *color == c,
                _ => false,
            })
        };
        assert!(
            last(HEAT) > last(FURNITURE),
            "radiator drawn over the wardrobe"
        );
    }

    #[test]
    fn the_two_halves_of_a_double_socket_are_one_symbol_and_one_callout() {
        let mut home = two_rooms();
        home.furniture.push(piece(
            10,
            "imported",
            "Doppelsteckdose Spüle",
            (200.0, 8.5),
            110.0,
        ));
        home.furniture.push(piece(
            11,
            "imported",
            "Doppelsteckdose Spüle",
            (208.0, 8.5),
            110.0,
        ));
        let face = wall_faces(&home, &home.walls)
            .into_iter()
            .find(|f| f.rooms == ["Kitchen"])
            .unwrap();
        let t = texts(&face_scene(&home, &face, 1.0, &SheetWords::default()));
        assert_eq!(
            t.iter().filter(|t| *t == "Doppelsteckdose Spüle").count(),
            1,
            "{t:?}"
        );
        assert!(t.iter().any(|t| t == "Double socket"), "legend: {t:?}");
        assert!(t.iter().any(|t| t == "204"), "between the halves: {t:?}");
    }

    #[test]
    fn furniture_against_the_face_is_drawn_and_furniture_away_from_it_is_not() {
        let mut home = two_rooms();
        let mut cabinet = piece(20, "base-cabinet", "Unterschrank", (200.0, 38.0), 0.0);
        (cabinet.width, cabinet.depth, cabinet.height) = (60.0, 60.0, 90.0);
        let mut table = piece(21, "dining-table-6", "Tisch", (200.0, 200.0), 0.0);
        (table.width, table.depth, table.height) = (180.0, 90.0, 75.0);
        home.furniture.extend([cabinet, table]);
        let face = wall_faces(&home, &home.walls)
            .into_iter()
            .find(|f| f.rooms == ["Kitchen"])
            .unwrap();
        let scene = face_scene(&home, &face, 1.0, &SheetWords::default());
        let grey: Vec<Vec<Point2>> = scene
            .items
            .iter()
            .filter_map(|i| match &i.primitive {
                Primitive::Line { points, color, .. } if *color == FURNITURE => {
                    Some(points.clone())
                }
                _ => None,
            })
            .collect();
        assert_eq!(grey.len(), 1, "only the cabinet: {grey:?}");
        let xs: Vec<f64> = grey[0].iter().map(|p| p.x).collect();
        assert!(xs.iter().any(|x| (x - 170.0).abs() < 0.5), "{xs:?}");
        assert!(grey[0].iter().any(|p| (p.y + 90.0).abs() < 0.5), "90 high");
    }
}
