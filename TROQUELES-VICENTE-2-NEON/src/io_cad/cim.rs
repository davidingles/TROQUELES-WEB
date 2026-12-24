//! Importación nativa de CimPACK a partir de cim2dwg, sin DWG intermedio.
mod reader;
#[cfg(test)]
pub(crate) mod tests;

use super::{Affine2D, Document, StrokeKind, Vec2};
use crate::model::Segment;
use reader::{Drawing, Entity, Layer};
use std::f64::consts::TAU;
use std::io::Read;
use std::path::Path;

const INCH_TO_MM: f64 = 25.4;
const MAX_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Default)]
pub struct Imported {
    pub document: Document,
    pub layers: Vec<ImportedLayer>,
    pub cuts: usize,
    pub folds: usize,
    pub construction: usize,
}

#[derive(Default)]
pub struct ImportedLayer {
    pub name: String,
    pub die: Vec<u64>,
    pub references: Vec<u64>,
}

pub fn import(path: &Path) -> Result<Imported, String> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(MAX_BYTES + 1).read_to_end(&mut bytes))
        .map_err(|e| format!("No se pudo leer el CIM ({e})."))?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err("El CIM supera 64 MiB.".into());
    }
    convert(&bytes).map_err(|e| format!("CIM · {e}"))
}

fn convert(bytes: &[u8]) -> Result<Imported, String> {
    let drawing = reader::parse(bytes)?;
    let mut importer = Importer {
        source: &drawing,
        output: Imported {
            construction: drawing.construction,
            ..Default::default()
        },
        visited: 0,
        text_bytes: 0,
    };
    let mm = Affine2D {
        a: INCH_TO_MM,
        d: INCH_TO_MM,
        ..Affine2D::identity()
    };
    for layer in &drawing.layers {
        let mut dest = ImportedLayer {
            name: layer.name.clone(),
            ..Default::default()
        };
        importer.expand(layer, &mut dest, mm, 0)?;
        if !dest.die.is_empty() || !dest.references.is_empty() {
            importer.output.layers.push(dest);
        }
    }
    if importer.output.layers.is_empty() {
        return Err("El archivo no contiene geometría ni texto visibles.".into());
    }
    importer.output.document.mark_changed();
    Ok(importer.output)
}

struct Importer<'a> {
    source: &'a Drawing,
    output: Imported,
    visited: usize,
    text_bytes: usize,
}

impl Importer<'_> {
    fn expand(
        &mut self,
        src: &Layer,
        dst: &mut ImportedLayer,
        xf: Affine2D,
        depth: usize,
    ) -> Result<(), String> {
        if depth > 32 {
            return Err("Referencia circular o demasiados bloques anidados.".into());
        }
        for (code, entity) in &src.entities {
            self.visited += 1;
            if self.visited > 500_000 {
                return Err("Demasiadas entidades al desplegar los bloques.".into());
            }
            if let Entity::Insert(name, local) = entity {
                let block = self
                    .source
                    .blocks
                    .get(name)
                    .ok_or_else(|| format!("Falta el bloque «{name}»."))?;
                let child = xf.mul(*local);
                for layer in block {
                    self.expand(layer, dst, child, depth + 1)?;
                }
                continue;
            }

            // .ORIGIN contiene una marca de registro, incluso si lleva código de cuchilla.
            let (kind, color) = if src.name.eq_ignore_ascii_case(".ORIGIN")
                || dst.name.eq_ignore_ascii_case(".ORIGIN")
                || matches!(entity, Entity::Text { .. })
            {
                (StrokeKind::Reference, None)
            } else {
                match code {
                    93 | 110 => (StrokeKind::Cut, None),
                    120 => (StrokeKind::Fold, None),
                    111 => (StrokeKind::Reference, Some([205, 62, 165])), // recorte
                    164 => (StrokeKind::Reference, Some([6, 182, 212])),  // madera
                    168 => (StrokeKind::Reference, Some([148, 163, 184])), // registro
                    40 => (StrokeKind::Reference, Some([217, 168, 12])),
                    _ => (StrokeKind::Reference, None),
                }
            };
            let doc = &mut self.output.document;
            let first = doc.next_id;
            let mut pen = Pen {
                doc,
                xf,
                kind,
                color,
            };
            match entity {
                Entity::Line(a, b) => pen.line(xf.apply(*a), xf.apply(*b))?,
                Entity::Arc {
                    center,
                    radius,
                    start,
                    sweep,
                } => pen.arc(*center, *radius, *start, *sweep)?,
                Entity::Text {
                    pos,
                    height,
                    text,
                    leader,
                } => {
                    let pos = xf.apply(*pos);
                    check(pos)?;
                    let height = *height * xf.c.hypot(xf.d);
                    if !height.is_finite() {
                        return Err("Altura de texto no válida.".into());
                    }
                    if let Some((tip, knee)) = leader {
                        let (tip, knee) = (xf.apply(*tip), xf.apply(*knee));
                        pen.line(tip, knee)?;
                        let v = knee - tip;
                        if let Some(dir) = v.normalized() {
                            let len = (height * 0.7).max(2.).min(v.len() * 0.35);
                            for angle in [-20_f64, 20.] {
                                pen.line(
                                    tip,
                                    tip + dir.rotate_around(Vec2::ZERO, angle.to_radians()) * len,
                                )?;
                            }
                        }
                    }
                    if !text.is_empty() {
                        self.text_bytes += text.len();
                        if self.text_bytes > 16 * 1024 * 1024 {
                            return Err("Demasiado texto al desplegar los bloques.".into());
                        }
                        doc.add_text(pos, text.clone(), height as f32, kind.default_rgb());
                    }
                }
                Entity::Insert(..) => unreachable!(),
            }
            if doc.next_id > first {
                let ids = first..doc.next_id;
                match kind {
                    StrokeKind::Reference => dst.references.extend(ids),
                    StrokeKind::Cut | StrokeKind::Fold => {
                        dst.die.extend(ids);
                        if kind == StrokeKind::Cut {
                            self.output.cuts += 1;
                        } else {
                            self.output.folds += 1;
                        }
                    }
                }
            }
        }
        Ok(())
    }
}

fn check(p: Vec2) -> Result<(), String> {
    if p.x.abs() <= 1e8 && p.y.abs() <= 1e8 {
        Ok(())
    } else {
        Err("Coordenadas fuera de rango.".into())
    }
}

struct Pen<'a> {
    doc: &'a mut Document,
    xf: Affine2D,
    kind: StrokeKind,
    color: Option<[u8; 3]>,
}

impl Pen<'_> {
    fn line(&mut self, p1: Vec2, p2: Vec2) -> Result<(), String> {
        check(p1)?;
        check(p2)?;
        if self.doc.segments.len() >= 1_000_000 {
            return Err("El dibujo supera un millón de segmentos.".into());
        }
        // El mínimo interactivo de 0,05 mm borraría detalles de los sellos.
        if p1.dist(p2) > 1e-9 {
            let id = self.doc.alloc_id();
            self.doc.segments.push(Segment {
                id,
                p1,
                p2,
                kind: self.kind,
                stroke_color: self.color,
                group_id: None,
            });
        }
        Ok(())
    }

    fn arc(&mut self, center: Vec2, radius: f64, start: f64, sweep: f64) -> Result<(), String> {
        let xf = self.xf;
        let x = Vec2::new(xf.a, xf.b) * radius;
        let y = Vec2::new(xf.c, xf.d) * radius;
        let center = xf.apply(center);
        check(center)?;
        check(x)?;
        check(y)?;
        let r = x.len().max(y.len());
        if r == 0. || sweep == 0. {
            return Ok(());
        }
        let full = sweep.abs() >= TAU - 1e-6;
        if full && ((x.len() - y.len()).abs() > 1e-8 || x.dot(y).abs() > 1e-8 * r * r) {
            // Una escala no uniforme produce una elipse. Dos semiarcos
            // conservan sus manejadores y evitan identificarla como círculo.
            self.arc_in_world(center, x, y, 0., TAU / 2.)?;
            return self.arc_in_world(center, x, y, TAU / 2., TAU / 2.);
        }
        let (start, sweep) = if full {
            (0., TAU)
        } else if sweep < 0. {
            (start + sweep, -sweep)
        } else {
            (start, sweep)
        };
        self.arc_in_world(center, x, y, start, sweep)
    }

    fn arc_in_world(
        &mut self,
        center: Vec2,
        x: Vec2,
        y: Vec2,
        start: f64,
        sweep: f64,
    ) -> Result<(), String> {
        // Transformar ambos ejes conserva giros, espejos y escalas anidadas.
        let point = |t: f64| center + x * t.cos() + y * t.sin();
        let r = x.len().max(y.len());
        let delta = 2. * (1. - 0.01 / r.max(0.01)).acos();
        let steps = (sweep / delta.min(TAU / 48.)).ceil().clamp(1., 4096.) as usize;
        let first = self.doc.segments.len();
        let mut prev = point(start);
        for i in 1..=steps {
            let p = point(start + sweep * i as f64 / steps as f64);
            self.line(prev, p)?;
            prev = p;
        }
        if sweep == TAU && first < self.doc.segments.len() {
            let group = self.doc.alloc_id();
            for s in &mut self.doc.segments[first..] {
                s.group_id = Some(group);
            }
        } else {
            super::preserve_arc(self.doc, first, start, sweep, point);
        }
        Ok(())
    }
}
