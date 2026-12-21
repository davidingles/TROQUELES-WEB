use super::*;

// In strip coordinates u runs along the perforations, v across the band.
// Both rows share the same origin and pitch, including across creases.
fn local(p: Vec2, vertical: bool) -> Vec2 {
    if vertical {
        Vec2::new(-p.y, p.x)
    } else {
        p
    }
}

fn section(face: &PlanarFace, v: f64, vertical: bool) -> Result<(f64, f64), String> {
    let mut hits = Vec::new();
    let mut ring = |points: &[Vec2]| {
        for (a, b) in points.iter().zip(points.iter().cycle().skip(1)) {
            let (a, b) = (local(*a, vertical), local(*b, vertical));
            if (a.y > v) != (b.y > v) {
                hits.push(a.x + (v - a.y) * (b.x - a.x) / (b.y - a.y));
            }
        }
    };
    ring(&face.polygon);
    for hole in &face.holes {
        ring(hole);
    }
    hits.sort_by(f64::total_cmp);
    if hits.len() != 2 {
        return Err(format!(
            "La tira sale de «{}» o cruza un hueco. Ajusta la posición o el ancho.",
            face.label
        ));
    }
    Ok((hits[0], hits[1]))
}

pub(super) fn apply(
    doc: &mut Document,
    graph: &PlanarGraph,
    op: &AppliedPartOp,
    p: &PartParams,
) -> Result<String, String> {
    let mut faces = Vec::new();
    for &pt in op
        .target_face_centroids
        .iter()
        .chain(op.target_face_centroid.iter())
    {
        let face = graph
            .faces
            .iter()
            .find(|f| !f.is_hole && f.centroid.dist(pt) < 1e-5)
            .or_else(|| graph.face_at_point(pt).map(|id| &graph.faces[id]))
            .ok_or("No se encuentra una de las caras seleccionadas.")?;
        if !faces.iter().any(|f: &&PlanarFace| f.id == face.id) {
            faces.push(face);
        }
    }
    if faces.is_empty() {
        return Err("Selecciona al menos una cara en el plano.".into());
    }
    let vertical = p.rotate90;
    let low = faces
        .iter()
        .map(|f| local(f.bbox_min, vertical).y)
        .fold(f64::NEG_INFINITY, f64::max);
    let high = faces
        .iter()
        .map(|f| local(f.bbox_max, vertical).y)
        .fold(f64::INFINITY, f64::min);
    let center = (low + high) * 0.5 + p.offset_y;
    let half = p.width * 0.5;
    let (a, b) = (center - half, center + half);
    if a <= low || b >= high {
        return Err(
            "La tira no cabe en todas las caras. Cambia la orientación, la posición o el ancho."
                .into(),
        );
    }
    // Check both sides of each change in profile, so the entire band stays
    // inside the selected material, also for tapered flaps and windows.
    let mut levels = vec![a, center, b];
    for face in &faces {
        for pt in face.polygon.iter().chain(face.holes.iter().flatten()) {
            let v = local(*pt, vertical).y;
            if a < v && v < b {
                levels.extend([(v - 1e-6).max(a), (v + 1e-6).min(b)]);
            }
        }
    }
    levels.sort_by(f64::total_cmp);
    levels.dedup();
    let mut start = f64::NEG_INFINITY;
    let mut end = f64::INFINITY;
    for v in levels {
        let mut spans = Vec::new();
        for face in &faces {
            let (lo, hi) = section(face, v, vertical)?;
            spans.push((lo, hi, face.id));
        }
        spans.sort_by(|x, y| x.0.total_cmp(&y.0));
        for pair in spans.windows(2) {
            let [(_, right, i), (left, _, j)] = [pair[0], pair[1]];
            if (right - left).abs() > 0.01
                || !graph
                    .hinges
                    .iter()
                    .any(|h| (h.face_a == i && h.face_b == j) || (h.face_a == j && h.face_b == i))
            {
                return Err(
                    "Selecciona caras consecutivas unidas por hendidos en la dirección de la tira."
                        .into(),
                );
            }
        }
        start = start.max(spans[0].0);
        end = end.min(spans.last().unwrap().1);
    }
    start += p.depth;
    end -= p.depth;
    let span = end - start;
    let lead = if p.strip_notch {
        p.clearance.min(2.)
    } else {
        0.
    };
    let pitch = p.length + p.clearance;
    let count = ((span - lead + p.clearance) / pitch).floor();
    if count < 1. {
        return Err("Reduce el margen o la longitud del corte para que quepa la tira.".into());
    }
    if count > 20000. {
        return Err("Aumenta la longitud del corte o el espacio entre cortes.".into());
    }
    let point = |u: f64, v: f64| {
        let x = if p.strip_reverse { end - u } else { start + u };
        if vertical {
            Vec2::new(v, -x)
        } else {
            Vec2::new(x, v)
        }
    };
    if p.strip_notch {
        add_polyline(
            doc,
            &[
                point(0., a),
                point(8_f64.min(span * 0.4), center),
                point(0., b),
            ],
            StrokeKind::Cut,
            false,
        );
    }
    for i in 0..count as usize {
        let u = lead + i as f64 * pitch;
        for v in [a, b] {
            add_polyline(
                doc,
                &[point(u, v), point(u + p.length, v)],
                StrokeKind::Cut,
                false,
            );
        }
    }
    Ok(format!(
        "{} cara(s) · {:.1} mm · {:.0} cortes por línea",
        faces.len(),
        span,
        count
    ))
}
