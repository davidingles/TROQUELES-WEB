use std::fs;
use std::path::{Path, PathBuf};

use crate::io_cad;
use crate::model::{Document, Segment, StrokeKind, Vec2};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CatalogCategory {
    Estuches,
    Bandejas,
    Cajas,
    PackMaster,
    Otros,
}

impl CatalogCategory {
    pub const ALL: [Self; 5] = [
        Self::Estuches,
        Self::Bandejas,
        Self::Cajas,
        Self::PackMaster,
        Self::Otros,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Estuches => "Estuches",
            Self::Bandejas => "Bandejas",
            Self::Cajas => "Cajas",
            Self::PackMaster => "Pack Master",
            Self::Otros => "Otros",
        }
    }

    pub fn folder_name(self) -> &'static str {
        match self {
            Self::Estuches => "estuches",
            Self::Bandejas => "bandejas",
            Self::Cajas => "cajas",
            Self::PackMaster => "pack-master",
            Self::Otros => "otros",
        }
    }

    pub fn accent_rgb(self) -> [u8; 3] {
        match self {
            Self::Estuches => [0xc0, 0x84, 0xfc],   // Violeta
            Self::Bandejas => [0x34, 0xd3, 0x99],   // Esmeralda
            Self::Cajas => [0x38, 0xbd, 0xf8],      // Cian
            Self::PackMaster => [0xfb, 0x92, 0x3c], // Naranja
            Self::Otros => [0xf4, 0x72, 0xb6],      // Rosa
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuiltInModel {
    // Estuches
    TuckBox0215,
    AutoBottom0713,
    // Bandejas
    AutoTray0421,
    DisplayTray0422,
    SimpleTray0401,
    // Cajas
    B1WithSetback0201,
    B1NoSetback0201,
    OverlapFlapBox0203,
    // Pack Master
    WrapAround0409,
    PackMasterTray,
    // Otros
    SlottedDivider,
    Sleeve0501,
}

#[derive(Debug, Clone)]
pub enum CatalogSource {
    BuiltIn(BuiltInModel),
    File(PathBuf),
}

#[derive(Debug, Clone)]
pub struct CatalogEntry {
    pub code: String,
    pub name: String,
    pub description: String,
    pub category: CatalogCategory,
    pub source: CatalogSource,
    pub preview_segs: Vec<(Vec2, Vec2, StrokeKind)>,
}

pub fn doc_to_preview_segs(doc: &Document) -> Vec<(Vec2, Vec2, StrokeKind)> {
    doc.segments.iter().map(|s| (s.p1, s.p2, s.kind)).collect()
}

#[derive(Debug, Clone)]
pub struct B1Params {
    pub length_mm: f64,
    pub width_mm: f64,
    pub height_mm: f64,
    pub glue_tab_mm: f64,
    pub slot_gap_mm: f64,
    pub setback_mm: f64,
}

impl Default for B1Params {
    fn default() -> Self {
        Self {
            length_mm: 300.0,
            width_mm: 200.0,
            height_mm: 150.0,
            glue_tab_mm: 35.0,
            slot_gap_mm: 4.0,
            setback_mm: 3.0,
        }
    }
}

#[derive(Debug, Clone)]
pub struct TrayParams {
    pub length_mm: f64,
    pub width_mm: f64,
    pub height_mm: f64,
    pub ear_mm: f64,
}

impl Default for TrayParams {
    fn default() -> Self {
        Self {
            length_mm: 260.0,
            width_mm: 180.0,
            height_mm: 55.0,
            ear_mm: 40.0,
        }
    }
}

#[derive(Debug, Clone)]
pub struct TuckBoxParams {
    pub length_mm: f64,
    pub width_mm: f64,
    pub height_mm: f64,
    pub tuck_mm: f64,
    pub glue_tab_mm: f64,
}

impl Default for TuckBoxParams {
    fn default() -> Self {
        Self {
            length_mm: 120.0,
            width_mm: 60.0,
            height_mm: 180.0,
            tuck_mm: 22.0,
            glue_tab_mm: 15.0,
        }
    }
}

#[derive(Debug, Clone)]
pub struct DividerParams {
    pub length_mm: f64,
    pub height_mm: f64,
    pub slots: usize,
    pub slot_width_mm: f64,
}

impl Default for DividerParams {
    fn default() -> Self {
        Self {
            length_mm: 240.0,
            height_mm: 100.0,
            slots: 3,
            slot_width_mm: 3.5,
        }
    }
}

fn center_document(doc: &mut Document) {
    if doc.segments.is_empty() {
        return;
    }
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
    let off = Vec2::new(0.5 * (min_x + max_x), 0.5 * (min_y + max_y));
    for s in &mut doc.segments {
        s.p1 = s.p1 - off;
        s.p2 = s.p2 - off;
    }
    doc.mark_changed();
}

/// Generates a parametric FEFCO 0201 (Caja Americana B1) with glue tab, flap slots, and setbacks.
pub fn generate_b1_box(p: &B1Params) -> Document {
    let mut doc = Document::new();
    let l = p.length_mm.max(20.0);
    let w = p.width_mm.max(20.0);
    let h = p.height_mm.max(20.0);
    let glue = p.glue_tab_mm.clamp(10.0, 120.0);
    let chamfer = (glue * 0.25).min(h * 0.2).max(4.0);
    let flap_h = (w * 0.5).max(15.0);
    let half_gap = (p.slot_gap_mm * 0.5).clamp(0.0, 10.0);
    let setback = p.setback_mm.clamp(0.0, 20.0);

    // X coordinates of the 4 body panels: [0..L], [L..L+W], [L+W..2L+W], [2L+W..2L+2W]
    let xs = [0.0, l, l + w, 2.0 * l + w, 2.0 * l + 2.0 * w];

    // 1. Glue tab on the left of Panel 0
    doc.add_segment(Vec2::new(0.0, 0.0), Vec2::new(0.0, h), StrokeKind::Fold, None, None);
    doc.add_segment(Vec2::new(0.0, h), Vec2::new(-glue, h - chamfer), StrokeKind::Cut, None, None);
    doc.add_segment(Vec2::new(-glue, h - chamfer), Vec2::new(-glue, chamfer), StrokeKind::Cut, None, None);
    doc.add_segment(Vec2::new(-glue, chamfer), Vec2::new(0.0, 0.0), StrokeKind::Cut, None, None);

    // 2. Vertical panel fold dividers and rightmost outer cut
    for i in 1..4 {
        doc.add_segment(Vec2::new(xs[i], 0.0), Vec2::new(xs[i], h), StrokeKind::Fold, None, None);
    }
    doc.add_segment(Vec2::new(xs[4], 0.0), Vec2::new(xs[4], h), StrokeKind::Cut, None, None);

    // 3. Top & Bottom flaps for all 4 panels (with slot gaps + outer panel setbacks)
    for i in 0..4 {
        let x0 = xs[i];
        let x1 = xs[i + 1];
        let is_outer = i == 0 || i == 2; // Length flaps are outer flaps
        let fl_h = if is_outer { flap_h } else { (flap_h - setback).max(10.0) };

        let left_inset = if i == 0 { 0.0 } else { half_gap };
        let right_inset = if i == 3 { 0.0 } else { half_gap };
        let fx0 = x0 + left_inset;
        let fx1 = x1 - right_inset;

        // Top fold line along panel
        doc.add_segment(Vec2::new(x0, h), Vec2::new(x1, h), StrokeKind::Fold, None, None);
        // Top flap cuts
        doc.add_segment(Vec2::new(fx0, h), Vec2::new(fx0, h + fl_h), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(fx0, h + fl_h), Vec2::new(fx1, h + fl_h), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(fx1, h + fl_h), Vec2::new(fx1, h), StrokeKind::Cut, None, None);

        // Bottom fold line along panel
        doc.add_segment(Vec2::new(x0, 0.0), Vec2::new(x1, 0.0), StrokeKind::Fold, None, None);
        // Bottom flap cuts
        doc.add_segment(Vec2::new(fx0, 0.0), Vec2::new(fx0, -fl_h), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(fx0, -fl_h), Vec2::new(fx1, -fl_h), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(fx1, -fl_h), Vec2::new(fx1, 0.0), StrokeKind::Cut, None, None);
    }

    center_document(&mut doc);
    doc
}

/// Generates a clean B1 American box without flap setbacks ("caja b1 americana sin retranqueos"),
/// matching the exact panel layout: Glue tab + [Width, Length, Width, Length] + flush half-width flaps.
pub fn generate_b1_sin_retranqueos(width_mm: f64, length_mm: f64, height_mm: f64) -> Document {
    let mut doc = Document::new();
    let w = width_mm.max(10.0);
    let l = length_mm.max(10.0);
    let h = height_mm.max(10.0);
    let glue = (w * 0.16).clamp(12.0, 35.0);
    let chamfer = (glue * 0.28).min(h * 0.18).max(3.0);
    let flap_h = w * 0.5;
    let half_gap = 4.0_f64.min(w.min(l) * 0.25);

    // Panels left-to-right: [W, L, W, L] (matching "caja b1 americana sin retranqueos")
    let xs = [0.0, w, w + l, 2.0 * w + l, 2.0 * w + 2.0 * l];

    // 1. Glue tab on the left of Panel 0
    doc.add_segment(Vec2::new(0.0, 0.0), Vec2::new(0.0, h), StrokeKind::Fold, None, None);
    doc.add_segment(Vec2::new(0.0, h), Vec2::new(-glue, h - chamfer), StrokeKind::Cut, None, None);
    doc.add_segment(Vec2::new(-glue, h - chamfer), Vec2::new(-glue, chamfer), StrokeKind::Cut, None, None);
    doc.add_segment(Vec2::new(-glue, chamfer), Vec2::new(0.0, 0.0), StrokeKind::Cut, None, None);

    // 2. Vertical panel fold dividers and rightmost outer cut
    for i in 1..4 {
        doc.add_segment(Vec2::new(xs[i], 0.0), Vec2::new(xs[i], h), StrokeKind::Fold, None, None);
    }
    doc.add_segment(Vec2::new(xs[4], 0.0), Vec2::new(xs[4], h), StrokeKind::Cut, None, None);

    // Each half-slot is tangent to the crease at the panel junction and to
    // the vertical knife at R. The glue side has just one quarter circle.
    for i in 0..4 {
        let x0 = xs[i];
        let x1 = xs[i + 1];
        for (y, side) in [(h, 1.0), (0.0, -1.0)] {
            doc.add_segment(Vec2::new(x0, y), Vec2::new(x1, y), StrokeKind::Fold, None, None);
            let mut edge = |x: f64, dir: f64| {
                let mut prev = Vec2::new(x, y);
                if dir != 0.0 {
                    for step in 1..=9 {
                        let t = step as f64 * std::f64::consts::FRAC_PI_2 / 9.0;
                        let next = Vec2::new(x + dir * half_gap * t.sin(),
                                             y + side * half_gap * (1.0 - t.cos()));
                        doc.add_segment(prev, next, StrokeKind::Cut, None, None);
                        prev = next;
                    }
                }
                let tip = Vec2::new(prev.x, y + side * flap_h);
                doc.add_segment(prev, tip, StrokeKind::Cut, None, None);
                tip
            };
            let left = edge(x0, 1.0);
            let right = edge(x1, if i == 3 { 0.0 } else { -1.0 });
            doc.add_segment(left, right, StrokeKind::Cut, None, None);
        }
    }

    center_document(&mut doc);
    doc
}

/// Generates a self-locking 4-wall tray (Bandeja Automontable FEFCO 0401/0421).
pub fn generate_tray(p: &TrayParams) -> Document {
    let mut doc = Document::new();
    let l = p.length_mm.max(30.0);
    let w = p.width_mm.max(30.0);
    let h = p.height_mm.max(15.0);
    let ear = p.ear_mm.clamp(10.0, w * 0.45);
    let ear_taper = (ear * 0.12).min(5.0);

    // Center base rectangle (4 fold edges)
    doc.add_segment(Vec2::new(0.0, 0.0), Vec2::new(l, 0.0), StrokeKind::Fold, None, None);
    doc.add_segment(Vec2::new(l, 0.0), Vec2::new(l, w), StrokeKind::Fold, None, None);
    doc.add_segment(Vec2::new(l, w), Vec2::new(0.0, w), StrokeKind::Fold, None, None);
    doc.add_segment(Vec2::new(0.0, w), Vec2::new(0.0, 0.0), StrokeKind::Fold, None, None);

    // Bottom wall (0..l, -h..0) + 2 corner ears
    doc.add_segment(Vec2::new(0.0, 0.0), Vec2::new(0.0, -h), StrokeKind::Fold, None, None);
    doc.add_segment(Vec2::new(0.0, -h), Vec2::new(l, -h), StrokeKind::Cut, None, None);
    doc.add_segment(Vec2::new(l, -h), Vec2::new(l, 0.0), StrokeKind::Fold, None, None);
    // Left bottom ear
    doc.add_segment(Vec2::new(0.0, 0.0), Vec2::new(-ear, -ear_taper), StrokeKind::Cut, None, None);
    doc.add_segment(Vec2::new(-ear, -ear_taper), Vec2::new(-ear, -h + ear_taper), StrokeKind::Cut, None, None);
    doc.add_segment(Vec2::new(-ear, -h + ear_taper), Vec2::new(0.0, -h), StrokeKind::Cut, None, None);
    // Right bottom ear
    doc.add_segment(Vec2::new(l, 0.0), Vec2::new(l + ear, -ear_taper), StrokeKind::Cut, None, None);
    doc.add_segment(Vec2::new(l + ear, -ear_taper), Vec2::new(l + ear, -h + ear_taper), StrokeKind::Cut, None, None);
    doc.add_segment(Vec2::new(l + ear, -h + ear_taper), Vec2::new(l, -h), StrokeKind::Cut, None, None);

    // Top wall (0..l, w..w+h) + 2 corner ears
    doc.add_segment(Vec2::new(0.0, w), Vec2::new(0.0, w + h), StrokeKind::Fold, None, None);
    doc.add_segment(Vec2::new(0.0, w + h), Vec2::new(l, w + h), StrokeKind::Cut, None, None);
    doc.add_segment(Vec2::new(l, w + h), Vec2::new(l, w), StrokeKind::Fold, None, None);
    // Left top ear
    doc.add_segment(Vec2::new(0.0, w), Vec2::new(-ear, w + ear_taper), StrokeKind::Cut, None, None);
    doc.add_segment(Vec2::new(-ear, w + ear_taper), Vec2::new(-ear, w + h - ear_taper), StrokeKind::Cut, None, None);
    doc.add_segment(Vec2::new(-ear, w + h - ear_taper), Vec2::new(0.0, w + h), StrokeKind::Cut, None, None);
    // Right top ear
    doc.add_segment(Vec2::new(l, w), Vec2::new(l + ear, w + ear_taper), StrokeKind::Cut, None, None);
    doc.add_segment(Vec2::new(l + ear, w + ear_taper), Vec2::new(l + ear, w + h - ear_taper), StrokeKind::Cut, None, None);
    doc.add_segment(Vec2::new(l + ear, w + h - ear_taper), Vec2::new(l, w + h), StrokeKind::Cut, None, None);

    // Left wall (-h..0, 0..w)
    doc.add_segment(Vec2::new(0.0, 0.0), Vec2::new(-h, 0.0), StrokeKind::Cut, None, None);
    doc.add_segment(Vec2::new(-h, 0.0), Vec2::new(-h, w), StrokeKind::Cut, None, None);
    doc.add_segment(Vec2::new(-h, w), Vec2::new(0.0, w), StrokeKind::Cut, None, None);

    // Right wall (l..l+h, 0..w)
    doc.add_segment(Vec2::new(l, 0.0), Vec2::new(l + h, 0.0), StrokeKind::Cut, None, None);
    doc.add_segment(Vec2::new(l + h, 0.0), Vec2::new(l + h, w), StrokeKind::Cut, None, None);
    doc.add_segment(Vec2::new(l + h, w), Vec2::new(l, w), StrokeKind::Cut, None, None);

    center_document(&mut doc);
    doc
}

/// Generates a Folding Carton / Estuche con Lengüeta (FEFCO 0215).
pub fn generate_tuck_box(p: &TuckBoxParams) -> Document {
    let mut doc = Document::new();
    let l = p.length_mm.max(25.0);
    let w = p.width_mm.max(20.0);
    let h = p.height_mm.max(30.0);
    let tuck = p.tuck_mm.clamp(10.0, 60.0);
    let glue = p.glue_tab_mm.clamp(8.0, 40.0);
    let dust_h = (w * 0.65).min(l * 0.45);
    let xs = [0.0, l, l + w, 2.0 * l + w, 2.0 * l + 2.0 * w];

    // Glue tab
    doc.add_segment(Vec2::new(0.0, 0.0), Vec2::new(0.0, h), StrokeKind::Fold, None, None);
    doc.add_segment(Vec2::new(0.0, h), Vec2::new(-glue, h - 5.0), StrokeKind::Cut, None, None);
    doc.add_segment(Vec2::new(-glue, h - 5.0), Vec2::new(-glue, 5.0), StrokeKind::Cut, None, None);
    doc.add_segment(Vec2::new(-glue, 5.0), Vec2::new(0.0, 0.0), StrokeKind::Cut, None, None);

    // Body folds & outer right cut
    for i in 1..4 {
        doc.add_segment(Vec2::new(xs[i], 0.0), Vec2::new(xs[i], h), StrokeKind::Fold, None, None);
    }
    doc.add_segment(Vec2::new(xs[4], 0.0), Vec2::new(xs[4], h), StrokeKind::Cut, None, None);

    // Top closure: lid + tuck on Panel 0, dust flaps on Panels 1 & 3, straight cut on Panel 2
    doc.add_segment(Vec2::new(xs[0], h), Vec2::new(xs[1], h), StrokeKind::Fold, None, None);
    doc.add_segment(Vec2::new(xs[0], h), Vec2::new(xs[0], h + w), StrokeKind::Cut, None, None);
    doc.add_segment(Vec2::new(xs[1], h), Vec2::new(xs[1], h + w), StrokeKind::Cut, None, None);
    doc.add_segment(Vec2::new(xs[0], h + w), Vec2::new(xs[1], h + w), StrokeKind::Fold, None, None);
    // Tuck tongue
    doc.add_segment(Vec2::new(xs[0], h + w), Vec2::new(xs[0] + 4.0, h + w + tuck), StrokeKind::Cut, None, None);
    doc.add_segment(Vec2::new(xs[0] + 4.0, h + w + tuck), Vec2::new(xs[1] - 4.0, h + w + tuck), StrokeKind::Cut, None, None);
    doc.add_segment(Vec2::new(xs[1] - 4.0, h + w + tuck), Vec2::new(xs[1], h + w), StrokeKind::Cut, None, None);

    // Dust flaps top (Panels 1 & 3)
    for i in [1usize, 3usize] {
        let a = xs[i];
        let b = xs[i + 1];
        doc.add_segment(Vec2::new(a, h), Vec2::new(b, h), StrokeKind::Fold, None, None);
        doc.add_segment(Vec2::new(a, h), Vec2::new(a + 3.0, h + dust_h), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(a + 3.0, h + dust_h), Vec2::new(b - 3.0, h + dust_h), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(b - 3.0, h + dust_h), Vec2::new(b, h), StrokeKind::Cut, None, None);
    }
    doc.add_segment(Vec2::new(xs[2], h), Vec2::new(xs[3], h), StrokeKind::Cut, None, None);

    // Bottom closure: lid + tuck on Panel 2, dust flaps on Panels 1 & 3, straight cut on Panel 0
    doc.add_segment(Vec2::new(xs[0], 0.0), Vec2::new(xs[1], 0.0), StrokeKind::Cut, None, None);
    doc.add_segment(Vec2::new(xs[2], 0.0), Vec2::new(xs[3], 0.0), StrokeKind::Fold, None, None);
    doc.add_segment(Vec2::new(xs[2], 0.0), Vec2::new(xs[2], -w), StrokeKind::Cut, None, None);
    doc.add_segment(Vec2::new(xs[3], 0.0), Vec2::new(xs[3], -w), StrokeKind::Cut, None, None);
    doc.add_segment(Vec2::new(xs[2], -w), Vec2::new(xs[3], -w), StrokeKind::Fold, None, None);
    doc.add_segment(Vec2::new(xs[2], -w), Vec2::new(xs[2] + 4.0, -w - tuck), StrokeKind::Cut, None, None);
    doc.add_segment(Vec2::new(xs[2] + 4.0, -w - tuck), Vec2::new(xs[3] - 4.0, -w - tuck), StrokeKind::Cut, None, None);
    doc.add_segment(Vec2::new(xs[3] - 4.0, -w - tuck), Vec2::new(xs[3], -w), StrokeKind::Cut, None, None);

    for i in [1usize, 3usize] {
        let a = xs[i];
        let b = xs[i + 1];
        doc.add_segment(Vec2::new(a, 0.0), Vec2::new(b, 0.0), StrokeKind::Fold, None, None);
        doc.add_segment(Vec2::new(a, 0.0), Vec2::new(a + 3.0, -dust_h), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(a + 3.0, -dust_h), Vec2::new(b - 3.0, -dust_h), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(b - 3.0, -dust_h), Vec2::new(b, 0.0), StrokeKind::Cut, None, None);
    }

    center_document(&mut doc);
    doc
}

/// Generates a slotted cardboard divider (Separador / Rejilla).
pub fn generate_divider(p: &DividerParams) -> Document {
    let mut doc = Document::new();
    let l = p.length_mm.max(30.0);
    let h = p.height_mm.max(20.0);
    let slots = p.slots.clamp(1, 20);
    let sw = p.slot_width_mm.clamp(1.0, 15.0);
    let slot_depth = h * 0.5;

    // Bottom, left, right edges
    doc.add_segment(Vec2::new(0.0, 0.0), Vec2::new(l, 0.0), StrokeKind::Cut, None, None);
    doc.add_segment(Vec2::new(0.0, 0.0), Vec2::new(0.0, h), StrokeKind::Cut, None, None);
    doc.add_segment(Vec2::new(l, 0.0), Vec2::new(l, h), StrokeKind::Cut, None, None);

    // Top edge with centered slots
    let step = l / ((slots + 1) as f64);
    let mut cur_x = 0.0;
    for k in 1..=slots {
        let cx = step * (k as f64);
        let sx0 = (cx - sw * 0.5).max(cur_x + 1.0);
        let sx1 = (cx + sw * 0.5).min(l - 1.0);
        doc.add_segment(Vec2::new(cur_x, h), Vec2::new(sx0, h), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(sx0, h), Vec2::new(sx0, h - slot_depth), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(sx0, h - slot_depth), Vec2::new(sx1, h - slot_depth), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(sx1, h - slot_depth), Vec2::new(sx1, h), StrokeKind::Cut, None, None);
        cur_x = sx1;
    }
    doc.add_segment(Vec2::new(cur_x, h), Vec2::new(l, h), StrokeKind::Cut, None, None);

    center_document(&mut doc);
    doc
}

// ============================================================================
// PIEZAS LIBRARY (Reusable sub-assemblies saved in ./piezas/)
// ============================================================================

pub fn piezas_dir() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            return dir.join("piezas");
        }
    }
    PathBuf::from("piezas")
}

pub fn save_piece(name: &str, segs: &[Segment]) -> Result<PathBuf, String> {
    if segs.is_empty() {
        return Err("Selecciona al menos un trazo para guardar como pieza.".into());
    }
    let clean: String = name
        .trim()
        .chars()
        .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' || c == ' ' { c } else { '_' })
        .collect();
    if clean.is_empty() {
        return Err("Escribe un nombre válido para la pieza.".into());
    }
    let dir = piezas_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("Error creando carpeta piezas: {e}"))?;

    // Normalize segments around (0, 0)
    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for s in segs {
        min_x = min_x.min(s.p1.x).min(s.p2.x);
        max_x = max_x.max(s.p1.x).max(s.p2.x);
        min_y = min_y.min(s.p1.y).min(s.p2.y);
        max_y = max_y.max(s.p1.y).max(s.p2.y);
    }
    let center = Vec2::new(0.5 * (min_x + max_x), 0.5 * (min_y + max_y));
    let mut doc = Document::new();
    for s in segs {
        doc.add_segment(s.p1 - center, s.p2 - center, s.kind, s.stroke_color, None);
    }
    let path = dir.join(format!("{clean}.tv2.json"));
    let json = serde_json::to_string_pretty(&doc).map_err(|e| format!("Error JSON: {e}"))?;
    fs::write(&path, json).map_err(|e| format!("Error guardando pieza: {e}"))?;
    Ok(path)
}

pub fn list_pieces() -> Vec<(String, PathBuf)> {
    let dir = piezas_dir();
    let Ok(entries) = fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for e in entries.flatten() {
        let p = e.path();
        if p.extension().and_then(|s| s.to_str()) == Some("json") {
            let label = p
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("pieza")
                .trim_end_matches(".tv2.json")
                .trim_end_matches(".json")
                .to_string();
            out.push((label, p));
        }
    }
    out.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
    out
}

pub fn load_piece_segments(path: &Path) -> Result<Vec<Segment>, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("Error leyendo pieza: {e}"))?;
    let doc: Document = serde_json::from_str(&text).map_err(|e| format!("Pieza inválida: {e}"))?;
    Ok(doc.segments)
}

// ============================================================================
// ESTAMPAS LIBRARY (Reusable multi-vector / multi-element stamps in ./estampas/)
// ============================================================================

pub fn estampas_dir() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            return dir.join("estampas");
        }
    }
    PathBuf::from("estampas")
}

/// Normalizes a full `Document` (segments, bezier paths, texts, dimensions) around (0, 0)
/// and saves it to the Estampas database (`./estampas/<name>.estampa.json`).
pub fn save_stamp_doc(name: &str, source: &Document) -> Result<(String, PathBuf), String> {
    if source.segments.is_empty()
        && source.bezier_paths.is_empty()
        && source.texts.is_empty()
        && source.dimensions.is_empty()
    {
        return Err("El lienzo está vacío. Dibuja primero un diseño para añadirlo como estampa.".into());
    }

    let clean: String = name
        .trim()
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' || c == ' ' {
                c
            } else {
                '_'
            }
        })
        .collect::<String>()
        .trim()
        .to_string();
    if clean.is_empty() {
        return Err("Escribe un nombre válido para la estampa.".into());
    }

    let dir = estampas_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("Error creando carpeta estampas: {e}"))?;

    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;

    let mut include_pt = |pt: Vec2| {
        if pt.x.is_finite() && pt.y.is_finite() {
            min_x = min_x.min(pt.x);
            max_x = max_x.max(pt.x);
            min_y = min_y.min(pt.y);
            max_y = max_y.max(pt.y);
        }
    };

    for s in &source.segments {
        include_pt(s.p1);
        include_pt(s.p2);
    }
    for bp in &source.bezier_paths {
        for n in &bp.nodes {
            include_pt(n.anchor);
        }
    }
    for t in &source.texts {
        include_pt(t.pos);
    }
    for d in &source.dimensions {
        include_pt(d.p1);
        include_pt(d.p2);
    }

    let center = if min_x.is_finite() && max_x.is_finite() && min_y.is_finite() && max_y.is_finite() {
        Vec2::new(0.5 * (min_x + max_x), 0.5 * (min_y + max_y))
    } else {
        Vec2::ZERO
    };

    let mut out = Document::new();
    for s in &source.segments {
        out.add_segment(s.p1 - center, s.p2 - center, s.kind, s.stroke_color, s.group_id);
    }
    for bp in &source.bezier_paths {
        let mut cloned = bp.clone();
        cloned.id = out.alloc_id();
        for n in &mut cloned.nodes {
            n.anchor = n.anchor - center;
            if let Some(hi) = &mut n.handle_in {
                *hi = *hi - center;
            }
            if let Some(ho) = &mut n.handle_out {
                *ho = *ho - center;
            }
        }
        out.bezier_paths.push(cloned);
    }
    for t in &source.texts {
        out.add_text(t.pos - center, t.content.clone(), t.size_mm, t.color);
    }
    for d in &source.dimensions {
        let mut cloned = d.clone();
        cloned.id = out.alloc_id();
        cloned.p1 = cloned.p1 - center;
        cloned.p2 = cloned.p2 - center;
        if let Some(tp) = &mut cloned.text_pos {
            *tp = *tp - center;
        }
        if let crate::model::DimensionKind::Angle { vertex, .. } = &mut cloned.kind {
            *vertex = *vertex - center;
        }
        out.dimensions.push(cloned);
    }

    let path = dir.join(format!("{clean}.estampa.json"));
    let json = serde_json::to_string_pretty(&out).map_err(|e| format!("Error JSON: {e}"))?;
    fs::write(&path, json).map_err(|e| format!("Error guardando estampa: {e}"))?;
    Ok((clean, path))
}

pub fn list_stamps() -> Vec<(String, PathBuf)> {
    let dir = estampas_dir();
    let Ok(entries) = fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for e in entries.flatten() {
        let p = e.path();
        if p.extension().and_then(|s| s.to_str()) == Some("json") {
            let label = p
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("estampa")
                .trim_end_matches(".estampa.json")
                .trim_end_matches(".tv2.json")
                .trim_end_matches(".json")
                .to_string();
            out.push((label, p));
        }
    }
    out.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
    out
}

pub fn load_stamp_doc(path: &Path) -> Result<Document, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("Error leyendo estampa: {e}"))?;
    serde_json::from_str(&text).map_err(|e| format!("Estampa inválida: {e}"))
}

pub fn delete_stamp(path: &Path) -> Result<(), String> {
    fs::remove_file(path).map_err(|e| format!("Error borrando estampa: {e}"))
}

// ============================================================================
// RECENT SAVED FILES (Last 5 saved files persisted in recent_files.json)
// ============================================================================

pub fn recent_files_path() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            return dir.join("recent_files.json");
        }
    }
    PathBuf::from("recent_files.json")
}

pub fn load_recent_files() -> Vec<PathBuf> {
    let path = recent_files_path();
    let Ok(text) = fs::read_to_string(&path) else {
        return Vec::new();
    };
    let list: Vec<String> = serde_json::from_str(&text).unwrap_or_default();
    list.into_iter().map(PathBuf::from)
        .filter(|p| p.extension().and_then(|e| e.to_str()).is_some_and(|ext| {
            ["svg", "dxf", "dwg", "cim", "json"].iter().any(|e| ext.eq_ignore_ascii_case(e))
        }))
        .take(5)
        .collect()
}

pub fn record_recent_file(saved_path: &Path) -> Vec<PathBuf> {
    let mut list = load_recent_files();
    let norm = saved_path.to_path_buf();
    list.retain(|p| p != &norm);
    list.insert(0, norm);
    list.truncate(5);
    let strings: Vec<String> = list.iter().map(|p| p.to_string_lossy().to_string()).collect();
    if let Ok(json) = serde_json::to_string_pretty(&strings) {
        let _ = fs::write(recent_files_path(), json);
    }
    list
}

// ============================================================================
// DATABASE OF DIELINES (5 CATEGORIES: ESTUCHES, BANDEJAS, CAJAS, PACK MASTER, OTROS)
// ============================================================================

pub fn modelos_root_dir() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            return dir.join("modelos");
        }
    }
    PathBuf::from("modelos")
}

/// Generates a Sleeve / Funda deslizante (FEFCO 0501).
pub fn generate_sleeve(l: f64, w: f64, h: f64, glue: f64) -> Document {
    let mut doc = Document::new();
    let xs = [0.0, l, l + h, 2.0 * l + h, 2.0 * l + 2.0 * h];
    // Glue tab
    doc.add_segment(Vec2::new(0.0, 0.0), Vec2::new(0.0, w), StrokeKind::Fold, None, None);
    doc.add_segment(Vec2::new(0.0, w), Vec2::new(-glue, w - 4.0), StrokeKind::Cut, None, None);
    doc.add_segment(Vec2::new(-glue, w - 4.0), Vec2::new(-glue, 4.0), StrokeKind::Cut, None, None);
    doc.add_segment(Vec2::new(-glue, 4.0), Vec2::new(0.0, 0.0), StrokeKind::Cut, None, None);
    // Vertical folds + right cut
    for i in 1..4 {
        doc.add_segment(Vec2::new(xs[i], 0.0), Vec2::new(xs[i], w), StrokeKind::Fold, None, None);
    }
    doc.add_segment(Vec2::new(xs[4], 0.0), Vec2::new(xs[4], w), StrokeKind::Cut, None, None);
    // Top and bottom outer cuts
    doc.add_segment(Vec2::new(0.0, 0.0), Vec2::new(xs[4], 0.0), StrokeKind::Cut, None, None);
    doc.add_segment(Vec2::new(0.0, w), Vec2::new(xs[4], w), StrokeKind::Cut, None, None);
    center_document(&mut doc);
    doc
}

/// Generates a Wrap-Around Pack Master box (FEFCO 0409).
pub fn generate_wrap_around(l: f64, w: f64, h: f64) -> Document {
    let mut doc = Document::new();
    let ys = [0.0, w, w + h, 2.0 * w + h, 2.0 * w + 2.0 * h];
    let flap = (w * 0.48).min(h * 0.85).max(20.0);
    // Main horizontal wrap panels
    for i in 1..4 {
        doc.add_segment(Vec2::new(0.0, ys[i]), Vec2::new(l, ys[i]), StrokeKind::Fold, None, None);
    }
    doc.add_segment(Vec2::new(0.0, ys[0]), Vec2::new(l, ys[0]), StrokeKind::Cut, None, None);
    doc.add_segment(Vec2::new(0.0, ys[4]), Vec2::new(l, ys[4]), StrokeKind::Cut, None, None);
    // Side flaps on every panel
    for i in 0..4 {
        let y0 = ys[i];
        let y1 = ys[i + 1];
        let fl = if i % 2 == 0 { flap } else { flap * 0.8 };
        // Left side
        doc.add_segment(Vec2::new(0.0, y0), Vec2::new(0.0, y1), StrokeKind::Fold, None, None);
        doc.add_segment(Vec2::new(0.0, y0 + 2.0), Vec2::new(-fl, y0 + 2.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(-fl, y0 + 2.0), Vec2::new(-fl, y1 - 2.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(-fl, y1 - 2.0), Vec2::new(0.0, y1 - 2.0), StrokeKind::Cut, None, None);
        // Right side
        doc.add_segment(Vec2::new(l, y0), Vec2::new(l, y1), StrokeKind::Fold, None, None);
        doc.add_segment(Vec2::new(l, y0 + 2.0), Vec2::new(l + fl, y0 + 2.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(l + fl, y0 + 2.0), Vec2::new(l + fl, y1 - 2.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(l + fl, y1 - 2.0), Vec2::new(l, y1 - 2.0), StrokeKind::Cut, None, None);
    }
    center_document(&mut doc);
    doc
}

/// Generates a simple 4-wall open tray (FEFCO 0401) without corner ears.
pub fn generate_simple_tray(l: f64, w: f64, h: f64) -> Document {
    let mut doc = Document::new();
    // Base
    doc.add_segment(Vec2::new(0.0, 0.0), Vec2::new(l, 0.0), StrokeKind::Fold, None, None);
    doc.add_segment(Vec2::new(l, 0.0), Vec2::new(l, w), StrokeKind::Fold, None, None);
    doc.add_segment(Vec2::new(l, w), Vec2::new(0.0, w), StrokeKind::Fold, None, None);
    doc.add_segment(Vec2::new(0.0, w), Vec2::new(0.0, 0.0), StrokeKind::Fold, None, None);
    // 4 walls
    doc.add_segment(Vec2::new(0.0, 0.0), Vec2::new(0.0, -h), StrokeKind::Cut, None, None);
    doc.add_segment(Vec2::new(0.0, -h), Vec2::new(l, -h), StrokeKind::Cut, None, None);
    doc.add_segment(Vec2::new(l, -h), Vec2::new(l, 0.0), StrokeKind::Cut, None, None);

    doc.add_segment(Vec2::new(0.0, w), Vec2::new(0.0, w + h), StrokeKind::Cut, None, None);
    doc.add_segment(Vec2::new(0.0, w + h), Vec2::new(l, w + h), StrokeKind::Cut, None, None);
    doc.add_segment(Vec2::new(l, w + h), Vec2::new(l, w), StrokeKind::Cut, None, None);

    doc.add_segment(Vec2::new(0.0, 0.0), Vec2::new(-h, 0.0), StrokeKind::Cut, None, None);
    doc.add_segment(Vec2::new(-h, 0.0), Vec2::new(-h, w), StrokeKind::Cut, None, None);
    doc.add_segment(Vec2::new(-h, w), Vec2::new(0.0, w), StrokeKind::Cut, None, None);

    doc.add_segment(Vec2::new(l, 0.0), Vec2::new(l + h, 0.0), StrokeKind::Cut, None, None);
    doc.add_segment(Vec2::new(l + h, 0.0), Vec2::new(l + h, w), StrokeKind::Cut, None, None);
    doc.add_segment(Vec2::new(l + h, w), Vec2::new(l, w), StrokeKind::Cut, None, None);
    center_document(&mut doc);
    doc
}

pub fn generate_builtin_model(
    model: BuiltInModel,
    b1: &B1Params,
    tray: &TrayParams,
    tuck: &TuckBoxParams,
    div: &DividerParams,
) -> Document {
    match model {
        BuiltInModel::TuckBox0215 => generate_tuck_box(tuck),
        BuiltInModel::AutoBottom0713 => {
            let mut p = tuck.clone();
            p.tuck_mm = (p.tuck_mm * 1.25).min(50.0);
            generate_tuck_box(&p)
        }
        BuiltInModel::AutoTray0421 => generate_tray(tray),
        BuiltInModel::DisplayTray0422 => {
            let mut p = tray.clone();
            p.height_mm = (p.height_mm * 1.35).min(300.0);
            generate_tray(&p)
        }
        BuiltInModel::SimpleTray0401 => generate_simple_tray(tray.length_mm, tray.width_mm, tray.height_mm),
        BuiltInModel::B1WithSetback0201 => generate_b1_box(b1),
        BuiltInModel::B1NoSetback0201 => {
            let mut p = b1.clone();
            p.setback_mm = 0.0;
            generate_b1_box(&p)
        }
        BuiltInModel::OverlapFlapBox0203 => {
            let mut p = b1.clone();
            p.setback_mm = 0.0;
            p.slot_gap_mm = 2.0;
            generate_b1_box(&p)
        }
        BuiltInModel::WrapAround0409 => generate_wrap_around(b1.length_mm, b1.width_mm, b1.height_mm),
        BuiltInModel::PackMasterTray => {
            let mut p = tray.clone();
            p.length_mm = p.length_mm.max(320.0);
            p.width_mm = p.width_mm.max(220.0);
            generate_tray(&p)
        }
        BuiltInModel::SlottedDivider => generate_divider(div),
        BuiltInModel::Sleeve0501 => generate_sleeve(tuck.length_mm, tuck.height_mm, tuck.width_mm, tuck.glue_tab_mm),
    }
}

pub fn save_doc_to_database(cat: CatalogCategory, name: &str, doc: &Document) -> Result<PathBuf, String> {
    if doc.segments.is_empty() {
        return Err("El lienzo está vacío; dibuja o carga un troquel primero.".into());
    }
    let clean: String = name
        .trim()
        .chars()
        .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' || c == ' ' { c } else { '_' })
        .collect();
    if clean.is_empty() {
        return Err("Escribe un nombre válido para guardar en la base de datos.".into());
    }
    let dir = modelos_root_dir().join(cat.folder_name());
    fs::create_dir_all(&dir).map_err(|e| format!("Error creando carpeta de modelos: {e}"))?;
    let path = dir.join(format!("{clean}.svg"));
    let svg = io_cad::export_svg_1to1(doc);
    fs::write(&path, svg).map_err(|e| format!("Error guardando troquel: {e}"))?;
    Ok(path)
}

pub fn list_database_entries(cat: CatalogCategory) -> Vec<CatalogEntry> {
    let b1_def = B1Params::default();
    let tray_def = TrayParams::default();
    let tuck_def = TuckBoxParams::default();
    let div_def = DividerParams::default();

    let mk = |code: &str, name: &str, desc: &str, m: BuiltInModel| -> CatalogEntry {
        let doc = generate_builtin_model(m, &b1_def, &tray_def, &tuck_def, &div_def);
        CatalogEntry {
            code: code.into(),
            name: name.into(),
            description: desc.into(),
            category: cat,
            source: CatalogSource::BuiltIn(m),
            preview_segs: doc_to_preview_segs(&doc),
        }
    };

    let mut entries = match cat {
        CatalogCategory::Estuches => vec![
            mk(
                "FEFCO 0215",
                "Estuche con Lengüeta",
                "Estuche estándar con tapa superior/inferior y solapas guardapolvo.",
                BuiltInModel::TuckBox0215,
            ),
            mk(
                "FEFCO 0713",
                "Estuche Fondo Automático",
                "Estuche de montaje rápido con lengüeta reforzada.",
                BuiltInModel::AutoBottom0713,
            ),
        ],
        CatalogCategory::Bandejas => vec![
            mk(
                "FEFCO 0421",
                "Bandeja Automontable 4 Paredes",
                "Bandeja con orejas de bloqueo en las 4 esquinas (sin cola).",
                BuiltInModel::AutoTray0421,
            ),
            mk(
                "FEFCO 0422",
                "Bandeja Expositora Alta",
                "Bandeja automontable de pared alta para lineal / PLV.",
                BuiltInModel::DisplayTray0422,
            ),
            mk(
                "FEFCO 0401",
                "Bandeja Simple 4 Paredes",
                "Base central con 4 paredes plegables a 90°.",
                BuiltInModel::SimpleTray0401,
            ),
        ],
        CatalogCategory::Cajas => vec![
            mk(
                "FEFCO 0201",
                "Caja Americana B1 (Con Retranqueos)",
                "Caja americana estándar 4 paneles, cola, ranuras y retranqueos.",
                BuiltInModel::B1WithSetback0201,
            ),
            mk(
                "FEFCO 0201-S",
                "Caja Americana B1 (Sin Retranqueos)",
                "Caja americana B1 con solapas al ras sin retranqueo.",
                BuiltInModel::B1NoSetback0201,
            ),
            mk(
                "FEFCO 0203",
                "Caja Solapas Solapadas",
                "Caja de transporte reforzada con ranura estrecha.",
                BuiltInModel::OverlapFlapBox0203,
            ),
        ],
        CatalogCategory::PackMaster => vec![
            mk(
                "FEFCO 0409",
                "Pack Master Wrap-Around",
                "Envolvente industrial de 4 caras con solapas laterales para encajado automático.",
                BuiltInModel::WrapAround0409,
            ),
            mk(
                "PM-TRAY",
                "Bandeja Pack Master Agrupación",
                "Bandeja robusta de gran formato para agrupación logística.",
                BuiltInModel::PackMasterTray,
            ),
        ],
        CatalogCategory::Otros => vec![
            mk(
                "DIV-01",
                "Separador / Rejilla con Ranuras",
                "Divisor interior de cartón con ranuras equidistantes.",
                BuiltInModel::SlottedDivider,
            ),
            mk(
                "FEFCO 0501",
                "Funda / Faja Deslizante (Sleeve)",
                "Faja envolvente abierta por los extremos con solapa de pegado.",
                BuiltInModel::Sleeve0501,
            ),
        ],
    };

    // Scan local database folder `modelos/<categoria>/*.svg|*.dxf`
    let dir = modelos_root_dir().join(cat.folder_name());
    if let Ok(read_dir) = fs::read_dir(&dir) {
        let mut files: Vec<PathBuf> = read_dir
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                matches!(
                    p.extension().and_then(|s| s.to_str()).map(|s| s.to_ascii_lowercase()).as_deref(),
                    Some("svg") | Some("dxf")
                )
            })
            .collect();
        files.sort();
        for path in files {
            let stem = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("troquel")
                .to_string();
            let ext = path
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or("SVG")
                .to_ascii_uppercase();
            let preview_segs = std::fs::read_to_string(&path)
                .ok()
                .and_then(|txt| {
                    if ext == "DXF" {
                        io_cad::import_dxf(&txt).ok()
                    } else {
                        io_cad::import_svg(&txt).ok()
                    }
                })
                .map(|d| doc_to_preview_segs(&d))
                .unwrap_or_default();
            entries.push(CatalogEntry {
                code: ext,
                name: stem,
                description: "Archivo guardado en tu base de datos local (1:1 mm).".into(),
                category: cat,
                source: CatalogSource::File(path),
                preview_segs,
            });
        }
    }

    entries
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::planar::build_planar_graph;

    #[test]
    fn test_b1_box_generates_closed_faces_and_hinges() {
        let doc = generate_b1_box(&B1Params::default());
        assert!(doc.segments.len() >= 30);
        let graph = build_planar_graph(&doc, None);
        // 4 body panels + 1 glue tab + 8 flaps = 13 closed faces
        assert_eq!(graph.faces.len(), 13, "B1 should have 13 closed faces");
        assert!(graph.hinges.len() >= 12, "B1 should have at least 12 fold hinges");
    }

    #[test]
    fn test_tray_generates_9_faces_and_8_hinges() {
        let doc = generate_tray(&TrayParams::default());
        let graph = build_planar_graph(&doc, None);
        // 1 base + 4 walls + 4 corner ears = 9 faces
        assert_eq!(graph.faces.len(), 9, "Tray should have 9 faces");
        assert_eq!(graph.hinges.len(), 8, "Tray should have 8 fold hinges");
    }
}
