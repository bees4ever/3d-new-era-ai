//! Draws an L and a U stair in plan and 3D: `turn_stairs <out-dir>`.
use newera_core::stairs::{Steps, Turn, TurnKind, TurnStair, build};
use newera_core::{Furniture, Home, Point2};

fn main() {
    let out = std::path::PathBuf::from(std::env::args().nth(1).expect("out dir"));
    let mut home = Home::default();
    let mut next = 1000;
    let mut ids = || {
        next += 1;
        newera_core::FurnitureId(next)
    };
    let spec = |kind, turn| TurnStair {
        bottom: [0.0; 2],
        top: [0.0; 2],
        turn,
        kind,
        width: 90.0,
        steps: Steps::Rise(18.0),
    };
    let l = build(
        Point2::new(0.0, 0.0),
        Point2::new(250.0, -300.0),
        0.0,
        270.0,
        spec(TurnKind::Quarter, Turn::Right),
        &Furniture::default(),
        &mut ids,
    )
    .unwrap();
    let u = build(
        Point2::new(500.0, 0.0),
        Point2::new(600.0, 0.0),
        0.0,
        270.0,
        spec(TurnKind::Half, Turn::Right),
        &Furniture::default(),
        &mut ids,
    )
    .unwrap();
    home.furniture.extend([l, u]);
    let scene = newera_draw::plan_scene(&home, &newera_draw::SceneOptions::default());
    let png = newera_draw::render_png(
        &scene,
        &newera_draw::RenderOptions {
            width: 1400,
            height: 900,
            ..newera_draw::RenderOptions::default()
        },
        &|_| None,
    )
    .unwrap();
    std::fs::write(out.join("plan.png"), png).unwrap();
    let view = newera_render::View::aerial(&home, 125.0, 45.0);
    newera_render::render_home(&home, &view, 1400, 900, None)
        .save(out.join("3d.png"))
        .unwrap();
}
