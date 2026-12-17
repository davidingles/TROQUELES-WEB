use crate::model::{
    Document,
    StrokeKind::{Cut, Fold},
    Vec2,
};
use egui::{self, pos2, vec2, Color32, Rect, Ui};

#[derive(Clone, Copy, PartialEq, Debug)]
enum End {
    Tuck,
    Seal,
    Open,
    Snap,
    Auto,
}

#[derive(Clone, Copy)]
struct Carton {
    faces: [f64; 4],
    height: f64,
    top: End,
    central: bool,
    base: End,
    base_central: bool,
    tongue: f64,
    round: bool,
    gap: f64,
    second_style: bool,
    reinforced: bool,
    angled: bool,
    short: bool,
    round_lock: bool,
    straight: bool,
    glue: f64,
    bevel: f64,
    inset: f64,
}

impl Default for Carton {
    fn default() -> Self {
        Self {
            faces: [120., 60., 120., 60.],
            height: 160.,
            top: End::Tuck,
            central: false,
            base: End::Snap,
            base_central: true,
            tongue: 18.,
            round: true,
            gap: 1.,
            second_style: false,
            reinforced: false,
            angled: false,
            short: false,
            round_lock: true,
            straight: false,
            glue: 15.,
            bevel: 4.,
            inset: 0.,
        }
    }
}

// Coordinates along a panel and out from its hinge. The same profile serves both ends.
struct Panel<'a> {
    doc: &'a mut Document,
    origin: Vec2,
    sign: f64,
    width: f64,
}
impl Panel<'_> {
    fn point(&self, x: f64, y: f64) -> Vec2 {
        self.origin.add(Vec2::new(x, self.sign * y))
    }
    fn fold(&mut self, x: f64, y: f64, u: f64, v: f64) {
        self.doc
            .add_segment(self.point(x, y), self.point(u, v), Fold, None, None);
    }
    fn cut(&mut self, path: &[(f64, f64)]) {
        for pair in path.windows(2) {
            let [(x, y), (u, v)] = [pair[0], pair[1]];
            self.doc
                .add_segment(self.point(x, y), self.point(u, v), Cut, None, None);
        }
    }
    fn tongue(&mut self, a: f64, b: f64, y: f64, h: f64, rounded: bool) {
        if !rounded {
            self.cut(&[(a, y), (a, y + h), (b, y + h), (b, y)]);
            return;
        }
        let r = (h * 0.65).min((b - a) * 0.22).min(12.);
        let mut path = vec![(a, y)];
        for (center, start) in [(a + r, 2.), (b - r, 1.)] {
            for i in 0..=8 {
                let t = (start - i as f64 / 8.) * std::f64::consts::FRAC_PI_2;
                path.push((center + r * t.cos(), y + h - r + r * t.sin()));
            }
        }
        path.push((b, y));
        self.cut(&path);
    }

    fn snap(&mut self, i: usize, d: f64, l: f64, c: &Carton) {
        let w = self.width;
        let mid = d * 0.5;
        let reach = mid + d * if c.reinforced { 0.37 } else { 0.24 };
        let tab = l * if c.second_style { 0.36 } else { 0.48 };
        match i {
            0 => {
                let x = (w - tab) * 0.5;
                self.cut(&[(0., 0.), (x, mid)]);
                self.tongue(x, w - x, mid, reach - mid, c.round_lock);
                self.cut(&[(w - x, mid), (w, 0.)]);
            }
            2 => {
                let x = (w - tab) * 0.5 - 1.;
                let s = if c.angled { x * 0.3 } else { 0. };
                self.cut(&[
                    (0., 0.),
                    (1., reach),
                    (x - s, reach),
                    (x, mid),
                    (w - x, mid),
                    (w - x + s, reach),
                    (w - 1., reach),
                    (w, 0.),
                ]);
            }
            _ => {
                let h = (l * 0.49).min(reach) * if c.short { 0.8 } else { 1. };
                let neck = if c.second_style { 0.44 } else { 0.55 };
                let mut path = vec![
                    (0., 0.),
                    (1., h),
                    (w * 0.68, h),
                    (w * 0.72, h * 0.89),
                    (w * neck, h * 0.58),
                ];
                if c.straight {
                    path.push((w * neck, h * 0.22));
                }
                path.push((w, 0.));
                if i == 3 {
                    for p in &mut path {
                        p.0 = w - p.0;
                    }
                }
                self.cut(&path);
            }
        }
    }

    fn closure(&mut self, i: usize, end: End, central: bool, c: &Carton) {
        let w = self.width;
        let l = c.faces[0].min(c.faces[2]);
        let d = c.faces[1].min(c.faces[3]);
        let main = i % 2 == 0;
        if end == End::Open || (end == End::Tuck && main && (i == 2) != central) {
            self.cut(&[(0., 0.), (w, 0.)]);
            return;
        }
        self.fold(0., 0., w, 0.);
        match end {
            End::Open => unreachable!(),
            End::Tuck if main => {
                self.cut(&[(0., 0.), (0., d)]);
                self.fold(0., d, w, d);
                self.tongue(0., w, d, c.tongue, c.round);
                self.cut(&[(w, d), (w, 0.)]);
            }
            End::Tuck => {
                let h = (d * 0.7).min(l * 0.47);
                let mut path = [(0., 0.), (c.gap, h), (w * 0.78, h), (w, 0.)];
                if (i == 3) != central {
                    for p in &mut path {
                        p.0 = w - p.0;
                    }
                }
                self.cut(&path);
            }
            End::Seal => {
                let h = if main {
                    d * 0.65
                } else {
                    (l * 0.45).min(d * 0.5)
                };
                self.cut(&[(0., 0.), (1., h), (w - 1., h), (w, 0.)]);
            }
            End::Snap => self.snap(i, d, l, c),
            End::Auto => {
                // Opposite major flaps each have a 45° glue wing. Split the
                // outline exactly at the diagonal so the CAD can fold it.
                let h = (d * 0.5).min(l * 0.5);
                if main == (l >= d) {
                    let lock = h * 0.24;
                    let x = (w - h) * 0.5;
                    self.cut(&[
                        (0., 0.),
                        (lock, h + lock),
                        (x, h + lock),
                        (x + lock, h),
                        (w - h, h),
                        (w - 1., h),
                        (w, 0.),
                    ]);
                    self.fold(w, 0., w - h, h);
                } else {
                    self.cut(&[(0., 0.), (1., h), (w - h * 0.65, h), (w, 0.)]);
                }
            }
        }
    }
}

impl Carton {
    fn document(&self) -> Document {
        let mut doc = Document::new();
        let h = self.height;
        let g = self.glue;
        let b = self.bevel;
        let s = self.inset;
        let mut body = Panel {
            doc: &mut doc,
            origin: Vec2::ZERO,
            sign: 1.,
            width: 0.,
        };
        if s > 0. {
            body.cut(&[(0., 0.), (0., s)]);
            body.cut(&[(0., h - s), (0., h)]);
        }
        body.fold(0., s, 0., h - s);
        body.cut(&[(0., s), (-g, s + b), (-g, h - s - b), (0., h - s)]);
        let mut x = 0.;
        for (i, width) in self.faces.into_iter().enumerate() {
            if i > 0 {
                doc.add_segment(Vec2::new(x, 0.), Vec2::new(x, h), Fold, None, None);
            }
            for (y, sign, end, central) in [
                (h, 1., self.top, self.central),
                (0., -1., self.base, self.base_central),
            ] {
                Panel {
                    doc: &mut doc,
                    origin: Vec2::new(x, y),
                    sign,
                    width,
                }
                .closure(i, end, central, self);
            }
            x += width;
        }
        doc.add_segment(Vec2::new(x, 0.), Vec2::new(x, h), Cut, None, None);
        doc
    }
}

const BLUE: Color32 = Color32::from_rgb(89, 164, 255);
const RED: Color32 = Color32::from_rgb(255, 99, 112);
const GREEN: Color32 = Color32::from_rgb(97, 231, 173);
const BG: Color32 = Color32::from_rgb(13, 23, 37);

fn preview(ui: &Ui, rect: Rect, c: Carton, dimensions: bool) {
    let doc = c.document();
    let mut bounds = Rect::NOTHING;
    let xy = |p: Vec2| pos2(p.x as f32, -p.y as f32);
    for seg in &doc.segments {
        bounds.extend_with(xy(seg.p1));
        bounds.extend_with(xy(seg.p2));
    }
    let area = rect.shrink2(if dimensions {
        vec2(54., 28.)
    } else {
        vec2(6., 5.)
    });
    let scale = (area.width() / bounds.width()).min(area.height() / bounds.height());
    let screen = |p| area.center() + (xy(p) - bounds.center()) * scale;
    let painter = ui.painter_at(rect);
    for seg in &doc.segments {
        painter.line_segment(
            [screen(seg.p1), screen(seg.p2)],
            (
                if dimensions { 1.6 } else { 1. },
                if seg.kind == Cut { BLUE } else { RED },
            ),
        );
    }
    if dimensions {
        let mut x = 0.;
        let mut last = -1000.;
        for w in c.faces {
            let mut at = screen(Vec2::new(x + w / 2., c.height));
            at.y = area.center().y - bounds.height() * scale * 0.5 - 14.;
            let half = w as f32 * scale * 0.5;
            if half > 37. {
                for sign in [-1., 1.] {
                    painter.arrow(
                        at + vec2(sign * 29., 0.),
                        vec2(sign * (half - 30.), 0.),
                        (1., GREEN),
                    );
                }
            }
            if at.x - last > 50. {
                painter.text(
                    at,
                    egui::Align2::CENTER_CENTER,
                    format!("{w:.1}"),
                    egui::FontId::monospace(13.),
                    GREEN,
                );
                last = at.x;
            }
            x += w;
        }
        painter.text(
            screen(Vec2::new(x, c.height / 2.)) + vec2(6., 0.),
            egui::Align2::LEFT_CENTER,
            format!("{:.1}", c.height),
            egui::FontId::monospace(13.),
            GREEN,
        );
    }
}

fn choice(ui: &mut Ui, w: f32, label: &str, c: Carton, selected: bool) -> bool {
    let (r, response) = ui.allocate_exact_size(vec2(w, 99.), egui::Sense::click());
    let accent = if selected {
        GREEN
    } else if response.hovered() {
        BLUE
    } else {
        Color32::from_gray(88)
    };
    ui.painter().rect_filled(r, 6., BG);
    ui.painter().rect_stroke(
        r,
        6.,
        (if selected { 2. } else { 1. }, accent),
        egui::StrokeKind::Inside,
    );
    let mut diagram = r.shrink(4.);
    diagram.max.y -= 23.;
    preview(ui, diagram, c, false);
    ui.painter().text(
        r.center_bottom() - vec2(0., 15.),
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::proportional(13.),
        if selected { GREEN } else { Color32::WHITE },
    );
    response.clicked()
}

fn mm(ui: &mut Ui, label: &str, v: &mut f64, min: f64, max: f64) -> bool {
    ui.label(label);
    ui.add(
        egui::DragValue::new(v)
            .speed(0.1)
            .range(min..=max)
            .fixed_decimals(2)
            .custom_parser(|s| {
                s.trim()
                    .replace(',', ".")
                    .parse::<f64>()
                    .ok()
                    .filter(|v| v.is_finite())
            }),
    )
    .changed()
}

#[derive(Default)]
pub struct Wizard {
    pub open: bool,
    step: usize,
    carton: Carton,
}
const STEPS: [&str; 7] = [
    "Medidas",
    "Caras",
    "Tapa",
    "Posición",
    "Fondo",
    "Detalles",
    "Pegado",
];

impl Wizard {
    pub fn start(&mut self) {
        self.open = true;
        self.step = 0;
    }
    fn controls(&mut self, ui: &mut Ui) {
        let c = &mut self.carton;
        let sample = Carton {
            height: 55.,
            top: End::Open,
            base: End::Open,
            ..Default::default()
        };
        let width = ui.available_width();
        match self.step {
            0 => {
                ui.strong("Dimensiones internas en mm");
                ui.horizontal_wrapped(|ui| {
                    if mm(ui, "Largo", &mut c.faces[0], 10., 5000.) {
                        c.faces[2] = c.faces[0];
                    }
                    if mm(ui, "Ancho", &mut c.faces[1], 10., 5000.) {
                        c.faces[3] = c.faces[1];
                    }
                    if mm(ui, "Alto", &mut c.height, 10., 5000.) {
                        c.inset = c.inset.min(c.height * 0.2);
                        c.bevel = c.bevel.min(c.height * 0.25);
                    }
                });
                ui.label("Al cambiar largo o ancho se actualizan las dos caras opuestas.");
            }
            1 => {
                ui.strong("Ajusta cada cara por separado en mm");
                ui.horizontal_wrapped(|ui| {
                    for (label, w) in ["Largo 1", "Ancho 1", "Largo 2", "Ancho 2"]
                        .into_iter()
                        .zip(&mut c.faces)
                    {
                        mm(ui, label, w, 10., 5000.);
                    }
                });
                if ui.button("Igualar caras opuestas").clicked() {
                    c.faces[2] = c.faces[0];
                    c.faces[3] = c.faces[1];
                }
            }
            2 | 4 => {
                let top = self.step == 2;
                ui.strong(if top {
                    "Tipo de tapa superior"
                } else {
                    "Tipo de fondo"
                });
                let options = if top {
                    &[
                        (End::Tuck, "Con solapa"),
                        (End::Seal, "Sellada"),
                        (End::Open, "Sin tapa"),
                    ][..]
                } else {
                    &[
                        (End::Tuck, "Con solapa"),
                        (End::Snap, "Semiautomático"),
                        (End::Auto, "Automático"),
                        (End::Seal, "Sellado"),
                        (End::Open, "Sin fondo"),
                    ][..]
                };
                let n = options.len() as f32;
                let w = ((width - ui.spacing().item_spacing.x * (n - 1.)) / n)
                    .floor()
                    .max(126.);
                ui.horizontal_wrapped(|ui| {
                    for &(kind, name) in options {
                        let mut model = sample;
                        let current = if top {
                            model.top = kind;
                            &mut c.top
                        } else {
                            model.base = kind;
                            &mut c.base
                        };
                        if choice(ui, w, name, model, *current == kind) {
                            *current = kind;
                        }
                    }
                });
                if !top && c.base == End::Tuck {
                    ui.horizontal(|ui| {
                        ui.label("Solapa inferior");
                        ui.selectable_value(&mut c.base_central, false, "Izquierda · cara 1");
                        ui.selectable_value(&mut c.base_central, true, "Central · cara 3");
                    });
                }
            }
            3 => {
                ui.strong("Posición de la tapa superior");
                ui.horizontal(|ui| {
                    for (central, label) in
                        [(false, "Izquierda · cara 1"), (true, "Central · cara 3")]
                    {
                        if choice(
                            ui,
                            (width - 12.) / 2.,
                            label,
                            Carton {
                                top: End::Tuck,
                                central,
                                ..sample
                            },
                            c.central == central,
                        ) {
                            c.central = central;
                        }
                    }
                });
            }
            5 => {
                if c.top == End::Tuck || c.base == End::Tuck {
                    ui.horizontal_wrapped(|ui| {
                        mm(ui, "Lengüeta (mm)", &mut c.tongue, 2., 150.);
                        ui.checkbox(&mut c.round, "Con radio");
                        mm(ui, "Separación lateral (mm)", &mut c.gap, 0.2, 5.);
                    });
                }
                if c.base == End::Snap {
                    ui.horizontal(|ui| {
                        for (second_style, name) in [(false, "Estilo 1"), (true, "Estilo 2")] {
                            if choice(
                                ui,
                                (width - 12.) / 2.,
                                name,
                                Carton {
                                    base: End::Snap,
                                    second_style,
                                    ..sample
                                },
                                c.second_style == second_style,
                            ) {
                                c.second_style = second_style;
                            }
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.checkbox(&mut c.reinforced, "Reforzado");
                        ui.checkbox(&mut c.round_lock, "Con radio");
                        ui.checkbox(&mut c.angled, "Ventana angular");
                        ui.checkbox(&mut c.short, "Solapas cortas");
                        ui.checkbox(&mut c.straight, "Gancho recto");
                    });
                } else if c.base == End::Auto {
                    ui.label("Fondo automático con dos alas para encolar y hendidos a 45°.");
                }
            }
            _ => {
                ui.strong("Pestaña de pegado lateral en mm");
                ui.horizontal_wrapped(|ui| {
                    mm(ui, "Ancho", &mut c.glue, 2., 100.);
                    mm(ui, "Separación", &mut c.inset, 0., c.height * 0.2);
                    if c.inset < 0.05 {
                        c.inset = 0.;
                    }
                    mm(ui, "Chaflán", &mut c.bevel, 0., c.height * 0.25);
                });
                if c.faces[0] != c.faces[2] || c.faces[1] != c.faces[3] {
                    ui.label("Caras opuestas distintas. Comprueba el encaje antes de cortar.");
                }
                if c.glue >= c.faces[3] {
                    ui.label("La pestaña es tan ancha como la última cara o mayor.");
                }
            }
        }
    }

    fn visible(&self, i: usize) -> bool {
        match i {
            3 => self.carton.top == End::Tuck,
            5 => {
                self.carton.top == End::Tuck
                    || matches!(self.carton.base, End::Tuck | End::Snap | End::Auto)
            }
            _ => true,
        }
    }

    pub fn show(&mut self, ctx: &egui::Context) -> Option<Document> {
        if !self.open {
            return None;
        }
        let size = ctx.screen_rect().size();
        let mut result = None;
        let response = egui::Modal::new("carton_wizard".into()).show(ctx, |ui| {
            ui.set_width((size.x - 60.).clamp(340., 840.));
            ui.heading("Crear estuche");
            ui.horizontal_wrapped(|ui| {
                for (i, name) in STEPS.iter().enumerate() {
                    if self.visible(i) && ui.selectable_label(i == self.step, *name).clicked() {
                        self.step = i;
                    }
                }
            });
            ui.separator();
            egui::ScrollArea::vertical()
                .max_height((size.y - 190.).max(150.))
                .show(ui, |ui| {
                    self.controls(ui);
                    ui.add_space(8.);
                    let mut model = self.carton;
                    if self.step < 2 {
                        model.top = End::Open;
                    }
                    if self.step < 4 {
                        model.base = End::Open;
                    }
                    let (r, _) = ui.allocate_exact_size(
                        vec2(ui.available_width(), (size.y - 410.).clamp(158., 370.)),
                        egui::Sense::hover(),
                    );
                    ui.painter().rect_filled(r, 7., BG);
                    preview(ui, r, model, true);
                });
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(BLUE, "━ Corte");
                ui.colored_label(RED, "━ Hendido");
                if ui.button("Cancelar").clicked() {
                    self.open = false;
                }
                if ui
                    .add_enabled(self.step > 0, egui::Button::new("Atrás"))
                    .clicked()
                {
                    self.step = (0..self.step).rev().find(|&i| self.visible(i)).unwrap_or(0);
                }
                let last = self.step == STEPS.len() - 1;
                if ui
                    .button(
                        egui::RichText::new(if last {
                            "Crear estuche"
                        } else {
                            "Siguiente →"
                        })
                        .strong(),
                    )
                    .clicked()
                {
                    if last {
                        result = Some(self.carton.document());
                    } else {
                        self.step = (self.step + 1..STEPS.len())
                            .find(|&i| self.visible(i))
                            .unwrap();
                    }
                }
            });
        });
        if response.should_close() {
            self.open = false;
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::planar::PlanarGraph;

    #[test]
    fn all_closures_form_connected_panels() {
        for top in [End::Tuck, End::Seal, End::Open] {
            for base in [End::Tuck, End::Seal, End::Open, End::Snap, End::Auto] {
                for alt in [false, true] {
                    let c = Carton {
                        top,
                        base,
                        central: alt,
                        base_central: !alt,
                        faces: if alt {
                            [60., 120., 60., 120.]
                        } else {
                            [170., 170., 171.5, 170.]
                        },
                        second_style: alt,
                        reinforced: alt,
                        angled: alt,
                        short: alt,
                        straight: alt,
                        round_lock: !alt,
                        inset: if alt { 2. } else { 0. },
                        ..Default::default()
                    };
                    let doc = c.document();
                    let mut graph = PlanarGraph::default();
                    graph.ensure_updated(&doc, None);
                    let count = |end| match end {
                        End::Open => 0,
                        End::Auto => 6,
                        _ => 4,
                    };
                    let expected = 5 + count(top) + count(base);
                    assert_eq!(graph.solid_face_count(), expected, "{top:?} {base:?} {alt}");
                    assert_eq!(graph.hinges.len(), expected - 1, "{top:?} {base:?} {alt}");
                    for s in doc.segments.iter().filter(|s| s.kind == Cut) {
                        for p in [s.p1, s.p2] {
                            assert_eq!(
                                doc.segments
                                    .iter()
                                    .filter(|e| e.kind == Cut
                                        && (e.p1.dist(p) < 1e-6 || e.p2.dist(p) < 1e-6))
                                    .count(),
                                2
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn independent_panels_and_lid_position() {
        for central in [true, false] {
            let c = Carton {
                faces: [170., 170., 171.5, 170.],
                central,
                ..Default::default()
            };
            let doc = c.document();
            for x in [0., 170., 340., 511.5, 681.5] {
                assert!(doc
                    .segments
                    .iter()
                    .any(|s| s.p1 == Vec2::new(x, 0.) && s.p2 == Vec2::new(x, c.height)));
            }
            let hinge = doc
                .segments
                .iter()
                .find(|s| s.kind == Fold && s.p1.y > c.height)
                .unwrap();
            assert_eq!(hinge.p1.x, if central { 340. } else { 0. });
            assert_eq!(hinge.p2.x, if central { 511.5 } else { 170. });
        }
    }

    #[test]
    fn wizard_renders_every_step() {
        let ctx = egui::Context::default();
        let mut wizard = Wizard::default();
        wizard.start();
        for step in 0..STEPS.len() {
            wizard.step = step;
            let _ = ctx.run(Default::default(), |ctx| {
                assert!(wizard.show(ctx).is_none());
            });
            assert!(wizard.open);
        }
    }
}
