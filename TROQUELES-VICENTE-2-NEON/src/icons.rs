use std::f32::consts::TAU;

use egui::{Color32, Painter, Pos2, Rect, Stroke, Vec2 as EguiVec2};

use crate::app::Tool;
use crate::templates::CatalogCategory;

/// Draws the classic curved Undo (back arrow) or Redo (forward arrow) icon inside `rect`.
pub fn draw_undo_redo_icon(painter: &Painter, rect: Rect, is_redo: bool, col: Color32) {
    let c = rect.center();
    let r = (rect.width().min(rect.height()) * 0.42).max(4.0);
    let s = Stroke::new(1.7_f32, col);
    let dir = if is_redo { 1.0_f32 } else { -1.0_f32 };

    // Classic curved arrow: starts at bottom-opposite side, arcs over the top, ends pointing in `dir`
    let steps = 12;
    let mut pts = Vec::with_capacity(steps + 1);
    let a0 = -0.45_f32;
    let a1 = std::f32::consts::PI * 0.92;
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let ang = a0 + t * (a1 - a0);
        let x = c.x - dir * ang.cos() * r * 0.78;
        let y = c.y - ang.sin() * r * 0.72 + r * 0.16;
        pts.push(Pos2::new(x, y));
    }
    if pts.len() >= 2 {
        let tip = *pts.last().unwrap();
        let prev = pts[pts.len() - 2];
        let fwd = (tip - prev).normalized();
        let perp = EguiVec2::new(-fwd.y, fwd.x);
        painter.add(egui::Shape::line(pts, s));
        let ah = r * 0.56;
        let p1 = tip - fwd * ah + perp * (ah * 0.65);
        let p2 = tip - fwd * ah - perp * (ah * 0.65);
        painter.line_segment([tip, p1], s);
        painter.line_segment([tip, p2], s);
    }
}

/// Draws a crisp, high-DPI GPU vector icon for each of the 23 CAD tools inside `rect`.
pub fn draw_tool_icon(painter: &Painter, rect: Rect, tool: Tool, col: Color32) {
    let c = rect.center();
    let r = (rect.width().min(rect.height()) * 0.42).max(4.0);
    let s = Stroke::new(1.4_f32, col);
    let thin = Stroke::new(1.1_f32, col);
    let dim = Stroke::new(1.1_f32, Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 150));

    match tool {
        Tool::Select => {
            // Crisp pointer arrow
            let pts = vec![
                Pos2::new(c.x - r * 0.65, c.y - r * 0.85),
                Pos2::new(c.x - r * 0.65, c.y + r * 0.75),
                Pos2::new(c.x - r * 0.15, c.y + r * 0.30),
                Pos2::new(c.x + r * 0.45, c.y + r * 0.85),
                Pos2::new(c.x + r * 0.65, c.y + r * 0.60),
                Pos2::new(c.x + r * 0.08, c.y + r * 0.12),
                Pos2::new(c.x + r * 0.65, c.y + r * 0.05),
            ];
            painter.add(egui::Shape::closed_line(pts, thin));
        }
        Tool::Move => {
            // Larger, well-separated 4-way move cross (left) + bold parallel lines (right)
            let bold = Stroke::new(1.75_f32, col);
            let hw = rect.width() * 0.48;
            let hh = rect.height() * 0.46;
            let mc = Pos2::new(c.x - hw * 0.42, c.y);
            let mr = hh * 0.92;
            painter.line_segment([Pos2::new(mc.x - mr, mc.y), Pos2::new(mc.x + mr, mc.y)], bold);
            painter.line_segment([Pos2::new(mc.x, mc.y - mr), Pos2::new(mc.x, mc.y + mr)], bold);
            let a = mr * 0.42;
            for (dx, dy) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
                let tip = Pos2::new(mc.x + dx * mr, mc.y + dy * mr);
                let p1 = Pos2::new(tip.x - dx * a - dy * a * 0.72, tip.y - dy * a + dx * a * 0.72);
                let p2 = Pos2::new(tip.x - dx * a + dy * a * 0.72, tip.y - dy * a - dx * a * 0.72);
                painter.line_segment([tip, p1], s);
                painter.line_segment([tip, p2], s);
            }
            // Clearly separated, larger parallel lines on the right
            let px = c.x + hw * 0.42;
            painter.line_segment(
                [Pos2::new(px - 2.5, c.y + hh * 0.78), Pos2::new(px + 2.5, c.y - hh * 0.78)],
                bold,
            );
            painter.line_segment(
                [Pos2::new(px + 3.5, c.y + hh * 0.78), Pos2::new(px + 8.5, c.y - hh * 0.78)],
                bold,
            );
        }
        Tool::Dimension => {
            // Dimension line |<--->|
            painter.line_segment([Pos2::new(c.x - r, c.y), Pos2::new(c.x + r, c.y)], s);
            painter.line_segment([Pos2::new(c.x - r, c.y - r * 0.65), Pos2::new(c.x - r, c.y + r * 0.65)], thin);
            painter.line_segment([Pos2::new(c.x + r, c.y - r * 0.65), Pos2::new(c.x + r, c.y + r * 0.65)], thin);
            painter.circle_filled(Pos2::new(c.x - r, c.y), 1.6, col);
            painter.circle_filled(Pos2::new(c.x + r, c.y), 1.6, col);
        }
        Tool::Line => {
            let a = Pos2::new(c.x - r * 0.8, c.y + r * 0.75);
            let b = Pos2::new(c.x + r * 0.8, c.y - r * 0.75);
            painter.line_segment([a, b], s);
            painter.circle_filled(a, 1.8, col);
            painter.circle_filled(b, 1.8, col);
        }
        Tool::Perpendicular => {
            // Classic geometric perpendicular symbol (⊥) with 90° right-angle corner square
            let base_y = c.y + r * 0.65;
            let top_y = c.y - r * 0.78;
            let x_l = c.x - r * 0.82;
            let x_r = c.x + r * 0.82;
            painter.line_segment([Pos2::new(x_l, base_y), Pos2::new(x_r, base_y)], s);
            painter.line_segment([Pos2::new(c.x, base_y), Pos2::new(c.x, top_y)], s);
            painter.circle_filled(Pos2::new(c.x, top_y), 2.1, col);
            let sq = r * 0.42;
            painter.line_segment([Pos2::new(c.x + sq, base_y), Pos2::new(c.x + sq, base_y - sq)], thin);
            painter.line_segment([Pos2::new(c.x, base_y - sq), Pos2::new(c.x + sq, base_y - sq)], thin);
        }
        Tool::Pen => {
            // Classic Illustrator-style fountain pen nib (angled top-left to bottom-right)
            let tip = Pos2::new(c.x - r * 0.80, c.y - r * 0.80);
            let wing_l = Pos2::new(c.x - r * 0.42, c.y + r * 0.28);
            let wing_r = Pos2::new(c.x + r * 0.28, c.y - r * 0.42);
            let base_l = Pos2::new(c.x + r * 0.14, c.y + r * 0.54);
            let base_r = Pos2::new(c.x + r * 0.54, c.y + r * 0.14);
            let collar_l = Pos2::new(c.x + r * 0.36, c.y + r * 0.78);
            let collar_r = Pos2::new(c.x + r * 0.78, c.y + r * 0.36);

            // Nib body
            let nib = vec![tip, wing_l, base_l, base_r, wing_r];
            painter.add(egui::Shape::closed_line(nib, s));
            // Base collar
            let collar = vec![base_l, collar_l, collar_r, base_r];
            painter.add(egui::Shape::closed_line(collar, thin));
            // Center slit from tip to breather hole
            let hole = Pos2::new(c.x - r * 0.08, c.y - r * 0.08);
            painter.line_segment([tip, hole], thin);
            painter.circle_filled(hole, 1.8, col);
        }
        Tool::Pencil => {
            // Crisp diagonal freehand pencil
            let tip = Pos2::new(c.x - r * 0.82, c.y + r * 0.82);
            let p_l = Pos2::new(c.x - r * 0.52, c.y + r * 0.15);
            let p_r = Pos2::new(c.x - r * 0.15, c.y + r * 0.52);
            let top_l = Pos2::new(c.x + r * 0.42, c.y - r * 0.78);
            let top_r = Pos2::new(c.x + r * 0.78, c.y - r * 0.42);
            let body = vec![tip, p_l, top_l, top_r, p_r];
            painter.add(egui::Shape::closed_line(body, thin));
            painter.line_segment([p_l, p_r], dim);
            painter.circle_filled(tip, 1.2, col);
        }
        Tool::Rect => {
            // Composite "Formas" icon: Square (top-left), Circle (top-right), Triangle (bottom-center)
            let sq = Rect::from_center_size(
                Pos2::new(c.x - r * 0.44, c.y - r * 0.36),
                EguiVec2::splat(r * 0.78),
            );
            painter.rect_stroke(sq, 0.0, thin, egui::StrokeKind::Middle);
            painter.circle_stroke(Pos2::new(c.x + r * 0.46, c.y - r * 0.36), r * 0.40, thin);
            let tri = vec![
                Pos2::new(c.x, c.y + r * 0.02),
                Pos2::new(c.x - r * 0.56, c.y + r * 0.86),
                Pos2::new(c.x + r * 0.56, c.y + r * 0.86),
            ];
            painter.add(egui::Shape::closed_line(tri, thin));
        }
        Tool::Circle => {
            painter.circle_stroke(c, r * 0.78, s);
        }
        Tool::Triangle => {
            let tri = vec![
                Pos2::new(c.x, c.y - r * 0.80),
                Pos2::new(c.x - r * 0.82, c.y + r * 0.72),
                Pos2::new(c.x + r * 0.82, c.y + r * 0.72),
            ];
            painter.add(egui::Shape::closed_line(tri, s));
        }
        Tool::Star => {
            // 5-point star icon
            let mut pts = Vec::with_capacity(10);
            for k in 0..10 {
                let a = (k as f32) * TAU / 10.0 - std::f32::consts::FRAC_PI_2;
                let rad = if k % 2 == 0 { r * 0.90 } else { r * 0.40 };
                pts.push(Pos2::new(c.x + rad * a.cos(), c.y + rad * a.sin()));
            }
            painter.add(egui::Shape::closed_line(pts, s));
        }
        Tool::StrokeColor => {
            // Two overlapping swatches (Cut / Fold)
            let [cr, cg, cb] = crate::model::StrokeKind::Cut.default_rgb();
            let [fr, fg, fb] = crate::model::StrokeKind::Fold.default_rgb();
            painter.circle_filled(Pos2::new(c.x - r * 0.3, c.y - r * 0.15), r * 0.45, Color32::from_rgb(cr, cg, cb));
            painter.circle_filled(Pos2::new(c.x + r * 0.3, c.y + r * 0.2), r * 0.45, Color32::from_rgb(fr, fg, fb));
        }
        Tool::Guide => {
            // Dashed guide cross
            for k in -2..=2 {
                let x = c.x + (k as f32) * r * 0.42;
                painter.line_segment([Pos2::new(x - 1.2, c.y), Pos2::new(x + 1.2, c.y)], s);
            }
            painter.line_segment([Pos2::new(c.x, c.y - r * 0.8), Pos2::new(c.x, c.y + r * 0.8)], dim);
        }
        Tool::Parallel => {
            // Contorno: concentric donut (two concentric circles)
            painter.circle_stroke(c, r * 0.88, s);
            painter.circle_stroke(c, r * 0.44, thin);
        }
        Tool::Mediatriz => {
            // Two solid parallel vertical lines + dashed midpoint guide line right in the middle
            let x_l = c.x - r * 0.72;
            let x_r = c.x + r * 0.72;
            let y0 = c.y - r * 0.82;
            let y1 = c.y + r * 0.82;
            painter.line_segment([Pos2::new(x_l, y0), Pos2::new(x_l, y1)], s);
            painter.line_segment([Pos2::new(x_r, y0), Pos2::new(x_r, y1)], s);
            let dash_s = Stroke::new(1.7_f32, Color32::from_rgb(0x38, 0xbd, 0xf8));
            for k in 0..4 {
                let dy0 = y0 + (k as f32) * (r * 0.45);
                let dy1 = (dy0 + r * 0.25).min(y1);
                painter.line_segment([Pos2::new(c.x, dy0), Pos2::new(c.x, dy1)], dash_s);
            }
        }
        Tool::Mirror => {
            // Crisp dashed vertical mirror axis + solid original triangle (left) + outlined mirrored triangle (right)
            let axis_s = Stroke::new(1.5_f32, dim.color);
            for k in 0..4 {
                let y0 = c.y - r * 0.95 + (k as f32) * (r * 0.52);
                let y1 = (y0 + r * 0.32).min(c.y + r * 0.95);
                painter.line_segment([Pos2::new(c.x, y0), Pos2::new(c.x, y1)], axis_s);
            }
            let left = vec![
                Pos2::new(c.x - r * 0.24, c.y - r * 0.68),
                Pos2::new(c.x - r * 0.96, c.y + r * 0.66),
                Pos2::new(c.x - r * 0.24, c.y + r * 0.66),
            ];
            let right = vec![
                Pos2::new(c.x + r * 0.24, c.y - r * 0.68),
                Pos2::new(c.x + r * 0.96, c.y + r * 0.66),
                Pos2::new(c.x + r * 0.24, c.y + r * 0.66),
            ];
            painter.add(egui::Shape::convex_polygon(left, col, Stroke::NONE));
            painter.add(egui::Shape::closed_line(right, Stroke::new(1.7_f32, col)));
        }
        Tool::Array => {
            // Bold, clean circular rotate arrow
            let rr = r * 0.88;
            let thick = Stroke::new(1.9_f32, col);
            let steps = 18usize;
            let a0 = 0.35_f32;
            let a1 = a0 + TAU * 0.78;
            let mut pts = Vec::with_capacity(steps + 1);
            for k in 0..=steps {
                let t = k as f32 / steps as f32;
                let a = a0 + (a1 - a0) * t;
                pts.push(Pos2::new(c.x + a.cos() * rr, c.y + a.sin() * rr));
            }
            if pts.len() >= 2 {
                let tip = *pts.last().unwrap();
                let prev = pts[pts.len() - 2];
                let fwd = (tip - prev).normalized();
                let perp = EguiVec2::new(-fwd.y, fwd.x);
                let ah = (rr * 0.56).max(4.0);
                let aw = (rr * 0.36).max(2.6);
                let base = tip - fwd * ah;
                painter.add(egui::Shape::line(pts, thick));
                painter.add(egui::Shape::convex_polygon(
                    vec![tip + fwd * 1.0, base + perp * aw, base - perp * aw],
                    col,
                    Stroke::NONE,
                ));
            }
        }
        Tool::Group => {
            let r1 = Rect::from_center_size(Pos2::new(c.x - r * 0.28, c.y - r * 0.22), EguiVec2::splat(r * 0.95));
            let r2 = Rect::from_center_size(Pos2::new(c.x + r * 0.28, c.y + r * 0.22), EguiVec2::splat(r * 0.95));
            painter.rect_stroke(r1, 1.0, thin, egui::StrokeKind::Middle);
            painter.rect_stroke(r2, 1.0, thin, egui::StrokeKind::Middle);
        }
        Tool::SmartTrim => {
            // Two crossing lines with trimmed gap
            painter.line_segment([Pos2::new(c.x - r * 0.85, c.y - r * 0.6), Pos2::new(c.x + r * 0.85, c.y + r * 0.6)], s);
            painter.line_segment([Pos2::new(c.x - r * 0.85, c.y + r * 0.6), Pos2::new(c.x - r * 0.15, c.y + r * 0.1)], s);
            painter.line_segment([Pos2::new(c.x + r * 0.2, c.y - r * 0.15), Pos2::new(c.x + r * 0.85, c.y - r * 0.6)], dim);
        }
        Tool::Intersect => {
            // Two lines converging to a crisp corner vertex
            let corner = Pos2::new(c.x + r * 0.55, c.y - r * 0.55);
            painter.line_segment([Pos2::new(c.x - r * 0.85, corner.y), corner], s);
            painter.line_segment([Pos2::new(corner.x, c.y + r * 0.85), corner], s);
            painter.circle_filled(corner, 2.2, col);
        }
        Tool::Extend => {
            // Merged Extender / Contraer: two boundary walls + double-headed arrow <-->
            let lx = c.x - r * 0.85;
            let rx = c.x + r * 0.85;
            painter.line_segment([Pos2::new(lx, c.y - r * 0.78), Pos2::new(lx, c.y + r * 0.78)], dim);
            painter.line_segment([Pos2::new(rx, c.y - r * 0.78), Pos2::new(rx, c.y + r * 0.78)], dim);
            painter.line_segment([Pos2::new(lx + 1.5, c.y), Pos2::new(rx - 1.5, c.y)], s);
            // Left arrow head
            painter.line_segment([Pos2::new(lx + 1.5, c.y), Pos2::new(lx + 4.3, c.y - 2.4)], thin);
            painter.line_segment([Pos2::new(lx + 1.5, c.y), Pos2::new(lx + 4.3, c.y + 2.4)], thin);
            // Right arrow head
            painter.line_segment([Pos2::new(rx - 1.5, c.y), Pos2::new(rx - 4.3, c.y - 2.4)], thin);
            painter.line_segment([Pos2::new(rx - 1.5, c.y), Pos2::new(rx - 4.3, c.y + 2.4)], thin);
        }
        Tool::Chamfer => {
            // Beveled corner with faint original 90° vertex guide
            let orig_v = Pos2::new(c.x - r * 0.8, c.y - r * 0.75);
            let p1 = Pos2::new(c.x - r * 0.8, c.y - r * 0.05);
            let p2 = Pos2::new(c.x + r * 0.05, c.y - r * 0.75);
            painter.line_segment([p1, orig_v], dim);
            painter.line_segment([orig_v, p2], dim);
            let pts = vec![
                Pos2::new(c.x - r * 0.8, c.y + r * 0.78),
                p1,
                p2,
                Pos2::new(c.x + r * 0.82, c.y - r * 0.75),
            ];
            painter.add(egui::Shape::line(pts, s));
            painter.circle_filled(p1, 1.5, col);
            painter.circle_filled(p2, 1.5, col);
        }
        Tool::Fillet => {
            // Rounded arc corner with faint original 90° vertex guide
            let orig_v = Pos2::new(c.x - r * 0.75, c.y - r * 0.78);
            let arc_c = Pos2::new(c.x + r * 0.1, c.y + r * 0.07);
            let ar = r * 0.85;
            let p1 = Pos2::new(arc_c.x - ar, arc_c.y);
            let p2 = Pos2::new(arc_c.x, arc_c.y - ar);
            painter.line_segment([p1, orig_v], dim);
            painter.line_segment([orig_v, p2], dim);
            let mut pts = vec![Pos2::new(c.x - r * 0.75, c.y + r * 0.78)];
            for i in 0..=8 {
                let ang = std::f32::consts::PI + (i as f32 / 8.0) * (std::f32::consts::FRAC_PI_2);
                pts.push(Pos2::new(arc_c.x + ang.cos() * ar, arc_c.y + ang.sin() * ar));
            }
            pts.push(Pos2::new(c.x + r * 0.85, c.y - r * 0.78));
            painter.add(egui::Shape::line(pts, s));
        }
        Tool::Scale => {
            // Small square + outer square
            let big = Rect::from_center_size(c, EguiVec2::splat(r * 1.65));
            let small = Rect::from_min_size(Pos2::new(big.min.x, big.center().y), EguiVec2::splat(r * 0.82));
            painter.rect_stroke(big, 0.0, dim, egui::StrokeKind::Middle);
            painter.rect_stroke(small, 0.0, s, egui::StrokeKind::Middle);
        }
        Tool::Erase => {
            // Crisp diagonal rubber eraser (goma de borrar) + erase baseline
            let fill = Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 55);
            let body = vec![
                Pos2::new(c.x - r * 0.10, c.y - r * 0.82),
                Pos2::new(c.x + r * 0.85, c.y - r * 0.05),
                Pos2::new(c.x + r * 0.15, c.y + r * 0.78),
                Pos2::new(c.x - r * 0.52, c.y + r * 0.78),
                Pos2::new(c.x - r * 0.85, c.y + r * 0.35),
            ];
            // Upper sleeve half filled
            let sleeve = vec![
                body[0],
                body[1],
                Pos2::new(c.x + r * 0.45, c.y + r * 0.40),
                Pos2::new(c.x - r * 0.48, c.y - r * 0.36),
            ];
            painter.add(egui::Shape::convex_polygon(sleeve, fill, Stroke::NONE));
            painter.add(egui::Shape::closed_line(body, s));
            painter.line_segment(
                [Pos2::new(c.x - r * 0.48, c.y - r * 0.36), Pos2::new(c.x + r * 0.45, c.y + r * 0.40)],
                thin,
            );
            // Baseline under eraser
            painter.line_segment(
                [Pos2::new(c.x - r * 0.85, c.y + r * 0.82), Pos2::new(c.x + r * 0.85, c.y + r * 0.82)],
                dim,
            );
        }
        Tool::ErasePartial => {
            // Box crossing a line
            let rr = Rect::from_center_size(c, EguiVec2::splat(r * 1.1));
            painter.rect_stroke(rr, 0.0, dim, egui::StrokeKind::Middle);
            painter.line_segment([Pos2::new(c.x - r * 0.95, c.y), Pos2::new(rr.min.x, c.y)], s);
            painter.line_segment([Pos2::new(rr.max.x, c.y), Pos2::new(c.x + r * 0.95, c.y)], s);
        }
        Tool::Stretch => {
            // Selection box wrapping right vertices + stretch arrow
            let box_r = Rect::from_min_max(
                Pos2::new(c.x - r * 0.85, c.y - r * 0.7),
                Pos2::new(c.x + r * 0.1, c.y + r * 0.7),
            );
            painter.rect_stroke(box_r, 0.0, dim, egui::StrokeKind::Middle);
            painter.circle_filled(Pos2::new(box_r.max.x, box_r.min.y + r * 0.35), 1.6, col);
            painter.circle_filled(Pos2::new(box_r.max.x, box_r.max.y - r * 0.35), 1.6, col);
            let tip = Pos2::new(c.x + r * 0.95, c.y);
            painter.line_segment([Pos2::new(c.x + r * 0.1, c.y), tip], s);
            painter.line_segment([tip, Pos2::new(tip.x - r * 0.38, tip.y - r * 0.32)], thin);
            painter.line_segment([tip, Pos2::new(tip.x - r * 0.38, tip.y + r * 0.32)], thin);
        }
        Tool::Zoom => {
            // Magnifying glass with + inside
            let gc = Pos2::new(c.x - r * 0.18, c.y - r * 0.18);
            let gr = r * 0.62;
            painter.circle_stroke(gc, gr, s);
            painter.line_segment([Pos2::new(gc.x + gr * 0.7, gc.y + gr * 0.7), Pos2::new(c.x + r * 0.88, c.y + r * 0.88)], s);
            painter.line_segment([Pos2::new(gc.x - gr * 0.42, gc.y), Pos2::new(gc.x + gr * 0.42, gc.y)], thin);
            painter.line_segment([Pos2::new(gc.x, gc.y - gr * 0.42), Pos2::new(gc.x, gc.y + gr * 0.42)], thin);
        }
        Tool::Tangent => {
            // Circle with a tangent line touching its top-left and contact dot
            let cc = Pos2::new(c.x + r * 0.12, c.y + r * 0.18);
            let cr = r * 0.62;
            painter.circle_stroke(cc, cr, s);
            // Tangent line at 45° touching top-left of circle
            let inv_s2 = std::f32::consts::FRAC_1_SQRT_2;
            let touch = Pos2::new(cc.x - cr * inv_s2, cc.y - cr * inv_s2);
            let dir = EguiVec2::new(inv_s2, -inv_s2);
            painter.line_segment([touch - dir * (r * 0.85), touch + dir * (r * 0.85)], s);
            painter.circle_filled(touch, 2.0, col);
        }
        Tool::Transform => {
            // Free-transform bounding box with corner squares + top rotation knob
            let rr = Rect::from_center_size(Pos2::new(c.x, c.y + r * 0.14), EguiVec2::new(r * 1.45, r * 1.15));
            painter.rect_stroke(rr, 0.0, dim, egui::StrokeKind::Middle);
            for pt in [rr.left_top(), rr.right_top(), rr.right_bottom(), rr.left_bottom()] {
                let h = Rect::from_center_size(pt, EguiVec2::splat(3.4));
                painter.rect_filled(h, 0.0, col);
            }
            let top_mid = Pos2::new(rr.center().x, rr.min.y);
            let knob = Pos2::new(rr.center().x, rr.min.y - r * 0.48);
            painter.line_segment([top_mid, knob], thin);
            painter.circle_filled(knob, 2.0, col);
        }
        Tool::Area => {
            // Hatched closed polygon representing measured island area
            let rr = Rect::from_center_size(c, EguiVec2::new(r * 1.6, r * 1.35));
            let fill = Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 55);
            painter.rect_filled(rr, 2.0, fill);
            painter.rect_stroke(rr, 2.0, s, egui::StrokeKind::Middle);
            // Diagonal area hatch lines inside
            painter.line_segment([Pos2::new(rr.min.x + 2.0, rr.center().y), Pos2::new(rr.center().x, rr.min.y + 2.0)], thin);
            painter.line_segment([Pos2::new(rr.min.x + 2.0, rr.max.y - 2.0), Pos2::new(rr.max.x - 2.0, rr.min.y + 2.0)], thin);
            painter.line_segment([Pos2::new(rr.center().x, rr.max.y - 2.0), Pos2::new(rr.max.x - 2.0, rr.center().y)], thin);
        }
        Tool::Text => {
            // Classic CAD / Illustrator serif "T" text tool icon
            let bold = Stroke::new(2.2_f32, col);
            let serif = Stroke::new(1.6_f32, col);
            let y_top = c.y - r * 0.72;
            let y_bot = c.y + r * 0.76;
            let x_l = c.x - r * 0.68;
            let x_r = c.x + r * 0.68;
            painter.line_segment([Pos2::new(x_l, y_top), Pos2::new(x_r, y_top)], bold);
            painter.line_segment([Pos2::new(x_l, y_top), Pos2::new(x_l, y_top + r * 0.24)], serif);
            painter.line_segment([Pos2::new(x_r, y_top), Pos2::new(x_r, y_top + r * 0.24)], serif);
            painter.line_segment([Pos2::new(c.x, y_top), Pos2::new(c.x, y_bot)], bold);
            painter.line_segment([Pos2::new(c.x - r * 0.34, y_bot), Pos2::new(c.x + r * 0.34, y_bot)], serif);
        }
        Tool::Stamp => {
            draw_estampas_icon(painter, rect, false, false);
        }
        Tool::Align => {
            draw_align_icon(painter, rect, false, false);
        }
        Tool::Doctor => {
            draw_red_cross_icon(painter, rect);
        }
        Tool::Palletize => {
            draw_palletize_icon(painter, rect, col);
        }
        Tool::View3D => {
            draw_3d_card_icon(painter, rect, col);
        }
        Tool::Texture => {
            draw_texture_card_icon(painter, rect, col);
        }
    }
}

/// Draws a large, representative vector icon for the 5 double-height catalog category buttons.
pub fn draw_category_icon(painter: &Painter, rect: Rect, cat: CatalogCategory, col: Color32) {
    let c = rect.center();
    let w = rect.width() * 0.42;
    let h = rect.height() * 0.42;
    let s = Stroke::new(1.5_f32, col);
    let [fr, fg, fb] = crate::model::StrokeKind::Fold.default_rgb();
    let fold = Stroke::new(1.1_f32, Color32::from_rgba_unmultiplied(fr, fg, fb, 210));
    let soft = Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 30);

    match cat {
        CatalogCategory::Estuches => {
            // Tall folding carton with open top tuck lid
            let body = Rect::from_min_max(
                Pos2::new(c.x - w * 0.55, c.y - h * 0.35),
                Pos2::new(c.x + w * 0.35, c.y + h * 0.95),
            );
            painter.rect_filled(body, 0.0, soft);
            painter.rect_stroke(body, 0.0, s, egui::StrokeKind::Middle);
            // Side 3D perspective face
            let side = vec![
                body.right_top(),
                Pos2::new(c.x + w * 0.72, c.y - h * 0.60),
                Pos2::new(c.x + w * 0.72, c.y + h * 0.70),
                body.right_bottom(),
            ];
            painter.add(egui::Shape::closed_line(side, s));
            // Open tuck lid on top
            let lid = vec![
                body.left_top(),
                Pos2::new(c.x - w * 0.18, c.y - h * 0.92),
                Pos2::new(c.x + w * 0.72, c.y - h * 0.92),
                Pos2::new(c.x + w * 0.72, c.y - h * 0.60),
            ];
            painter.add(egui::Shape::line(lid, fold));
        }
        CatalogCategory::Bandejas => {
            // Low wide open tray (Bandeja)
            let p_bl = Pos2::new(c.x - w * 0.85, c.y + h * 0.55);
            let p_br = Pos2::new(c.x + w * 0.45, c.y + h * 0.75);
            let p_tr = Pos2::new(c.x + w * 0.92, c.y + h * 0.05);
            let p_tl = Pos2::new(c.x - w * 0.38, c.y - h * 0.15);
            let wall = h * 0.52;
            let top_pts = vec![
                Pos2::new(p_bl.x, p_bl.y - wall),
                Pos2::new(p_br.x, p_br.y - wall),
                Pos2::new(p_tr.x, p_tr.y - wall),
                Pos2::new(p_tl.x, p_tl.y - wall),
            ];
            painter.add(egui::Shape::convex_polygon(top_pts.clone(), soft, s));
            painter.line_segment([top_pts[0], p_bl], s);
            painter.line_segment([top_pts[1], p_br], s);
            painter.line_segment([top_pts[2], p_tr], s);
            painter.line_segment([p_bl, p_br], s);
            painter.line_segment([p_br, p_tr], s);
            // Inner base crease line
            painter.line_segment([p_tl, Pos2::new(p_tl.x, p_tl.y - wall)], fold);
        }
        CatalogCategory::Cajas => {
            // Isometric American box (Caja B1) with open top flaps
            let top = Pos2::new(c.x, c.y - h * 0.30);
            let left = Pos2::new(c.x - w * 0.72, c.y - h * 0.02);
            let right = Pos2::new(c.x + w * 0.72, c.y - h * 0.02);
            let mid = Pos2::new(c.x, c.y + h * 0.28);
            let bot = Pos2::new(c.x, c.y + h * 0.92);
            let bot_l = Pos2::new(left.x, left.y + h * 0.64);
            let bot_r = Pos2::new(right.x, right.y + h * 0.64);

            painter.add(egui::Shape::convex_polygon(vec![left, mid, bot, bot_l], soft, s));
            painter.add(egui::Shape::convex_polygon(vec![mid, right, bot_r, bot], soft, s));
            painter.line_segment([left, top], s);
            painter.line_segment([top, right], s);
            // Open flaps sticking out
            painter.line_segment([left, Pos2::new(left.x - w * 0.25, left.y - h * 0.42)], fold);
            painter.line_segment([Pos2::new(left.x - w * 0.25, left.y - h * 0.42), Pos2::new(mid.x - w * 0.22, mid.y - h * 0.42)], s);
            painter.line_segment([right, Pos2::new(right.x + w * 0.25, right.y - h * 0.42)], fold);
            painter.line_segment([Pos2::new(right.x + w * 0.25, right.y - h * 0.42), Pos2::new(mid.x + w * 0.22, mid.y - h * 0.42)], s);
        }
        CatalogCategory::PackMaster => {
            // Wrap-around master pack with inner grid cells
            let outer = Rect::from_center_size(Pos2::new(c.x, c.y + h * 0.08), EguiVec2::new(w * 1.75, h * 1.45));
            painter.rect_filled(outer, 2.0, soft);
            painter.rect_stroke(outer, 2.0, s, egui::StrokeKind::Middle);
            // Inner divider grid (2x2 pack master)
            painter.line_segment([Pos2::new(outer.center().x, outer.min.y), Pos2::new(outer.center().x, outer.max.y)], fold);
            painter.line_segment([Pos2::new(outer.min.x, outer.center().y), Pos2::new(outer.max.x, outer.center().y)], fold);
            // Top handle strip
            let h_rect = Rect::from_center_size(Pos2::new(c.x, outer.min.y - h * 0.18), EguiVec2::new(w * 0.75, h * 0.32));
            painter.rect_stroke(h_rect, 2.0, s, egui::StrokeKind::Middle);
        }
        CatalogCategory::Otros => {
            // Special shapes: hexagon + slotted divider
            let pts: Vec<Pos2> = (0..6)
                .map(|k| {
                    let a = (k as f32) * TAU / 6.0 - 0.52;
                    Pos2::new(c.x + a.cos() * w * 0.8, c.y + a.sin() * h * 0.82)
                })
                .collect();
            painter.add(egui::Shape::convex_polygon(pts, soft, s));
            painter.line_segment([Pos2::new(c.x - w * 0.42, c.y), Pos2::new(c.x + w * 0.42, c.y)], fold);
            painter.line_segment([Pos2::new(c.x, c.y - h * 0.42), Pos2::new(c.x, c.y + h * 0.42)], fold);
        }
    }
}

/// Draws a crisp Sun icon (when in dark mode, click for light) or Crescent Moon icon (when in light mode, click for dark).
pub fn draw_theme_icon(painter: &Painter, rect: Rect, light_mode: bool, col: Color32) {
    let c = rect.center();
    let r = (rect.width().min(rect.height()) * 0.44).max(4.0);
    let s = Stroke::new(1.4_f32, col);
    if !light_mode {
        // Sun icon (center circle + 8 rays)
        painter.circle_stroke(c, r * 0.46, s);
        for k in 0..8 {
            let a = (k as f32) * TAU / 8.0;
            let p0 = Pos2::new(c.x + a.cos() * r * 0.68, c.y + a.sin() * r * 0.68);
            let p1 = Pos2::new(c.x + a.cos() * r * 0.98, c.y + a.sin() * r * 0.98);
            painter.line_segment([p0, p1], s);
        }
    } else {
        // Crescent Moon icon (arc + inner arc)
        let mut pts = Vec::with_capacity(14);
        let steps = 10;
        let a_start = 0.55_f32;
        let a_end = 4.65_f32;
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            let a = a_start + (a_end - a_start) * t;
            pts.push(Pos2::new(c.x + a.cos() * r * 0.82, c.y + a.sin() * r * 0.82));
        }
        let inner_c = Pos2::new(c.x + r * 0.34, c.y - r * 0.20);
        for i in (0..=steps).rev() {
            let t = i as f32 / steps as f32;
            let a = a_start + 0.35 + (a_end - a_start - 0.70) * t;
            pts.push(Pos2::new(
                inner_c.x + a.cos() * r * 0.64,
                inner_c.y + a.sin() * r * 0.64,
            ));
        }
        painter.add(egui::Shape::closed_line(pts, s));
    }
}

/// Draws a crisp Artboard + Rulers icon to toggle black/white drawing canvas & rulers.
pub fn draw_canvas_theme_icon(painter: &Painter, rect: Rect, light_canvas: bool, col: Color32) {
    let r = rect.shrink(1.0);
    let board_fill = if light_canvas {
        Color32::from_rgb(0x11, 0x18, 0x27)
    } else {
        Color32::WHITE
    };
    let border = Stroke::new(1.3_f32, col);
    let ruler_line = Stroke::new(1.0_f32, Color32::from_rgb(0x02, 0x84, 0xc7));
    painter.rect_filled(r, 2.0, board_fill);
    painter.rect_stroke(r, 2.0, border, egui::StrokeKind::Inside);
    // Mini top & left ruler bars inside the icon
    let rx = r.min.x + 4.0;
    let ry = r.min.y + 4.0;
    painter.line_segment([Pos2::new(r.min.x + 1.0, ry), Pos2::new(r.max.x - 1.0, ry)], ruler_line);
    painter.line_segment([Pos2::new(rx, r.min.y + 1.0), Pos2::new(rx, r.max.y - 1.0)], ruler_line);
}

/// Draws a crisp Printer icon (Imprimir).
pub fn draw_printer_icon(painter: &Painter, rect: Rect, col: Color32) {
    let c = rect.center();
    let w = rect.width() * 0.44;
    let h = rect.height() * 0.44;
    let s = Stroke::new(1.3_f32, col);
    // Top paper tray
    let top = Rect::from_min_max(Pos2::new(c.x - w * 0.58, c.y - h * 0.92), Pos2::new(c.x + w * 0.58, c.y - h * 0.28));
    painter.rect_stroke(top, 0.5, s, egui::StrokeKind::Middle);
    // Main printer body
    let body = Rect::from_min_max(Pos2::new(c.x - w * 0.95, c.y - h * 0.28), Pos2::new(c.x + w * 0.95, c.y + h * 0.48));
    painter.rect_filled(body, 1.5, Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 35));
    painter.rect_stroke(body, 1.5, s, egui::StrokeKind::Middle);
    // Bottom output sheet
    let sheet = Rect::from_min_max(Pos2::new(c.x - w * 0.55, c.y + h * 0.15), Pos2::new(c.x + w * 0.55, c.y + h * 0.92));
    painter.rect_filled(sheet, 0.5, Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 20));
    painter.rect_stroke(sheet, 0.5, s, egui::StrokeKind::Middle);
}

/// Draws a crisp Folder icon (yellow = Open project, green = Import SVG/DXF).
pub fn draw_folder_icon(painter: &Painter, rect: Rect, col: Color32) {
    let c = rect.center();
    let w = rect.width() * 0.46;
    let h = rect.height() * 0.42;
    let fill = Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 65);
    let s = Stroke::new(1.35_f32, col);
    let pts = vec![
        Pos2::new(c.x - w, c.y - h * 0.85),
        Pos2::new(c.x - w * 0.18, c.y - h * 0.85),
        Pos2::new(c.x + w * 0.05, c.y - h * 0.42),
        Pos2::new(c.x + w, c.y - h * 0.42),
        Pos2::new(c.x + w, c.y + h * 0.88),
        Pos2::new(c.x - w, c.y + h * 0.88),
    ];
    painter.add(egui::Shape::convex_polygon(pts.clone(), fill, Stroke::NONE));
    painter.add(egui::Shape::closed_line(pts, s));
}

/// Draws a crisp Floppy Disk icon (yellow = Save project, green = Export SVG/DXF).
pub fn draw_floppy_icon(painter: &Painter, rect: Rect, col: Color32) {
    let c = rect.center();
    let w = rect.width() * 0.44;
    let h = rect.height() * 0.44;
    let fill = Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 50);
    let s = Stroke::new(1.35_f32, col);
    let thin = Stroke::new(1.0_f32, col);
    // Outer disk with chamfered top-right corner
    let pts = vec![
        Pos2::new(c.x - w, c.y - h),
        Pos2::new(c.x + w * 0.62, c.y - h),
        Pos2::new(c.x + w, c.y - h * 0.62),
        Pos2::new(c.x + w, c.y + h),
        Pos2::new(c.x - w, c.y + h),
    ];
    painter.add(egui::Shape::convex_polygon(pts.clone(), fill, Stroke::NONE));
    painter.add(egui::Shape::closed_line(pts, s));
    // Top metal shutter
    let shutter = Rect::from_min_max(
        Pos2::new(c.x - w * 0.55, c.y - h),
        Pos2::new(c.x + w * 0.35, c.y - h * 0.25),
    );
    painter.rect_stroke(shutter, 0.5, thin, egui::StrokeKind::Middle);
    // Bottom label area
    let lbl = Rect::from_min_max(
        Pos2::new(c.x - w * 0.62, c.y + h * 0.15),
        Pos2::new(c.x + w * 0.62, c.y + h),
    );
    painter.rect_stroke(lbl, 0.5, thin, egui::StrokeKind::Middle);
}

/// Scissors icon for Cut (Ctrl+X).
pub fn draw_cut_icon(painter: &Painter, rect: Rect, col: Color32) {
    let c = rect.center();
    let w = rect.width() * 0.44;
    let h = rect.height() * 0.44;
    let s = Stroke::new(1.4_f32, col);
    // Two handle rings at bottom
    let r = (w.min(h) * 0.40).max(2.2);
    let left_ring = Pos2::new(c.x - w * 0.52, c.y + h * 0.52);
    let right_ring = Pos2::new(c.x + w * 0.52, c.y + h * 0.52);
    painter.circle_stroke(left_ring, r, s);
    painter.circle_stroke(right_ring, r, s);
    // Crossed blades going up
    painter.line_segment(
        [
            Pos2::new(left_ring.x + r * 0.65, left_ring.y - r * 0.65),
            Pos2::new(c.x + w * 0.72, c.y - h * 0.85),
        ],
        s,
    );
    painter.line_segment(
        [
            Pos2::new(right_ring.x - r * 0.65, right_ring.y - r * 0.65),
            Pos2::new(c.x - w * 0.72, c.y - h * 0.85),
        ],
        s,
    );
    painter.circle_filled(Pos2::new(c.x, c.y - h * 0.08), 1.3, col);
}

/// Overlapping sheets icon for Copy (Ctrl+C).
pub fn draw_copy_icon(painter: &Painter, rect: Rect, col: Color32) {
    let c = rect.center();
    let w = rect.width() * 0.44;
    let h = rect.height() * 0.44;
    let s = Stroke::new(1.35_f32, col);
    let fill = Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 42);
    // Back sheet (top-left)
    let back = Rect::from_min_max(
        Pos2::new(c.x - w * 0.85, c.y - h * 0.90),
        Pos2::new(c.x + w * 0.35, c.y + h * 0.45),
    );
    painter.rect_stroke(back, 1.5, s, egui::StrokeKind::Middle);
    // Front sheet (bottom-right)
    let front = Rect::from_min_max(
        Pos2::new(c.x - w * 0.35, c.y - h * 0.45),
        Pos2::new(c.x + w * 0.85, c.y + h * 0.90),
    );
    painter.rect_filled(front, 1.5, fill);
    painter.rect_stroke(front, 1.5, s, egui::StrokeKind::Middle);
}

/// Clipboard icon for Paste (Ctrl+V).
pub fn draw_paste_icon(painter: &Painter, rect: Rect, col: Color32) {
    let c = rect.center();
    let w = rect.width() * 0.44;
    let h = rect.height() * 0.44;
    let s = Stroke::new(1.35_f32, col);
    let thin = Stroke::new(1.1_f32, col);
    let fill = Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 40);
    // Board body
    let body = Rect::from_min_max(
        Pos2::new(c.x - w * 0.78, c.y - h * 0.62),
        Pos2::new(c.x + w * 0.78, c.y + h * 0.92),
    );
    painter.rect_filled(body, 1.8, fill);
    painter.rect_stroke(body, 1.8, s, egui::StrokeKind::Middle);
    // Top clip
    let clip = Rect::from_min_max(
        Pos2::new(c.x - w * 0.38, c.y - h * 0.92),
        Pos2::new(c.x + w * 0.38, c.y - h * 0.40),
    );
    painter.rect_filled(clip, 1.0, col);
    // Content lines
    painter.line_segment(
        [Pos2::new(c.x - w * 0.42, c.y + h * 0.02), Pos2::new(c.x + w * 0.42, c.y + h * 0.02)],
        thin,
    );
    painter.line_segment(
        [Pos2::new(c.x - w * 0.42, c.y + h * 0.42), Pos2::new(c.x + w * 0.25, c.y + h * 0.42)],
        thin,
    );
}

/// Draws a miniature carton dieline icon matching foto 1: left glue tab, 4 body panels with red folds,
/// top tuck lid with rounded tongue & latch + two angled ears, and semi-automatic snap bottom.
pub fn draw_estuche_dieline_icon(painter: &Painter, rect: Rect, light: bool, active: bool) {
    let [cr, cg, cb] = crate::model::StrokeKind::Cut.default_rgb();
    let [fr, fg, fb] = crate::model::StrokeKind::Fold.default_rgb();
    let cut_col = if active && light {
        Color32::WHITE
    } else if light {
        Color32::from_rgb(0x00, 0x4b, 0xa0)
    } else {
        Color32::from_rgb(cr, cg, cb)
    };
    let fold_col = if active && light {
        Color32::from_rgb(0xfe, 0xca, 0xca)
    } else if light {
        Color32::from_rgb(0xb9, 0x1c, 0x1c)
    } else {
        Color32::from_rgb(fr, fg, fb)
    };

    let cut = Stroke::new(1.1_f32, cut_col);
    let fold = Stroke::new(1.1_f32, fold_col);

    let pt = |u: f32, v: f32| -> Pos2 {
        Pos2::new(
            rect.min.x + u * rect.width(),
            rect.min.y + v * rect.height(),
        )
    };
    let poly = |pts: &[(f32, f32)], stroke: Stroke| {
        for w in pts.windows(2) {
            painter.line_segment([pt(w[0].0, w[0].1), pt(w[1].0, w[1].1)], stroke);
        }
    };

    // Panel X boundaries: glue [0..0.06], face0 [0.06..0.38], face1 [0.38..0.54], face2 [0.54..0.86], face3 [0.86..1.00]
    let xs = [0.06_f32, 0.38, 0.54, 0.86, 1.00];
    let vt = 0.32_f32; // top body fold
    let vb = 0.80_f32; // bottom body fold

    // 1. Left glue tab
    poly(
        &[(xs[0], vt), (0.01, vt + 0.04), (0.01, vb - 0.04), (xs[0], vb)],
        cut,
    );

    // 2. Body vertical folds + right outer cut
    for &x in &xs[0..4] {
        painter.line_segment([pt(x, vt), pt(x, vb)], fold);
    }
    painter.line_segment([pt(xs[4], vt), pt(xs[4], vb)], cut);

    // 3. Top closures:
    // Face 0: tuck lid + rounded tongue + red tongue crease
    painter.line_segment([pt(xs[0], vt), pt(xs[1], vt)], fold);
    poly(
        &[
            (xs[0], vt),
            (xs[0], 0.07),
            (xs[0] + 0.04, 0.02),
            (xs[1] - 0.04, 0.02),
            (xs[1], 0.07),
            (xs[1], vt),
        ],
        cut,
    );
    painter.line_segment([pt(xs[0] + 0.04, 0.11), pt(xs[1] - 0.04, 0.11)], fold);
    painter.line_segment([pt(xs[0], 0.11), pt(xs[0] + 0.04, 0.11)], cut);
    painter.line_segment([pt(xs[1] - 0.04, 0.11), pt(xs[1], 0.11)], cut);

    // Face 1: ear (angled right)
    painter.line_segment([pt(xs[1], vt), pt(xs[2], vt)], fold);
    poly(
        &[
            (xs[1], vt),
            (xs[1], 0.16),
            (xs[2] - 0.04, 0.16),
            (xs[2], vt),
        ],
        cut,
    );

    // Face 2: open top cut
    painter.line_segment([pt(xs[2], vt), pt(xs[3], vt)], cut);

    // Face 3: ear (angled left)
    painter.line_segment([pt(xs[3], vt), pt(xs[4], vt)], fold);
    poly(
        &[
            (xs[3], vt),
            (xs[3] + 0.04, 0.16),
            (xs[4], 0.16),
            (xs[4], vt),
        ],
        cut,
    );

    // 4. Bottom closures (semi-automatic snap bottom):
    for i in 0..4 {
        painter.line_segment([pt(xs[i], vb), pt(xs[i + 1], vb)], fold);
    }
    // Face 0: tapered tongue
    poly(
        &[
            (xs[0], vb),
            (xs[0] + 0.08, 0.98),
            (xs[1] - 0.08, 0.98),
            (xs[1], vb),
        ],
        cut,
    );
    // Face 1: stepped side flap
    poly(
        &[
            (xs[1], vb),
            (xs[1], 0.98),
            (xs[1] + 0.08, 0.98),
            (xs[1] + 0.08, 0.90),
            (xs[2], vb),
        ],
        cut,
    );
    // Face 2: window cutout
    poly(
        &[
            (xs[2], vb),
            (xs[2], 0.98),
            (xs[2] + 0.07, 0.98),
            (xs[2] + 0.07, 0.91),
            (xs[3] - 0.07, 0.91),
            (xs[3] - 0.07, 0.98),
            (xs[3], 0.98),
            (xs[3], vb),
        ],
        cut,
    );
    // Face 3: mirrored stepped side flap
    poly(
        &[
            (xs[3], vb),
            (xs[4] - 0.08, 0.90),
            (xs[4] - 0.08, 0.98),
            (xs[4], 0.98),
            (xs[4], vb),
        ],
        cut,
    );
}

/// Draws a miniature B1 (FEFCO 0201) dieline icon matching the dark-blue cut / red fold layout:
/// left glue tab + 4 panels (L, A, L, A) + top and bottom slotted flaps.
pub fn draw_b1_box_icon(painter: &Painter, rect: Rect, light: bool, active: bool) {
    let [cr, cg, cb] = crate::model::StrokeKind::Cut.default_rgb();
    let [fr, fg, fb] = crate::model::StrokeKind::Fold.default_rgb();
    let cut_col = if active && light {
        Color32::WHITE
    } else if light {
        Color32::from_rgb(0x00, 0x4b, 0xa0)
    } else {
        Color32::from_rgb(cr, cg, cb)
    };
    let fold_col = if active && light {
        Color32::from_rgb(0xfe, 0xca, 0xca)
    } else if light {
        Color32::from_rgb(0xb9, 0x1c, 0x1c)
    } else {
        Color32::from_rgb(fr, fg, fb)
    };

    let cut = Stroke::new(1.15_f32, cut_col);
    let fold = Stroke::new(1.15_f32, fold_col);

    let pt = |u: f32, v: f32| -> Pos2 {
        Pos2::new(
            rect.min.x + u * rect.width(),
            rect.min.y + v * rect.height(),
        )
    };

    let us = [0.08_f32, 0.35, 0.54, 0.81, 1.00];
    let v_top = 0.04_f32;
    let v_f1 = 0.33_f32;
    let v_f2 = 0.67_f32;
    let v_bot = 0.96_f32;
    let gap = 0.012_f32;

    // 1. Left glue tab (trapezoidal cyan cut)
    painter.line_segment([pt(us[0], v_f1), pt(0.0, v_f1 + 0.04)], cut);
    painter.line_segment([pt(0.0, v_f1 + 0.04), pt(0.0, v_f2 - 0.04)], cut);
    painter.line_segment([pt(0.0, v_f2 - 0.04), pt(us[0], v_f2)], cut);

    // 2. Top & bottom flaps (4 panels with slot gaps, cyan cut)
    for i in 0..4 {
        let fu0 = if i == 0 { us[i] } else { us[i] + gap };
        let fu1 = if i == 3 { us[i + 1] } else { us[i + 1] - gap };

        // Top flap
        painter.line_segment([pt(fu0, v_f1), pt(fu0, v_top)], cut);
        painter.line_segment([pt(fu0, v_top), pt(fu1, v_top)], cut);
        painter.line_segment([pt(fu1, v_top), pt(fu1, v_f1)], cut);

        // Bottom flap
        painter.line_segment([pt(fu0, v_f2), pt(fu0, v_bot)], cut);
        painter.line_segment([pt(fu0, v_bot), pt(fu1, v_bot)], cut);
        painter.line_segment([pt(fu1, v_bot), pt(fu1, v_f2)], cut);
    }

    // 3. Rightmost middle band cut
    painter.line_segment([pt(us[4], v_f1), pt(us[4], v_f2)], cut);

    // 4. Interior fold grid (red)
    painter.line_segment([pt(us[0], v_f1), pt(us[4], v_f1)], fold);
    painter.line_segment([pt(us[0], v_f2), pt(us[4], v_f2)], fold);
    for &u in &us[0..4] {
        painter.line_segment([pt(u, v_f1), pt(u, v_f2)], fold);
    }
}

/// Draws a distinctive icon for "Calcular Hendidos": dark-blue outer cut frame + red inner fold crease + sparkle.
pub fn draw_calc_folds_icon(painter: &Painter, rect: Rect) {
    let r = rect.shrink(1.5);
    let [cr, cg, cb] = crate::model::StrokeKind::Cut.default_rgb();
    let [fr, fg, fb] = crate::model::StrokeKind::Fold.default_rgb();
    let cut = Stroke::new(1.5_f32, Color32::from_rgb(cr, cg, cb));
    let fold = Stroke::new(1.7_f32, Color32::from_rgb(fr, fg, fb));
    let spark = Stroke::new(1.3_f32, Color32::from_rgb(0xfb, 0xbf, 0x24));

    // Outer cut rectangle (blue)
    painter.rect_stroke(r, 2.0, cut, egui::StrokeKind::Middle);
    // Inner crease/fold cross (red)
    let cx = r.center().x;
    let cy = r.center().y;
    painter.line_segment([Pos2::new(cx, r.min.y + 1.5), Pos2::new(cx, r.max.y - 1.5)], fold);
    painter.line_segment([Pos2::new(r.min.x + 1.5, cy), Pos2::new(r.max.x - 1.5, cy)], fold);
    // Tiny golden sparkle at top-right corner
    let sp = Pos2::new(r.max.x - 1.5, r.min.y + 1.5);
    painter.line_segment([Pos2::new(sp.x - 2.6, sp.y), Pos2::new(sp.x + 2.6, sp.y)], spark);
    painter.line_segment([Pos2::new(sp.x, sp.y - 2.6), Pos2::new(sp.x, sp.y + 2.6)], spark);
}

/// Draws a miniature wooden flatbed die-board ("troquel con su madera"):
/// warm birch-plywood rounded board, wood-grain lines, top-center carrying handle cutout,
/// inlaid blue/red steel-rule box dieline, and bottom-center gripper block ("pinza").
pub fn draw_troquel_icon(painter: &Painter, rect: Rect, light: bool, active: bool) {
    let wood_fill = if active && light {
        Color32::from_rgb(0xe8, 0xb8, 0x7d)
    } else if light {
        Color32::from_rgb(0xd4, 0x9b, 0x5c)
    } else {
        Color32::from_rgb(0xb8, 0x7d, 0x42)
    };
    let wood_border = if active && light {
        Color32::WHITE
    } else if light {
        Color32::from_rgb(0x78, 0x3f, 0x0e)
    } else {
        Color32::from_rgb(0xf5, 0x9e, 0x0b)
    };
    let grain_col = Color32::from_rgba_unmultiplied(0x5c, 0x2d, 0x09, 60);
    let slot_fill = if light {
        Color32::from_rgb(0xe2, 0xe8, 0xf0)
    } else {
        Color32::from_rgb(0x0f, 0x17, 0x24)
    };
    let [cr, cg, cb] = crate::model::StrokeKind::Cut.default_rgb();
    let [fr, fg, fb] = crate::model::StrokeKind::Fold.default_rgb();
    let cut_col = if light {
        Color32::from_rgb(0x00, 0x4b, 0xa0)
    } else {
        Color32::from_rgb(cr, cg, cb)
    };
    let fold_col = if light {
        Color32::from_rgb(0xb9, 0x1c, 0x1c)
    } else {
        Color32::from_rgb(fr, fg, fb)
    };
    let gripper_col = Color32::from_rgb(0xea, 0x58, 0x0c);

    // 1. Wooden board body with rounded corners (represents R10 mm corners)
    let board = rect.shrink(1.0);
    let corner_r = (board.width().min(board.height()) * 0.14).clamp(2.5, 4.5);
    painter.rect_filled(board, corner_r, wood_fill);

    // Subtle horizontal wood grain streaks
    for frac in [0.28_f32, 0.56, 0.80] {
        let y = board.min.y + board.height() * frac;
        painter.line_segment(
            [Pos2::new(board.min.x + 2.5, y), Pos2::new(board.max.x - 2.5, y)],
            Stroke::new(0.8_f32, grain_col),
        );
    }

    painter.rect_stroke(
        board,
        corner_r,
        Stroke::new(1.3_f32, wood_border),
        egui::StrokeKind::Inside,
    );

    // 2. Top-center carrying handle cutout ("asa")
    let handle_w = (board.width() * 0.34).max(10.0);
    let handle_h = (board.height() * 0.16).clamp(3.2, 5.0);
    let handle_cy = board.min.y + board.height() * 0.16;
    let handle_rect = Rect::from_center_size(
        Pos2::new(board.center().x, handle_cy),
        EguiVec2::new(handle_w, handle_h),
    );
    painter.rect_filled(handle_rect, handle_h * 0.5, slot_fill);
    painter.rect_stroke(
        handle_rect,
        handle_h * 0.5,
        Stroke::new(0.95_f32, wood_border),
        egui::StrokeKind::Inside,
    );

    // 3. Inlaid mini dieline (steel rules inside the wood)
    let die_rect = Rect::from_min_max(
        Pos2::new(board.min.x + board.width() * 0.17, board.min.y + board.height() * 0.32),
        Pos2::new(board.max.x - board.width() * 0.17, board.max.y - board.height() * 0.22),
    );
    let cut_s = Stroke::new(1.15_f32, cut_col);
    let fold_s = Stroke::new(1.0_f32, fold_col);
    painter.rect_stroke(die_rect, 0.0, cut_s, egui::StrokeKind::Middle);
    // Inner crease lines (3-panel mini carton)
    let x1 = die_rect.min.x + die_rect.width() * 0.33;
    let x2 = die_rect.min.x + die_rect.width() * 0.67;
    painter.line_segment([Pos2::new(x1, die_rect.min.y), Pos2::new(x1, die_rect.max.y)], fold_s);
    painter.line_segment([Pos2::new(x2, die_rect.min.y), Pos2::new(x2, die_rect.max.y)], fold_s);
    let ym = die_rect.center().y;
    painter.line_segment([Pos2::new(die_rect.min.x, ym), Pos2::new(die_rect.max.x, ym)], fold_s);

    // 4. Bottom-center 15 mm gripper block ("taco / pinza de la troqueladora")
    let grip_s = (board.height() * 0.17).clamp(3.2, 5.2);
    let grip_rect = Rect::from_min_max(
        Pos2::new(board.center().x - grip_s * 0.55, board.max.y - grip_s),
        Pos2::new(board.center().x + grip_s * 0.55, board.max.y - 0.5),
    );
    painter.rect_filled(grip_rect, 0.5, gripper_col);
    painter.rect_stroke(
        grip_rect,
        0.5,
        Stroke::new(0.8_f32, wood_border),
        egui::StrokeKind::Inside,
    );
}

/// Draws a crisp rubber-stamp / multi-vector "Estampas" icon.
pub fn draw_estampas_icon(painter: &Painter, rect: Rect, light: bool, active: bool) {
    let c = rect.center();
    let w = rect.width() * 0.44;
    let h = rect.height() * 0.44;
    let main_col = if active && light {
        Color32::WHITE
    } else if light {
        Color32::from_rgb(0x0f, 0x76, 0x6e)
    } else {
        Color32::from_rgb(0x2d, 0xd4, 0xbf)
    };
    let fill = Color32::from_rgba_unmultiplied(main_col.r(), main_col.g(), main_col.b(), 52);
    let s = Stroke::new(1.4_f32, main_col);
    let thin = Stroke::new(1.1_f32, main_col);

    // 1. Stamp handle knob (top rounded circle + neck)
    let knob_c = Pos2::new(c.x, c.y - h * 0.56);
    let knob_r = (h * 0.34).clamp(3.0, 5.5);
    painter.circle_filled(knob_c, knob_r, fill);
    painter.circle_stroke(knob_c, knob_r, s);

    // Tapered neck connecting knob to base
    let neck = vec![
        Pos2::new(c.x - knob_r * 0.55, knob_c.y + knob_r * 0.72),
        Pos2::new(c.x + knob_r * 0.55, knob_c.y + knob_r * 0.72),
        Pos2::new(c.x + w * 0.36, c.y + h * 0.14),
        Pos2::new(c.x - w * 0.36, c.y + h * 0.14),
    ];
    painter.add(egui::Shape::convex_polygon(neck.clone(), fill, Stroke::NONE));
    painter.add(egui::Shape::closed_line(neck, thin));

    // 2. Wide stamp base block
    let base = Rect::from_min_max(
        Pos2::new(c.x - w * 0.88, c.y + h * 0.14),
        Pos2::new(c.x + w * 0.88, c.y + h * 0.62),
    );
    painter.rect_filled(base, 2.2, fill);
    painter.rect_stroke(base, 2.2, s, egui::StrokeKind::Inside);

    // 3. Stamped impression baseline below
    let y_ink = c.y + h * 0.88;
    painter.line_segment(
        [Pos2::new(c.x - w * 0.92, y_ink), Pos2::new(c.x + w * 0.92, y_ink)],
        Stroke::new(1.7_f32, main_col),
    );
}

/// Draws a crisp Adobe Illustrator-style "Centrado" (Align & Distribute) icon:
/// vertical center axis + two horizontally centered bars of different widths.
pub fn draw_align_icon(painter: &Painter, rect: Rect, light: bool, active: bool) {
    let c = rect.center();
    let w = rect.width() * 0.44;
    let h = rect.height() * 0.44;
    let main_col = if active && light {
        Color32::WHITE
    } else if light {
        Color32::from_rgb(0x6d, 0x28, 0xd9)
    } else {
        Color32::from_rgb(0xc0, 0x84, 0xfc)
    };
    let fill = Color32::from_rgba_unmultiplied(main_col.r(), main_col.g(), main_col.b(), 65);
    let s = Stroke::new(1.4_f32, main_col);

    // Vertical center alignment axis
    painter.line_segment(
        [Pos2::new(c.x, c.y - h * 0.92), Pos2::new(c.x, c.y + h * 0.92)],
        Stroke::new(1.5_f32, main_col),
    );
    // Top wider rectangle centered on axis
    let top_bar = Rect::from_center_size(
        Pos2::new(c.x, c.y - h * 0.34),
        EguiVec2::new(w * 1.65, h * 0.44),
    );
    painter.rect_filled(top_bar, 1.5, fill);
    painter.rect_stroke(top_bar, 1.5, s, egui::StrokeKind::Inside);
    // Bottom narrower rectangle centered on axis
    let bot_bar = Rect::from_center_size(
        Pos2::new(c.x, c.y + h * 0.36),
        EguiVec2::new(w * 1.05, h * 0.44),
    );
    painter.rect_filled(bot_bar, 1.5, fill);
    painter.rect_stroke(bot_bar, 1.5, s, egui::StrokeKind::Inside);
}

/// Draws a miniature Illustrator-style icon for each Align / Distribute sub-tool.
pub fn draw_align_op_icon(painter: &Painter, rect: Rect, op: crate::geometry::AlignOp, col: Color32) {
    let c = rect.center();
    let w = rect.width() * 0.44;
    let h = rect.height() * 0.44;
    let axis = Stroke::new(1.5_f32, col);
    let fill = Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 85);
    let stroke = Stroke::new(1.1_f32, col);

    match op {
        crate::geometry::AlignOp::Left => {
            let x = c.x - w * 0.85;
            painter.line_segment([Pos2::new(x, c.y - h), Pos2::new(x, c.y + h)], axis);
            let r1 = Rect::from_min_max(Pos2::new(x + 2.0, c.y - h * 0.65), Pos2::new(c.x + w * 0.85, c.y - h * 0.12));
            let r2 = Rect::from_min_max(Pos2::new(x + 2.0, c.y + h * 0.12), Pos2::new(c.x + w * 0.25, c.y + h * 0.65));
            painter.rect_filled(r1, 1.0, fill);
            painter.rect_stroke(r1, 1.0, stroke, egui::StrokeKind::Inside);
            painter.rect_filled(r2, 1.0, fill);
            painter.rect_stroke(r2, 1.0, stroke, egui::StrokeKind::Inside);
        }
        crate::geometry::AlignOp::CenterH => {
            painter.line_segment([Pos2::new(c.x, c.y - h), Pos2::new(c.x, c.y + h)], axis);
            let r1 = Rect::from_center_size(Pos2::new(c.x, c.y - h * 0.38), EguiVec2::new(w * 1.65, h * 0.48));
            let r2 = Rect::from_center_size(Pos2::new(c.x, c.y + h * 0.38), EguiVec2::new(w * 1.0, h * 0.48));
            painter.rect_filled(r1, 1.0, fill);
            painter.rect_stroke(r1, 1.0, stroke, egui::StrokeKind::Inside);
            painter.rect_filled(r2, 1.0, fill);
            painter.rect_stroke(r2, 1.0, stroke, egui::StrokeKind::Inside);
        }
        crate::geometry::AlignOp::Right => {
            let x = c.x + w * 0.85;
            painter.line_segment([Pos2::new(x, c.y - h), Pos2::new(x, c.y + h)], axis);
            let r1 = Rect::from_min_max(Pos2::new(c.x - w * 0.85, c.y - h * 0.65), Pos2::new(x - 2.0, c.y - h * 0.12));
            let r2 = Rect::from_min_max(Pos2::new(c.x - w * 0.25, c.y + h * 0.12), Pos2::new(x - 2.0, c.y + h * 0.65));
            painter.rect_filled(r1, 1.0, fill);
            painter.rect_stroke(r1, 1.0, stroke, egui::StrokeKind::Inside);
            painter.rect_filled(r2, 1.0, fill);
            painter.rect_stroke(r2, 1.0, stroke, egui::StrokeKind::Inside);
        }
        crate::geometry::AlignOp::Top => {
            let y = c.y - h * 0.85;
            painter.line_segment([Pos2::new(c.x - w, y), Pos2::new(c.x + w, y)], axis);
            let r1 = Rect::from_min_max(Pos2::new(c.x - w * 0.65, y + 2.0), Pos2::new(c.x - w * 0.12, c.y + h * 0.85));
            let r2 = Rect::from_min_max(Pos2::new(c.x + w * 0.12, y + 2.0), Pos2::new(c.x + w * 0.65, c.y + h * 0.25));
            painter.rect_filled(r1, 1.0, fill);
            painter.rect_stroke(r1, 1.0, stroke, egui::StrokeKind::Inside);
            painter.rect_filled(r2, 1.0, fill);
            painter.rect_stroke(r2, 1.0, stroke, egui::StrokeKind::Inside);
        }
        crate::geometry::AlignOp::CenterV => {
            painter.line_segment([Pos2::new(c.x - w, c.y), Pos2::new(c.x + w, c.y)], axis);
            let r1 = Rect::from_center_size(Pos2::new(c.x - w * 0.38, c.y), EguiVec2::new(w * 0.48, h * 1.65));
            let r2 = Rect::from_center_size(Pos2::new(c.x + w * 0.38, c.y), EguiVec2::new(w * 0.48, h * 1.0));
            painter.rect_filled(r1, 1.0, fill);
            painter.rect_stroke(r1, 1.0, stroke, egui::StrokeKind::Inside);
            painter.rect_filled(r2, 1.0, fill);
            painter.rect_stroke(r2, 1.0, stroke, egui::StrokeKind::Inside);
        }
        crate::geometry::AlignOp::Bottom => {
            let y = c.y + h * 0.85;
            painter.line_segment([Pos2::new(c.x - w, y), Pos2::new(c.x + w, y)], axis);
            let r1 = Rect::from_min_max(Pos2::new(c.x - w * 0.65, c.y - h * 0.85), Pos2::new(c.x - w * 0.12, y - 2.0));
            let r2 = Rect::from_min_max(Pos2::new(c.x + w * 0.12, c.y - h * 0.25), Pos2::new(c.x + w * 0.65, y - 2.0));
            painter.rect_filled(r1, 1.0, fill);
            painter.rect_stroke(r1, 1.0, stroke, egui::StrokeKind::Inside);
            painter.rect_filled(r2, 1.0, fill);
            painter.rect_stroke(r2, 1.0, stroke, egui::StrokeKind::Inside);
        }
        crate::geometry::AlignOp::DistributeH => {
            for dx in [-w * 0.68, 0.0, w * 0.68] {
                let r = Rect::from_center_size(Pos2::new(c.x + dx, c.y), EguiVec2::new(w * 0.34, h * 1.3));
                painter.rect_filled(r, 1.0, fill);
                painter.rect_stroke(r, 1.0, stroke, egui::StrokeKind::Inside);
            }
        }
        crate::geometry::AlignOp::DistributeV => {
            for dy in [-h * 0.68, 0.0, h * 0.68] {
                let r = Rect::from_center_size(Pos2::new(c.x, c.y + dy), EguiVec2::new(w * 1.3, h * 0.34));
                painter.rect_filled(r, 1.0, fill);
                painter.rect_stroke(r, 1.0, stroke, egui::StrokeKind::Inside);
            }
        }
    }
}

/// Draws a crisp Stopwatch ("cronómetro") icon for Recent Saved Files ("Recientes").
pub fn draw_recent_stopwatch_icon(painter: &Painter, rect: Rect, col: Color32) {
    let c = Pos2::new(rect.center().x, rect.center().y + rect.height() * 0.08);
    let r = (rect.width().min(rect.height()) * 0.38).max(3.5);
    let s = Stroke::new(1.4_f32, col);
    let fill = Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 30);

    // Top crown button & stem
    let top_y = c.y - r;
    painter.line_segment([Pos2::new(c.x, top_y), Pos2::new(c.x, top_y - r * 0.36)], s);
    painter.line_segment(
        [Pos2::new(c.x - r * 0.38, top_y - r * 0.36), Pos2::new(c.x + r * 0.38, top_y - r * 0.36)],
        Stroke::new(1.6_f32, col),
    );
    // Side angled push-button (classic stopwatch detail)
    painter.line_segment(
        [
            Pos2::new(c.x + r * 0.66, c.y - r * 0.66),
            Pos2::new(c.x + r * 0.94, c.y - r * 0.94),
        ],
        s,
    );
    // Watch dial
    painter.circle_filled(c, r, fill);
    painter.circle_stroke(c, r, s);
    // Hands (12 o'clock and 2 o'clock)
    painter.line_segment([c, Pos2::new(c.x, c.y - r * 0.62)], s);
    painter.line_segment([c, Pos2::new(c.x + r * 0.48, c.y - r * 0.25)], Stroke::new(1.2_f32, col));
    painter.circle_filled(c, 1.2, col);
}

/// Draws a crisp technical diagnostic gear/wrench icon for the "Técnico" category card.
pub fn draw_tecnico_icon(painter: &Painter, rect: Rect, col: Color32) {
    let c = rect.center();
    let r = (rect.width().min(rect.height()) * 0.36).max(5.0);
    let s = Stroke::new(1.5_f32, col);
    let fill = Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 38);

    // Outer gear teeth (8 teeth)
    let teeth = 8usize;
    let mut pts = Vec::with_capacity(teeth * 4);
    let r_in = r * 0.78;
    let r_out = r * 1.10;
    for k in 0..teeth {
        let a0 = (k as f32) * TAU / (teeth as f32);
        let step = TAU / (teeth as f32);
        pts.push(Pos2::new(c.x + (a0 + step * 0.08).cos() * r_in, c.y + (a0 + step * 0.08).sin() * r_in));
        pts.push(Pos2::new(c.x + (a0 + step * 0.22).cos() * r_out, c.y + (a0 + step * 0.22).sin() * r_out));
        pts.push(Pos2::new(c.x + (a0 + step * 0.56).cos() * r_out, c.y + (a0 + step * 0.56).sin() * r_out));
        pts.push(Pos2::new(c.x + (a0 + step * 0.70).cos() * r_in, c.y + (a0 + step * 0.70).sin() * r_in));
    }
    painter.add(egui::Shape::closed_line(pts, s));
    painter.circle_filled(c, r * 0.44, fill);
    painter.circle_stroke(c, r * 0.44, s);
}

/// Draws a bold classic Red Cross (hospital / pharmacy style) for cleaning overlapping strokes.
pub fn draw_red_cross_icon(painter: &Painter, rect: Rect) {
    let c = rect.center();
    let s = (rect.width().min(rect.height()) * 0.86).max(8.0);
    let arm_w = s * 0.34;
    let red = Color32::from_rgb(0xef, 0x44, 0x44);
    let border = Color32::from_rgb(0xfc, 0xa5, 0xa5);

    let v_bar = Rect::from_center_size(c, EguiVec2::new(arm_w, s));
    let h_bar = Rect::from_center_size(c, EguiVec2::new(s, arm_w));
    painter.rect_filled(v_bar, 1.5, red);
    painter.rect_filled(h_bar, 1.5, red);
    // Subtle inner highlight
    painter.rect_stroke(
        Rect::from_center_size(c, EguiVec2::new(arm_w - 1.5, s - 1.5)),
        1.0,
        Stroke::new(0.7_f32, Color32::from_rgba_unmultiplied(border.r(), border.g(), border.b(), 110)),
        egui::StrokeKind::Inside,
    );
}

/// Draws a crisp "El dibujante" icon: dark-blue cut box frame + auto-detected red fold creases + pen nib.
pub fn draw_dibujante_icon(painter: &Painter, rect: Rect) {
    let r = rect.shrink(1.5);
    let [cr, cg, cb] = crate::model::StrokeKind::Cut.default_rgb();
    let [fr, fg, fb] = crate::model::StrokeKind::Fold.default_rgb();
    let cut = Stroke::new(1.6_f32, Color32::from_rgb(cr, cg, cb));
    let fold = Stroke::new(1.6_f32, Color32::from_rgb(fr, fg, fb));
    let nib_col = Color32::from_rgb(0xfb, 0xbf, 0x24);

    // Blue cut outer box
    let box_r = Rect::from_min_max(
        Pos2::new(r.min.x, r.min.y + r.height() * 0.14),
        Pos2::new(r.max.x - r.width() * 0.18, r.max.y),
    );
    painter.rect_stroke(box_r, 1.0, cut, egui::StrokeKind::Middle);
    // Red fold lines inside
    painter.line_segment(
        [Pos2::new(box_r.center().x, box_r.min.y + 1.0), Pos2::new(box_r.center().x, box_r.max.y - 1.0)],
        fold,
    );
    painter.line_segment(
        [Pos2::new(box_r.min.x + 1.0, box_r.center().y), Pos2::new(box_r.max.x - 1.0, box_r.center().y)],
        fold,
    );
    // Diagonal drafting pencil / nib at top-right
    let tip = Pos2::new(box_r.center().x + 2.0, box_r.center().y - 2.0);
    let top = Pos2::new(r.max.x, r.min.y);
    painter.line_segment([tip, top], Stroke::new(2.2_f32, nib_col));
    painter.circle_filled(tip, 1.8, Color32::WHITE);
}

/// Draws a crisp Cutting Plotter ("ploter de corte") icon:
/// horizontal gantry beam, sliding blade carriage with cutter tip, and cardboard sheet feeding out.
pub fn draw_plotter_icon(painter: &Painter, rect: Rect, col: Color32) {
    let c = rect.center();
    let w = rect.width() * 0.46;
    let h = rect.height() * 0.46;
    let s = Stroke::new(1.3_f32, col);
    let thin = Stroke::new(1.0_f32, col);
    let fill = Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 55);

    // 1. Cardboard sheet feeding down out of the plotter
    let sheet = Rect::from_min_max(
        Pos2::new(c.x - w * 0.68, c.y - h * 0.10),
        Pos2::new(c.x + w * 0.68, c.y + h * 0.92),
    );
    painter.rect_filled(sheet, 0.5, Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 22));
    painter.rect_stroke(sheet, 0.5, thin, egui::StrokeKind::Middle);

    // 2. Plotter gantry beam & side end-caps
    let beam = Rect::from_min_max(
        Pos2::new(c.x - w, c.y - h * 0.78),
        Pos2::new(c.x + w, c.y - h * 0.16),
    );
    painter.rect_filled(beam, 1.5, fill);
    painter.rect_stroke(beam, 1.5, s, egui::StrokeKind::Middle);

    // 3. Sliding cutting head carriage + sharp blade tip pointing down onto the sheet
    let head = Rect::from_min_max(
        Pos2::new(c.x - w * 0.10, c.y - h * 0.92),
        Pos2::new(c.x + w * 0.40, c.y - h * 0.02),
    );
    painter.rect_filled(head, 1.0, col);
    // Blade tip
    let tip = Pos2::new(head.center().x, c.y + h * 0.36);
    painter.line_segment([Pos2::new(head.center().x, head.max.y), tip], s);
    // Cut line being traced across the sheet
    painter.line_segment(
        [Pos2::new(sheet.min.x + 2.0, tip.y), tip],
        Stroke::new(1.1_f32, col),
    );
}

/// Draws a crisp top-down (vista cenital) Palletization ("Paletizado") icon:
/// thick wooden pallet border + mixed 0° (cyan) and 90° (amber) packed boxes inside.
pub fn draw_palletize_icon(painter: &Painter, rect: Rect, col: Color32) {
    let board = rect.shrink2(EguiVec2::new(1.0, 2.0));
    let wood_border = Stroke::new(2.0_f32, col);

    // 1. Clean thicker pallet outline
    painter.rect_stroke(board, 2.0, wood_border, egui::StrokeKind::Inside);

    // 2. Mixed 0° (left, horizontal) & 90° (right, vertical) packed boxes inside pallet
    let inner = board.shrink(3.0);
    let split_x = inner.min.x + inner.width() * 0.56;
    let mid_y = inner.center().y;
    let gap = 1.4_f32;

    let box0_fill = Color32::from_rgba_unmultiplied(0x06, 0xb6, 0xd4, 95);
    let box0_stroke = Stroke::new(1.1_f32, Color32::from_rgb(0x06, 0xb6, 0xd4));
    let box90_fill = Color32::from_rgba_unmultiplied(0xf5, 0x9e, 0x0b, 105);
    let box90_stroke = Stroke::new(1.1_f32, Color32::from_rgb(0xf5, 0x9e, 0x0b));

    // Two horizontal boxes (0°) on left
    let b1 = Rect::from_min_max(inner.min, Pos2::new(split_x - gap * 0.5, mid_y - gap * 0.5));
    let b2 = Rect::from_min_max(
        Pos2::new(inner.min.x, mid_y + gap * 0.5),
        Pos2::new(split_x - gap * 0.5, inner.max.y),
    );
    for b in [b1, b2] {
        painter.rect_filled(b, 0.8, box0_fill);
        painter.rect_stroke(b, 0.8, box0_stroke, egui::StrokeKind::Inside);
    }

    // Two vertical rotated boxes (90°) on right
    let rx0 = split_x + gap * 0.5;
    let rmid = 0.5 * (rx0 + inner.max.x);
    let b3 = Rect::from_min_max(Pos2::new(rx0, inner.min.y), Pos2::new(rmid - gap * 0.4, inner.max.y));
    let b4 = Rect::from_min_max(Pos2::new(rmid + gap * 0.4, inner.min.y), inner.max);
    for b in [b3, b4] {
        painter.rect_filled(b, 0.8, box90_fill);
        painter.rect_stroke(b, 0.8, box90_stroke, egui::StrokeKind::Inside);
    }
}

/// Draws a crisp isometric 3D folding cube icon for the "3D" top card.
pub fn draw_3d_card_icon(painter: &Painter, rect: Rect, col: Color32) {
    let c = rect.center();
    let rx = (rect.width() * 0.34).min(13.0);
    let ry = (rect.height() * 0.24).min(7.5);
    let h = (rect.height() * 0.44).min(13.0);

    let top_c = Pos2::new(c.x, c.y - h * 0.22);
    let p_top = Pos2::new(top_c.x, top_c.y - ry);
    let p_right = Pos2::new(top_c.x + rx, top_c.y);
    let p_front = Pos2::new(top_c.x, top_c.y + ry);
    let p_left = Pos2::new(top_c.x - rx, top_c.y);

    let b_right = Pos2::new(p_right.x, p_right.y + h);
    let b_front = Pos2::new(p_front.x, p_front.y + h);
    let b_left = Pos2::new(p_left.x, p_left.y + h);

    // Subtle shaded faces
    painter.add(egui::Shape::convex_polygon(
        vec![p_top, p_right, p_front, p_left],
        Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 68),
        Stroke::NONE,
    ));
    painter.add(egui::Shape::convex_polygon(
        vec![p_left, p_front, b_front, b_left],
        Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 38),
        Stroke::NONE,
    ));
    painter.add(egui::Shape::convex_polygon(
        vec![p_front, p_right, b_right, b_front],
        Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 22),
        Stroke::NONE,
    ));

    let s = Stroke::new(1.5_f32, col);
    for (a, b) in [
        (p_top, p_right),
        (p_right, p_front),
        (p_front, p_left),
        (p_left, p_top),
        (p_left, b_left),
        (p_front, b_front),
        (p_right, b_right),
        (b_left, b_front),
        (b_front, b_right),
    ] {
        painter.line_segment([a, b], s);
    }
}

/// Draws a crisp image + marker brush icon for the independent "Textura" card.
pub fn draw_texture_card_icon(painter: &Painter, rect: Rect, col: Color32) {
    let frame = rect.shrink2(EguiVec2::new(3.0, 2.0));
    painter.rect_filled(
        frame,
        3.0,
        Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 34),
    );
    painter.rect_stroke(frame, 3.0, Stroke::new(1.4_f32, col), egui::StrokeKind::Inside);

    // Mountain / graphic silhouette inside
    let p1 = Pos2::new(frame.min.x + 3.0, frame.max.y - 3.0);
    let p2 = Pos2::new(frame.min.x + frame.width() * 0.36, frame.min.y + frame.height() * 0.44);
    let p3 = Pos2::new(frame.min.x + frame.width() * 0.62, frame.max.y - 3.0);
    painter.add(egui::Shape::convex_polygon(
        vec![p1, p2, p3],
        Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 110),
        Stroke::NONE,
    ));

    // Sun / dot
    painter.circle_filled(
        Pos2::new(frame.max.x - frame.width() * 0.28, frame.min.y + frame.height() * 0.28),
        2.5,
        col,
    );

    // Marker stroke diagonal at bottom-right
    let m0 = Pos2::new(frame.center().x + 2.0, frame.max.y - 4.0);
    let m1 = Pos2::new(frame.max.x - 2.0, frame.center().y - 2.0);
    painter.line_segment([m0, m1], Stroke::new(2.6_f32, Color32::from_rgb(0xf5, 0x9e, 0x0b)));
}

/// Dimension sub-tool icon: Point-to-point (diagonal free measurement between two points).
pub fn draw_dim_p2p_icon(painter: &Painter, rect: Rect, col: Color32) {
    let c = rect.center();
    let r = (rect.width().min(rect.height()) * 0.40).max(5.0);
    let s = Stroke::new(1.5_f32, col);
    let thin = Stroke::new(1.1_f32, col);
    let a = Pos2::new(c.x - r * 0.85, c.y + r * 0.80);
    let b = Pos2::new(c.x + r * 0.85, c.y - r * 0.80);
    painter.line_segment([a, b], s);
    // Small perpendicular extension ticks
    let t = r * 0.30;
    painter.line_segment([Pos2::new(a.x - t, a.y - t), Pos2::new(a.x + t, a.y + t)], thin);
    painter.line_segment([Pos2::new(b.x - t, b.y - t), Pos2::new(b.x + t, b.y + t)], thin);
    painter.circle_filled(a, 2.1, col);
    painter.circle_filled(b, 2.1, col);
}

/// Dimension sub-tool icon: Horizontal X axis measurement.
pub fn draw_dim_x_icon(painter: &Painter, rect: Rect, col: Color32) {
    let c = rect.center();
    let r = (rect.width().min(rect.height()) * 0.42).max(5.0);
    let s = Stroke::new(1.5_f32, col);
    let thin = Stroke::new(1.2_f32, col);
    let y = c.y + r * 0.58;
    let x0 = c.x - r * 0.92;
    let x1 = c.x + r * 0.92;
    painter.line_segment([Pos2::new(x0, y), Pos2::new(x1, y)], s);
    // Left and right arrowheads
    let ah = r * 0.30;
    painter.line_segment([Pos2::new(x0, y), Pos2::new(x0 + ah, y - ah * 0.75)], thin);
    painter.line_segment([Pos2::new(x0, y), Pos2::new(x0 + ah, y + ah * 0.75)], thin);
    painter.line_segment([Pos2::new(x1, y), Pos2::new(x1 - ah, y - ah * 0.75)], thin);
    painter.line_segment([Pos2::new(x1, y), Pos2::new(x1 - ah, y + ah * 0.75)], thin);
    // Bold "X" above
    let font = egui::FontId::proportional((r * 1.25).clamp(9.0, 12.0));
    painter.text(
        Pos2::new(c.x, c.y - r * 0.28),
        egui::Align2::CENTER_CENTER,
        "X",
        font,
        col,
    );
}

/// Dimension sub-tool icon: Vertical Y axis measurement.
pub fn draw_dim_y_icon(painter: &Painter, rect: Rect, col: Color32) {
    let c = rect.center();
    let r = (rect.width().min(rect.height()) * 0.42).max(5.0);
    let s = Stroke::new(1.5_f32, col);
    let thin = Stroke::new(1.2_f32, col);
    let x = c.x - r * 0.52;
    let y0 = c.y - r * 0.92;
    let y1 = c.y + r * 0.92;
    painter.line_segment([Pos2::new(x, y0), Pos2::new(x, y1)], s);
    // Top and bottom arrowheads
    let ah = r * 0.30;
    painter.line_segment([Pos2::new(x, y0), Pos2::new(x - ah * 0.75, y0 + ah)], thin);
    painter.line_segment([Pos2::new(x, y0), Pos2::new(x + ah * 0.75, y0 + ah)], thin);
    painter.line_segment([Pos2::new(x, y1), Pos2::new(x - ah * 0.75, y1 - ah)], thin);
    painter.line_segment([Pos2::new(x, y1), Pos2::new(x + ah * 0.75, y1 - ah)], thin);
    // Bold "Y" to the right
    let font = egui::FontId::proportional((r * 1.25).clamp(9.0, 12.0));
    painter.text(
        Pos2::new(c.x + r * 0.36, c.y),
        egui::Align2::CENTER_CENTER,
        "Y",
        font,
        col,
    );
}

/// Dimension sub-tool icon: Multi-cotas (chain line crossing multiple parallel segments).
pub fn draw_dim_multi_icon(painter: &Painter, rect: Rect, col: Color32) {
    let c = rect.center();
    let r = (rect.width().min(rect.height()) * 0.42).max(5.0);
    let s = Stroke::new(1.5_f32, col);
    let thin = Stroke::new(1.15_f32, col);
    // Three parallel vertical lines
    for dx in [-r * 0.80, 0.0, r * 0.80] {
        painter.line_segment(
            [Pos2::new(c.x + dx, c.y - r * 0.82), Pos2::new(c.x + dx, c.y + r * 0.82)],
            thin,
        );
    }
    // Horizontal scan/dimension line crossing all three with intersection dots
    painter.line_segment(
        [Pos2::new(c.x - r * 0.95, c.y), Pos2::new(c.x + r * 0.95, c.y)],
        s,
    );
    for dx in [-r * 0.80, 0.0, r * 0.80] {
        painter.circle_filled(Pos2::new(c.x + dx, c.y), 1.9, col);
    }
}
