use super::*;

fn drawing() -> CadApp {
    let mut app = CadApp::default();
    app.load_template_doc(templates::generate_b1_sin_retranqueos(80., 120., 90.), "B1");
    app.doc.add_text(Vec2::ZERO, "CAD".into(), 5., [1, 2, 3]);
    app.commit_dimensions(
        vec![(Vec2::ZERO, Vec2::new(80., 0.), "80".into())],
        Vec2::new(0., 15.),
        "",
    );
    app
}

#[test]
fn cad_layers_protect_selection_geometry_and_history() {
    let mut app = drawing();
    let before = app.doc.snapshot();
    let ctx = egui::Context::default();
    app.select_all();
    app.change_layer(Kind::Die, false);
    assert_eq!(app.selected.len(), 1);
    app.select_all();
    assert_eq!(app.selected.len(), 1);
    app.set_tool(Tool::Line);
    assert_eq!(app.tool, Tool::Select);
    app.transform_dieline(1, false, false);
    app.select_part_card(PartKind::NarrowFlaps);
    app.clear_layer(Kind::Die);
    assert_eq!(app.doc.snapshot(), before);
    app.dims_mode = DimsMode::Principales;
    app.clear_layer(Kind::Dims);
    assert!(app.doc.dimensions.is_empty());
    assert_eq!(app.visible_dims(), DimsMode::Hidden);
    assert_eq!(app.doc.segments, before.segments);
    app.apply_history(&ctx, false);
    assert_eq!(app.visible_dims(), DimsMode::Principales);
    assert_eq!(app.doc.snapshot(), before);
    app.apply_history(&ctx, true);
    assert_eq!(app.visible_dims(), DimsMode::Hidden);
    app.apply_history(&ctx, false);
    app.change_layer(Kind::Dims, false);
    app.apply_history(&ctx, false);
    assert_eq!(app.doc.snapshot(), before);
    app.change_layer(Kind::Die, false);
    app.clear_layer(Kind::Die);
    assert!(app.doc.texts.is_empty() && app.doc.segments.is_empty() && app.planar.faces.is_empty());
    assert_eq!(app.doc.dimensions, before.dimensions);
}

#[test]
fn hidden_layers_are_excluded_from_exports_but_saved() {
    let mut app = drawing();
    let before = app.doc.snapshot();
    app.change_layer(Kind::Dims, true);
    assert_eq!(app.visible_dims(), DimsMode::Hidden);
    assert!(app.visible_export().dimensions.is_empty());
    assert!(app.nearest_dimension(Vec2::ZERO, 1000.).is_none());
    app.select_all();
    assert!(!app.selected.contains(&before.dimensions[0].id));
    app.change_layer(Kind::Dims, true);
    assert_eq!(app.visible_dims(), DimsMode::Principales);
    app.change_layer(Kind::Die, true);
    app.change_layer(Kind::Print, false);
    app.change_layer(Kind::Notes, true);
    let doc = app.visible_export();
    assert!(doc.segments.is_empty() && doc.texts.is_empty());
    assert!(io_cad::export_pdf_bytes_with_notes(
        &doc,
        app.pdf_page_mode,
        Some(&app.planar),
        app.visible_dims(),
        &[]
    )
    .unwrap()
    .starts_with(b"%PDF"));
    let encoded = serde_json::to_value(app.project()).unwrap();
    let mut copy = CadApp::default();
    copy.restore_project(
        &egui::Context::default(),
        serde_json::from_value(encoded.clone()).unwrap(),
    );
    assert!(copy.layers == app.layers);
    assert_eq!(copy.doc.snapshot(), before);
    assert!(!copy.has_unsaved_changes());
    copy.change_layer(Kind::Print, false);
    assert!(copy.has_unsaved_changes());
    let mut old = encoded;
    old["workspace"].as_object_mut().unwrap().remove("layers");
    copy.restore_project(
        &egui::Context::default(),
        serde_json::from_value(old).unwrap(),
    );
    assert!(copy.layers == Layers::default());
}

#[test]
fn photo_and_notes_can_be_picked_hidden_and_cleared_independently() {
    let ctx = egui::Context::default();
    let mut app = drawing();
    app.create_blank_artwork(&ctx);
    let art = app.artwork.as_mut().unwrap();
    let pixel = [10, 20, 30, 255];
    art.photo = Some(renderer_2d::PhotoLayer {
        texture: ctx.load_texture(
            "print",
            egui::ColorImage::from_rgba_unmultiplied([1, 1], &pixel),
            Default::default(),
        ),
        raw_rgba: pixel.to_vec().into(),
        orig_w: 1,
        orig_h: 1,
        center: Vec2::ZERO,
        width_mm: 40.,
        height_mm: 40.,
        rotation_deg: 0.,
        flip_x: false,
        flip_y: false,
        illustrator: None,
        name: "print".into(),
    });
    art.items.push(renderer_2d::PaintItem {
        layer: Default::default(),
        kind: renderer_2d::PaintItemKind::Stroke {
            pts: vec![Vec2::ZERO],
            radius_mm: 3.,
            erase: false,
        },
        rgba: [255, 0, 0, 255],
        rotation_deg: 0.,
    });
    app.select_layer(Kind::Print);
    assert_eq!(app.paint_selection, Some(PaintSelection::Photo));
    assert_eq!(app.tool, Tool::Texture);
    let art = app.artwork.as_mut().unwrap();
    art.items.push(art.items[0].clone());
    app.select_layer(Kind::Notes);
    assert!(app.selected.is_empty());
    assert_eq!(app.paint_selection, Some(PaintSelection::Notes));
    app.delete_selected_paint_target();
    assert!(app.artwork.as_ref().unwrap().items.is_empty());
    assert!(app.artwork.as_ref().unwrap().photo.is_some());
    app.undo_artwork(&ctx);
    let art = app.artwork.as_mut().unwrap();
    assert_eq!(art.items.len(), 2);
    art.items.pop();
    let pick = |app: &CadApp| {
        app.layers
            .pick_paint(app.artwork.as_ref().unwrap(), Vec2::ZERO, 0.2)
    };
    assert_eq!(pick(&app), Some(PaintSelection::Item(0)));
    app.change_layer(Kind::Notes, true);
    assert_eq!(pick(&app), Some(PaintSelection::Photo));
    assert!(app.artwork.as_ref().unwrap().uses_direct_photo_3d());
    app.change_layer(Kind::Print, false);
    assert_eq!(pick(&app), None);
    app.clear_layer(Kind::Print);
    assert!(app.artwork.as_ref().unwrap().photo.is_some());
    app.change_layer(Kind::Notes, true);
    app.clear_layer(Kind::Notes);
    assert!(app.artwork.as_ref().unwrap().items.is_empty());
    app.tool = Tool::Select;
    app.editing_artwork = false;
    app.texture_marker_active = false;
    app.apply_history(&ctx, false);
    assert_eq!(pick(&app), Some(PaintSelection::Item(0)));
    app.change_layer(Kind::Print, false);
    app.change_layer(Kind::Print, true);
    let art = app.artwork.as_ref().unwrap();
    assert!(art.photo.is_some() && !art.uses_direct_photo_3d());
    assert!(art.pixels.chunks_exact(4).any(|p| p[0] == 255 && p[3] > 0));
    assert!(!art.pixels.chunks_exact(4).any(|p| p == pixel));
    app.change_layer(Kind::Print, true);
    app.clear_layer(Kind::Print);
    let art = app.artwork.as_ref().unwrap();
    assert!(art.photo.is_none() && art.items.len() == 1);
    assert!(!app.doc.segments.is_empty() && !app.doc.dimensions.is_empty());
}

#[test]
fn eye_and_lock_are_distinct_targets_in_the_left_column() {
    let ctx = egui::Context::default();
    let mut app = drawing();
    let render = |app: &mut CadApp, events: Vec<egui::Event>| {
        let input = egui::RawInput {
            events,
            ..Default::default()
        };
        let mut row = None;
        let _ = ctx.run(input, |ctx| {
            egui::SidePanel::left("dock")
                .exact_width(248.)
                .show(ctx, |ui| {
                    app.show_layers(ui);
                    row = Some(ROWS.map(|kind| {
                        let id = ui.id().with(("layer", kind.label()));
                        [id.with(0usize), id.with(1usize), id.with("name")]
                            .map(|id| ctx.read_response(id).unwrap().rect.center())
                    }));
                });
        });
        row.unwrap()
    };
    let buttons = render(&mut app, vec![]);
    let pointer = |app: &mut CadApp, pos: Pos2, pressed: Option<bool>| {
        let mut events = vec![egui::Event::PointerMoved(pos)];
        if let Some(pressed) = pressed {
            events.push(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            });
        }
        render(app, events);
    };
    let click = |app: &mut CadApp, pos| {
        pointer(app, pos, Some(true));
        pointer(app, pos, Some(false));
    };
    click(&mut app, buttons[0][2]);
    assert!(app.active_layer == Some(Kind::Die));
    assert!(app
        .doc
        .segments
        .iter()
        .all(|s| app.selected.contains(&s.id)));
    assert!(app.doc.texts.iter().all(|s| app.selected.contains(&s.id)));
    assert!(!app.selected.contains(&app.doc.dimensions[0].id));
    click(&mut app, buttons[1][2]);
    assert!(app.active_layer == Some(Kind::Dims));
    assert_eq!(
        app.selected,
        app.doc.dimensions.iter().map(|d| d.id).collect()
    );
    click(&mut app, buttons[0][0]);
    click(&mut app, buttons[0][1]);
    assert!(app.layers.die.hidden && app.layers.die.locked);
    assert!(app.layers.dims.editable());
    click(&mut app, buttons[0][2]);
    assert!(app.selected.is_empty());
    assert!(app.layers.die.hidden && app.layers.die.locked);

    for col in [0, 1] {
        let flag = |layer: Layer| if col == 0 { layer.hidden } else { layer.locked };
        pointer(&mut app, buttons[3][col], Some(true));
        assert!(flag(app.layers.notes));
        pointer(&mut app, buttons[0][col], None);
        pointer(&mut app, buttons[2][col], None);
        pointer(&mut app, buttons[2][col], Some(false));
        assert!(ROWS.iter().all(|&k| flag(*app.layers.get_mut(k))));
        pointer(&mut app, buttons[0][col], Some(true));
        pointer(&mut app, buttons[3][col], Some(false));
        assert!(ROWS.iter().all(|&k| !flag(*app.layers.get_mut(k))));
        if col == 0 {
            assert!(app.layers.die.locked && !app.layers.notes.locked);
        }
    }
    assert!(app.layers == Layers::default());
}

#[test]
fn assigned_objects_keep_their_layer_across_save_hide_lock_and_clear() {
    let mut app = drawing();
    let id = app.doc.segments[0].id;
    let dim = app.doc.dimensions[0].id;
    app.selected.extend([id, dim]);
    app.add_layer();
    let k = Kind::Custom(0);
    app.layers.names.insert(k.index(), "Auxiliar".into());
    app.assign_layer(k);
    app.select_layer(Kind::Die);
    assert!(!app.selected.contains(&id));
    app.select_layer(k);
    assert_eq!(app.selected, HashSet::from([id, dim]));
    app.change_layer(k, false);
    assert!(app.selected.is_empty());
    app.select_all();
    assert!(!app.selected.contains(&id));
    app.change_layer(k, false);
    app.change_layer(k, true);
    let doc = app.visible_export();
    assert!(!doc.segments.iter().any(|s| s.id == id));
    assert!(doc.dimensions.is_empty());
    let saved = serde_json::to_vec(&app.project()).unwrap();
    let mut copy = CadApp::default();
    copy.restore_project(
        &egui::Context::default(),
        serde_json::from_slice(&saved).unwrap(),
    );
    assert!(copy.layers == app.layers);
    copy.change_layer(k, true);
    copy.clear_layer(Kind::Die);
    assert_eq!(copy.doc.segments.len(), 1);
    copy.select_layer(k);
    assert_eq!(copy.selected, HashSet::from([id, dim]));
    copy.assign_layer(Kind::Print);
    copy.clear_layer(k);
    assert_eq!(copy.doc.segments.len(), 1);
    copy.clear_layer(Kind::Print);
    assert!(copy.doc.segments.is_empty() && copy.doc.dimensions.is_empty());
}

#[test]
fn layer_arrow_and_inline_rename_use_separate_targets() {
    let mut app = drawing();
    let ctx = egui::Context::default();
    let id = app.doc.segments[0].id;
    app.selected.insert(id);
    app.add_layer();
    let kind = Kind::Custom(0);
    let frame = |app: &mut CadApp, events| {
        let mut row = egui::Id::NULL;
        let _ = ctx.run(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ctx| {
                egui::SidePanel::left("test")
                    .exact_width(248.)
                    .show(ctx, |ui| {
                        row = ui.id().with(("custom-layer", 0usize));
                        app.show_layers(ui);
                    });
            },
        );
        row
    };
    let row = frame(&mut app, vec![]);
    let enter = || egui::Event::Key {
        key: Key::Enter,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Default::default(),
    };
    frame(&mut app, vec![egui::Event::Text("Corte".into()), enter()]);
    assert_eq!(app.layers.name(kind), "Corte");
    frame(&mut app, vec![]);
    let click = |app: &mut CadApp, target| {
        let pos = ctx.read_response(target).unwrap().rect.center();
        for pressed in [true, false] {
            frame(
                app,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ],
            );
        }
    };
    click(&mut app, row.with(3usize));
    assert!(app.layers.owner(id, Kind::Die) == kind);
    click(&mut app, row.with("name"));
    click(&mut app, row.with("name"));
    assert!(app.layer_edit.is_some());
}
