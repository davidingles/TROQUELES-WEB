use super::*;
use crate::{geometry, io_cad, planar};
use std::f64::consts::FRAC_PI_2;

// Registros sintéticos. Las pruebas no dependen de planos de clientes.
fn header() -> Vec<u8> {
    let mut b = vec![0; 81];
    b[..5].copy_from_slice(&[1, 15, 2, 0, 15]);
    b[33..40].copy_from_slice(b"P11.0.3");
    b[50] = b'M';
    b
}

fn record(b: &mut Vec<u8>, tag: u16, code: u16, flags: u16, values: &[f64]) {
    for word in [tag, code, flags] {
        b.extend(word.to_le_bytes());
    }
    b.extend(1u32.to_le_bytes());
    for x in values {
        b.extend(x.to_le_bytes());
    }
}

fn layer(b: &mut Vec<u8>, name: &str) {
    b.extend(name.as_bytes());
    b.resize(b.len() + 12 - name.len(), 0);
}

pub(crate) fn example() -> Vec<u8> {
    let mut b = header();
    layer(&mut b, "CAJA");
    record(&mut b, 2, 110, 0, &[0., 0., 2., 0.]);
    b.extend([0, 0, 0, 0, 255, 0]); // Un puente manual
    b.extend([0; 12 + 9]);
    record(&mut b, 2, 120, 0, &[2., 0., 2., 1.]);
    b.extend([0, 0, 0, 0, 2, 0]); // Dos automáticos
    b.extend([0; 12]);
    record(&mut b, 2, 110, 0x100, &[0., 0., 999., 0.]);
    b.extend([0; 10]);
    record(&mut b, 2, 111, 0, &[0., 10., 1., 10.]);
    b.extend([0; 10]);
    record(&mut b, 9, 218, 0, &[0., 1., 10., 0.1, 0.]);
    b.extend([0; 14]);
    b.extend(b"Ca\xf1\xf3n\0");
    b.extend([0; 13]);
    b
}

#[test]
fn units_bridges_and_auxiliary_exports() {
    for unit in [b'M', b'I'] {
        let mut bytes = example();
        bytes[50] = unit;
        let result = convert(&bytes).unwrap();
        assert_eq!((result.cuts, result.folds, result.construction), (1, 1, 1));
        assert_eq!(result.layers[0].name, "CAJA");
        let doc = result.document;
        assert_eq!(doc.segments.len(), 3);
        assert!(planar::is_auxiliary_segment(&doc.segments[2]));
        assert_eq!(doc.texts[0].content, "Cañón");
        let svg = io_cad::export_svg_1to1(&doc);
        let dxf = io_cad::export_dxf_1to1(&doc);
        for copy in [
            doc,
            io_cad::import_dxf(&dxf).unwrap(),
            io_cad::import_svg(&svg).unwrap(),
        ] {
            assert!((copy.total_cut_length_mm() - 50.8).abs() < 1e-6);
            assert!((copy.total_fold_length_mm() - 25.4).abs() < 1e-6);
            assert_eq!(
                copy.segments
                    .iter()
                    .filter(|s| s.kind == StrokeKind::Reference)
                    .count(),
                1
            );
        }
    }
}

fn insert(b: &mut Vec<u8>, name: &str, transform: [f64; 5]) {
    record(b, 1, 0, 0, &[0.]);
    for v in transform {
        b.extend(v.to_le_bytes());
    }
    b.extend(name.as_bytes());
    b.push(0);
}

#[test]
fn nested_mirrored_clockwise_arc_and_circle_are_editable() {
    let mut b = header();
    layer(&mut b, "PLANO");
    insert(&mut b, "A", [2., 1., -2., 2., 0.]);
    b.extend([0; 13]);
    b.extend(b"\x01A\0");
    layer(&mut b, "INTERIOR");
    insert(&mut b, "B", [1., 0., 1., 1., FRAC_PI_2]);
    b.extend([0; 13]);
    b.extend(b"\x01B\0");
    layer(&mut b, "PIEZA");
    record(
        &mut b,
        3,
        93,
        0,
        &[1., 0., 0., -1., 0., 0., 1., 0., -FRAC_PI_2],
    );
    b.extend([0; 10]);
    record(&mut b, 4, 110, 0, &[0., 3., 0., 0.5, 0.]);
    b.extend([0; 10 + 13]);
    let result = convert(&b).unwrap();
    assert_eq!(result.cuts, 2);
    assert_eq!(result.layers[0].name, "PLANO");
    let doc = result.document;
    let nodes = &doc.bezier_paths[0].nodes;
    assert!(nodes[0].anchor.dist(Vec2::new(-50.8, 25.4)) < 1e-8);
    assert!(nodes[1].anchor.dist(Vec2::new(0., 76.2)) < 1e-8);
    let circles = geometry::detect_circles(&doc);
    assert_eq!(circles.len(), 1);
    assert!(circles[0].center.dist(Vec2::new(0., 177.8)) < 1e-8);
    assert!((circles[0].radius - 25.4).abs() < 1e-8);
    let dxf = io_cad::export_dxf_1to1(&doc);
    assert!(dxf.contains("\nARC\n") && dxf.contains("\nCIRCLE\n"));
}

#[test]
fn non_uniform_scale_preserves_both_axes_and_small_details() {
    let mut b = header();
    layer(&mut b, "PLANO");
    insert(&mut b, "A", [0., 0., 2., 1., 0.]);
    b.extend([0; 13]);
    b.extend(b"\x01A\0");
    layer(&mut b, "PIEZA");
    record(&mut b, 4, 110, 0, &[0., 0., 0., 1., 0.]);
    b.extend([0; 10]);
    record(&mut b, 2, 218, 0, &[0., 0., 0., 0.001]);
    b.extend([0; 10 + 13]);
    let doc = convert(&b).unwrap().document;
    assert!(geometry::detect_circles(&doc).is_empty());
    assert_eq!(doc.bezier_paths.len(), 2);
    assert!(
        doc.bezier_paths[0].nodes[0]
            .anchor
            .dist(Vec2::new(50.8, 0.))
            < 1e-8
    );
    assert!(
        doc.bezier_paths[0].nodes[1]
            .anchor
            .dist(Vec2::new(0., 25.4))
            < 1e-8
    );
    assert!((doc.segments.last().unwrap().length() - 0.0254).abs() < 1e-8);
}

#[test]
fn malformed_files_never_return_partial_drawings() {
    let bytes = example();
    for end in 0..bytes.len() {
        assert!(convert(&bytes[..end]).is_err(), "truncado en {end}");
    }
    let mut bad = bytes.clone();
    bad[1] = 0;
    assert!(convert(&bad).is_err());
    let mut b = header();
    layer(&mut b, "PIEZA");
    record(&mut b, 2, 110, 0, &[0., 0., f64::NAN, 0.]);
    b.extend([0; 10 + 13]);
    assert!(convert(&b).is_err());
    let mut b = header();
    layer(&mut b, "PIEZA");
    record(&mut b, 17, 110, 0, &[]);
    assert!(convert(&b).err().unwrap().contains("17"));
    let mut b = header();
    layer(&mut b, "PIEZA");
    insert(&mut b, "A", [0., 0., 1., 1., 0.]);
    b.extend([0; 13]);
    assert!(convert(&b).err().unwrap().contains("Falta"));
    b.extend(b"\x01A\0");
    layer(&mut b, "PIEZA");
    insert(&mut b, "A", [0., 0., 1., 1., 0.]);
    b.extend([0; 13]);
    assert!(convert(&b).err().unwrap().contains("circular"));
}
