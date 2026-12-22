use super::{dxf_kind, is_fold_rgb, Document, Vec2};
use acadrust::{CadDocument, Color, DwgReader, EntityType as E, Vector3};
use std::f64::consts::TAU;
use std::path::Path;

pub fn import(path: &Path) -> Result<(Document, usize), String> {
    std::panic::catch_unwind(|| {
        let cad = DwgReader::from_file(path)
            .and_then(|mut r| r.read())
            .map_err(|e| format!("No se pudo leer el DWG ({e})."))?;
        convert(&cad)
    })
    .map_err(|_| {
        "No se pudo interpretar el DWG. Comprueba la versión y el contenido.".to_string()
    })?
}

struct Drawing<'a> {
    cad: &'a CadDocument,
    doc: Document,
    scale: f64,
    skipped: usize,
    visited: usize,
}

fn convert(cad: &CadDocument) -> Result<(Document, usize), String> {
    let scale = super::cad_unit_scale(Some(&cad.header.insertion_units.to_string()))?;
    let mut drawing = Drawing {
        cad,
        doc: Document::new(),
        scale,
        skipped: 0,
        visited: 0,
    };
    for entity in cad.model_space_entities() {
        drawing.add(entity, "0", Color::ByLayer, 0)?;
    }
    if drawing.doc.segments.is_empty() && drawing.doc.texts.is_empty() {
        return Err("El DWG no contiene geometría 2D compatible en el espacio modelo.".into());
    }
    Ok((drawing.doc, drawing.skipped))
}

impl Drawing<'_> {
    fn add(
        &mut self,
        e: &E,
        parent_layer: &str,
        parent_color: Color,
        depth: usize,
    ) -> Result<(), String> {
        self.visited += 1;
        if depth > 32 || self.visited > 500_000 || self.doc.segments.len() > 1_000_000 {
            return Err("El DWG supera el límite de geometría o de bloques anidados.".into());
        }
        let c = e.common();
        let name = if c.layer == "0" {
            parent_layer
        } else {
            &c.layer
        };
        let layer = self.cad.layers.get(name);
        if c.invisible || layer.is_some_and(|l| l.flags.off || l.flags.frozen) {
            return Ok(());
        }
        let color = match c.color {
            Color::ByBlock => parent_color,
            Color::ByLayer => layer.map_or(Color::ByLayer, |l| l.color),
            color => color,
        };
        let lt = if c.linetype.is_empty() || c.linetype.eq_ignore_ascii_case("bylayer") {
            layer.map_or("", |l| l.line_type.as_str())
        } else {
            &c.linetype
        };
        let rgb = color.rgb().map(|(r, g, b)| [r, g, b]);
        let index = match color {
            Color::Index(n) => n as i32,
            _ if rgb.is_some_and(is_fold_rgb) => 1,
            _ => 0,
        };
        let kind = dxf_kind(name, index, lt);
        let custom = if matches!(index, 1 | 5 | 6 | 7) {
            None
        } else {
            rgb
        };
        let scale = self.scale;
        let xy = |p: Vector3| Vec2::new(p.x * scale, p.y * scale);
        let mut curve = |start: f64, sweep: f64, radius: f64, point: &dyn Fn(f64) -> Vector3| {
            let angle = 2. * (1. - 0.03 / (radius * scale).max(0.03)).acos();
            let steps = (sweep / angle.clamp(0.003, TAU / 48.))
                .ceil()
                .clamp(1., 2048.) as usize;
            let pts: Vec<_> = (0..=steps)
                .map(|i| xy(point(start + sweep * i as f64 / steps as f64)))
                .collect();
            let first = self.doc.segments.len();
            crate::geometry::emit_polyline_segments(&mut self.doc, &pts, 0.08, kind, custom, None);
            super::preserve_arc(&mut self.doc,first,start,sweep,|t|xy(point(t)));
        };
        match e {
            E::Line(l) => {
                self.doc
                    .add_segment(xy(l.start), xy(l.end), kind, custom, None);
            }
            E::Arc(a) => curve(a.start_angle, a.sweep_angle(), a.radius, &|v| {
                a.point_at_angle_wcs(v)
            }),
            E::Circle(c) => curve(0., TAU, c.radius, &|v| c.point_at_angle_wcs(v)),
            E::Ellipse(el) => {
                let major = el.major_axis;
                let minor = el.normal.cross(&major) * el.minor_axis_ratio;
                let delta = el.end_parameter - el.start_parameter;
                curve(
                    el.start_parameter,
                    if delta <= 0. { delta + TAU } else { delta },
                    el.major_axis_length(),
                    &|v| el.center + major * v.cos() + minor * v.sin(),
                );
            }
            E::Text(t) => {
                self.doc.add_text(
                    xy(t.insertion_point),
                    t.value.clone(),
                    (t.height * scale) as f32,
                    rgb.unwrap_or([220; 3]),
                );
            }
            E::Insert(_)
            | E::LwPolyline(_)
            | E::Polyline2D(_)
            | E::Polyline(_)
            | E::Polyline3D(_) => {
                let parts = if let E::Insert(i) = e {
                    i.explode_from_document(self.cad)
                } else {
                    e.explode()
                };
                if parts.is_empty() {
                    self.skipped += 1;
                }
                for part in parts {
                    self.add(&part, name, color, depth + 1)?;
                }
            }
            _ => self.skipped += 1,
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dwg_reference() {
        let path = Path::new("../para añadir al programa/1_Bandejas_Automontables.dwg");
        let (doc, skipped) = import(path).unwrap();
        assert_eq!(skipped, 0);
        assert_eq!(doc.texts.len(), 103);
        assert!(!doc.bezier_paths.is_empty());
        // Longitudes analíticas del inventario de bandejas, incluidos los bloques.
        // Las longitudes se calculan sobre las muestras del grafo de plegado.
        assert!((doc.total_cut_length_mm() - 283329.804).abs() < 10.);
        assert!((doc.total_fold_length_mm() - 137712.302).abs() < 1.);
    }

    #[test]
    fn dwg_2018_inches_and_closed_polyline() {
        use acadrust::{DwgWriter, DxfVersion, Line, LwPolyline, Vector2};
        let mut cad = CadDocument::new();
        cad.version = DxfVersion::AC1032;
        cad.header.insertion_units = 1;
        let mut line = Line::from_coords(0., 0., 0., 2., 0., 0.);
        line.common.color = Color::Index(1);
        cad.add_entity(E::Line(line)).unwrap();
        let mut poly = LwPolyline::from_points(vec![
            Vector2::new(0., 0.),
            Vector2::new(0., 3.),
            Vector2::new(4., 0.),
        ]);
        poly.close();
        cad.add_entity(E::LwPolyline(poly)).unwrap();
        let path = std::env::temp_dir().join(format!("tv2-2018-{}.DWG", std::process::id()));
        DwgWriter::write_to_file(&path, &cad).unwrap();
        let result = import(&path);
        std::fs::remove_file(path).unwrap();
        let (doc, skipped) = result.unwrap();
        assert_eq!(skipped, 0);
        assert_eq!(doc.segments.len(), 4);
        assert!((doc.total_fold_length_mm() - 50.8).abs() < 1e-6);
        assert!((doc.total_cut_length_mm() - 304.8).abs() < 1e-6);
    }
}
