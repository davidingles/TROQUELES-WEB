use std::collections::HashMap;
use std::f64::consts::PI;

use crate::model::{BezierNode, BezierPath, Document, StrokeKind, Vec2};

// ============================================================================
// PROJECT SAVE / LOAD (.tv2.json)
// ============================================================================

pub fn normalize_project(doc: &mut Document) {
    // Normalize legacy default Cut (#009ee3) / Fold (#e5007d) explicit stroke_color to None
    // so loaded projects seamlessly adopt the updated standard palette.
    for s in &mut doc.segments {
        if (s.kind == StrokeKind::Cut && s.stroke_color == Some([0x00, 0x9e, 0xe3]))
            || (s.kind == StrokeKind::Fold && s.stroke_color == Some([0xe5, 0x00, 0x7d]))
        {
            s.stroke_color = None;
        }
    }
    for bp in &mut doc.bezier_paths {
        if (bp.kind == StrokeKind::Cut && bp.stroke_color == Some([0x00, 0x9e, 0xe3]))
            || (bp.kind == StrokeKind::Fold && bp.stroke_color == Some([0xe5, 0x00, 0x7d]))
        {
            bp.stroke_color = None;
        }
    }
    doc.mark_changed();
}

// ============================================================================
// EXPORT SVG 1:1 MILLIMETERS
// ============================================================================

pub fn export_svg_1to1(doc: &Document) -> String {
    if doc.segments.is_empty() {
        return r#"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="100mm" viewBox="0 0 100 100"></svg>"#
            .to_string();
    }

    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for s in &doc.segments {
        min_x = min_x.min(s.p1.x).min(s.p2.x);
        min_y = min_y.min(s.p1.y).min(s.p2.y);
        max_x = max_x.max(s.p1.x).max(s.p2.x);
        max_y = max_y.max(s.p1.y).max(s.p2.y);
    }

    let margin = 5.0;
    let w = (max_x - min_x + 2.0 * margin).max(1.0);
    let h = (max_y - min_y + 2.0 * margin).max(1.0);

    let mut out = String::with_capacity(doc.segments.len() * 96 + 512);
    out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    out.push_str(&format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w:.3}mm\" height=\"{h:.3}mm\" viewBox=\"0 0 {w:.3} {h:.3}\">\n"
    ));
    out.push_str("  <!-- Troqueles Vicente 2.0 — Escala 1:1 mm (1 unidad = 1 mm) -->\n");

    let circles = crate::geometry::detect_circles(doc);
    let mut circle_seg_ids = std::collections::HashSet::new();
    for c in &circles {
        for &sid in &c.seg_ids {
            circle_seg_ids.insert(sid);
        }
    }

    let curves = crate::geometry::intact_curves(doc, &circle_seg_ids);
    let export_curves = |out: &mut String, kind| {
        for path in doc.bezier_paths.iter().filter(|p| p.kind == kind && curves.contains_key(&p.id)) {
            let xy = |p: Vec2| format!("{:.5} {:.5}", p.x-min_x+margin, max_y-p.y+margin);
            let mut d = format!("M {}",xy(path.nodes[0].anchor));
            for (a,b) in path.nodes.iter().zip(path.nodes.iter().cycle().skip(1))
                .take(path.nodes.len() - usize::from(!path.closed)) {
                if a.handle_out.is_some() || b.handle_in.is_some() {
                    d.push_str(&format!(" C {} {} {}",xy(a.handle_out.unwrap_or(a.anchor)),
                        xy(b.handle_in.unwrap_or(b.anchor)),xy(b.anchor)));
                } else {
                    d.push_str(&format!(" L {}",xy(b.anchor)));
                }
            }
            if path.closed {d.push_str(" Z");}
            let [r,g,b] = path.stroke_color.unwrap_or(kind.default_rgb());
            out.push_str(&format!("    <path d=\"{d}\" stroke=\"#{r:02x}{g:02x}{b:02x}\"/>\n"));
        }
    };

    // Cut layer
    let [cr, cg, cb] = StrokeKind::Cut.default_rgb();
    out.push_str(&format!(
        "  <g id=\"CUT\" fill=\"none\" stroke=\"#{cr:02x}{cg:02x}{cb:02x}\" stroke-width=\"0.35\" stroke-linecap=\"round\">\n"
    ));
    for c in &circles {
        let first_seg = c.seg_ids.first().and_then(|id| doc.find_segment_index(*id)).map(|i| &doc.segments[i]);
        if first_seg.map_or(true, |s| s.kind == StrokeKind::Cut) {
            let cx = c.center.x - min_x + margin;
            let cy = max_y - c.center.y + margin;
            let r = c.radius;
            if let Some(Some([cr, cg, cb])) = first_seg.map(|s| s.stroke_color) {
                out.push_str(&format!(
                    "    <circle cx=\"{cx:.4}\" cy=\"{cy:.4}\" r=\"{r:.4}\" stroke=\"#{cr:02x}{cg:02x}{cb:02x}\"/>\n"
                ));
            } else {
                out.push_str(&format!(
                    "    <circle cx=\"{cx:.4}\" cy=\"{cy:.4}\" r=\"{r:.4}\"/>\n"
                ));
            }
        }
    }
    export_curves(&mut out, StrokeKind::Cut);
    for s in &doc.segments {
        if s.kind != StrokeKind::Cut || circle_seg_ids.contains(&s.id)
            || s.group_id.is_some_and(|id| curves.contains_key(&id)) {
            continue;
        }
        let x1 = s.p1.x - min_x + margin;
        let y1 = max_y - s.p1.y + margin;
        let x2 = s.p2.x - min_x + margin;
        let y2 = max_y - s.p2.y + margin;
        if let Some([r, g, b]) = s.stroke_color {
            out.push_str(&format!(
                "    <line x1=\"{x1:.4}\" y1=\"{y1:.4}\" x2=\"{x2:.4}\" y2=\"{y2:.4}\" stroke=\"#{r:02x}{g:02x}{b:02x}\"/>\n"
            ));
        } else {
            out.push_str(&format!(
                "    <line x1=\"{x1:.4}\" y1=\"{y1:.4}\" x2=\"{x2:.4}\" y2=\"{y2:.4}\"/>\n"
            ));
        }
    }
    out.push_str("  </g>\n");

    // Fold / Crease layer
    let [fr, fg, fb] = StrokeKind::Fold.default_rgb();
    out.push_str(&format!(
        "  <g id=\"CREASE\" fill=\"none\" stroke=\"#{fr:02x}{fg:02x}{fb:02x}\" stroke-width=\"0.35\" stroke-linecap=\"round\">\n"
    ));
    for c in &circles {
        let first_seg = c.seg_ids.first().and_then(|id| doc.find_segment_index(*id)).map(|i| &doc.segments[i]);
        if first_seg.map_or(false, |s| s.kind == StrokeKind::Fold) {
            let cx = c.center.x - min_x + margin;
            let cy = max_y - c.center.y + margin;
            let r = c.radius;
            out.push_str(&format!(
                "    <circle cx=\"{cx:.4}\" cy=\"{cy:.4}\" r=\"{r:.4}\"/>\n"
            ));
        }
    }
    export_curves(&mut out, StrokeKind::Fold);
    for s in &doc.segments {
        if s.kind != StrokeKind::Fold || circle_seg_ids.contains(&s.id)
            || s.group_id.is_some_and(|id| curves.contains_key(&id)) {
            continue;
        }
        let x1 = s.p1.x - min_x + margin;
        let y1 = max_y - s.p1.y + margin;
        let x2 = s.p2.x - min_x + margin;
        let y2 = max_y - s.p2.y + margin;
        out.push_str(&format!(
            "    <line x1=\"{x1:.4}\" y1=\"{y1:.4}\" x2=\"{x2:.4}\" y2=\"{y2:.4}\"/>\n"
        ));
    }
    out.push_str("  </g>\n");
    out.push_str("</svg>\n");
    out
}

/// Generates a print-ready HTML document embedding the exact 1:1 mm vector SVG (including user
/// dimensions/cotas) that automatically opens the native OS Print / Save-as-PDF dialog.
pub fn export_printable_html(doc: &Document) -> String {
    let mut svg = export_svg_1to1(doc);
    // Inject user dimensions (cotas) into the SVG right before </svg> if any exist
    if !doc.dimensions.is_empty() && !doc.segments.is_empty() {
        let mut min_x = f64::INFINITY;
        let mut max_y = f64::NEG_INFINITY;
        for s in &doc.segments {
            min_x = min_x.min(s.p1.x).min(s.p2.x);
            max_y = max_y.max(s.p1.y).max(s.p2.y);
        }
        let margin = 5.0;
        let mut dims_svg = String::from("  <g id=\"DIMENSIONS\" fill=\"none\" stroke-width=\"0.28\" font-family=\"Arial, sans-serif\" font-size=\"3.5\">\n");
        for d in &doc.dimensions {
            let (p1, p2) = d.line_endpoints();
            let x1 = p1.x - min_x + margin;
            let y1 = max_y - p1.y + margin;
            let x2 = p2.x - min_x + margin;
            let y2 = max_y - p2.y + margin;
            let [r, g, b] = d.color;
            let hex = format!("#{r:02x}{g:02x}{b:02x}");
            if d.offset.len() > 0.15 {
                let ax1 = d.p1.x - min_x + margin;
                let ay1 = max_y - d.p1.y + margin;
                let ax2 = d.p2.x - min_x + margin;
                let ay2 = max_y - d.p2.y + margin;
                dims_svg.push_str(&format!(
                    "    <line x1=\"{ax1:.3}\" y1=\"{ay1:.3}\" x2=\"{x1:.3}\" y2=\"{y1:.3}\" stroke=\"{hex}\" stroke-opacity=\"0.55\"/>\n"
                ));
                dims_svg.push_str(&format!(
                    "    <line x1=\"{ax2:.3}\" y1=\"{ay2:.3}\" x2=\"{x2:.3}\" y2=\"{y2:.3}\" stroke=\"{hex}\" stroke-opacity=\"0.55\"/>\n"
                ));
            }
            dims_svg.push_str(&format!(
                "    <line x1=\"{x1:.3}\" y1=\"{y1:.3}\" x2=\"{x2:.3}\" y2=\"{y2:.3}\" stroke=\"{hex}\"/>\n"
            ));
            let tp = d.text_pos.unwrap_or_else(|| p1.mid(p2));
            let tx = tp.x - min_x + margin;
            let ty = max_y - tp.y + margin - 1.2;
            dims_svg.push_str(&format!(
                "    <text x=\"{tx:.3}\" y=\"{ty:.3}\" fill=\"{hex}\" text-anchor=\"middle\">{}</text>\n",
                d.label
            ));
        }
        dims_svg.push_str("  </g>\n");
        if let Some(pos) = svg.rfind("</svg>") {
            svg.insert_str(pos, &dims_svg);
        }
    }

    let cut_mm = doc.total_cut_length_mm();
    let fold_mm = doc.total_fold_length_mm();
    format!(
        r#"<!DOCTYPE html>
<html lang="es">
<head>
<meta charset="utf-8"/>
<title>Imprimir — Troqueles Vicente 2.0</title>
<style>
  @page {{ margin: 8mm; }}
  body {{ margin: 0; padding: 16px; background: #ffffff; color: #0f172a; font-family: system-ui, -apple-system, sans-serif; }}
  .toolbar {{ display: flex; align-items: center; gap: 12px; margin-bottom: 14px; padding: 10px 14px; background: #0f172a; color: #e2e8f0; border-radius: 8px; }}
  .toolbar button {{ background: #0284c7; color: #fff; border: none; padding: 8px 16px; border-radius: 6px; font-weight: 700; cursor: pointer; font-size: 14px; }}
  .toolbar button:hover {{ background: #0369a1; }}
  .sheet {{ display: flex; justify-content: center; align-items: center; }}
  svg {{ max-width: 100%; height: auto; }}
  @media print {{
    body {{ padding: 0; }}
    .toolbar {{ display: none !important; }}
    svg {{ max-width: 100%; max-height: 100vh; }}
  }}
</style>
</head>
<body>
  <div class="toolbar">
    <button onclick="window.print()">Imprimir / Guardar PDF</button>
    <span>Troqueles Vicente 2.0 · Escala vectorial 1:1 mm · Corte: {cut_mm:.1} mm · Hendido: {fold_mm:.1} mm</span>
  </div>
  <div class="sheet">
{svg}
  </div>
  <script>window.addEventListener('load', () => setTimeout(() => window.print(), 180));</script>
</body>
</html>
"#
    )
}

// ============================================================================
// IMPORT SVG 1:1 MILLIMETERS
// ============================================================================

fn extract_attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let bytes = tag.as_bytes();
    let needle = name;
    let mut start = 0;
    while let Some(pos) = tag[start..].find(needle) {
        let abs = start + pos;
        let prev_ok = abs == 0
            || matches!(
                bytes[abs - 1],
                b' ' | b'\t' | b'\n' | b'\r' | b'<'
            );
        if prev_ok {
            let suffix = tag[abs + needle.len()..].trim_start();
            let Some(after) = suffix.strip_prefix('=').map(str::trim_start) else {
                start = abs + needle.len();
                continue;
            };
            let quote = after.chars().next()?;
            if quote == '"' || quote == '\'' {
                let rest = &after[1..];
                let end = rest.find(quote)?;
                return Some(&rest[..end]);
            }
        }
        start = abs + needle.len();
    }
    None
}

fn parse_length_mm(s: &str) -> Option<f64> {
    let s = s.trim();
    if let Some(v) = s.strip_suffix("mm") {
        v.trim().parse::<f64>().ok()
    } else if let Some(v) = s.strip_suffix("cm") {
        v.trim().parse::<f64>().ok().map(|x| x * 10.0)
    } else if let Some(v) = s.strip_suffix("in") {
        v.trim().parse::<f64>().ok().map(|x| x * 25.4)
    } else if let Some(v) = s.strip_suffix("pt") {
        v.trim().parse::<f64>().ok().map(|x| x * 25.4 / 72.0)
    } else if let Some(v) = s.strip_suffix("px") {
        v.trim().parse::<f64>().ok().map(|x| x * 25.4 / 96.0)
    } else {
        s.parse::<f64>().ok()
    }
}

fn parse_hex_color(s: &str) -> Option<[u8; 3]> {
    let hex = s.trim().strip_prefix('#')?;
    if !hex.is_ascii() {
        return None;
    }
    if hex.len() == 6 {
        let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
        let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
        let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
        Some([r, g, b])
    } else if hex.len() == 3 {
        let r = u8::from_str_radix(&hex[0..1], 16).ok()? * 17;
        let g = u8::from_str_radix(&hex[1..2], 16).ok()? * 17;
        let b = u8::from_str_radix(&hex[2..3], 16).ok()? * 17;
        Some([r, g, b])
    } else {
        None
    }
}

fn parse_css_color(raw: &str) -> Option<[u8; 3]> {
    let s = raw.trim().to_ascii_lowercase();
    if s.is_empty() || s == "none" || s == "transparent" {
        return None;
    }
    if s.starts_with('#') {
        return parse_hex_color(&s);
    }
    if let Some(inner) = s
        .strip_prefix("rgb(")
        .or_else(|| s.strip_prefix("rgba("))
        .and_then(|v| v.strip_suffix(')'))
    {
        let parts: Vec<&str> = inner.split(',').collect();
        if parts.len() >= 3 {
            let parse_chan = |part: &str| -> Option<u8> {
                let t = part.trim();
                if let Some(pct) = t.strip_suffix('%') {
                    let v = pct.trim().parse::<f64>().ok()?;
                    Some((v * 2.55).clamp(0.0, 255.0).round() as u8)
                } else {
                    let v = t.parse::<f64>().ok()?;
                    Some(v.clamp(0.0, 255.0).round() as u8)
                }
            };
            if let (Some(r), Some(g), Some(b)) = (parse_chan(parts[0]), parse_chan(parts[1]), parse_chan(parts[2])) {
                return Some([r, g, b]);
            }
        }
        let nums = parse_nums(inner);
        if nums.len() >= 3 {
            return Some([
                nums[0].clamp(0.0, 255.0).round() as u8,
                nums[1].clamp(0.0, 255.0).round() as u8,
                nums[2].clamp(0.0, 255.0).round() as u8,
            ]);
        }
    }
    match s.as_str() {
        "black" => Some([0x00, 0x00, 0x00]),
        "white" => Some([0xff, 0xff, 0xff]),
        "red" => Some(StrokeKind::Fold.default_rgb()),
        "green" => Some([0x22, 0xc5, 0x5e]),
        "lime" => Some([0x84, 0xcc, 0x16]),
        "blue" => Some(StrokeKind::Cut.default_rgb()),
        "cyan" | "aqua" => Some([0x06, 0xb6, 0xd4]),
        "magenta" | "fuchsia" => Some(StrokeKind::Fold.default_rgb()),
        "yellow" => Some([0xfa, 0xcc, 0x15]),
        "orange" => Some([0xf9, 0x73, 0x16]),
        "purple" => Some([0xa8, 0x55, 0xf7]),
        "gray" | "grey" => Some([0x94, 0xa3, 0xb8]),
        _ => None,
    }
}

#[derive(Clone, Debug, Default)]
struct CssClassStyle {
    stroke: Option<[u8; 3]>,
    is_dashed: bool,
}

fn strip_css_comments(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let mut rest = css;
    while let Some(start) = rest.find("/*") {
        out.push_str(&rest[..start]);
        if let Some(end) = rest[start + 2..].find("*/") {
            rest = &rest[start + 2 + end + 2..];
        } else {
            return out;
        }
    }
    out.push_str(rest);
    out
}

/// Parses all `<style>...</style>` blocks in an SVG into a map of CSS class name -> stroke style.
fn parse_svg_css_styles(svg_text: &str) -> HashMap<String, CssClassStyle> {
    let mut map: HashMap<String, CssClassStyle> = HashMap::new();
    let lower = svg_text.to_ascii_lowercase();
    let mut search = 0usize;
    while let Some(rel_start) = lower[search..].find("<style") {
        let open_pos = search + rel_start;
        let Some(gt_rel) = lower[open_pos..].find('>') else { break };
        let body_start = open_pos + gt_rel + 1;
        let Some(close_rel) = lower[body_start..].find("</style") else { break };
        let body_end = body_start + close_rel;
        search = body_end + 7;

        let raw_css = &svg_text[body_start..body_end];
        let raw_css = raw_css
            .trim()
            .strip_prefix("<![CDATA[")
            .and_then(|s| s.strip_suffix("]]>"))
            .unwrap_or(raw_css);
        let clean = strip_css_comments(raw_css);

        let mut cur = clean.as_str();
        while let Some(brace_open) = cur.find('{') {
            let selectors = &cur[..brace_open];
            let after_open = &cur[brace_open + 1..];
            let Some(brace_close) = after_open.find('}') else { break };
            let decls = &after_open[..brace_close];
            cur = &after_open[brace_close + 1..];

            let mut rule_stroke: Option<[u8; 3]> = None;
            let mut rule_dashed: Option<bool> = None;
            for decl in decls.split(';') {
                let mut parts = decl.splitn(2, ':');
                if let (Some(k), Some(v)) = (parts.next(), parts.next()) {
                    let key = k.trim().to_ascii_lowercase();
                    let val = v.trim();
                    if key == "stroke" {
                        if let Some(rgb) = parse_css_color(val) {
                            rule_stroke = Some(rgb);
                        }
                    } else if key == "stroke-dasharray" {
                        let lv = val.to_ascii_lowercase();
                        rule_dashed = Some(!lv.is_empty() && lv != "none" && lv != "0");
                    }
                }
            }
            if rule_stroke.is_none() && rule_dashed.is_none() {
                continue;
            }
            for sel in selectors.split(',') {
                let sel = sel.trim();
                // Extract `.classname` (supports `.st0`, `line.st0`, `g .st4`, etc.)
                if let Some(dot) = sel.rfind('.') {
                    let cls: String = sel[dot + 1..]
                        .chars()
                        .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
                        .collect();
                    if !cls.is_empty() {
                        let entry = map.entry(cls).or_default();
                        if let Some(rgb) = rule_stroke {
                            entry.stroke = Some(rgb);
                        }
                        if let Some(d) = rule_dashed {
                            entry.is_dashed = d;
                        }
                    }
                }
            }
        }
    }
    map
}

/// True if an RGB stroke color represents a Fold / Crease line (red, crimson, magenta, fuchsia).
fn is_fold_rgb([r, g, b]: [u8; 3]) -> bool {
    let is_red = r >= 160 && g <= 95 && b <= 95 && (r as i32 - g as i32) >= 85;
    let is_magenta = r >= 170 && g <= 90 && b >= 100;
    is_red || is_magenta
}

/// True if an RGB stroke color represents a Cut line (blue / CAD cut blue).
fn is_cut_blue_rgb([r, g, b]: [u8; 3]) -> bool {
    b >= 140 && r <= 70 && (b as i32 - r as i32) >= 90 && g <= 175
}

fn resolve_svg_stroke(
    tag: &str,
    inherited_color: Option<[u8; 3]>,
    inherited_fold: bool,
    css_classes: &HashMap<String, CssClassStyle>,
) -> (Option<[u8; 3]>, bool) {
    let mut own_color: Option<[u8; 3]> = None;
    let mut own_dashed = false;

    // 1. CSS classes (`class="st0 st4"`)
    if let Some(cls_attr) = extract_attr(tag, "class") {
        for cls in cls_attr.split_whitespace() {
            if let Some(st) = css_classes.get(cls) {
                if let Some(rgb) = st.stroke {
                    own_color = Some(rgb);
                }
                if st.is_dashed {
                    own_dashed = true;
                }
            }
        }
    }

    // 2. Direct XML presentation attributes (`stroke="..."`, `stroke-dasharray="..."`)
    if let Some(st) = extract_attr(tag, "stroke") {
        if let Some(rgb) = parse_css_color(st) {
            own_color = Some(rgb);
        }
    }
    if let Some(da) = extract_attr(tag, "stroke-dasharray") {
        let lv = da.trim().to_ascii_lowercase();
        if !lv.is_empty() && lv != "none" && lv != "0" {
            own_dashed = true;
        }
    }

    // 3. Inline `style="..."` (highest CSS specificity)
    if let Some(style) = extract_attr(tag, "style") {
        for decl in style.split(';') {
            let mut parts = decl.splitn(2, ':');
            if let (Some(k), Some(v)) = (parts.next(), parts.next()) {
                let key = k.trim().to_ascii_lowercase();
                if key == "stroke" {
                    if let Some(rgb) = parse_css_color(v) {
                        own_color = Some(rgb);
                    }
                } else if key == "stroke-dasharray" {
                    let lv = v.trim().to_ascii_lowercase();
                    own_dashed = !lv.is_empty() && lv != "none" && lv != "0";
                }
            }
        }
    }

    let resolved_color = own_color.or(inherited_color);

    // Priority: explicit stroke color on this element (red/magenta -> Fold, blue -> Cut),
    // then stroke-dasharray, then tag/layer name hints, then inherited group state.
    let is_fold = if own_dashed {
        true
    } else if let Some(rgb) = own_color {
        if is_fold_rgb(rgb) {
            true
        } else if is_cut_blue_rgb(rgb) {
            false
        } else {
            is_fold_hint(tag, inherited_fold)
        }
    } else if let Some(rgb) = resolved_color {
        if is_fold_rgb(rgb) {
            true
        } else if is_cut_blue_rgb(rgb) {
            false
        } else {
            is_fold_hint(tag, inherited_fold)
        }
    } else {
        is_fold_hint(tag, inherited_fold)
    };

    (resolved_color, is_fold)
}

#[derive(Clone, Copy, Debug)]
struct Affine2D {
    a: f64,
    b: f64,
    c: f64,
    d: f64,
    e: f64,
    f: f64,
}

impl Affine2D {
    const fn identity() -> Self {
        Self { a: 1.0, b: 0.0, c: 0.0, d: 1.0, e: 0.0, f: 0.0 }
    }

    fn mul(self, rhs: Self) -> Self {
        Self {
            a: self.a * rhs.a + self.c * rhs.b,
            b: self.b * rhs.a + self.d * rhs.b,
            c: self.a * rhs.c + self.c * rhs.d,
            d: self.b * rhs.c + self.d * rhs.d,
            e: self.a * rhs.e + self.c * rhs.f + self.e,
            f: self.b * rhs.e + self.d * rhs.f + self.f,
        }
    }

    fn apply(self, p: Vec2) -> Vec2 {
        Vec2::new(self.a * p.x + self.c * p.y + self.e, self.b * p.x + self.d * p.y + self.f)
    }
}

fn parse_svg_transform(tag: &str) -> Affine2D {
    let Some(attr) = extract_attr(tag, "transform") else {
        return Affine2D::identity();
    };
    let mut cur = Affine2D::identity();
    let mut rest = attr.trim();
    while let Some(open) = rest.find('(') {
        let name = rest[..open].trim().trim_start_matches(',').trim().to_ascii_lowercase();
        let after = &rest[open + 1..];
        let Some(close) = after.find(')') else { break };
        let args = parse_nums(&after[..close]);
        rest = &after[close + 1..];

        let op = match name.as_str() {
            "translate" if !args.is_empty() => Affine2D {
                a: 1.0,
                b: 0.0,
                c: 0.0,
                d: 1.0,
                e: args[0],
                f: args.get(1).copied().unwrap_or(0.0),
            },
            "scale" if !args.is_empty() => {
                let sx = args[0];
                let sy = args.get(1).copied().unwrap_or(sx);
                Affine2D { a: sx, b: 0.0, c: 0.0, d: sy, e: 0.0, f: 0.0 }
            }
            "rotate" if !args.is_empty() => {
                let rad = args[0].to_radians();
                let (s, c) = (rad.sin(), rad.cos());
                let rot = Affine2D { a: c, b: s, c: -s, d: c, e: 0.0, f: 0.0 };
                if args.len() >= 3 {
                    let (cx, cy) = (args[1], args[2]);
                    let t1 = Affine2D { a: 1.0, b: 0.0, c: 0.0, d: 1.0, e: cx, f: cy };
                    let t2 = Affine2D { a: 1.0, b: 0.0, c: 0.0, d: 1.0, e: -cx, f: -cy };
                    t1.mul(rot).mul(t2)
                } else {
                    rot
                }
            }
            "matrix" if args.len() >= 6 => Affine2D {
                a: args[0],
                b: args[1],
                c: args[2],
                d: args[3],
                e: args[4],
                f: args[5],
            },
            _ => Affine2D::identity(),
        };
        cur = cur.mul(op);
    }
    cur
}

fn is_fold_hint(tag: &str, group_fold: bool) -> bool {
    let lower = tag.to_ascii_lowercase();
    if lower.contains("crease")
        || lower.contains("fold")
        || lower.contains("hendido")
        || lower.contains("dobl")
        || lower.contains("score")
        || lower.contains("stroke-dasharray")
        || lower.contains("#e52222")
        || lower.contains("#ff0000")
        || lower.contains("#dc2626")
        || lower.contains("#ef4444")
        || lower.contains("stroke=\"red\"")
        || lower.contains("stroke:red")
        || lower.contains("stroke: red")
        || lower.contains("rgb(229,34,34)")
        || lower.contains("rgb(229, 34, 34)")
        || lower.contains("#e5007d")
        || lower.contains("#ff00ff")
        || lower.contains("#ec4899")
        || lower.contains("magenta")
        || lower.contains("#e6007e")
        || lower.contains("rgb(229,0,125)")
        || lower.contains("rgb(229, 0, 125)")
    {
        return true;
    }
    if lower.contains("#005cc5")
        || lower.contains("#009ee3")
        || lower.contains("#0000ff")
        || lower.contains("id=\"cut\"")
    {
        return false;
    }
    group_fold
}

fn parse_nums(s: &str) -> Vec<f64> {
    let mut out = Vec::new();
    let mut buf = String::new();
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let is_sign = (c == '-' || c == '+')
            && (buf.is_empty() || buf.ends_with('e') || buf.ends_with('E'));
        if c.is_ascii_digit() || c == '.' || c == 'e' || c == 'E' || is_sign {
            if c == '.' && buf.contains('.') {
                if let Ok(v) = buf.parse::<f64>() {
                    out.push(v);
                }
                buf.clear();
            }
            buf.push(c);
        } else if !buf.is_empty() {
            if let Ok(v) = buf.parse::<f64>() {
                out.push(v);
            }
            buf.clear();
            if c == '-' || c == '+' {
                buf.push(c);
            }
        }
        i += 1;
    }
    if !buf.is_empty() {
        if let Ok(v) = buf.parse::<f64>() {
            out.push(v);
        }
    }
    out
}

struct ParsedSvgSubpath {
    nodes: Vec<BezierNode>,
    closed: bool,
    has_curves: bool,
}

/// Convert an SVG endpoint arc into cubic spans of at most 90 degrees.
/// Work in unit-circle space so the same construction covers rotated ellipses.
fn append_svg_arc(nodes: &mut Vec<BezierNode>, end: Vec2, radii: Vec2, degrees: f64, large: bool, sweep: bool) {
    let Some(start) = nodes.last().map(|n| n.anchor) else { return };
    if start == end {
        return;
    }
    let (mut rx, mut ry) = (radii.x.abs(), radii.y.abs());
    if rx == 0.0 || ry == 0.0 {
        nodes.push(BezierNode { anchor: end, handle_in: None, handle_out: None });
        return;
    }
    let phi = degrees.to_radians();
    let half = ((start - end) * 0.5).rotate_around(Vec2::ZERO, -phi);
    let mut u = Vec2::new(half.x / rx, half.y / ry);
    let scale = u.len().max(1.0);
    rx *= scale;
    ry *= scale;
    u = u * (1.0 / scale);
    let side = if large == sweep { -1.0 } else { 1.0 };
    let offset = Vec2::new(u.y, -u.x) * (side * (1.0 / u.len_sq() - 1.0).max(0.0).sqrt());
    let transform = |p: Vec2| Vec2::new(rx * p.x, ry * p.y).rotate_around(Vec2::ZERO, phi);
    let center = start.mid(end) + transform(offset);
    let a = u - offset;
    let b = u * -1.0 - offset;
    let mut angle = a.y.atan2(a.x);
    let mut delta = a.cross(b).atan2(a.dot(b));
    if sweep && delta < 0.0 {
        delta += 2.0 * PI;
    } else if !sweep && delta > 0.0 {
        delta -= 2.0 * PI;
    }
    let spans = ((delta.abs() / (PI * 0.5)).ceil() as usize).clamp(1, 4);
    let step = delta / spans as f64;
    let k = (4.0 / 3.0) * (step / 4.0).tan();
    let tangent = |t: f64| transform(Vec2::new(-t.sin(), t.cos())) * k;
    for i in 1..=spans {
        if let Some(node) = nodes.last_mut() {
            node.handle_out = Some(node.anchor + tangent(angle));
        }
        angle += step;
        let anchor = if i == spans { end } else { center + transform(Vec2::new(angle.cos(), angle.sin())) };
        nodes.push(BezierNode { anchor, handle_in: Some(anchor - tangent(angle)), handle_out: None });
    }
}

fn parse_svg_path_subpaths(d: &str) -> Result<Vec<ParsedSvgSubpath>, String> {
    let mut subpaths: Vec<ParsedSvgSubpath> = Vec::new();
    let mut tokens: Vec<String> = Vec::new();
    let mut cur = String::new();
    for ch in d.chars() {
        if matches!(ch, 'e' | 'E') && !cur.is_empty() {
            cur.push(ch);
        } else if ch.is_ascii_alphabetic() {
            if !cur.is_empty() {
                tokens.push(std::mem::take(&mut cur));
            }
            tokens.push(ch.to_string());
        } else if ch == ',' || ch.is_whitespace() {
            if !cur.is_empty() {
                tokens.push(std::mem::take(&mut cur));
            }
        } else if (ch == '.' && cur.contains('.'))
            || ((ch == '-' || ch == '+') && !cur.is_empty() && !cur.ends_with(['e', 'E']))
        {
            tokens.push(std::mem::take(&mut cur));
            cur.push(ch);
        } else {
            cur.push(ch);
        }
    }
    if !cur.is_empty() {
        tokens.push(cur);
    }

    if tokens.iter().any(|t| !(t.len() == 1 && t.as_bytes()[0].is_ascii_alphabetic())
        && !t.parse::<f64>().is_ok_and(f64::is_finite)) {
        return Err("Coordenada no válida en el trazado SVG.".into());
    }
    let mut i = 0usize;
    let mut cmd = ' ';
    let mut prev_cmd = ' ';
    let mut pos = Vec2::ZERO;
    let mut start = Vec2::ZERO;
    let mut last_cubic_c2 = Vec2::ZERO;
    let mut last_quad_c = Vec2::ZERO;
    let mut cur_nodes: Vec<BezierNode> = Vec::new();
    let mut cur_has_curves = false;

    let flush_subpath = |subpaths: &mut Vec<ParsedSvgSubpath>,
                         nodes: &mut Vec<BezierNode>,
                         has_curves: &mut bool,
                         closed: bool| {
        if nodes.len() >= 2 {
            // If closed and last node duplicates the first anchor, merge its handle_in into node 0
            if closed && nodes.len() >= 3 && nodes.last().unwrap().anchor.dist(nodes[0].anchor) < 0.05 {
                let last_in = nodes.pop().unwrap().handle_in;
                if last_in.is_some() {
                    nodes[0].handle_in = last_in;
                }
            }
            subpaths.push(ParsedSvgSubpath {
                nodes: std::mem::take(nodes),
                closed,
                has_curves: *has_curves,
            });
        } else {
            nodes.clear();
        }
        *has_curves = false;
    };

    let next_f = |tokens: &[String], idx: &mut usize| -> Option<f64> {
        if *idx < tokens.len() {
            let v = tokens[*idx].parse::<f64>().ok()?;
            *idx += 1;
            Some(v)
        } else {
            None
        }
    };

    while i < tokens.len() {
        if tokens[i].len() == 1 && tokens[i].chars().next().unwrap().is_ascii_alphabetic() {
            cmd = tokens[i].chars().next().unwrap();
            i += 1;
            if cmd == 'Z' || cmd == 'z' {
                flush_subpath(&mut subpaths, &mut cur_nodes, &mut cur_has_curves, true);
                pos = start;
                prev_cmd = cmd;
                continue;
            }
        }
        match cmd {
            'M' | 'm' => {
                let (Some(x), Some(y)) = (next_f(&tokens, &mut i), next_f(&tokens, &mut i)) else {
                    return Err(format!("Faltan coordenadas para la orden SVG {cmd}."));
                };
                flush_subpath(&mut subpaths, &mut cur_nodes, &mut cur_has_curves, false);
                pos = if cmd == 'm' { pos + Vec2::new(x, y) } else { Vec2::new(x, y) };
                start = pos;
                cur_nodes.push(BezierNode {
                    anchor: pos,
                    handle_in: None,
                    handle_out: None,
                });
                prev_cmd = cmd;
                cmd = if cmd == 'm' { 'l' } else { 'L' };
            }
            'L' | 'l' => {
                let (Some(x), Some(y)) = (next_f(&tokens, &mut i), next_f(&tokens, &mut i)) else {
                    return Err(format!("Faltan coordenadas para la orden SVG {cmd}."));
                };
                let nxt = if cmd == 'l' { pos + Vec2::new(x, y) } else { Vec2::new(x, y) };
                if pos.dist(nxt) > 1e-4 {
                    cur_nodes.push(BezierNode {
                        anchor: nxt,
                        handle_in: None,
                        handle_out: None,
                    });
                }
                pos = nxt;
                prev_cmd = cmd;
            }
            'H' | 'h' => {
                let Some(x) = next_f(&tokens, &mut i) else { return Err(format!("Faltan coordenadas para la orden SVG {cmd}.")) };
                let nxt = if cmd == 'h' { Vec2::new(pos.x + x, pos.y) } else { Vec2::new(x, pos.y) };
                if pos.dist(nxt) > 1e-4 {
                    cur_nodes.push(BezierNode {
                        anchor: nxt,
                        handle_in: None,
                        handle_out: None,
                    });
                }
                pos = nxt;
                prev_cmd = cmd;
            }
            'V' | 'v' => {
                let Some(y) = next_f(&tokens, &mut i) else { return Err(format!("Faltan coordenadas para la orden SVG {cmd}.")) };
                let nxt = if cmd == 'v' { Vec2::new(pos.x, pos.y + y) } else { Vec2::new(pos.x, y) };
                if pos.dist(nxt) > 1e-4 {
                    cur_nodes.push(BezierNode {
                        anchor: nxt,
                        handle_in: None,
                        handle_out: None,
                    });
                }
                pos = nxt;
                prev_cmd = cmd;
            }
            'A' | 'a' => {
                let (Some(rx), Some(ry), Some(rotation), Some(large), Some(sweep), Some(x), Some(y)) = (
                    next_f(&tokens, &mut i), next_f(&tokens, &mut i), next_f(&tokens, &mut i),
                    next_f(&tokens, &mut i), next_f(&tokens, &mut i),
                    next_f(&tokens, &mut i), next_f(&tokens, &mut i),
                ) else { return Err("Arco SVG incompleto.".into()) };
                let end = if cmd == 'a' { pos + Vec2::new(x, y) } else { Vec2::new(x, y) };
                append_svg_arc(&mut cur_nodes, end, Vec2::new(rx, ry), rotation, large != 0.0, sweep != 0.0);
                cur_has_curves |= rx != 0.0 && ry != 0.0;
                pos = end;
                prev_cmd = cmd;
            }
            'C' | 'c' => {
                let (Some(x1), Some(y1), Some(x2), Some(y2), Some(x3), Some(y3)) = (
                    next_f(&tokens, &mut i),
                    next_f(&tokens, &mut i),
                    next_f(&tokens, &mut i),
                    next_f(&tokens, &mut i),
                    next_f(&tokens, &mut i),
                    next_f(&tokens, &mut i),
                ) else {
                    return Err(format!("Faltan coordenadas para la orden SVG {cmd}."));
                };
                let (c1, c2, p3) = if cmd == 'c' {
                    (pos + Vec2::new(x1, y1), pos + Vec2::new(x2, y2), pos + Vec2::new(x3, y3))
                } else {
                    (Vec2::new(x1, y1), Vec2::new(x2, y2), Vec2::new(x3, y3))
                };
                if let Some(prev) = cur_nodes.last_mut() {
                    prev.handle_out = Some(c1);
                }
                cur_nodes.push(BezierNode {
                    anchor: p3,
                    handle_in: Some(c2),
                    handle_out: None,
                });
                cur_has_curves = true;
                last_cubic_c2 = c2;
                pos = p3;
                prev_cmd = cmd;
            }
            'S' | 's' => {
                let (Some(x2), Some(y2), Some(x3), Some(y3)) = (
                    next_f(&tokens, &mut i),
                    next_f(&tokens, &mut i),
                    next_f(&tokens, &mut i),
                    next_f(&tokens, &mut i),
                ) else {
                    return Err(format!("Faltan coordenadas para la orden SVG {cmd}."));
                };
                let c1 = if matches!(prev_cmd, 'C' | 'c' | 'S' | 's') {
                    pos * 2.0 - last_cubic_c2
                } else {
                    pos
                };
                let (c2, p3) = if cmd == 's' {
                    (pos + Vec2::new(x2, y2), pos + Vec2::new(x3, y3))
                } else {
                    (Vec2::new(x2, y2), Vec2::new(x3, y3))
                };
                if let Some(prev) = cur_nodes.last_mut() {
                    prev.handle_out = Some(c1);
                }
                cur_nodes.push(BezierNode {
                    anchor: p3,
                    handle_in: Some(c2),
                    handle_out: None,
                });
                cur_has_curves = true;
                last_cubic_c2 = c2;
                pos = p3;
                prev_cmd = cmd;
            }
            'Q' | 'q' => {
                let (Some(x1), Some(y1), Some(x2), Some(y2)) = (
                    next_f(&tokens, &mut i),
                    next_f(&tokens, &mut i),
                    next_f(&tokens, &mut i),
                    next_f(&tokens, &mut i),
                ) else {
                    return Err(format!("Faltan coordenadas para la orden SVG {cmd}."));
                };
                let (q1, p2) = if cmd == 'q' {
                    (pos + Vec2::new(x1, y1), pos + Vec2::new(x2, y2))
                } else {
                    (Vec2::new(x1, y1), Vec2::new(x2, y2))
                };
                let c1 = pos + (q1 - pos) * (2.0 / 3.0);
                let c2 = p2 + (q1 - p2) * (2.0 / 3.0);
                if let Some(prev) = cur_nodes.last_mut() {
                    prev.handle_out = Some(c1);
                }
                cur_nodes.push(BezierNode {
                    anchor: p2,
                    handle_in: Some(c2),
                    handle_out: None,
                });
                cur_has_curves = true;
                last_quad_c = q1;
                pos = p2;
                prev_cmd = cmd;
            }
            'T' | 't' => {
                let (Some(x2), Some(y2)) = (next_f(&tokens, &mut i), next_f(&tokens, &mut i)) else {
                    return Err(format!("Faltan coordenadas para la orden SVG {cmd}."));
                };
                let q1 = if matches!(prev_cmd, 'Q' | 'q' | 'T' | 't') {
                    pos * 2.0 - last_quad_c
                } else {
                    pos
                };
                let p2 = if cmd == 't' { pos + Vec2::new(x2, y2) } else { Vec2::new(x2, y2) };
                let c1 = pos + (q1 - pos) * (2.0 / 3.0);
                let c2 = p2 + (q1 - p2) * (2.0 / 3.0);
                if let Some(prev) = cur_nodes.last_mut() {
                    prev.handle_out = Some(c1);
                }
                cur_nodes.push(BezierNode {
                    anchor: p2,
                    handle_in: Some(c2),
                    handle_out: None,
                });
                cur_has_curves = true;
                last_quad_c = q1;
                pos = p2;
                prev_cmd = cmd;
            }
            _ => return Err(format!("Orden de trazado SVG no válida: {cmd}.")),
        }
    }
    flush_subpath(&mut subpaths, &mut cur_nodes, &mut cur_has_curves, false);
    Ok(subpaths)
}

pub fn import_svg(svg_text: &str) -> Result<Document, String> {
    let mut doc = Document::new();
    let mut mm_per_unit = 1.0_f64;

    // Determine SVG scale to millimeters from <svg width="..." viewBox="...">
    if let Some(svg_start) = svg_text.find("<svg") {
        if let Some(rel_end) = svg_text[svg_start..].find('>') {
            let svg_tag = &svg_text[svg_start..svg_start + rel_end + 1];
            let width_mm = extract_attr(svg_tag, "width").and_then(parse_length_mm);
            let vb = extract_attr(svg_tag, "viewBox").map(parse_nums);
            if let (Some(w_mm), Some(vb_nums)) = (width_mm, vb) {
                if vb_nums.len() == 4 && vb_nums[2].abs() > 1e-6 {
                    mm_per_unit = w_mm / vb_nums[2];
                }
            }
        }
    }

    let css_classes = parse_svg_css_styles(svg_text);
    let mut raw_segs: Vec<(Vec2, Vec2, StrokeKind, Option<[u8; 3]>)> = Vec::new();
    let mut raw_beziers: Vec<(Vec<BezierNode>, bool, StrokeKind, Option<[u8; 3]>)> = Vec::new();
    let mut group_fold_stack: Vec<bool> = vec![false];
    let mut group_color_stack: Vec<Option<[u8; 3]>> = vec![None];
    let mut group_xf_stack: Vec<Affine2D> = vec![Affine2D::identity()];

    let mut pos = 0usize;
    while let Some(lt) = svg_text[pos..].find('<') {
        let tag_start = pos + lt;
        let Some(gt_rel) = svg_text[tag_start..].find('>') else { break };
        let tag_end = tag_start + gt_rel + 1;
        let tag = &svg_text[tag_start..tag_end];
        pos = tag_end;

        let trimmed = tag.trim();
        let trimmed_lower = trimmed.to_ascii_lowercase();
        if trimmed_lower.starts_with("<style") && !trimmed_lower.ends_with("/>") {
            if let Some(end_rel) = svg_text[pos..].to_ascii_lowercase().find("</style>") {
                pos += end_rel + 8;
            }
            continue;
        }
        if trimmed_lower.starts_with("</g") {
            if group_fold_stack.len() > 1 {
                group_fold_stack.pop();
            }
            if group_color_stack.len() > 1 {
                group_color_stack.pop();
            }
            if group_xf_stack.len() > 1 {
                group_xf_stack.pop();
            }
            continue;
        }
        if trimmed_lower.starts_with("<g")
            && (trimmed.len() == 2 || trimmed.as_bytes()[2].is_ascii_whitespace() || trimmed.as_bytes()[2] == b'>')
            && !trimmed.ends_with("/>")
        {
            let parent_fold = *group_fold_stack.last().unwrap_or(&false);
            let parent_col = *group_color_stack.last().unwrap_or(&None);
            let parent_xf = *group_xf_stack.last().unwrap_or(&Affine2D::identity());
            let (col, is_fold) = resolve_svg_stroke(trimmed, parent_col, parent_fold, &css_classes);
            group_fold_stack.push(is_fold);
            group_color_stack.push(col);
            group_xf_stack.push(parent_xf.mul(parse_svg_transform(trimmed)));
            continue;
        }

        let group_fold = *group_fold_stack.last().unwrap_or(&false);
        let group_col = *group_color_stack.last().unwrap_or(&None);
        let group_xf = *group_xf_stack.last().unwrap_or(&Affine2D::identity());
        let (raw_stroke_col, is_fold) = resolve_svg_stroke(trimmed, group_col, group_fold, &css_classes);
        let kind = if is_fold {
            StrokeKind::Fold
        } else {
            StrokeKind::Cut
        };
        let stroke_col = match (kind, raw_stroke_col) {
            (StrokeKind::Cut, Some(rgb))
                if rgb == StrokeKind::Cut.default_rgb()
                    || rgb == [0x00, 0x9e, 0xe3]
                    || is_cut_blue_rgb(rgb) =>
            {
                None
            }
            (StrokeKind::Fold, Some(rgb))
                if rgb == StrokeKind::Fold.default_rgb()
                    || rgb == [0xe5, 0x00, 0x7d]
                    || rgb == [0xff, 0x00, 0xff]
                    || is_fold_rgb(rgb) =>
            {
                None
            }
            (_, other) => other,
        };
        let xf = group_xf.mul(parse_svg_transform(trimmed));
        let to_mm = |p: Vec2| xf.apply(p) * mm_per_unit;

        if trimmed.starts_with("<line") {
            let x1 = extract_attr(trimmed, "x1").and_then(|s| s.trim().parse::<f64>().ok()).unwrap_or(0.0);
            let y1 = extract_attr(trimmed, "y1").and_then(|s| s.trim().parse::<f64>().ok()).unwrap_or(0.0);
            let x2 = extract_attr(trimmed, "x2").and_then(|s| s.trim().parse::<f64>().ok()).unwrap_or(0.0);
            let y2 = extract_attr(trimmed, "y2").and_then(|s| s.trim().parse::<f64>().ok()).unwrap_or(0.0);
            let p1 = to_mm(Vec2::new(x1, y1));
            let p2 = to_mm(Vec2::new(x2, y2));
            if p1.dist(p2) > 0.05 {
                raw_segs.push((p1, p2, kind, stroke_col));
            }
        } else if trimmed.starts_with("<rect") {
            let x = extract_attr(trimmed, "x").and_then(|s| s.trim().parse::<f64>().ok()).unwrap_or(0.0);
            let y = extract_attr(trimmed, "y").and_then(|s| s.trim().parse::<f64>().ok()).unwrap_or(0.0);
            let w = extract_attr(trimmed, "width").and_then(|s| s.trim().parse::<f64>().ok()).unwrap_or(0.0);
            let h = extract_attr(trimmed, "height").and_then(|s| s.trim().parse::<f64>().ok()).unwrap_or(0.0);
            let p0 = to_mm(Vec2::new(x, y));
            let p1 = to_mm(Vec2::new(x + w, y));
            let p2 = to_mm(Vec2::new(x + w, y + h));
            let p3 = to_mm(Vec2::new(x, y + h));
            if p0.dist(p1) > 0.05 && p1.dist(p2) > 0.05 {
                raw_segs.push((p0, p1, kind, stroke_col));
                raw_segs.push((p1, p2, kind, stroke_col));
                raw_segs.push((p2, p3, kind, stroke_col));
                raw_segs.push((p3, p0, kind, stroke_col));
            }
        } else if trimmed.starts_with("<polyline") || trimmed.starts_with("<polygon") {
            let closed = trimmed.starts_with("<polygon");
            if let Some(pts_str) = extract_attr(trimmed, "points") {
                let nums = parse_nums(pts_str);
                let pts: Vec<Vec2> = nums
                    .chunks_exact(2)
                    .map(|c| to_mm(Vec2::new(c[0], c[1])))
                    .collect();
                for w in pts.windows(2) {
                    if w[0].dist(w[1]) > 0.05 {
                        raw_segs.push((w[0], w[1], kind, stroke_col));
                    }
                }
                if closed && pts.len() >= 3 && pts[0].dist(*pts.last().unwrap()) > 0.05 {
                    raw_segs.push((*pts.last().unwrap(), pts[0], kind, stroke_col));
                }
            }
        } else if trimmed.starts_with("<circle") || trimmed.starts_with("<ellipse") {
            let cx = extract_attr(trimmed, "cx").and_then(|s| s.trim().parse::<f64>().ok()).unwrap_or(0.0);
            let cy = extract_attr(trimmed, "cy").and_then(|s| s.trim().parse::<f64>().ok()).unwrap_or(0.0);
            let radius = |name| extract_attr(trimmed, name).and_then(|s| s.trim().parse::<f64>().ok()).unwrap_or(0.0);
            let (rx, ry) = if trimmed.starts_with("<circle") {
                (radius("r"), radius("r"))
            } else {
                (radius("rx"), radius("ry"))
            };
            if rx > 0.0 && ry > 0.0 {
                let center = to_mm(Vec2::new(cx, cy));
                let r = center.dist(to_mm(Vec2::new(cx + rx, cy))).min(center.dist(to_mm(Vec2::new(cx, cy + ry))));
                let steps = crate::geometry::circle_steps(r, 48);
                for k in 0..steps {
                    let a0 = (k as f64) * 2.0 * PI / (steps as f64);
                    let a1 = ((k + 1) as f64) * 2.0 * PI / (steps as f64);
                    let p1 = to_mm(Vec2::new(cx + rx * a0.cos(), cy + ry * a0.sin()));
                    let p2 = to_mm(Vec2::new(cx + rx * a1.cos(), cy + ry * a1.sin()));
                    if p1.dist(p2) > 0.02 {
                        raw_segs.push((p1, p2, kind, stroke_col));
                    }
                }
            }
        } else if trimmed.starts_with("<path") {
            if let Some(d) = extract_attr(trimmed, "d") {
                for sp in parse_svg_path_subpaths(d)? {
                    if sp.has_curves {
                        let scaled_nodes: Vec<BezierNode> = sp
                            .nodes
                            .into_iter()
                            .map(|n| BezierNode {
                                anchor: to_mm(n.anchor),
                                handle_in: n.handle_in.map(to_mm),
                                handle_out: n.handle_out.map(to_mm),
                            })
                            .collect();
                        raw_beziers.push((scaled_nodes, sp.closed, kind, stroke_col));
                    } else {
                        let n = sp.nodes.len();
                        let spans = if sp.closed { n } else { n.saturating_sub(1) };
                        for k in 0..spans {
                            let p1 = to_mm(sp.nodes[k].anchor);
                            let p2 = to_mm(sp.nodes[(k + 1) % n].anchor);
                            if p1.dist(p2) > 0.05 {
                                raw_segs.push((p1, p2, kind, stroke_col));
                            }
                        }
                    }
                }
            }
        }
    }

    if raw_segs.is_empty() && raw_beziers.is_empty() {
        return Err("No se encontraron trazos vectoriales en el archivo SVG.".into());
    }

    let invalid = |p: Vec2| !p.x.is_finite() || !p.y.is_finite();
    if raw_segs.iter().any(|&(a, b, _, _)| invalid(a) || invalid(b))
        || raw_beziers.iter().any(|(nodes, ..)| nodes.iter().any(|n| {
            invalid(n.anchor) || n.handle_in.is_some_and(invalid) || n.handle_out.is_some_and(invalid)
        }))
    {
        return Err("El SVG contiene coordenadas fuera de rango.".into());
    }
    // Flip Y (SVG +Y down -> CAD +Y up) and center around (0, 0)
    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for &(a, b, _, _) in &raw_segs {
        min_x = min_x.min(a.x).min(b.x);
        max_x = max_x.max(a.x).max(b.x);
        min_y = min_y.min(a.y).min(b.y);
        max_y = max_y.max(a.y).max(b.y);
    }
    for (nodes, _, _, _) in &raw_beziers {
        for n in nodes {
            min_x = min_x.min(n.anchor.x);
            max_x = max_x.max(n.anchor.x);
            min_y = min_y.min(n.anchor.y);
            max_y = max_y.max(n.anchor.y);
        }
    }
    let cx = 0.5 * (min_x + max_x);
    let cy = 0.5 * (min_y + max_y);

    for (a, b, kind, stroke_col) in raw_segs {
        let p1 = Vec2::new(a.x - cx, -(a.y - cy));
        let p2 = Vec2::new(b.x - cx, -(b.y - cy));
        doc.add_segment(p1, p2, kind, stroke_col, None);
    }

    for (nodes, closed, kind, stroke_col) in raw_beziers {
        let flip = |p: Vec2| Vec2::new(p.x - cx, -(p.y - cy));
        let cad_nodes: Vec<BezierNode> = nodes
            .into_iter()
            .map(|n| BezierNode {
                anchor: flip(n.anchor),
                handle_in: n.handle_in.map(flip),
                handle_out: n.handle_out.map(flip),
            })
            .collect();
        let bp_id = doc.alloc_id();
        doc.bezier_paths.push(BezierPath {
            id: bp_id,
            kind,
            stroke_color: stroke_col,
            nodes: cad_nodes,
            closed,
        });
        crate::geometry::rebuild_bezier_segments(&mut doc, bp_id);
    }

    if doc.segments.is_empty() {
        return Err("El SVG no contiene trazos de longitud válida.".into());
    }
    Ok(doc)
}

// ============================================================================
// EXPORT DXF 1:1 MILLIMETERS (AC1009 / R12)
// ============================================================================

// AC1009 stores circular arcs exactly. Only convert cubic spans whose end
// tangents and handle lengths agree with the same circular construction.
fn dxf_arc(a: &BezierNode, b: &BezierNode) -> Option<(Vec2, f64, f64, f64)> {
    let t = a.handle_out? - a.anchor;
    let u = b.anchor - b.handle_in?;
    let normal = Vec2::new(-t.y,t.x).normalized()?;
    let chord = b.anchor - a.anchor;
    let denom = 2. * normal.dot(chord);
    if denom.abs() < 1e-8 {return None;}
    let center = a.anchor + normal * (chord.len_sq()/denom);
    let p = a.anchor-center;
    let q = b.anchor-center;
    let sweep = p.cross(q).atan2(p.dot(q));
    let k = 4./3.*(sweep/4.).tan();
    if (t-Vec2::new(-p.y,p.x)*k).len()>1e-6 || (u-Vec2::new(-q.y,q.x)*k).len()>1e-6 {
        return None;
    }
    let deg = |v:Vec2| v.y.atan2(v.x).to_degrees().rem_euclid(360.);
    let (start,end) = if sweep>0. {(deg(p),deg(q))} else {(deg(q),deg(p))};
    Some((center,p.len(),start,end))
}

pub fn export_dxf_1to1(doc: &Document) -> String {
    let mut out = String::with_capacity(doc.segments.len() * 110 + 600);
    // Header
    out.push_str("0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1009\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n");
    // Layer table (CUT = color 5 blue, CREASE = color 1 red)
    out.push_str(
        "0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLAYER\n70\n2\n\
         0\nLAYER\n2\nCUT\n70\n0\n62\n5\n6\nCONTINUOUS\n\
         0\nLAYER\n2\nCREASE\n70\n0\n62\n1\n6\nCONTINUOUS\n\
         0\nENDTAB\n0\nENDSEC\n",
    );
    // Entities
    out.push_str("0\nSECTION\n2\nENTITIES\n");
    let circles = crate::geometry::detect_circles(doc);
    let mut circle_seg_ids = std::collections::HashSet::new();
    for c in &circles {
        for &sid in &c.seg_ids {
            circle_seg_ids.insert(sid);
        }
        let kind = c
            .seg_ids
            .first()
            .and_then(|id| doc.find_segment_index(*id))
            .map(|i| doc.segments[i].kind)
            .unwrap_or(StrokeKind::Cut);
        let (layer, color) = match kind {
            StrokeKind::Cut => ("CUT", 5),
            StrokeKind::Fold => ("CREASE", 1),
        };
        out.push_str(&format!(
            "0\nCIRCLE\n8\n{layer}\n62\n{color}\n10\n{:.4}\n20\n{:.4}\n30\n0.0\n40\n{:.4}\n",
            c.center.x, c.center.y, c.radius
        ));
    }
    let mut curves = crate::geometry::intact_curves(doc,&circle_seg_ids);
    for path in &doc.bezier_paths {
        if !curves.contains_key(&path.id) {continue;}
        let spans: Option<Vec<_>> = path.nodes.windows(2).map(|p|dxf_arc(&p[0],&p[1])).collect();
        let Some(spans) = spans.filter(|_|!path.closed) else {
            curves.remove(&path.id);
            continue;
        };
        let (layer,color) = if path.kind == StrokeKind::Cut {("CUT",5)} else {("CREASE",1)};
        for (center,r,start,end) in spans {
            out.push_str(&format!(
                "0\nARC\n8\n{layer}\n62\n{color}\n10\n{:.6}\n20\n{:.6}\n30\n0.0\n40\n{r:.6}\n50\n{start:.8}\n51\n{end:.8}\n",
                center.x,center.y
            ));
        }
    }
    for s in &doc.segments {
        if circle_seg_ids.contains(&s.id) || s.group_id.is_some_and(|id|curves.contains_key(&id)) {
            continue;
        }
        let (layer, color) = match s.kind {
            StrokeKind::Cut => ("CUT", 5),
            StrokeKind::Fold => ("CREASE", 1),
        };
        out.push_str(&format!(
            "0\nLINE\n8\n{layer}\n62\n{color}\n10\n{:.4}\n20\n{:.4}\n30\n0.0\n11\n{:.4}\n21\n{:.4}\n31\n0.0\n",
            s.p1.x, s.p1.y, s.p2.x, s.p2.y
        ));
    }
    out.push_str("0\nENDSEC\n0\nEOF\n");
    out
}

// ============================================================================
// IMPORT DXF 1:1 MILLIMETERS
// ============================================================================

pub mod dwg;

// The drawing graph needs samples, but the editable curve keeps its own
// handles. Derivatives from opposite quadrants also work for rotated ellipses.
fn preserve_arc(doc: &mut Document, first:usize, start:f64, sweep:f64, point:impl Fn(f64)->Vec2) {
    use std::f64::consts::{FRAC_PI_2,TAU};
    if first==doc.segments.len() || sweep<=0. || sweep>=TAU-1e-8 {return;}
    let id=doc.alloc_id();
    for s in &mut doc.segments[first..] {s.group_id=Some(id);}
    let n=(sweep/FRAC_PI_2).ceil() as usize;
    let step=sweep/n as f64;
    let nodes=(0..=n).map(|i|{
        let t=start+step*i as f64;
        let anchor=point(t);
        let tangent=(point(t+FRAC_PI_2)-point(t-FRAC_PI_2))*(2./3.*(step/4.).tan());
        BezierNode{anchor,handle_in:(i>0).then_some(anchor-tangent),handle_out:(i<n).then_some(anchor+tangent)}
    }).collect();
    let sample=&doc.segments[first];
    doc.bezier_paths.push(BezierPath{id,kind:sample.kind,stroke_color:sample.stroke_color,nodes,closed:false});
}

fn dxf_kind(layer: &str, color: i32, linetype: &str) -> StrokeKind {
    let l = layer.to_ascii_lowercase();
    let lt = linetype.to_ascii_lowercase();
    if l.contains("crease")
        || l.contains("fold")
        || l.contains("hendido")
        || l.contains("dobl")
        || l.contains("score")
        || color == 1
        || color == 6
        || lt.contains("dash")
        || lt.contains("hidden")
    {
        StrokeKind::Fold
    } else {
        StrokeKind::Cut
    }
}

fn dxf_unit_scale(pairs: &[(i32, &str)]) -> Result<f64, String> {
    let code = pairs.windows(2).find_map(|p| match p {
        [(9, "$INSUNITS"), (70, unit)] => Some(*unit),
        _ => None,
    });
    cad_unit_scale(code)
}

fn cad_unit_scale(code: Option<&str>) -> Result<f64, String> {
    match code {
        None | Some("0" | "4") => Ok(1.0), // Legacy files without a unit use mm.
        Some("1") => Ok(25.4),
        Some("2") => Ok(304.8),
        Some("3") => Ok(1_609_344.0),
        Some("5") => Ok(10.0),
        Some("6") => Ok(1000.0),
        Some("7") => Ok(1_000_000.0),
        Some("8") => Ok(0.0000254),
        Some("9") => Ok(0.0254),
        Some("10") => Ok(914.4),
        Some("11") => Ok(1e-7),
        Some("12") => Ok(1e-6),
        Some("13") => Ok(0.001),
        Some("14") => Ok(100.0),
        Some("15") => Ok(10_000.0),
        Some("16") => Ok(100_000.0),
        Some(unit) => Err(format!("Unidad CAD no admitida ($INSUNITS = {unit}).")),
    }
}

// A bulge belongs to the starting vertex of a span, including the closing span.
// Its signed value is tan(sweep/4). Sample with at most 5 degrees per chord.
fn add_dxf_polyline(doc: &mut Document, pts: &[(Vec2, f64)], closed: bool, kind: StrokeKind) {
    if pts.len() < 2 {
        return;
    }
    let count = if closed { pts.len() } else { pts.len() - 1 };
    for i in 0..count {
        let (a, bulge) = pts[i];
        let b = pts[(i + 1) % pts.len()].0;
        if bulge.abs() < 1e-10 || a == b {
            doc.add_segment(a, b, kind, None, None);
            continue;
        }
        let chord = b - a;
        let center = a.mid(b) + Vec2::new(-chord.y, chord.x) * (0.25 * (1.0 / bulge - bulge));
        let sweep = 4.0 * bulge.atan();
        let max_steps = ((sweep.abs() * a.dist(center) / 0.052).floor() as usize).max(1);
        let steps = ((sweep.abs().to_degrees() / 5.0).ceil() as usize).clamp(1, max_steps);
        let mut start = a;
        for k in 1..=steps {
            let end = if k == steps { b } else { a.rotate_around(center, sweep * k as f64 / steps as f64) };
            doc.add_segment(start, end, kind, None, None);
            start = end;
        }
    }
}

pub fn import_dxf(dxf_text: &str) -> Result<Document, String> {
    let lines: Vec<&str> = dxf_text.lines().map(|l| l.trim()).collect();
    let mut pairs: Vec<(i32, &str)> = Vec::with_capacity(lines.len() / 2);
    let mut i = 0;
    while i + 1 < lines.len() {
        if let Ok(code) = lines[i].parse::<i32>() {
            pairs.push((code, lines[i + 1]));
            i += 2;
        } else {
            i += 1;
        }
    }

    let mut doc = Document::new();
    let scale = dxf_unit_scale(&pairs)?;
    let number = |s: &str, factor: f64| {
        s.parse::<f64>().ok().map(|v| v * factor).filter(|v| v.is_finite())
            .ok_or_else(|| format!("Valor numérico no válido en el DXF: {s}"))
    };
    let mut in_entities = false;
    let mut idx = 0usize;

    while idx < pairs.len() {
        let (code, val) = pairs[idx];
        if code == 0 && val == "SECTION" {
            if idx + 1 < pairs.len() && pairs[idx + 1].0 == 2 && pairs[idx + 1].1 == "ENTITIES" {
                in_entities = true;
                idx += 2;
                continue;
            }
        }
        if code == 0 && val == "ENDSEC" {
            in_entities = false;
            idx += 1;
            continue;
        }
        if !in_entities {
            idx += 1;
            continue;
        }

        if code == 0 {
            let entity = val;
            idx += 1;
            let mut layer = "";
            let mut linetype = "";
            let mut color = 0i32;

            match entity {
                "LINE" => {
                    let (mut x1, mut y1, mut x2, mut y2) = (0.0, 0.0, 0.0, 0.0);
                    while idx < pairs.len() && pairs[idx].0 != 0 {
                        let (c, v) = pairs[idx];
                        match c {
                            8 => layer = v,
                            6 => linetype = v,
                            62 => color = v.parse().unwrap_or(0),
                            10 => x1 = number(v, scale)?,
                            20 => y1 = number(v, scale)?,
                            11 => x2 = number(v, scale)?,
                            21 => y2 = number(v, scale)?,
                            _ => {}
                        }
                        idx += 1;
                    }
                    let p1 = Vec2::new(x1, y1);
                    let p2 = Vec2::new(x2, y2);
                    if p1.dist(p2) > 0.05 {
                        doc.add_segment(p1, p2, dxf_kind(layer, color, linetype), None, None);
                    }
                }
                "LWPOLYLINE" | "POLYLINE" => {
                    let mut pts: Vec<(Vec2, f64)> = Vec::new();
                    let mut flags = 0i32;
                    let mut pending = None;
                    while idx < pairs.len() && pairs[idx].0 != 0 {
                        let (c, v) = pairs[idx];
                        match c {
                            8 => layer = v,
                            6 => linetype = v,
                            62 => color = v.parse().unwrap_or(0),
                            70 => flags = v.parse().unwrap_or(0),
                            10 if entity == "LWPOLYLINE" => pending = Some(number(v, scale)?),
                            20 if entity == "LWPOLYLINE" => {
                                let x = pending.take().ok_or("Vértice DXF sin coordenada X.")?;
                                pts.push((Vec2::new(x, number(v, scale)?), 0.0));
                            }
                            42 => {
                                if let Some(last) = pts.last_mut() {
                                    last.1 = number(v, 1.0)?;
                                }
                            }
                            _ => {}
                        }
                        idx += 1;
                    }
                    if pending.is_some() {
                        return Err("Vértice DXF sin coordenada Y.".into());
                    }
                    if entity == "POLYLINE" {
                        while pairs.get(idx) == Some(&(0, "VERTEX")) {
                            idx += 1;
                            let (mut x, mut y, mut bulge) = (0.0, 0.0, 0.0);
                            while idx < pairs.len() && pairs[idx].0 != 0 {
                                let (code, value) = pairs[idx];
                                match code {
                                    10 => x = number(value, scale)?,
                                    20 => y = number(value, scale)?,
                                    42 => bulge = number(value, 1.0)?,
                                    _ => {}
                                }
                                idx += 1;
                            }
                            pts.push((Vec2::new(x, y), bulge));
                        }
                    }
                    add_dxf_polyline(&mut doc, &pts, flags & 1 != 0, dxf_kind(layer, color, linetype));
                }
                "CIRCLE" => {
                    let (mut cx, mut cy, mut r) = (0.0, 0.0, 0.0);
                    while idx < pairs.len() && pairs[idx].0 != 0 {
                        let (c, v) = pairs[idx];
                        match c {
                            8 => layer = v,
                            6 => linetype = v,
                            62 => color = v.parse().unwrap_or(0),
                            10 => cx = number(v, scale)?,
                            20 => cy = number(v, scale)?,
                            40 => r = number(v, scale)?,
                            _ => {}
                        }
                        idx += 1;
                    }
                    if r > 0.05 {
                        let kind = dxf_kind(layer, color, linetype);
                        let steps = crate::geometry::circle_steps(r, 48);
                        for k in 0..steps {
                            let a0 = (k as f64) * 2.0 * PI / (steps as f64);
                            let a1 = ((k + 1) as f64) * 2.0 * PI / (steps as f64);
                            doc.add_segment(
                                Vec2::new(cx + r * a0.cos(), cy + r * a0.sin()),
                                Vec2::new(cx + r * a1.cos(), cy + r * a1.sin()),
                                kind,
                                None,
                                None,
                            );
                        }
                    }
                }
                "ARC" => {
                    let (mut cx, mut cy, mut r, mut a0_deg, mut a1_deg) =
                        (0.0_f64, 0.0_f64, 0.0_f64, 0.0_f64, 0.0_f64);
                    while idx < pairs.len() && pairs[idx].0 != 0 {
                        let (c, v) = pairs[idx];
                        match c {
                            8 => layer = v,
                            6 => linetype = v,
                            62 => color = v.parse().unwrap_or(0),
                            10 => cx = number(v, scale)?,
                            20 => cy = number(v, scale)?,
                            40 => r = number(v, scale)?,
                            50 => a0_deg = number(v, 1.0)?,
                            51 => a1_deg = number(v, 1.0)?,
                            _ => {}
                        }
                        idx += 1;
                    }
                    if r > 0.05 {
                        let kind = dxf_kind(layer, color, linetype);
                        let mut sweep = a1_deg - a0_deg;
                        if sweep <= 0.0 {
                            sweep += 360.0;
                        }
                        let max_steps =
                            ((sweep.to_radians() * r / 0.10).floor() as usize).max(1);
                        let steps = ((sweep / 7.5).ceil() as usize).clamp(1, 64).min(max_steps);
                        let first = doc.segments.len();
                        for k in 0..steps {
                            let t0 = (a0_deg + sweep * (k as f64 / steps as f64)).to_radians();
                            let t1 = (a0_deg + sweep * ((k + 1) as f64 / steps as f64)).to_radians();
                            doc.add_segment(
                                Vec2::new(cx + r * t0.cos(), cy + r * t0.sin()),
                                Vec2::new(cx + r * t1.cos(), cy + r * t1.sin()),
                                kind,
                                None,
                                None,
                            );
                        }
                        preserve_arc(&mut doc, first, a0_deg.to_radians(), sweep.to_radians(),
                            |t| Vec2::new(cx+r*t.cos(),cy+r*t.sin()));
                    }
                }
                _ => {
                    while idx < pairs.len() && pairs[idx].0 != 0 {
                        idx += 1;
                    }
                }
            }
        } else {
            idx += 1;
        }
    }

    if doc.segments.is_empty() {
        return Err("No se encontraron entidades vectoriales en el archivo DXF.".into());
    }

    Ok(doc)
}

// ============================================================================
// EXPORT VECTOR PDF 1.4 (1:1 SCALE OR FIT A4 FOLIO, DARKENED PRINT LINES)
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PdfPageMode {
    Scale1to1,
    FitA4,
}

/// Darkens a stroke RGB color for crisp high-contrast printing/viewing on white PDF paper.
fn darken_rgb_for_pdf(rgb: [u8; 3]) -> (f64, f64, f64) {
    // Near-white strokes become dark slate on white PDF paper
    if rgb[0] > 230 && rgb[1] > 230 && rgb[2] > 230 {
        return (0.08, 0.11, 0.16);
    }
    // Deepen standard Cut blue (#005cc5) and Fold red (#e52222) and all other strokes for crisp print contrast
    let f = 0.68_f64;
    (
        (rgb[0] as f64 / 255.0) * f,
        (rgb[1] as f64 / 255.0) * f,
        (rgb[2] as f64 / 255.0) * f,
    )
}

/// Escapes a Rust string into a PDF literal string using WinAnsiEncoding (Windows-1252).
fn pdf_escape_winansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '(' => out.push_str("\\("),
            ')' => out.push_str("\\)"),
            ' '..='~' => out.push(c),
            // Latin-1 supplement (U+00A0..=U+00FF) maps 1:1 to WinAnsiEncoding
            '\u{00A0}'..='\u{00FF}' => {
                let b = c as u32;
                out.push_str(&format!("\\{:03o}", b));
            }
            // Common Unicode symbols mapped to WinAnsi / ASCII equivalents
            '€' => out.push_str("\\200"),
            '–' | '—' => out.push('-'),
            '•' => out.push_str("\\225"),
            _ => out.push('?'),
        }
    }
    out
}

/// Appends a solid filled triangle arrowhead pointing to `(tip_x, tip_y)` from unit direction `(ux, uy)`
/// (where `u` points FROM tip BACKWARDS along the shaft).
fn pdf_push_arrowhead(
    stream: &mut String,
    tip_x: f64,
    tip_y: f64,
    ux: f64,
    uy: f64,
    arrow_len_pt: f64,
    arrow_half_w_pt: f64,
) {
    let bx = tip_x + ux * arrow_len_pt;
    let by = tip_y + uy * arrow_len_pt;
    let px = -uy * arrow_half_w_pt;
    let py = ux * arrow_half_w_pt;
    let x1 = bx + px;
    let y1 = by + py;
    let x2 = bx - px;
    let y2 = by - py;
    stream.push_str(&format!(
        "{tip_x:.3} {tip_y:.3} m {x1:.3} {y1:.3} l {x2:.3} {y2:.3} l h f\n"
    ));
}

/// Generates a clean native PDF 1.4 vector file from `doc`:
/// - `PdfPageMode::Scale1to1`: exact millimeter dimensions (1:1 scale) + 10 mm margin.
/// - `PdfPageMode::FitA4`: fits proportionally centered on a vertical A4 folio (210 × 297 mm).
/// - All lines (Cut and Fold) are continuous solid lines matching the 2D canvas.
/// - Includes user dimensions (`doc.dimensions`) and visible automatic dimensions (`dims_mode`).
pub fn export_pdf_bytes(
    doc: &Document,
    mode: PdfPageMode,
    planar: Option<&crate::planar::PlanarGraph>,
    dims_mode: crate::renderer_2d::DimsMode,
) -> Result<Vec<u8>, String> {
    export_pdf_bytes_with_notes(doc, mode, planar, dims_mode, &[])
}

pub fn export_pdf_bytes_with_notes(
    doc: &Document,
    mode: PdfPageMode,
    planar: Option<&crate::planar::PlanarGraph>,
    dims_mode: crate::renderer_2d::DimsMode,
    paint_items: &[crate::renderer_2d::PaintItem],
) -> Result<Vec<u8>, String> {

    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for s in &doc.segments {
        min_x = min_x.min(s.p1.x).min(s.p2.x);
        max_x = max_x.max(s.p1.x).max(s.p2.x);
        min_y = min_y.min(s.p1.y).min(s.p2.y);
        max_y = max_y.max(s.p1.y).max(s.p2.y);
    }
    for t in &doc.texts {
        min_x = min_x.min(t.pos.x);
        max_x = max_x.max(t.pos.x);
        min_y = min_y.min(t.pos.y);
        max_y = max_y.max(t.pos.y);
    }

    let base_w = if min_x.is_finite() { (max_x - min_x).max(1.0) } else { 100.0 };
    let base_h = if min_y.is_finite() { (max_y - min_y).max(1.0) } else { 100.0 };
    let ext_mm = (base_w.max(base_h) * 0.045).clamp(8.0, 22.0);

    // Collect visible automatic dimensions (exact same rules as the 2D canvas)
    let auto_dims = if let Some(pg) = planar {
        crate::renderer_2d::collect_visible_auto_dims(pg, dims_mode, ext_mm)
    } else {
        Vec::new()
    };

    if doc.segments.is_empty() && doc.texts.is_empty() && paint_items.is_empty()
        && doc.dimensions.is_empty() && auto_dims.is_empty() {
        return Err("El lienzo está vacío. No hay trazos para exportar a PDF.".into());
    }
    // Expand bounding box to include all visible manual & automatic dimensions
    let mut include_pt = |p: Vec2| {
        min_x = min_x.min(p.x);
        max_x = max_x.max(p.x);
        min_y = min_y.min(p.y);
        max_y = max_y.max(p.y);
    };
    for d in &doc.dimensions {
        match d.kind {
            crate::model::DimensionKind::Angle {
                vertex,
                start_angle,
                sweep_angle,
                arc_radius,
            } => {
                include_pt(vertex);
                for k in 0..=8 {
                    let a = start_angle + sweep_angle * (k as f64) / 8.0;
                    include_pt(Vec2::new(
                        vertex.x + a.cos() * arc_radius,
                        vertex.y + a.sin() * arc_radius,
                    ));
                }
                if let Some(tp) = d.text_pos {
                    include_pt(tp);
                }
            }
            _ => {
                include_pt(d.p1);
                include_pt(d.p2);
                let (e1, e2) = d.line_endpoints();
                include_pt(e1);
                include_pt(e2);
                if let Some(tp) = d.text_pos {
                    include_pt(tp);
                }
            }
        }
    }
    for ad in &auto_dims {
        include_pt(ad.p1);
        include_pt(ad.p2);
        if let Some(e1) = ad.ext1 {
            include_pt(e1);
        }
        if let Some(e2) = ad.ext2 {
            include_pt(e2);
        }
        if ad.is_overall {
            // Reserve a little room for the overall label text next to the dimension line
            if ad.is_vertical {
                include_pt(Vec2::new(ad.p1.x + ext_mm * 0.65, ad.p1.y));
            } else {
                include_pt(Vec2::new(ad.p1.x, ad.p1.y - ext_mm * 0.35));
            }
        }
    }

    for item in paint_items {
        if item.layer.hidden { continue; }
        let (a, b) = item.world_aabb();
        include_pt(a);
        include_pt(b);
    }

    if !min_x.is_finite() {
        min_x = 0.0;
        max_x = 100.0;
        min_y = 0.0;
        max_y = 100.0;
    }

    let design_w = (max_x - min_x).max(1.0);
    let design_h = (max_y - min_y).max(1.0);
    let pt_per_mm = 72.0 / 25.4;

    let (page_w_mm, page_h_mm, scale, off_x_mm, off_y_mm) = match mode {
        PdfPageMode::Scale1to1 => {
            let margin = 10.0;
            let pw = design_w + 2.0 * margin;
            let ph = design_h + 2.0 * margin;
            (pw, ph, 1.0, margin - min_x, margin - min_y)
        }
        PdfPageMode::FitA4 => {
            // Standard vertical A4 folio: 210 x 297 mm (always portrait)
            let (pw, ph): (f64, f64) = (210.0, 297.0);
            let margin = 12.0;
            let avail_w = (pw - 2.0 * margin).max(10.0);
            let avail_h = (ph - 2.0 * margin).max(10.0);
            let s = (avail_w / design_w).min(avail_h / design_h);
            let drawn_w = design_w * s;
            let drawn_h = design_h * s;
            let ox = (pw - drawn_w) * 0.5 - min_x * s;
            let oy = (ph - drawn_h) * 0.5 - min_y * s;
            (pw, ph, s, ox, oy)
        }
    };

    let page_w_pt = page_w_mm * pt_per_mm;
    let page_h_pt = page_h_mm * pt_per_mm;
    let to_pt = |p: Vec2| -> (f64, f64) {
        (
            (p.x * scale + off_x_mm) * pt_per_mm,
            (p.y * scale + off_y_mm) * pt_per_mm,
        )
    };

    // Build PDF content stream (PDF coordinate system is already +X right, +Y up — exact match to CAD!)
    let mut stream = String::with_capacity(doc.segments.len() * 64 + paint_items.len() * 96 + 1024);
    stream.push_str("1 J 1 j [] 0 d\n"); // round caps/joins, ALWAYS continuous solid lines

    // 0. Canvas Paint Annotations / Notes (drawn underneath dieline vectors so dieline stays crisp on top!)
    for item in paint_items {
        if item.layer.hidden { continue; }
        let r = item.rgba[0] as f64 / 255.0;
        let g = item.rgba[1] as f64 / 255.0;
        let b = item.rgba[2] as f64 / 255.0;
        stream.push_str(&format!("{r:.3} {g:.3} {b:.3} RG {r:.3} {g:.3} {b:.3} rg\n"));
        match &item.kind {
            crate::renderer_2d::PaintItemKind::Stroke { pts, radius_mm, erase } => {
                if *erase || pts.is_empty() {
                    continue;
                }
                let lw = (*radius_mm * 2.0 * scale * pt_per_mm).clamp(0.6, 40.0);
                stream.push_str(&format!("{lw:.2} w\n"));
                let (x0, y0) = to_pt(item.unrot_to_world(pts[0]));
                stream.push_str(&format!("{x0:.3} {y0:.3} m "));
                if pts.len() == 1 {
                    stream.push_str(&format!("{:.3} {y0:.3} l S\n", x0 + 0.2));
                } else {
                    for &pt in &pts[1..] {
                        let (x, y) = to_pt(item.unrot_to_world(pt));
                        stream.push_str(&format!("{x:.3} {y:.3} l "));
                    }
                    stream.push_str("S\n");
                }
            }
            crate::renderer_2d::PaintItemKind::Oval { p1, p2, stroke_mm, filled } => {
                let c = Vec2::new(0.5 * (p1.x + p2.x), 0.5 * (p1.y + p2.y));
                let rx = 0.5 * (p2.x - p1.x).abs();
                let ry = 0.5 * (p2.y - p1.y).abs();
                let lw = (*stroke_mm * scale * pt_per_mm).clamp(0.6, 40.0);
                stream.push_str(&format!("{lw:.2} w\n"));
                for k in 0..48 {
                    let a = (k as f64) * std::f64::consts::TAU / 48.0;
                    let (x, y) = to_pt(item.unrot_to_world(Vec2::new(c.x + a.cos() * rx, c.y + a.sin() * ry)));
                    if k == 0 {
                        stream.push_str(&format!("{x:.3} {y:.3} m "));
                    } else {
                        stream.push_str(&format!("{x:.3} {y:.3} l "));
                    }
                }
                stream.push_str(if *filled { "h f\n" } else { "h S\n" });
            }
            crate::renderer_2d::PaintItemKind::Rect { p1, p2, stroke_mm, filled } => {
                let x0 = p1.x.min(p2.x);
                let x1 = p1.x.max(p2.x);
                let y0 = p1.y.min(p2.y);
                let y1 = p1.y.max(p2.y);
                let lw = (*stroke_mm * scale * pt_per_mm).clamp(0.6, 40.0);
                stream.push_str(&format!("{lw:.2} w\n"));
                let pts = [
                    Vec2::new(x0, y1),
                    Vec2::new(x1, y1),
                    Vec2::new(x1, y0),
                    Vec2::new(x0, y0),
                ];
                for (k, pt) in pts.iter().enumerate() {
                    let (x, y) = to_pt(item.unrot_to_world(*pt));
                    if k == 0 {
                        stream.push_str(&format!("{x:.3} {y:.3} m "));
                    } else {
                        stream.push_str(&format!("{x:.3} {y:.3} l "));
                    }
                }
                stream.push_str(if *filled { "h f\n" } else { "h S\n" });
            }
            crate::renderer_2d::PaintItemKind::Arrow { p1, p2, stroke_mm } => {
                let wp1 = item.unrot_to_world(*p1);
                let wp2 = item.unrot_to_world(*p2);
                let lw = (*stroke_mm * scale * pt_per_mm).clamp(0.7, 40.0);
                stream.push_str(&format!("{lw:.2} w\n"));
                let (x1, y1) = to_pt(wp1);
                let (x2, y2) = to_pt(wp2);
                stream.push_str(&format!("{x1:.3} {y1:.3} m {x2:.3} {y2:.3} l S\n"));
                let dir = wp2 - wp1;
                let len = dir.len();
                if len > 1e-3 {
                    let u = Vec2::new(dir.x / len, dir.y / len);
                    let perp = Vec2::new(-u.y, u.x);
                    let head_len = (stroke_mm * 3.6).clamp(8.0, len * 0.45);
                    let head_w = head_len * 0.52;
                    let base = Vec2::new(wp2.x - u.x * head_len, wp2.y - u.y * head_len);
                    let (lx, ly) = to_pt(Vec2::new(base.x + perp.x * head_w, base.y + perp.y * head_w));
                    let (rx, ry) = to_pt(Vec2::new(base.x - perp.x * head_w, base.y - perp.y * head_w));
                    stream.push_str(&format!("{x2:.3} {y2:.3} m {lx:.3} {ly:.3} l S {x2:.3} {y2:.3} m {rx:.3} {ry:.3} l S\n"));
                }
            }
            crate::renderer_2d::PaintItemKind::Text { pos, text, height_mm } => {
                if !text.trim().is_empty() {
                    let f_pt = (*height_mm * scale * pt_per_mm).clamp(5.0, 144.0);
                    let (tx, ty) = to_pt(item.unrot_to_world(*pos));
                    let esc = pdf_escape_winansi(text);
                    if item.rotation_deg.abs() < 0.25 {
                        stream.push_str(&format!(
                            "BT /F1 {f_pt:.2} Tf {tx:.3} {:.3} Td ({esc}) Tj ET\n",
                            ty - f_pt * 0.35
                        ));
                    } else {
                        let (s, c) = item.rotation_deg.to_radians().sin_cos();
                        stream.push_str(&format!(
                            "BT /F1 {f_pt:.2} Tf {c:.4} {s:.4} {:.4} {c:.4} {tx:.3} {ty:.3} Tm ({esc}) Tj ET\n",
                            -s
                        ));
                    }
                }
            }
        }
    }

    // 1. Visible Dimensions (drawn underneath cut/fold lines, matching the 2D canvas)
    let dim_font_pt = match mode {
        PdfPageMode::Scale1to1 => 8.5_f64,
        PdfPageMode::FitA4 => 7.0_f64,
    };
    let dim_arrow_len = dim_font_pt * 0.72;
    let dim_arrow_hw = dim_font_pt * 0.24;

    if !doc.dimensions.is_empty() || !auto_dims.is_empty() {
        stream.push_str("0.55 w\n");

        // 1a. Manual / user dimensions (`doc.dimensions`)
        for d in &doc.dimensions {
            let (r, g, b) = darken_rgb_for_pdf(d.color);
            let f_pt = (dim_font_pt * (d.text_scale as f64).clamp(0.4, 3.0)).clamp(4.5, 36.0);
            let a_len = dim_arrow_len * (d.arrow_scale as f64).clamp(0.4, 3.0);
            let a_hw = dim_arrow_hw * (d.arrow_scale as f64).clamp(0.4, 3.0);
            stream.push_str(&format!("{r:.3} {g:.3} {b:.3} RG {r:.3} {g:.3} {b:.3} rg\n"));

            match d.kind {
                crate::model::DimensionKind::Angle {
                    vertex,
                    start_angle,
                    sweep_angle,
                    arc_radius,
                } => {
                    let steps = 28usize;
                    let mut first = true;
                    for k in 0..=steps {
                        let a = start_angle + sweep_angle * (k as f64) / (steps as f64);
                        let (ax, ay) = to_pt(Vec2::new(
                            vertex.x + a.cos() * arc_radius,
                            vertex.y + a.sin() * arc_radius,
                        ));
                        if first {
                            stream.push_str(&format!("{ax:.3} {ay:.3} m "));
                            first = false;
                        } else {
                            stream.push_str(&format!("{ax:.3} {ay:.3} l "));
                        }
                    }
                    stream.push_str("S\n");
                    let tp = d.text_pos.unwrap_or_else(|| d.line_midpoint());
                    let (tx, ty) = to_pt(tp);
                    let esc = pdf_escape_winansi(&d.label);
                    let est_w = d.label.chars().count() as f64 * f_pt * 0.52;
                    stream.push_str(&format!(
                        "BT /F1 {f_pt:.2} Tf {:.3} {:.3} Td ({esc}) Tj ET\n",
                        tx - est_w * 0.5,
                        ty - f_pt * 0.32
                    ));
                }
                crate::model::DimensionKind::Radius | crate::model::DimensionKind::Diameter => {
                    let (p1, p2) = d.line_endpoints();
                    let (x1, y1) = to_pt(p1);
                    let (x2, y2) = to_pt(p2);
                    stream.push_str(&format!("{x1:.3} {y1:.3} m {x2:.3} {y2:.3} l S\n"));
                    let dx = x2 - x1;
                    let dy = y2 - y1;
                    let len = dx.hypot(dy);
                    if len > a_len * 1.5 {
                        let ux = dx / len;
                        let uy = dy / len;
                        pdf_push_arrowhead(&mut stream, x2, y2, -ux, -uy, a_len, a_hw);
                        if matches!(d.kind, crate::model::DimensionKind::Diameter) && len > a_len * 2.4 {
                            pdf_push_arrowhead(&mut stream, x1, y1, ux, uy, a_len, a_hw);
                        }
                    }
                    let tp = d.text_pos.unwrap_or_else(|| p1.mid(p2));
                    let (tx, ty) = to_pt(tp);
                    let esc = pdf_escape_winansi(&d.label);
                    let est_w = d.label.chars().count() as f64 * f_pt * 0.52;
                    stream.push_str(&format!(
                        "BT /F1 {f_pt:.2} Tf {:.3} {:.3} Td ({esc}) Tj ET\n",
                        tx - est_w * 0.5,
                        ty + f_pt * 0.35
                    ));
                }
                crate::model::DimensionKind::Linear => {
                    let (p1, p2) = d.line_endpoints();
                    let (x1, y1) = to_pt(p1);
                    let (x2, y2) = to_pt(p2);
                    if d.offset.len() > 0.15 {
                        let (ax1, ay1) = to_pt(d.p1);
                        let (ax2, ay2) = to_pt(d.p2);
                        stream.push_str(&format!(
                            "{ax1:.3} {ay1:.3} m {x1:.3} {y1:.3} l S {ax2:.3} {ay2:.3} m {x2:.3} {y2:.3} l S\n"
                        ));
                    }
                    stream.push_str(&format!("{x1:.3} {y1:.3} m {x2:.3} {y2:.3} l S\n"));
                    let dx = x2 - x1;
                    let dy = y2 - y1;
                    let len = dx.hypot(dy);
                    if len > a_len * 2.2 {
                        let ux = dx / len;
                        let uy = dy / len;
                        pdf_push_arrowhead(&mut stream, x1, y1, ux, uy, a_len, a_hw);
                        pdf_push_arrowhead(&mut stream, x2, y2, -ux, -uy, a_len, a_hw);
                    }
                    let tp = d.text_pos.unwrap_or_else(|| p1.mid(p2));
                    let (tx, ty) = to_pt(tp);
                    let esc = pdf_escape_winansi(&d.label);
                    let est_w = d.label.chars().count() as f64 * f_pt * 0.52;
                    let is_vert = dy.abs() > dx.abs();
                    let (lx, ly) = if is_vert {
                        (tx + 2.5, ty - f_pt * 0.32)
                    } else {
                        (tx - est_w * 0.5, ty + 2.5)
                    };
                    stream.push_str(&format!(
                        "BT /F1 {f_pt:.2} Tf {lx:.3} {ly:.3} Td ({esc}) Tj ET\n"
                    ));
                }
            }
        }

        // 1b. Automatic dimensions (`Principales` / `Todas`)
        if !auto_dims.is_empty() {
            let (r, g, b) = darken_rgb_for_pdf([0x22, 0xc5, 0x5e]);
            stream.push_str(&format!("{r:.3} {g:.3} {b:.3} RG {r:.3} {g:.3} {b:.3} rg\n"));
            for ad in &auto_dims {
                let (x1, y1) = to_pt(ad.p1);
                let (x2, y2) = to_pt(ad.p2);
                if let Some(e1) = ad.ext1 {
                    let (ex1, ey1) = to_pt(e1);
                    stream.push_str(&format!("{ex1:.3} {ey1:.3} m {x1:.3} {y1:.3} l S\n"));
                }
                if let Some(e2) = ad.ext2 {
                    let (ex2, ey2) = to_pt(e2);
                    stream.push_str(&format!("{ex2:.3} {ey2:.3} m {x2:.3} {y2:.3} l S\n"));
                }
                stream.push_str(&format!("{x1:.3} {y1:.3} m {x2:.3} {y2:.3} l S\n"));
                let dx = x2 - x1;
                let dy = y2 - y1;
                let len = dx.hypot(dy);
                if len > dim_arrow_len * 2.2 {
                    let ux = dx / len;
                    let uy = dy / len;
                    pdf_push_arrowhead(&mut stream, x1, y1, ux, uy, dim_arrow_len, dim_arrow_hw);
                    pdf_push_arrowhead(&mut stream, x2, y2, -ux, -uy, dim_arrow_len, dim_arrow_hw);
                }
                let mx = (x1 + x2) * 0.5;
                let my = (y1 + y2) * 0.5;
                let esc = pdf_escape_winansi(&ad.label);
                let est_w = ad.label.chars().count() as f64 * dim_font_pt * 0.52;
                let (lx, ly) = if ad.is_vertical {
                    (mx + 2.5, my - dim_font_pt * 0.32)
                } else {
                    (mx - est_w * 0.5, my + 2.5)
                };
                stream.push_str(&format!(
                    "BT /F1 {dim_font_pt:.2} Tf {lx:.3} {ly:.3} Td ({esc}) Tj ET\n"
                ));
            }
        }
    }

    // 2. Cut & Fold Segments — ALWAYS continuous solid lines (no dots or dashes!)
    for s in &doc.segments {
        let w = if s.stroke_color == Some(crate::palletize::PALLET_WOOD_RGB) {
            "1.80"
        } else {
            "0.90"
        };
        let (r, g, b) = darken_rgb_for_pdf(s.effective_rgb());
        let (x1, y1) = to_pt(s.p1);
        let (x2, y2) = to_pt(s.p2);
        stream.push_str(&format!(
            "{w} w {r:.3} {g:.3} {b:.3} RG {x1:.3} {y1:.3} m {x2:.3} {y2:.3} l S\n"
        ));
    }

    // 3. Text items using built-in Helvetica font with WinAnsiEncoding
    if !doc.texts.is_empty() {
        for t in &doc.texts {
            let (r, g, b) = darken_rgb_for_pdf(t.color);
            let (tx, ty) = to_pt(t.pos);
            let font_pt = ((t.size_mm as f64) * scale * pt_per_mm).clamp(5.0, 200.0);
            let escaped = pdf_escape_winansi(&t.content);
            stream.push_str(&format!(
                "BT {r:.3} {g:.3} {b:.3} rg /F1 {font_pt:.2} Tf {tx:.3} {ty:.3} Td ({escaped}) Tj ET\n"
            ));
        }
    }

    let stream_bytes = stream.as_bytes();

    // Assemble PDF 1.4 objects with exact xref byte offsets
    let mut pdf: Vec<u8> = Vec::with_capacity(stream_bytes.len() + 1024);
    pdf.extend_from_slice(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");

    let mut offsets: Vec<usize> = Vec::with_capacity(6);
    offsets.push(0); // obj 0 free entry

    // 1: Catalog
    offsets.push(pdf.len());
    pdf.extend_from_slice(b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n");

    // 2: Pages
    offsets.push(pdf.len());
    pdf.extend_from_slice(b"2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n");

    // 3: Page
    offsets.push(pdf.len());
    let page_obj = format!(
        "3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {page_w_pt:.3} {page_h_pt:.3}] /Resources << /Font << /F1 5 0 R >> >> /Contents 4 0 R >>\nendobj\n"
    );
    pdf.extend_from_slice(page_obj.as_bytes());

    // 4: Content Stream
    offsets.push(pdf.len());
    let stream_hdr = format!("4 0 obj\n<< /Length {} >>\nstream\n", stream_bytes.len());
    pdf.extend_from_slice(stream_hdr.as_bytes());
    pdf.extend_from_slice(stream_bytes);
    pdf.extend_from_slice(b"\nendstream\nendobj\n");

    // 5: Standard Helvetica Font with WinAnsiEncoding (supports °, Ø, accents, etc.)
    offsets.push(pdf.len());
    pdf.extend_from_slice(
        b"5 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>\nendobj\n",
    );

    // XRef table
    let xref_offset = pdf.len();
    let xref_hdr = format!("xref\n0 {}\n0000000000 65535 f \n", offsets.len());
    pdf.extend_from_slice(xref_hdr.as_bytes());
    for &off in &offsets[1..] {
        let entry = format!("{off:010} 00000 n \n");
        pdf.extend_from_slice(entry.as_bytes());
    }

    let trailer = format!(
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_offset}\n%%EOF\n",
        offsets.len()
    );
    pdf.extend_from_slice(trailer.as_bytes());

    Ok(pdf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn svg_rotated_ellipse_with_compact_numbers_and_relative_arc() {
        let doc = import_svg(r#"<svg><path d = "M.5.5 a20 10 90 0 1 0 40"/></svg>"#).unwrap();
        let nodes = &doc.bezier_paths[0].nodes;
        assert!((nodes[0].anchor.dist(nodes.last().unwrap().anchor) - 40.0).abs() < 1e-6);
        assert!((doc.total_cut_length_mm() - 48.442).abs() < 0.1);
        assert!(import_svg(r#"<svg><path d="M0 0 L 10 10 A 20"/></svg>"#).is_err());
    }

    #[test]
    fn dxf_closing_bulge_and_metric_scaling() {
        let input = "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n5\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n0\nLWPOLYLINE\n8\nCREASE\n70\n1\n10\n0\n20\n0\n10\n2\n20\n0\n42\n-1\n0\nENDSEC";
        let doc = import_dxf(input).unwrap();
        assert!((doc.total_fold_length_mm() - (20.0 + PI * 10.0)).abs() < 0.1);
        assert_eq!(doc.segments.last().unwrap().p2, Vec2::ZERO);
    }

    #[test]
    fn svg_scientific_notation_and_arc() {
        let doc = import_svg(r#"<svg><path d="M1e1 0 H3E+1 a10 10 0 0 1 20 0 h20"/></svg>"#).unwrap();
        let expected = 40.0 + PI * 10.0;
        assert!((doc.total_cut_length_mm() - expected).abs() < 0.1);
    }

    #[test]
    fn dxf_units_and_bulges() {
        for entity in [
            "LWPOLYLINE\n10\n0\n20\n0\n42\n1\n10\n2\n20\n0",
            "POLYLINE\n0\nVERTEX\n10\n0\n20\n0\n42\n1\n0\nVERTEX\n10\n2\n20\n0\n0\nSEQEND",
        ] {
            let text = format!("0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n1\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n0\n{entity}\n0\nENDSEC\n0\nEOF\n");
            let doc = import_dxf(&text).unwrap();
            assert!((doc.total_cut_length_mm() - PI * 25.4).abs() < 0.1);
            assert!(doc.segments.iter().any(|s| s.p2.y < -25.3));
        }
    }

    #[test]
    fn invalid_cad_coordinates_are_rejected() {
        assert!(import_svg(r#"<svg><line x2="Infinity"/></svg>"#).is_err());
        assert!(import_dxf("0\nSECTION\n2\nENTITIES\n0\nLINE\n10\nNaN\n11\n10\n0\nENDSEC").is_err());
        assert_eq!(parse_hex_color("#éa"), None);
    }

    #[test]
    fn test_svg_roundtrip_1to1_mm() {
        let mut doc = Document::new();
        doc.add_segment(Vec2::new(0.0, 0.0), Vec2::new(120.0, 0.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(120.0, 0.0), Vec2::new(120.0, 80.0), StrokeKind::Fold, None, None);
        let svg = export_svg_1to1(&doc);
        assert!(svg.contains("mm\""));
        let imported = import_svg(&svg).expect("SVG import should succeed");
        assert_eq!(imported.segments.len(), 2);
        assert!((imported.total_cut_length_mm() - 120.0).abs() < 0.05);
        assert!((imported.total_fold_length_mm() - 80.0).abs() < 0.05);
    }

    #[test]
    fn test_dxf_roundtrip_1to1_mm() {
        let mut doc = Document::new();
        doc.add_segment(Vec2::new(10.0, 20.0), Vec2::new(110.0, 20.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(110.0, 20.0), Vec2::new(110.0, 70.0), StrokeKind::Fold, None, None);
        let dxf = export_dxf_1to1(&doc);
        let imported = import_dxf(&dxf).expect("DXF import should succeed");
        assert_eq!(imported.segments.len(), 2);
        assert!((imported.total_cut_length_mm() - 100.0).abs() < 0.05);
        assert!((imported.total_fold_length_mm() - 50.0).abs() < 0.05);
    }

    #[test]
    fn test_pdf_export_scale_1to1_and_fit_a4() {
        let mut doc = Document::new();
        doc.add_segment(Vec2::new(0.0, 0.0), Vec2::new(300.0, 0.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(0.0, 0.0), Vec2::new(0.0, 150.0), StrokeKind::Fold, None, None);

        let pdf_scale = export_pdf_bytes(&doc, PdfPageMode::Scale1to1, None, crate::renderer_2d::DimsMode::Hidden)
            .expect("PDF 1:1 should succeed");
        let s1 = String::from_utf8_lossy(&pdf_scale);
        assert!(s1.starts_with("%PDF-1.4"));
        assert!(s1.contains("%%EOF"));
        // Fold lines must be continuous solid lines (never dashed!)
        assert!(!s1.contains("[5 3]"), "PDF must not contain dashed fold lines");
        // 300 + 20 = 320 mm = 907.087 pt
        assert!(s1.contains("907.087"));

        let pdf_a4 = export_pdf_bytes(&doc, PdfPageMode::FitA4, None, crate::renderer_2d::DimsMode::Hidden)
            .expect("PDF A4 should succeed");
        let s2 = String::from_utf8_lossy(&pdf_a4);
        assert!(s2.starts_with("%PDF-1.4"));
        // Portrait A4 folio: 210 x 297 mm = 595.276 x 841.890 pt
        assert!(s2.contains("595.276 841.890"));

        // Verify visible dimensions are printed in PDF
        let planar = crate::planar::build_planar_graph(&doc, None);
        let pdf_with_dims = export_pdf_bytes(
            &doc,
            PdfPageMode::FitA4,
            Some(&planar),
            crate::renderer_2d::DimsMode::Todas,
        )
        .expect("PDF with dims should succeed");
        let s3 = String::from_utf8_lossy(&pdf_with_dims);
        assert!(s3.contains("(300.0 mm)"), "PDF should include overall width dimension when visible");
        assert!(s3.contains("(150.0 mm)"), "PDF should include overall height dimension when visible");
    }

    #[test]
    fn test_dieboard_ignored_in_overall_dims_and_principales_hides_global() {
        let mut doc = Document::new();
        // Two adjacent closed panels: BASE (150 x 120) and side (100 x 120) -> total cut+fold = 250 x 120
        doc.add_segment(Vec2::new(0.0, 0.0), Vec2::new(150.0, 0.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(150.0, 0.0), Vec2::new(250.0, 0.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(250.0, 0.0), Vec2::new(250.0, 120.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(250.0, 120.0), Vec2::new(150.0, 120.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(150.0, 120.0), Vec2::new(0.0, 120.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(0.0, 120.0), Vec2::new(0.0, 0.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(150.0, 0.0), Vec2::new(150.0, 120.0), StrokeKind::Fold, None, None);

        // Add wooden dieboard around it (adds 40/40/60/15 mm margins)
        crate::geometry::add_dieboard_template(&mut doc, &crate::geometry::DieboardParams::default(), None)
            .expect("Dieboard should be added");

        let planar = crate::planar::build_planar_graph(&doc, None);
        let (bmin, bmax) = planar.bbox.expect("Planar bbox should exist");
        assert!((bmax.x - bmin.x - 250.0).abs() < 0.2, "Global width must ignore wooden dieboard");
        assert!((bmax.y - bmin.y - 120.0).abs() < 0.2, "Global height must ignore wooden dieboard");

        // Principales must NOT contain any overall/global dimensions
        let princ = crate::renderer_2d::collect_visible_auto_dims(
            &planar,
            crate::renderer_2d::DimsMode::Principales,
            12.0,
        );
        assert!(princ.iter().all(|d| !d.is_overall), "Principales must not show global dimensions");
        assert_eq!(princ.len(), 3, "Principales should show width, height, and adjacent panel width");

        // Todas MUST contain overall/global dimensions matching cut+fold only (250.0 mm & 120.0 mm)
        let todas = crate::renderer_2d::collect_visible_auto_dims(
            &planar,
            crate::renderer_2d::DimsMode::Todas,
            12.0,
        );
        assert!(todas.iter().any(|d| d.is_overall && d.label == "250.0 mm"));
        assert!(todas.iter().any(|d| d.is_overall && d.label == "120.0 mm"));
    }

    #[test]
    fn test_svg_import_preserves_native_bezier_handles() {
        let svg = r##"<svg width="100mm" height="100mm" viewBox="0 0 100 100">
            <path d="M 50 90 C 10 60 20 10 50 10 C 80 10 90 60 50 90 Z" stroke="#009ee3" fill="none"/>
        </svg>"##;
        let doc = import_svg(svg).expect("SVG with cubic curves should import");
        assert_eq!(doc.bezier_paths.len(), 1, "Should preserve 1 native BezierPath");
        let bp = &doc.bezier_paths[0];
        assert!(bp.closed);
        assert_eq!(bp.nodes.len(), 2);
        assert!(bp.nodes[0].handle_out.is_some());
        assert!(bp.nodes[0].handle_in.is_some());
        assert!(bp.nodes[1].handle_in.is_some());
        assert!(bp.nodes[1].handle_out.is_some());
        assert!(!doc.segments.is_empty());
        assert!(doc.segments.iter().all(|s| s.group_id == Some(bp.id)));
    }

    #[test]
    fn test_svg_import_respects_css_style_colors_and_group_transforms() {
        let svg = r##"<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg" width="385.0000mm" height="378.9993mm" viewBox="0 0 385.0000 378.9993">
  <defs>
    <style>
      .st0 { stroke: blue; }
      .st0, .st1, .st4 { fill: none; stroke-width: .71px; }
      .st1 { stroke: #f0f; }
      .st4 { stroke: red; }
    </style>
  </defs>
  <g transform="translate(2.0, 2.0) scale(0.352777777778) translate(1000.0, 1000.0)">
    <g id="LINE1"><line class="st0" x1="-1000" y1="-1000" x2="0" y2="-1000" /></g>
    <g id="LINE2"><line class="st4" x1="-1000" y1="-800" x2="0" y2="-800" /></g>
    <g id="LINE3"><line class="st1" x1="-1000" y1="-600" x2="0" y2="-600" /></g>
  </g>
</svg>"##;
        let doc = import_svg(svg).expect("Illustrator CSS SVG should import");
        assert_eq!(doc.segments.len(), 3);
        let cuts = doc.segments.iter().filter(|s| s.kind == StrokeKind::Cut).count();
        let folds = doc.segments.iter().filter(|s| s.kind == StrokeKind::Fold).count();
        assert_eq!(cuts, 1, "Blue .st0 line must be Cut");
        assert_eq!(folds, 2, "Red .st4 and magenta .st1 lines must be Fold");
        // Verify 1000 pt * 0.352777777778 = 352.778 mm
        let len = doc.segments[0].length();
        assert!(
            (len - 352.7778).abs() < 0.05,
            "Expected ~352.78 mm after group scale transform, got {len:.3}"
        );
    }

    #[test]
    fn test_pdf_export_includes_off_dieline_paint_annotations() {
        let mut doc = Document::new();
        doc.add_segment(Vec2::new(0.0, 0.0), Vec2::new(100.0, 0.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(100.0, 0.0), Vec2::new(100.0, 60.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(100.0, 60.0), Vec2::new(0.0, 60.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(0.0, 60.0), Vec2::new(0.0, 0.0), StrokeKind::Cut, None, None);

        let notes = [
            crate::renderer_2d::PaintItem {
                layer: Default::default(),
                kind: crate::renderer_2d::PaintItemKind::Text {
                    pos: Vec2::new(160.0, 80.0),
                    text: "NOTA CLIENTE".to_string(),
                    height_mm: 12.0,
                },
                rgba: [220, 38, 38, 255],
                rotation_deg: 0.0,
            },
            crate::renderer_2d::PaintItem {
                layer: Default::default(),
                kind: crate::renderer_2d::PaintItemKind::Arrow {
                    p1: Vec2::new(155.0, 75.0),
                    p2: Vec2::new(105.0, 55.0),
                    stroke_mm: 2.0,
                },
                rgba: [220, 38, 38, 255],
                rotation_deg: 0.0,
            },
        ];
        let pdf = export_pdf_bytes_with_notes(
            &doc,
            PdfPageMode::Scale1to1,
            None,
            crate::renderer_2d::DimsMode::Hidden,
            &notes,
        )
        .expect("PDF with off-dieline notes should export");
        let pdf_str = String::from_utf8_lossy(&pdf);
        assert!(pdf_str.contains("NOTA CLIENTE"), "Exported PDF must include off-dieline client annotation text");
    }
}
