//! Import layered PDFs and the PDF representation embedded in Illustrator files.
//! Rasterize only the artwork. Geometry and all 3D operations remain in the CAD engine.
use crate::model::{BezierNode, BezierPath, Document, StrokeKind, Vec2};
use crate::{geometry, planar};
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const MM_PER_PT: f64 = 25.4 / 72.0;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Source {
    pub names: Vec<String>,
    pub visible: Vec<bool>,
    pub die: usize,
    pub page: usize,
    #[serde(default)]
    pub pdf: bool,
    pub geometry: String,
    pub artwork: String,
    pub native: bool,
    // Never auto-open a path supplied by a project. Relink explicitly after reopening.
    #[serde(skip)]
    pub path: PathBuf,
}

#[derive(Deserialize)]
pub struct Choice {
    pub names: Vec<String>,
    pub pages: usize,
    #[serde(default)]
    pub empty: bool,
    pub native: bool,
    pub die: usize,
    #[serde(default)]
    pub page: usize,
}

type Curve = ([f64; 3], bool, Vec<[f64; 2]>);

#[derive(Deserialize)]
struct Data {
    source: Source,
    lines: Vec<Curve>,
    bounds: [f64; 4],
    raster: [f64; 4],
}

pub struct Import {
    pub document: Document,
    pub source: Source,
    pub image: image::RgbaImage,
    pub center: Vec2,
    pub size: Vec2,
    pub inferred: bool,
}

pub enum Output {
    Choose(Choice),
    Ready(Box<Import>),
}

fn red_or_magenta([r, g, b]: [f64; 3]) -> bool {
    r > 0.45 && r > g * 2.0 && r >= b * 0.85
}

// Sampling every cubic with a fixed segment count loses short radii: each
// chord can fall below Document's minimum segment length. Split by flatness.
fn flatten(points: [Vec2; 4], depth: u8, out: &mut Vec<Vec2>) {
    let [a, b, c, d] = points;
    let flat =
        geometry::dist_point_to_segment(b, a, d).max(geometry::dist_point_to_segment(c, a, d));
    if depth == 10 || flat <= 0.035 {
        out.push(d);
        return;
    }
    let ab = (a + b) * 0.5;
    let bc = (b + c) * 0.5;
    let cd = (c + d) * 0.5;
    let left = (ab + bc) * 0.5;
    let right = (bc + cd) * 0.5;
    let mid = (left + right) * 0.5;
    flatten([a, ab, left, mid], depth + 1, out);
    flatten([mid, right, cd, d], depth + 1, out);
}

// A two-piece tray and lid can be nested edge-to-edge in a one-ink die.
// The shared knife can look like a crease. Only split it if both nearly
// matching bases have four walls and BOTH adjoining walls carry end flaps.
// A one-piece hinged lid has just one common wall and must stay connected.
fn separate_paired_trays(doc: &mut Document) {
    let graph = planar::build_planar_graph(doc, None);
    let mut panels: Vec<_> = graph.faces.iter().filter(|f| !f.is_hole).collect();
    if panels.len() < 14 {
        return;
    }
    panels.sort_by(|a, b| b.area_mm2.total_cmp(&a.area_mm2));
    let (a, b) = (panels[0], panels[1]);
    let size_a = a.bbox_max - a.bbox_min;
    let size_b = b.bbox_max - b.bbox_min;
    if (size_a.x - size_b.x).abs() > 0.1 * size_a.x
        || (size_a.y - size_b.y).abs() > 0.1 * size_a.y
        || panels[2].area_mm2 > b.area_mm2 * 0.5
    {
        return;
    }
    let mut neighbors = vec![std::collections::BTreeSet::new(); graph.faces.len()];
    for h in &graph.hinges {
        neighbors[h.face_a].insert(h.face_b);
        neighbors[h.face_b].insert(h.face_a);
    }
    let (left, right) = (&neighbors[a.id], &neighbors[b.id]);
    if left.len() != 4 || right.len() != 4 || !left.is_disjoint(right) {
        return;
    }
    let mut shared = graph.hinges.iter().filter(|h| {
        let (u, v) = (h.face_a, h.face_b);
        neighbors[u].len() == 4
            && neighbors[v].len() == 4
            && ((left.contains(&u) && right.contains(&v))
                || (left.contains(&v) && right.contains(&u)))
            && h.length_mm >= size_a.x.min(size_a.y) * 0.85
    });
    let Some(h) = shared.next() else { return };
    if shared.next().is_some() {
        return;
    }
    for s in &mut doc.segments {
        if (s.p1.dist(h.p1) < 0.25 && s.p2.dist(h.p2) < 0.25)
            || (s.p1.dist(h.p2) < 0.25 && s.p2.dist(h.p1) < 0.25)
        {
            s.kind = StrokeKind::Cut;
        }
    }
}

impl Data {
    fn convert(self, image: image::RgbaImage) -> Result<Import, String> {
        let [left, top, right, bottom] = self.bounds;
        let world = |[x, y]: [f64; 2]| {
            Vec2::new(x - (left + right) * 0.5, (top + bottom) * 0.5 - y) * MM_PER_PT
        };
        let [x, y, w, h] = self.raster;
        let mut doc = Document::new();
        // With only one ink (including a red die), the dashed/solid convention takes priority.
        let all_red = self.lines.iter().all(|line| red_or_magenta(line.0));
        let is_fold = |(rgb, dashed, _): &Curve| *dashed || (!all_red && red_or_magenta(*rgb));
        let inferred = !self.lines.iter().any(is_fold) || self.lines.iter().all(is_fold);
        let mut count = 0;
        for line in &self.lines {
            let kind = if !inferred && is_fold(line) {
                StrokeKind::Fold
            } else {
                StrokeKind::Cut
            };
            let points = &line.2;
            match points.as_slice() {
                [a, b] => {
                    doc.add_segment(world(*a), world(*b), kind, None, None);
                    count += 1;
                }
                [a, c1, c2, b] => {
                    let id = doc.alloc_id();
                    doc.bezier_paths.push(BezierPath {
                        id,
                        kind,
                        stroke_color: None,
                        closed: false,
                        nodes: vec![
                            BezierNode {
                                anchor: world(*a),
                                handle_in: None,
                                handle_out: Some(world(*c1)),
                            },
                            BezierNode {
                                anchor: world(*b),
                                handle_in: Some(world(*c2)),
                                handle_out: None,
                            },
                        ],
                    });
                    let mut sample = vec![world(*a)];
                    flatten(
                        [world(*a), world(*c1), world(*c2), world(*b)],
                        0,
                        &mut sample,
                    );
                    for pair in sample.windows(2) {
                        doc.add_segment(pair[0], pair[1], kind, None, Some(id));
                    }
                    count += sample.len() - 1;
                }
                _ => return Err("Curva vectorial no válida.".into()),
            }
            if count > 25000 {
                return Err(
                    "La capa es demasiado compleja. Aísla los vectores técnicos del troquel."
                        .into(),
                );
            }
        }
        if doc.segments.is_empty() {
            return Err("No se encontraron trazos útiles en el troquel.".into());
        }
        if inferred {
            planar::classify_cuts_and_folds(&mut doc);
            separate_paired_trays(&mut doc);
            doc.clear_history();
            for s in &mut doc.segments {
                s.stroke_color = None;
            }
        }
        Ok(Import {
            document: doc,
            source: self.source,
            image,
            center: world([x + w * 0.5, y + h * 0.5]),
            size: Vec2::new(w, h) * MM_PER_PT,
            inferred,
        })
    }
}

pub(crate) fn python() -> Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // Explorer-launched apps may not inherit the same PATH as the terminal.
        let mut candidates = Vec::new();
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            let root = PathBuf::from(local).join("Programs/Python");
            for dir in root.read_dir().into_iter().flatten().flatten() {
                let exe = dir.path().join("python.exe");
                if exe.is_file() && dir.path().join("Lib/site-packages/pymupdf").is_dir() {
                    candidates.push(exe);
                }
            }
        }
        candidates.sort();
        let mut cmd = Command::new(
            candidates
                .pop()
                .unwrap_or_else(|| PathBuf::from("python.exe")),
        );
        cmd.creation_flags(0x08000000);
        cmd
    }
    #[cfg(not(windows))]
    Command::new("python3")
}

pub fn load(path: &Path, config: Option<&Source>, limit: usize) -> Result<Output, String> {
    let side = limit.min(6144);
    if side < 16 {
        return Err("Tamaño de textura insuficiente.".into());
    }
    let mut child = python()
        .args(["-I", "-X", "utf8", "-c", include_str!("illustrator_pdf.py")])
        .arg(path)
        .arg(side.to_string())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Para abrir AI o PDF se necesita Python 3 con PyMuPDF. {e}"))?;
    let bridge = config
        .filter(|c| c.native)
        .map(|_| include_str!("illustrator_bridge.jsx"));
    let request = serde_json::to_vec(&(config, bridge)).map_err(|e| e.to_string())?;
    let sent = child.stdin.take().unwrap().write_all(&request);
    let output = child.wait_with_output().map_err(|e| e.to_string())?;
    if !output.status.success() {
        let reason = String::from_utf8_lossy(&output.stderr);
        return Err(format!("No se pudo importar el archivo. {}", reason.trim()));
    }
    sent.map_err(|e| e.to_string())?;
    let mut parts = output.stdout.splitn(2, |b| *b == b'\n');
    let header = parts.next().unwrap_or_default();
    let png = parts
        .next()
        .ok_or("El lector de capas no devolvió datos.")?;
    if png.is_empty() {
        return serde_json::from_slice(header)
            .map(Output::Choose)
            .map_err(|e| e.to_string());
    }
    let mut data: Data =
        serde_json::from_slice(header).map_err(|e| format!("Datos de capas incorrectos. {e}"))?;
    data.source.pdf = path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"));
    data.source.path = path.to_owned();
    let image = image::load_from_memory_with_format(png, image::ImageFormat::Png)
        .map_err(|e| format!("Error de textura. {e}"))?
        .into_rgba8();
    if image.width().max(image.height()) as usize > side {
        return Err("La textura supera el límite de la tarjeta gráfica.".into());
    }
    Ok(Output::Ready(Box::new(data.convert(image)?)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn separate_trays_fold_on_their_own_bases_but_a_shared_wall_stays_hinged() {
        use crate::fold_3d::{self, BoardMaterial};
        for two_pieces in [false, true] {
            let mut doc = Document::new();
            let cut = StrokeKind::Cut;
            let fold = StrokeKind::Fold;
            let mut line = |x, y, u, v, kind| {
                doc.add_segment(Vec2::new(x, y), Vec2::new(u, v), kind, None, None);
            };
            for sign in [-1., 1.] {
                // Both bases have four walls and folded tabs on the side walls.
                let (l, r, e) = (10. * sign, 110. * sign, 120. * sign);
                for x in [l, r, e] {
                    line(x, -50., x, 50., if x == e { cut } else { fold });
                }
                for y in [-50., 50.] {
                    line(l, y, r, y, fold);
                    line(l, y, l, y * 1.2, cut);
                    line(r, y, r, y * 1.2, cut);
                    line(l, y * 1.2, r, y * 1.2, cut);
                    for (x, u) in [(l, 0.), (r, e)] {
                        line(x, y, u, y, fold);
                        let a = 0.8 * x + 0.2 * u;
                        let b = 0.2 * x + 0.8 * u;
                        line(x, y, a, y * 1.28, cut);
                        line(a, y * 1.28, b, y * 1.28, cut);
                        line(b, y * 1.28, u, y, cut);
                    }
                }
            }
            if two_pieces {
                line(0., -50., 0., 50., fold);
            }
            separate_paired_trays(&mut doc);
            let graph = planar::build_planar_graph(&doc, None);
            let roots = if two_pieces { 2 } else { 1 };
            let count = graph.faces.len();
            assert_eq!(count, 16 + roots);
            let mesh = fold_3d::build_folded_mesh(&graph, 1., 1., BoardMaterial::WhiteKraft);
            assert_eq!(mesh.folded_count, count);
            assert_eq!(mesh.hinges_3d.len(), count - roots);
            assert_eq!(
                fold_3d::plan_coherent_auto_fold_steps(&graph, None).len(),
                count - roots
            );
            if two_pieces {
                assert!(mesh.min_z > -2.);
            }
        }
    }

    #[test]
    fn dashes_on_a_red_die_still_distinguish_the_crease() {
        let data = Data {
            source: Source::default(),
            bounds: [0., 0., 20., 20.],
            raster: [0., 0., 20., 20.],
            lines: vec![
                ([1., 0., 0.], false, vec![[0., 0.], [20., 0.]]),
                ([1., 0., 0.], true, vec![[10., 0.], [10., 20.]]),
            ],
        };
        let imported = data.convert(image::RgbaImage::new(4, 4)).unwrap();
        assert!(!imported.inferred);
        assert_eq!(imported.document.segments[0].kind, StrokeKind::Cut);
        assert_eq!(imported.document.segments[1].kind, StrokeKind::Fold);
    }

    #[test]
    fn small_cubic_preserves_anchors_and_editable_handles() {
        let data = Data {
            source: Source::default(),
            bounds: [0., 0., 1., 1.],
            raster: [0., 0., 1., 1.],
            lines: vec![(
                [0.; 3],
                false,
                vec![[0., 0.], [0.55, 0.], [1., 0.45], [1., 1.]],
            )],
        };
        let imported = data.convert(image::RgbaImage::new(4, 4)).unwrap();
        let doc = imported.document;
        assert!(imported.inferred);
        assert!(doc.bezier_paths[0].nodes[0].handle_out.is_some());
        assert!(doc.segments.len() >= 2);
        assert_eq!(doc.segments[0].p1, doc.bezier_paths[0].nodes[0].anchor);
        assert_eq!(
            doc.segments.last().unwrap().p2,
            doc.bezier_paths[0].nodes[1].anchor
        );
        assert!(!doc.can_undo());
    }

    #[test]
    fn single_ink_dieline_finds_shared_crease_without_coloring_perimeter_red() {
        let line = |a, b| ([1., 0., 0.], false, vec![a, b]);
        let data = Data {
            source: Source::default(),
            bounds: [0., 0., 200., 100.],
            raster: [0., 0., 200., 100.],
            lines: vec![
                line([0., 0.], [200., 0.]),
                line([200., 0.], [200., 100.]),
                line([200., 100.], [0., 100.]),
                line([0., 100.], [0., 0.]),
                line([100., 0.], [100., 100.]),
            ],
        };
        let imported = data.convert(image::RgbaImage::new(8, 4)).unwrap();
        let mut graph = planar::PlanarGraph::default();
        graph.ensure_updated_with_auto_base(&imported.document, None, true);
        assert_eq!(graph.hinges.len(), 1);
        assert!(imported
            .document
            .segments
            .iter()
            .all(|s| s.stroke_color.is_none()));
    }
}
