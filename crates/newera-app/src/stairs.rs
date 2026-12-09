//! The dialog of a turning stair: drawn with the stair tool (two clicks)
//! or opened on an existing one, and built again on OK.

use eframe::egui::{self, DragValue, RichText};
use newera_core::stairs::{self, StairError, StairLayout, Steps, Turn, TurnKind, TurnStair};
use newera_core::{Command, CoreError, Document, Furniture, FurnitureId, Point2};

use crate::app::NewEraApp;
use crate::dialogs::{DialogOutcome, cm, grid, modal};
use crate::i18n::{fill, tr};

/// Colour of a new stair: light stone.
const STONE: [u8; 3] = [214, 206, 192];

/// What the dialog edits.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct StairForm {
    /// The stair being changed; `None` for a new one.
    pub(crate) id: Option<FurnitureId>,
    pub(crate) bottom: Point2,
    pub(crate) top: Point2,
    /// Frame of the runs, degrees clockwise.
    pub(crate) angle: f64,
    pub(crate) height: f64,
    pub(crate) width: f64,
    pub(crate) turn: Turn,
    pub(crate) kind: TurnKind,
    /// Steps given as a count; otherwise as a rise.
    pub(crate) by_count: bool,
    pub(crate) count: u32,
    pub(crate) rise: f64,
}

impl StairForm {
    /// A new stair between two clicked points: as high as the storey, 90 cm
    /// wide, 18 cm steps, turning whichever way and as far as fits.
    pub(crate) fn new(doc: &Document, bottom: Point2, top: Point2) -> Self {
        let home = doc.home();
        let here = home.elevation_of(home.current_level());
        let height = home
            .levels
            .iter()
            .map(|l| l.elevation - here)
            .filter(|d| *d > 20.0)
            .fold(None, |best: Option<f64>, d| {
                Some(best.map_or(d, |b| b.min(d)))
            })
            .unwrap_or(home.wall_height + 20.0);
        let mut form = Self {
            id: None,
            bottom,
            top,
            angle: 0.0,
            height,
            width: 90.0,
            turn: Turn::Right,
            kind: TurnKind::Quarter,
            by_count: false,
            count: stairs::risers(Steps::Rise(18.0), height),
            rise: 18.0,
        };
        // Points side by side make a U; far apart along both axes an L.
        if form.layout().is_err() {
            form.kind = TurnKind::Half;
            if form.layout().is_err() {
                form.kind = TurnKind::Quarter;
            }
        }
        form
    }

    /// The form of an existing stair group.
    pub(crate) fn of(group: &Furniture) -> Option<Self> {
        let spec = group.stair?;
        let (bottom, top) = stairs::points(group, &spec);
        let (by_count, count, rise) = match spec.steps {
            Steps::Count(n) => (true, n, group.height / f64::from(n.max(1))),
            Steps::Rise(r) => (false, stairs::risers(spec.steps, group.height), r),
        };
        Some(Self {
            id: Some(group.id),
            bottom,
            top,
            angle: group.angle,
            height: group.height,
            width: spec.width,
            turn: spec.turn,
            kind: spec.kind,
            by_count,
            count,
            rise,
        })
    }

    fn spec(&self) -> TurnStair {
        TurnStair {
            bottom: [0.0; 2],
            top: [0.0; 2],
            turn: self.turn,
            kind: self.kind,
            width: self.width,
            steps: if self.by_count {
                Steps::Count(self.count)
            } else {
                Steps::Rise(self.rise)
            },
        }
    }

    pub(crate) fn layout(&self) -> Result<StairLayout, StairError> {
        stairs::layout(self.bottom, self.top, self.angle, self.height, &self.spec())
    }

    /// Builds the stair and puts it into the document, or replaces the one
    /// it was opened on.
    pub(crate) fn apply(&self, doc: &mut Document) -> Result<FurnitureId, CoreError> {
        let template = match self.id {
            Some(id) => doc
                .home()
                .piece(id)
                .cloned()
                .ok_or_else(|| CoreError::InvalidGeometry(format!("{id} is gone")))?,
            None => Furniture {
                color: Some(STONE),
                ..Furniture::default()
            },
        };
        let mut first = self.id;
        let group = {
            let mut ids = || first.take().unwrap_or_else(|| doc.new_furniture_id());
            stairs::build(
                self.bottom,
                self.top,
                self.angle,
                self.height,
                self.spec(),
                &template,
                &mut ids,
            )
            .map_err(|e| CoreError::InvalidGeometry(e.to_string()))?
        };
        let id = group.id;
        if self.id.is_some() {
            doc.execute(Command::update(group))?;
        } else {
            doc.execute(Command::insert(group))?;
        }
        Ok(id)
    }
}

/// What went wrong, in the window's language.
pub(crate) fn explain(error: &StairError) -> String {
    let n = |v: f64| format!("{v:.0}");
    match *error {
        StairError::Width(w) => fill("Largura {} cm: use de 30 a 400 cm", &[&n(w)]),
        StairError::Height(h) => fill(
            "Altura {} cm: uma escada precisa de pelo menos 20 cm",
            &[&n(h)],
        ),
        StairError::QuarterTooClose {
            least,
            along_x,
            along_y,
        } => fill(
            "Para girar 90° a chegada precisa ficar a pelo menos {} cm do início nos dois eixos (agora {} e {})",
            &[&n(least), &n(along_x), &n(along_y)],
        ),
        StairError::HalfTooNarrow { width, across } => fill(
            "Para girar 180° os dois pontos precisam estar a pelo menos a largura ({} cm) um do outro (agora {} cm)",
            &[&n(width), &n(across)],
        ),
        StairError::Turn => tr("Os degraus não cabem nesta curva").to_owned(),
    }
}

/// Shows the dialog; on OK the stair is built.
pub(crate) fn show(app: &mut NewEraApp, ctx: &egui::Context, mut form: StairForm) -> DialogOutcome {
    let title = if form.id.is_some() {
        tr("Modificar escada")
    } else {
        tr("Escada com curva")
    };
    let unit = app.unit();
    let answer = modal(ctx, title, |ui| {
        grid(ui, "stair", |ui| {
            ui.label(tr("Giro"));
            ui.horizontal(|ui| {
                ui.selectable_value(&mut form.kind, TurnKind::Quarter, tr("90° (em L)"));
                ui.selectable_value(&mut form.kind, TurnKind::Half, tr("180° (em U)"));
            });
            ui.end_row();
            ui.label(tr("Sentido"));
            ui.horizontal(|ui| {
                ui.selectable_value(&mut form.turn, Turn::Left, tr("Esquerda"));
                ui.selectable_value(&mut form.turn, Turn::Right, tr("Direita"));
            });
            ui.end_row();
            ui.label(tr("Altura total"));
            ui.add(cm(&mut form.height, 20.0..=2000.0));
            ui.end_row();
            ui.label(tr("Largura"));
            ui.add(cm(&mut form.width, 30.0..=400.0));
            ui.end_row();
            ui.label(tr("Degraus"));
            ui.horizontal(|ui| {
                ui.radio_value(&mut form.by_count, true, tr("Número"));
                ui.add_enabled(
                    form.by_count,
                    DragValue::new(&mut form.count).range(2..=100),
                );
                ui.radio_value(&mut form.by_count, false, tr("Altura"));
                ui.add_enabled(!form.by_count, cm(&mut form.rise, 10.0..=30.0));
            });
            ui.end_row();
            ui.label(tr("Início embaixo"));
            ui.horizontal(|ui| {
                ui.add(cm(&mut form.bottom.x, -100_000.0..=100_000.0).prefix("x "));
                ui.add(cm(&mut form.bottom.y, -100_000.0..=100_000.0).prefix("y "));
            });
            ui.end_row();
            ui.label(tr("Chegada em cima"));
            ui.horizontal(|ui| {
                ui.add(cm(&mut form.top.x, -100_000.0..=100_000.0).prefix("x "));
                ui.add(cm(&mut form.top.y, -100_000.0..=100_000.0).prefix("y "));
            });
            ui.end_row();
            ui.label(tr("Rotação"));
            ui.add(
                DragValue::new(&mut form.angle)
                    .range(-360.0..=360.0)
                    .suffix("°")
                    .speed(1.0),
            );
            ui.end_row();
        });
        ui.add_space(6.0);
        match form.layout() {
            Ok(plan) => {
                ui.label(fill(
                    "{} degraus · espelho {} · piso {} · passo {}",
                    &[
                        &plan.treads.len(),
                        &unit.format_length(plan.rise),
                        &unit.format_length(plan.going),
                        &unit.format_length(plan.stride()),
                    ],
                ));
                if !(59.0..=65.0).contains(&plan.stride()) {
                    ui.label(
                        RichText::new(tr(
                            "O passo (2 × espelho + piso) deveria ficar entre 59 e 65 cm",
                        ))
                        .color(egui::Color32::from_rgb(200, 120, 20)),
                    );
                }
                if plan.narrowest < 10.0 {
                    ui.label(
                        RichText::new(fill(
                            "Degrau mais estreito no lado interno: {}",
                            &[&unit.format_length(plan.narrowest)],
                        ))
                        .color(egui::Color32::from_rgb(200, 120, 20)),
                    );
                }
            }
            Err(error) => {
                ui.label(
                    RichText::new(explain(&error)).color(egui::Color32::from_rgb(200, 50, 40)),
                );
            }
        }
    });
    form.count = form.count.max(2);
    match answer {
        Some(true) => {
            if let Err(error) = form.layout() {
                app.set_status(format!("⚠ {}", explain(&error)));
                return DialogOutcome::Keep(crate::dialogs::Dialog::Stair(form));
            }
            app.run(|doc| form.apply(doc).map(|_| ()));
            DialogOutcome::Close
        }
        Some(false) => DialogOutcome::Close,
        None => DialogOutcome::Keep(crate::dialogs::Dialog::Stair(form)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_stair_is_as_high_as_the_storey_and_turns_as_far_as_fits() {
        let doc = Document::default();
        let l = StairForm::new(&doc, Point2::new(0.0, 0.0), Point2::new(250.0, -300.0));
        assert_eq!(l.kind, TurnKind::Quarter);
        assert!((l.height - (doc.home().wall_height + 20.0)).abs() < 1e-9);
        let u = StairForm::new(&doc, Point2::new(0.0, 0.0), Point2::new(100.0, 0.0));
        assert_eq!(u.kind, TurnKind::Half);
    }

    #[test]
    fn applying_twice_changes_the_stair_in_place() {
        let mut doc = Document::default();
        let mut form = StairForm::new(&doc, Point2::new(0.0, 0.0), Point2::new(250.0, -300.0));
        let id = form.apply(&mut doc).unwrap();
        let first = doc.home().piece(id).unwrap().clone();
        assert_eq!(first.catalog, stairs::CATALOG);
        let mut again = StairForm::of(&first).unwrap();
        assert!(again.bottom.distance(form.bottom) < 1e-6);
        again.by_count = true;
        again.count = 12;
        again.apply(&mut doc).unwrap();
        let home = doc.home();
        assert_eq!(home.furniture.len(), 1, "replaced, not added");
        assert_eq!(home.piece(id).unwrap().children.len(), 12);
        form.width = 10.0;
        assert!(form.apply(&mut doc).is_err());
    }
}
