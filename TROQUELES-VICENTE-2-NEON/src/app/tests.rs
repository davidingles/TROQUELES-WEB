use super::*;
use std::fs;

fn test_project(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("tv2-{}-{name}", std::process::id()));
    fs::write(&path, serde_json::to_vec(&Document::new()).unwrap()).unwrap();
    path
}

fn ctrl_s(app: &mut CadApp, ctx: &egui::Context) {
    let mut event = key_down(Key::S);
    if let egui::Event::Key { modifiers, .. } = &mut event {
        *modifiers = egui::Modifiers::CTRL;
    }
    shortcut_frame(app, ctx, vec![event]);
}

#[test]
fn ctrl_s_updates_only_the_active_project_and_keeps_open_order() {
    let ctx = egui::Context::default();
    let mut app = CadApp::default();
    let a = test_project("edición.tv2.JSON");
    let b = test_project("otro.json");
    let original_b = fs::read(&b).unwrap();
    app.open_recent_file(&ctx, a.clone());
    app.open_recent_file(&ctx, b.clone());
    app.switch_tab(0);
    app.doc.add_guide(GuideOrientation::Horizontal(15.75));
    app.board_thickness_mm = 2.5;
    assert!(app.has_unsaved_changes());
    ctrl_s(&mut app, &ctx);
    assert!(!app.has_unsaved_changes(), "{}", app.status);
    assert_eq!(app.last_project_path.as_ref(), Some(&a));
    let on_disk = project::load(&a, 4096).unwrap();
    assert_eq!(on_disk.document.guides[0].orientation, GuideOrientation::Horizontal(15.75));
    assert_eq!(on_disk.workspace.unwrap().thickness_mm, 2.5);
    assert_eq!(fs::read(&b).unwrap(), original_b);
    assert_eq!(app.recent_files.entries, [b.clone(), a.clone()]);
    assert!(!app.save_project_to(b.clone()));
    assert_eq!(app.last_project_path.as_ref(), Some(&a));
    app.next_tab();
    app.doc.add_guide(GuideOrientation::Vertical(22.));
    ctrl_s(&mut app, &egui::Context::default());
    assert_eq!(project::load(&b, 4096).unwrap().document.guides[0].orientation, GuideOrientation::Vertical(22.));
    fs::remove_file(a).unwrap();
    fs::remove_file(b).unwrap();
}

#[test]
fn ctrl_s_and_save_menu_update_the_same_project_without_changing_its_name() {
    let ctx = egui::Context::default();
    let mut app = CadApp::default();
    let path = test_project("menu.json");
    app.open_recent_file(&ctx, path.clone());
    app.doc.add_guide(GuideOrientation::Vertical(3.));
    cad_frame(&mut app, &ctx, vec![]);
    let button = ctx.read_response(egui::Id::new("save_export_button")).unwrap();
    click_canvas(&mut app, &ctx, button.rect.center(), egui::PointerButton::Primary);
    let frame = cad_frame(&mut app, &ctx, vec![]);
    let option = |label: &str| frame.shapes.iter().find_map(|s| match &s.shape {
        egui::Shape::Text(t) if t.galley.text() == label && s.clip_rect.contains(t.pos) => Some(t.pos),
        _ => None,
    }).unwrap_or_else(|| panic!("Falta la opción {label}"));
    let save = option("Guardar proyecto  Ctrl+S");
    assert!(option("Guardar como…").y > save.y);
    click_canvas(&mut app, &ctx, save + egui::vec2(4., 5.), egui::PointerButton::Primary);
    assert_eq!(project::load(&path,4096).unwrap().document.guides.len(), 1);
    app.doc.add_guide(GuideOrientation::Vertical(12.));
    ctrl_s(&mut app, &ctx);
    assert_eq!(project::load(&path,4096).unwrap().document.guides.len(), 2);
    assert_eq!(app.last_project_path.as_ref(), Some(&path));
    fs::remove_file(path).unwrap();
}

#[test]
fn ctrl_s_preserves_imports_and_tracks_the_save_as_destination() {
    let ctx = egui::Context::default();
    let mut app = CadApp::default();
    assert!(app.project_save_target().is_none());
    for ext in ["cim", "DWG", "svg", "dxf", "pdf", "AI"] {
        app.last_project_path = Some(PathBuf::from(format!("original.{ext}")));
        assert!(app.project_save_target().is_none());
    }
    let source = std::env::temp_dir().join(format!("tv2-save-as-{}.cim", std::process::id()));
    let data = io_cad::cim::tests::example();
    fs::write(&source, &data).unwrap();
    app.last_project_path = None;
    app.open_recent_file(&ctx, source.clone());
    assert!(!app.save_project_to(source.clone()));
    let saved = source.with_extension("tv2.json");
    assert!(app.save_project_to(saved.clone()));
    app.doc.add_guide(GuideOrientation::Vertical(77.));
    ctrl_s(&mut app, &ctx);
    assert_eq!(project::load(&saved,4096).unwrap().document.guides.last().unwrap().orientation, GuideOrientation::Vertical(77.));
    assert_eq!(fs::read(&source).unwrap(), data);
    assert_eq!(app.recent_files.entries, [source.clone()]);
    fs::remove_file(source).unwrap();
    fs::remove_file(saved).unwrap();
}

#[test]
fn ctrl_s_failure_leaves_unsaved_changes_and_the_original_target() {
    let ctx = egui::Context::default();
    let mut app = CadApp::default();
    let path = std::env::temp_dir().join(format!("tv2-missing-parent-{}", std::process::id())).join("caja.json");
    app.last_project_path = Some(path.clone());
    app.doc.add_guide(GuideOrientation::Vertical(2.));
    ctrl_s(&mut app, &ctx);
    assert!(app.status.contains("No se pudo guardar"));
    assert!(app.has_unsaved_changes());
    assert_eq!(app.last_project_path.as_ref(), Some(&path));
    assert!(app.recent_files.entries.is_empty());
}

#[test]
fn recent_ten_unmodified_opens_survive_restart_and_both_clocks_work() {
    let ctx = egui::Context::default();
    let mut app = CadApp::default();
    let settings = std::env::temp_dir().join(format!("tv2-history-{}.json", std::process::id()));
    let legacy = settings.with_extension("missing");
    app.recent_files = recent::History::from_file(settings.clone(), &legacy);
    let paths: Vec<_> = (0..12).map(|i| test_project(&format!("sin-cambios-{i}.json"))).collect();
    let untouched = fs::read(&paths[5]).unwrap();
    for path in &paths {
        app.open_recent_file(&ctx, path.clone());
        assert!(!app.has_unsaved_changes());
    }
    let expected: Vec<_> = paths.iter().rev().take(10).cloned().collect();
    assert_eq!(app.recent_files.entries, expected);
    let bad = settings.with_extension("bad.json");
    fs::write(&bad, b"{").unwrap();
    app.open_recent_file(&ctx, bad.clone());
    assert_eq!(app.recent_files.entries, expected);
    app.open_recent_file(&ctx, paths[5].clone());
    assert_eq!(app.tab_number, 6);
    assert_eq!(app.recent_files.entries.len(), 10);
    assert_eq!(app.recent_files.entries[0], paths[5]);
    assert_eq!(app.recent_files.entries[1], paths[11]);
    assert_eq!(fs::read(&paths[5]).unwrap(), untouched);
    let mut restarted = CadApp::default();
    restarted.recent_files = recent::History::from_file(settings.clone(), &legacy);
    assert_eq!(restarted.recent_files.entries, app.recent_files.entries);
    cad_frame(&mut restarted, &ctx, vec![]);
    cad_frame(&mut restarted, &ctx, vec![]);
    for (i, button) in ["recent_projects", "recent_search"].iter().enumerate() {
        let response = ctx.read_response(egui::Id::new(*button)).unwrap();
        let wanted = restarted.recent_files.entries[9].clone();
        click_canvas(&mut restarted, &ctx, response.rect.center(), egui::PointerButton::Primary);
        let frame = cad_frame(&mut restarted, &ctx, vec![]);
        let rows: Vec<_> = frame.shapes.iter().filter_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text().contains(".  tv2-") && s.clip_rect.contains(t.pos) => Some(t.pos),
            _ => None,
        }).collect();
        assert_eq!(rows.len(), 10, "{button}");
        if i == 0 {
            click_canvas(&mut restarted, &ctx, rows[9] + egui::vec2(12., 5.), egui::PointerButton::Primary);
        } else {
            cad_frame(&mut restarted, &ctx, vec![key_down(Key::ArrowUp)]);
            cad_frame(&mut restarted, &ctx, vec![key_down(Key::Enter)]);
        }
        assert_eq!(restarted.last_project_path.as_ref(), Some(&wanted), "{button}");
        assert_eq!(restarted.recent_files.entries[0], wanted);
    }
    for path in paths { fs::remove_file(path).unwrap(); }
    fs::remove_file(bad).unwrap();
    fs::remove_file(settings).unwrap();
}

#[test]
fn recent_imports_old_list_and_keeps_ai_pdf_and_cim_without_duplicates() {
    let old = std::env::temp_dir().join(format!("tv2-legacy-{}.json", std::process::id()));
    let new = old.with_extension("new.json");
    fs::write(&old, br#"["caja.ai","dibujo.PDF","plano.cim","caja.ai","invalido.jpg","troquel.DWG","archivo.dxf","logo.svg","prueba.json"]"#).unwrap();
    let history = recent::History::from_file(new.clone(), &old);
    assert_eq!(history.entries.len(), 7);
    assert_eq!(history.entries[1], PathBuf::from("dibujo.PDF"));
    assert_eq!(recent::History::from_file(new.clone(), &old).entries, history.entries);
    fs::remove_file(old).unwrap();
    fs::remove_file(new).unwrap();
}

#[test]
fn dropped_cim_preserves_work_layers_and_editable_vectors() {
    let ctx = egui::Context::default();
    let mut app = CadApp::default();
    app.doc.add_guide(GuideOrientation::Vertical(12.));
    let original = app.doc.snapshot();
    let path = std::env::temp_dir().join(format!("tv2-ñ-{}.CIM", std::process::id()));
    let drop_file = |app: &mut CadApp| {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1440., 900.))),
            dropped_files: vec![egui::DroppedFile {
                path: Some(path.clone()), ..Default::default()
            }],
            ..Default::default()
        };
        let frame = ctx.run(input, |ctx| app.draw_frame(ctx));
        assert!(frame.shapes.iter().any(|s| {
            matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == "CIM" && s.clip_rect.contains(t.pos))
        }));
    };
    fs::write(&path, b"incompleto").unwrap();
    drop_file(&mut app);
    assert!(app.status.contains("CIM"));
    assert_eq!(app.doc.snapshot(), original);
    assert_eq!(app.tab_number, 1);
    let bytes = io_cad::cim::tests::example();
    fs::write(&path, &bytes).unwrap();
    drop_file(&mut app);
    assert_eq!(app.tab_number, 2);
    assert_eq!(app.last_project_path.as_ref(), Some(&path));
    assert!(app.recent_files.entries.contains(&path));
    assert!(!app.has_unsaved_changes());
    let visible = app.visible_export();
    assert_eq!(visible.segments.len(), 2);
    assert!(visible.texts.is_empty());
    let aux = LayerKind::Custom(1);
    let mark = Vec2::new(0., 254.);
    assert!(app.spatial.snap(&app.doc, mark, 0.1).kind.is_none());
    app.change_layer(aux, true);
    assert!(app.spatial.snap(&app.doc, mark, 0.1).kind.is_some());
    assert_eq!(app.visible_export().texts[0].content, "Cañón");
    app.change_layer(aux, true);
    let saved = path.with_extension("tv2.json");
    project::save(&saved, &app.project()).unwrap();
    let mut copy = CadApp::default();
    copy.restore_project(&ctx, project::load(&saved, 4096).unwrap());
    assert!(copy.layers == app.layers);
    assert_eq!(copy.visible_export().snapshot(), visible.snapshot());
    assert!(copy.spatial.snap(&copy.doc, mark, 0.1).kind.is_none());
    app.next_tab();
    assert_eq!(app.doc.snapshot(), original);
    drop_file(&mut app);
    assert_eq!(app.tab_number, 2);
    assert_eq!(fs::read(&path).unwrap(), bytes);
    fs::remove_file(path).unwrap();
    fs::remove_file(saved).unwrap();
}

#[test]
fn dropped_json_opens_once_and_invalid_json_keeps_document() {
    let ctx = egui::Context::default();
    let mut app = CadApp::default();
    let doc = templates::generate_b1_box(&B1Params::default());
    let path = std::env::temp_dir().join(format!("tv2-drop-{}.tv2.JSON", std::process::id()));
    fs::write(&path, serde_json::to_vec(&doc).unwrap()).unwrap();
    let drop_file = |app: &mut CadApp, path: &PathBuf| {
        ctx.input_mut(|i| i.raw.dropped_files.push(egui::DroppedFile {
            path: Some(path.clone()),
            ..Default::default()
        }));
        app.handle_project_drop(&ctx);
        assert!(ctx.input(|i| i.raw.dropped_files.is_empty()));
    };
    drop_file(&mut app, &path);
    assert_eq!(app.last_project_path.as_ref(), Some(&path));
    assert_eq!(app.doc.snapshot(), doc.snapshot());
    let invalid = path.with_extension("invalid.json");
    fs::write(&invalid, "{").unwrap();
    drop_file(&mut app, &invalid);
    assert_eq!(app.last_project_path.as_ref(), Some(&path));
    fs::remove_file(invalid).unwrap();
    let broken_dwg = path.with_extension("DWG");
    fs::write(&broken_dwg, b"AC1032").unwrap();
    drop_file(&mut app, &broken_dwg);
    assert!(app.status.contains("DWG"));
    assert_eq!(app.last_project_path.as_ref(), Some(&path));
    fs::remove_file(broken_dwg).unwrap();
    fs::remove_file(path).unwrap();
    assert_eq!(app.doc.snapshot(), doc.snapshot());
    assert!(!app.status.starts_with("Diseño abierto"));
}

#[test]
fn projects_cycle_in_order_and_keep_independent_history_and_view() {
    let mut app = CadApp::default();
    let ctx = egui::Context::default();
    app.doc.push_undo();
    app.doc.add_guide(GuideOrientation::Vertical(42.));
    app.cam.zoom = 7.;
    app.fold_progress = 0.63;
    app.library.active_model_num = Some(88);
    app.library.search = "estuche".into();
    app.last_project_path = Some("primero.tv2.json".into());
    app.new_tab();
    assert!(app.doc.guides.is_empty() && !app.doc.can_undo() && app.last_project_path.is_none());
    assert_eq!(app.library.search, "estuche");
    assert_eq!(app.library.active_model_num, None);
    app.cam.zoom = 3.;
    app.new_tab();
    assert_eq!(app.tab_number, 3);
    app.next_tab();
    assert_eq!(app.tab_number, 1);
    assert_eq!(app.cam.zoom, 7.);
    assert_eq!(app.fold_progress, 0.63);
    assert_eq!(app.library.active_model_num, Some(88));
    assert!(app.doc.undo());
    assert!(app.doc.guides.is_empty());
    app.next_tab();
    assert_eq!(app.cam.zoom, 3.);
    assert!(!app.doc.can_redo());
    app.close_tab(2);
    assert_eq!(app.tab_number, 2);
    app.open_recent_file(&ctx, "primero.tv2.json".into());
    assert_eq!(app.tab_number, 1);
    assert!(app.doc.can_redo());
    app.close_tab(0);
    assert_eq!(app.tab_number, 2);
    app.close_tab(0);
    assert_eq!(app.tab_number, 4);
    assert!(!app.has_unsaved_changes());
}

#[test]
fn opening_a_project_keeps_unsaved_work_and_reuses_an_existing_tab() {
    let mut app = CadApp::default();
    let ctx = egui::Context::default();
    app.doc.add_guide(GuideOrientation::Vertical(10.));
    let path = std::env::temp_dir().join(format!("tv2-tabs-{}.json", std::process::id()));
    let doc = templates::generate_b1_box(&B1Params::default());
    fs::write(&path, serde_json::to_vec(&doc).unwrap()).unwrap();
    app.open_recent_file(&ctx, path.clone());
    assert_eq!(app.doc.snapshot(), doc.snapshot());
    app.doc.add_guide(GuideOrientation::Horizontal(123.));
    app.next_tab();
    assert_eq!(app.doc.guides[0].orientation, GuideOrientation::Vertical(10.));
    app.open_recent_file(&ctx, path.clone());
    fs::remove_file(path).unwrap();
    assert_eq!(app.tab_number, 2);
    assert_eq!(app.doc.guides.last().unwrap().orientation, GuideOrientation::Horizontal(123.));
}

#[test]
fn palette_converts_selected_and_clicked_segments_to_native_guides() {
    let mut app = CadApp::default();
    let a = app.doc.add_segment(Vec2::ZERO, Vec2::new(0., 50.), StrokeKind::Cut, None, None).unwrap();
    let b = app.doc.add_segment(Vec2::ZERO, Vec2::new(50., 0.), StrokeKind::Fold, None, None).unwrap();
    let c = app.doc.add_segment(Vec2::ZERO, Vec2::new(50., 50.), StrokeKind::Cut, None, None).unwrap();
    app.selected.extend([a, b]);
    app.activate_paint(geometry::GUIDE_RGB);
    assert_eq!(app.doc.guides[0].orientation, GuideOrientation::Vertical(0.));
    assert_eq!(app.doc.guides[1].orientation, GuideOrientation::Horizontal(0.));
    assert_eq!(app.doc.segments.len(), 1);
    app.spatial.ensure_fresh(&app.doc);
    let at = Vec2::new(30., 30.);
    app.handle_canvas_click(at, at, 1., false, false);
    assert!(app.doc.segments.is_empty());
    assert_eq!(app.doc.guides[2].id, c);
    assert_eq!(app.doc.guides[2].orientation, GuideOrientation::Angled { origin: Vec2::ZERO, angle_deg: 45. });
    assert!(app.doc.undo());
    assert_eq!(app.doc.segments.len(), 1);
    assert!(app.doc.undo());
    assert_eq!(app.doc.segments.len(), 3);
    assert!(app.doc.guides.is_empty());
}

#[test]
fn tab_strip_handles_new_click_and_keyboard_without_a_native_window() {
    let mut app = CadApp::default();
    let ctx = egui::Context::default();
    let frame = |app: &mut CadApp, events| {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, EguiVec2::new(960., 620.))),
            events,
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            app.project_tabs(ctx, Color32::BLACK, Color32::WHITE);
            assert!(ctx.available_rect().top() < 50.);
        });
    };
    frame(&mut app, vec![]);
    let pos = Pos2::new(45., 12.);
    for pressed in [true, false] {
        frame(&mut app, vec![egui::Event::PointerMoved(pos), egui::Event::PointerButton {
            pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
        }]);
    }
    assert_eq!(app.tab_number, 2);
    for (key, expected) in [(Key::Tab, 1), (Key::N, 3)] {
        shortcut_frame(&mut app, &ctx, vec![egui::Event::Key {
            key, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::CTRL,
        }]);
        assert_eq!(app.tab_number, expected);
    }
    app.finish_close_shortcut(&ctx, false, rfd::MessageDialogResult::Cancel);
    assert_eq!(app.tab_number, 3);
    app.finish_close_shortcut(&ctx, false, rfd::MessageDialogResult::Ok);
    assert_eq!(app.tab_number, 2);
    for accept in [false,true] {
        let out=ctx.run(Default::default(),|ctx| {
            app.finish_close_shortcut(ctx,true,if accept {rfd::MessageDialogResult::Ok}else{rfd::MessageDialogResult::Cancel});
        });
        assert_eq!(out.viewport_output.values().any(|v|v.commands.contains(&egui::ViewportCommand::Close)),accept);
    }
}

fn tray_with_hinges() -> CadApp {
    let mut app = CadApp::default();
    app.view_mode = ViewMode::Split;
    app.replace_document(
        io_cad::import_svg(include_str!("../../ejemplos/Bandeja-ASTRA.svg")).unwrap(),
    );
    app.ensure_mesh_3d();
    app.fold_pick_mode = FoldPickMode::ManualFold;
    app.animation_cleared = true;
    app.manual_fold_enabled = true;
    app
}

#[test]
fn manual_creation_overlap_and_one_undo_per_gesture() {
    let mut app = tray_with_hinges();
    let axes = app.cached_mesh_3d.hinges_3d.clone();
    app.handle_3d_hinge_pick(axes[0]);
    assert_eq!(app.fold_tracks[0].keyframes.len(), 1);
    assert_eq!(app.fold_tracks[0].eval_deg(1.0), 0.0);
    assert!(app.undo_fold());
    assert!(app.manual_fold_pts.is_empty() && app.fold_order_pts.is_empty());
    assert!(app.redo_fold());
    app.fold_progress = 0.8;
    let before = app.fold_undo_stack.len();
    for angle in [15., 37., 90.] {
        app.apply_viewport_3d_result(viewport_3d::Viewport3DResult {
            fold_edit_started: angle == 15.,
            set_active_step_signed_angle: Some(angle),
            ..Default::default()
        });
    }
    assert_eq!(app.fold_undo_stack.len(), before + 1);
    assert_eq!(app.fold_tracks[0].keyframes.len(), 2);
    let ctx = egui::Context::default();
    app.apply_history(&ctx, false);
    assert_eq!(app.fold_tracks[0].keyframes.len(), 1);
    app.apply_history(&ctx, true);
    let first = app.fold_tracks[0].keyframes.clone();
    app.fold_progress = 0.30;
    app.handle_3d_hinge_pick(axes[1]);
    assert_eq!(app.fold_progress, 0.30);
    assert_eq!(app.fold_tracks[1].keyframes[0].t, 0.15);
    app.fold_progress = 1.20;
    app.apply_active_step_signed_angle(-90.);
    assert_eq!(app.fold_tracks[0].keyframes, first);
    assert_eq!(app.fold_tracks[1].keyframes.len(), 2);
    assert!((app.fold_tracks[0].eval_deg(0.30) - 67.5).abs() < 1e-6);
    assert!((app.fold_tracks[1].eval_deg(0.30) + 30.).abs() < 1e-6);
    app.handle_3d_hinge_pick(axes[0]);
    assert_eq!(app.fold_tracks.len(), 2);
    assert_eq!(app.selected_fold_track, Some(0));
    assert_eq!(app.fold_progress, 1.20);
}

#[test]
fn six_hundred_frames_keep_adjacent_keys_and_restore_selection_on_undo() {
    let mut app = tray_with_hinges();
    app.fold_total_frames = 600;
    let first = app.cached_mesh_3d.hinges_3d[0];
    app.handle_3d_hinge_pick(first);
    for frame in 1..=4 {
        app.fold_progress = frame as f64 / 300.;
        app.apply_active_step_signed_angle(frame as f64);
    }
    assert_eq!(app.fold_tracks[0].keyframes.len(), 5);
    app.selected_keyframes = vec![(0, 1), (0, 3), (0, 3)];
    app.delete_selected_keyframes();
    let angles = app.fold_tracks[0]
        .keyframes
        .iter()
        .map(|k| k.angle_deg)
        .collect::<Vec<_>>();
    assert_eq!(angles, [0., 2., 4.]);
    assert!(app.undo_fold());
    assert_eq!(app.fold_tracks[0].keyframes.len(), 5);
    assert_eq!(app.selected_keyframes.len(), 3);
    app.apply_viewport_3d_result(viewport_3d::Viewport3DResult {
        set_frames: Some(20),
        fold_edit_started: true,
        ..Default::default()
    });
    assert!(app.undo_fold());
    assert_eq!(app.fold_total_frames, 600);
}

#[test]
fn remove_multiple_tracks_without_changing_the_other_hinge() {
    let mut app = tray_with_hinges();
    let axes = app.cached_mesh_3d.hinges_3d.clone();
    for &axis in &axes {
        app.handle_3d_hinge_pick(axis);
    }
    app.selected_fold_track = Some(2);
    app.selected_keyframes = vec![(1, 0), (0, 0)];
    assert!(app.delete_selected_keyframes());
    assert_eq!(app.selected_fold_track, Some(0));
    assert_eq!(app.fold_tracks[0].hinge_pt, Some(axes[2].mid_2d));
    assert_eq!(app.manual_fold_pts.len(), 2);
    assert_eq!(app.fold_order_pts.len(), 2);
    assert!(app.undo_fold());
    assert_eq!(app.fold_tracks.len(), 4);
    assert_eq!(app.selected_fold_track, Some(2));
}

#[test]
fn zero_key_on_rerooted_base_stays_flat_through_rotation_and_flip() {
    let mut app = tray_with_hinges();
    let support = app.cached_mesh_3d.hinges_3d[0].child_face_id;
    app.set_support_face_by_id(support, None);
    let base = app.planar.base_face_id.unwrap();
    app.fold_progress = 0.70;
    app.handle_3d_face_pick(base, None);
    assert_eq!(app.fold_tracks.len(), 1);
    assert_eq!(app.resolve_keyframe_tracks()[0].0, support);
    for (rotation, horizontal, vertical) in [
        (0, false, false),
        (1, false, false),
        (0, true, false),
        (0, false, true),
    ] {
        if rotation != 0 || horizontal || vertical {
            app.transform_dieline(rotation, horizontal, vertical);
        }
        app.ensure_mesh_3d();
        let mid = app.fold_tracks[0].hinge_pt.unwrap();
        let h = app
            .cached_mesh_3d
            .hinges_3d
            .iter()
            .find(|h| h.mid_2d.dist(mid) < 1e-6)
            .unwrap();
        assert!(h.current_angle_deg.abs() < 1e-6);
        assert_eq!(app.fold_progress, 0.70);
    }
}

#[test]
fn history_limit_and_negative_only_reset() {
    let mut app = tray_with_hinges();
    app.manual_fold_enabled = false;
    app.negative_fold_pts.push(Vec2::ZERO);
    app.action_reset_total_3d();
    assert!(app.undo_fold());
    assert_eq!(app.negative_fold_pts.len(), 1);
    for _ in 0..110 {
        app.push_fold_undo();
    }
    assert_eq!(app.fold_undo_stack.len(), 100);
    assert!(!app.redo_fold());
}

#[test]
fn fast_file_shortcuts_use_keydown_modifiers_and_respect_copy_mode() {
    let press = |key, modifiers, pressed, repeat| egui::Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat,
        modifiers,
    };
    for key in [Key::O, Key::S, Key::N, Key::W, Key::Q, Key::Tab] {
        let down = press(key, egui::Modifiers::CTRL, true, false);
        let up = press(key, egui::Modifiers::NONE, false, false);
        assert_eq!(CadApp::project_shortcut(&[down, up]), Some(key));
        for modifiers in [
            egui::Modifiers::NONE,
            egui::Modifiers::CTRL | egui::Modifiers::SHIFT,
            egui::Modifiers::CTRL | egui::Modifiers::ALT,
        ] {
            assert_eq!(
                CadApp::project_shortcut(&[press(key, modifiers, true, false)]),
                None
            );
        }
        let held = press(key, egui::Modifiers::CTRL, true, true);
        assert_eq!(CadApp::project_shortcut(&[held]), None);
    }
}

#[test]
fn imported_tray_folds_from_cached_2d_and_preserves_manual_reset() {
    let svg = r##"<svg width="300mm" viewBox="0 0 300 200">
        <path stroke="#005cc5" d="M50 0H250V50H300V150H250V200H50V150H0V50H50Z"/>
        <path stroke="#e52222" d="M50 50H250V150H50Z"/>
    </svg>"##;
    let mut app = CadApp::default();
    app.replace_document(io_cad::import_svg(svg).unwrap());
    app.spatial.ensure_fresh(&app.doc);
    assert_eq!((app.spatial.cut_mm, app.spatial.fold_mm), (1000.0, 600.0));
    app.planar
        .ensure_updated_with_auto_base(&app.doc, None, false);
    assert_eq!(app.planar.faces.len(), 5);
    assert_eq!(app.planar.hinges.len(), 4);
    assert!(app.planar.base_face_id.is_none());
    app.view_mode = ViewMode::Split;
    app.fold_progress = 1.0;
    app.ensure_mesh_3d();
    let height = |app: &CadApp| {
        app.cached_mesh_3d
            .tris
            .iter()
            .flat_map(|t| [t.a.z, t.b.z, t.c.z])
            .fold(0.0, f64::max)
    };
    assert!(app.planar.base_face_id.is_some());
    // By default, 3D has NO automatic animation: even at fold_progress = 1.0 the tray stays flat!
    assert!(
        height(&app) < 3.0,
        "By default 3D must stay flat without automatic animation, got Z = {}",
        height(&app)
    );
    // Explicitly triggering 'Animación automática' activates coherent folding to 90°!
    app.action_auto_animate_3d();
    app.fold_progress = 1.0;
    app.ensure_mesh_3d();
    assert!((49.0..53.0).contains(&height(&app)), "Z = {}", height(&app));
    app.action_reset_total_3d();
    app.fold_progress = 1.0;
    app.ensure_mesh_3d();
    assert!(height(&app) < 3.0);
}

#[test]
fn double_flaps_replace_previous_rows_and_highlight_only_the_chosen_side() {
    let mut app = CadApp::default();
    app.load_template_doc(templates::generate_b1_sin_retranqueos(200., 300., 150.), "B1");
    let base = app.planar.faces[app.planar.base_face_id.unwrap()].clone();
    for mode in [0, 1, 2, 0] {
        app.select_part_card(PartKind::DoubleFlaps);
        app.parts.draft_op.as_mut().unwrap().params.count = mode;
        app.apply_parts_rebuild();
        assert!(app.parts.error_msg.is_none(), "{:?}", app.parts.error_msg);
        let draft = app.parts.draft_op.as_ref().unwrap();
        let ids = parts::affected_faces_for_hover(&app.planar, draft.kind, None, Some(&draft.params));
        assert_eq!(ids.len(), if mode == 0 { 8 } else { 4 });
        let mut checked = 0;
        for f in &app.planar.faces {
            let active = if f.centroid.y > base.bbox_max.y {
                mode != 2
            } else if f.centroid.y < base.bbox_min.y {
                mode != 1
            } else {
                continue;
            };
            assert_eq!(ids.contains(&f.id), active);
            let expected = if !active { 100. } else if f.bbox_max.x - f.bbox_min.x < 250. { 148. } else { 198. };
            assert!((f.bbox_max.y - f.bbox_min.y - expected).abs() < 0.01);
            checked += 1;
        }
        assert_eq!(checked, 8);
        let preview = app.doc.segments.clone();
        app.commit_draft_part();
        assert_eq!(app.parts.applied_ops.len(), 1);
        assert_eq!(app.doc.segments, preview);
    }
}

#[test]
fn b1_catalog_stays_with_base_until_external_edit() {
    let mut app = CadApp::default();
    app.load_template_doc(templates::generate_b1_sin_retranqueos(200., 300., 150.), "B1");
    app.select_part_card(PartKind::NarrowFlaps);
    app.commit_draft_part();
    app.select_part_card(PartKind::Chamfer);
    let incomplete = PlanarGraph::default();
    let cards = app.parts.cards(&incomplete);
    assert!(cards.contains(&PartKind::NarrowFlaps));
    for kind in [PartKind::ThumbNotch, PartKind::TabLock, PartKind::SideLocks] {
        assert!(!cards.contains(&kind));
    }
    app.parts.sync_external_doc_change(app.doc.revision + 1);
    assert_eq!(app.parts.cards(&incomplete), PartKind::ALL);
}

#[test]
fn b1_cards_preview_cancel_reedit_and_restore() {
    let mut app = CadApp::default();
    app.load_template_doc(templates::generate_b1_sin_retranqueos(69.2, 103.4, 76.1), "B1");
    let original = app.doc.segments.clone();
    app.parts.selected_face_centroids = vec![app.planar.faces[0].centroid, app.planar.faces[1].centroid];
    app.select_part_card(PartKind::NarrowFlaps);
    app.commit_draft_part();
    let narrow = app.doc.segments.clone();
    assert_ne!(narrow, original);
    app.select_part_card(PartKind::NarrowFlaps);
    assert_eq!(app.doc.segments, narrow);
    app.cancel_draft_part();
    assert_eq!(app.doc.segments, narrow);
    app.select_part_card(PartKind::Setbacks);
    for mm in [0.0, 0.5, 1.0, 1.5, 2.0, 5.0, 10.0, 2.0] {
        app.parts.draft_op.as_mut().unwrap().params.size = mm;
        app.apply_parts_rebuild();
        assert!(app.parts.error_msg.is_none(), "{:?}", app.parts.error_msg);
        assert_eq!((app.planar.solid_face_count(), app.planar.hinges.len()), (13,12), "{mm}");
    }
    app.commit_draft_part();
    app.select_part_card(PartKind::DoubleFlaps);
    assert!(app.parts.error_msg.is_none(), "{:?}", app.parts.error_msg);
    assert_eq!((app.planar.solid_face_count(), app.planar.hinges.len()), (13,12));
    app.select_part_card(PartKind::Original);
    assert_eq!(app.doc.segments, original);
}

#[test]
fn changes_are_detected_beyond_the_geometry_revision() {
    let mut app = CadApp::default();
    assert!(!app.has_unsaved_changes());
    app.load_template_doc(templates::generate_b1_box(&B1Params::default()), "B1");
    assert!(!app.has_unsaved_changes());
    app.fold_progress = 0.6;
    assert!(!app.has_unsaved_changes());
    app.board_thickness_mm = 5.0;
    assert!(app.has_unsaved_changes());
    app.clean_project = Some(app.project_signature());
    app.negative_fold_pts.push(Vec2::ZERO);
    assert!(app.has_unsaved_changes());
    app.clean_project = Some(app.project_signature());
    app.doc.add_text(Vec2::ZERO, "A".into(), 5.0, [0; 3]);
    assert!(app.has_unsaved_changes());
}

#[test]
fn project_roundtrip_preserves_editable_artwork_and_folds() {
    let ctx = egui::Context::default();
    let mut app = CadApp::default();
    app.load_template_doc(templates::generate_b1_box(&B1Params::default()), "B1");
    app.fold_progress = 0.75;
    app.fold_total_frames = 180;
    app.board_material = BoardMaterial::WhiteKraft;
    app.board_thickness_mm = 3.0;
    app.support_face_pt = Some(app.planar.faces[0].centroid);
    app.fold_tracks.push(FoldTrack {
        pt: app.planar.faces[1].centroid,
        hinge_pt: None,
        keyframes: vec![fold_3d::FoldKeyframe {
            t: 0.5,
            angle_deg: 66.0,
        }],
        awaiting_initial_angle: false,
    });
    app.create_blank_artwork(&ctx);
    let art = app.artwork.as_mut().unwrap();
    art.items.push(renderer_2d::PaintItem {
        layer: Default::default(),
        kind: renderer_2d::PaintItemKind::Text {
            pos: Vec2::ZERO,
            text: "Caja nº 1".into(),
            height_mm: 12.0,
        },
        rgba: [255, 0, 0, 255],
        rotation_deg: 30.0,
    });
    art.pixels[10] = 123;
    let path = std::env::temp_dir().join(format!("tv2-{}-prueba-ñ.tv2.json", std::process::id()));
    project::save(&path, &app.project()).unwrap();
    // Older builds must still recognize the document fields at the top level.
    let old: Document = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(old.snapshot(), app.doc.snapshot());
    let saved = project::load(&path, 8192).unwrap();
    fs::remove_file(path).unwrap();
    let mut restored = CadApp::default();
    restored.restore_project(&ctx, saved);
    assert_eq!(restored.doc.snapshot(), app.doc.snapshot());
    assert_eq!(restored.planar.base_face_id, app.planar.base_face_id);
    assert_eq!(restored.fold_progress, app.fold_progress);
    assert_eq!(restored.fold_total_frames, app.fold_total_frames);
    assert_eq!(restored.board_material, app.board_material);
    assert_eq!(restored.board_thickness_mm, app.board_thickness_mm);
    assert_eq!(restored.support_face_pt, app.support_face_pt);
    assert_eq!(
        restored.fold_tracks[0].keyframes,
        app.fold_tracks[0].keyframes
    );
    let art = restored.artwork.as_ref().unwrap();
    assert_eq!(art.pixels[10], 123);
    assert_eq!(art.items.len(), 1);
    assert!(restored
        .build_animated_glb_bytes()
        .unwrap()
        .starts_with(b"glTF"));
}

#[test]
fn replacing_same_revision_refreshes_hits_faces_and_mesh() {
    let mut app = CadApp::default();
    app.view_mode = ViewMode::Split;
    let rectangle = |width| {
        let mut doc = Document::new();
        geometry::add_rectangle(
            &mut doc,
            Vec2::ZERO,
            Vec2::new(width, 50.0),
            StrokeKind::Cut,
            None,
        )
        .unwrap();
        doc
    };
    app.load_template_doc(rectangle(100.0), "primero");
    app.ensure_mesh_3d();
    let p = Vec2::new(100.0, 25.0);
    assert!(app.spatial.nearest_segment(&app.doc, p, 0.1).is_some());
    assert!(!app.cached_mesh_3d.tris.is_empty());
    app.artwork_undo.push(None);
    app.selected.insert(1);
    app.load_template_doc(rectangle(200.0), "segundo");
    assert!(app.artwork_undo.is_empty());
    assert!(app.selected.is_empty());
    assert!(app.spatial.nearest_segment(&app.doc, p, 0.1).is_none());
    assert_eq!(app.planar.faces[0].area_mm2, 10000.0);
    assert!(app.cached_mesh_3d.tris.is_empty());
    app.ensure_mesh_3d();
    assert!(!app.cached_mesh_3d.tris.is_empty());
}

#[test]
fn bad_texture_is_rejected_before_replacing_the_document() {
    let mut app = CadApp::default();
    app.create_blank_artwork(&egui::Context::default());
    let mut project = app.project();
    project
        .workspace
        .as_mut()
        .unwrap()
        .artwork
        .as_mut()
        .unwrap()
        .tex_w = usize::MAX;
    let path = std::env::temp_dir().join(format!("tv2-{}-damaged.json", std::process::id()));
    fs::write(&path, serde_json::to_vec(&project).unwrap()).unwrap();
    assert!(project::load(&path, 8192).is_err());
    fs::remove_file(path).unwrap();
}

#[test]
fn numbered_folds_assign_overwrite_reject_base_and_remove() {
    let mut app = CadApp::default();
    app.load_template_doc(
        templates::generate_tray(&templates::TrayParams::default()),
        "Bandeja",
    );
    app.planar
        .ensure_updated_with_auto_base(&app.doc, app.preferred_base_pt, true);
    let base_id = app.planar.base_face_id.expect("tray must have base");
    let flaps: Vec<usize> = (0..app.planar.faces.len())
        .filter(|&f| f != base_id)
        .collect();
    assert!(flaps.len() >= 3);

    // Base face cannot be assigned a fold number
    assert!(!app.assign_numbered_fold_face(base_id, 1));
    assert!(app.resolve_numbered_steps().is_empty());

    // Same number can be assigned to multiple areas (simultaneous folding)
    assert!(app.assign_numbered_fold_face(flaps[0], 1));
    assert!(app.assign_numbered_fold_face(flaps[1], 1));
    assert_eq!(
        app.resolve_numbered_steps(),
        vec![(flaps[0], 1), (flaps[1], 1)]
    );

    // Dragging a new number onto an already-numbered area overwrites it
    assert!(app.assign_numbered_fold_face(flaps[1], 2));
    assert_eq!(
        app.resolve_numbered_steps(),
        vec![(flaps[0], 1), (flaps[1], 2)]
    );

    // Removing one area leaves the other intact
    assert!(app.remove_numbered_fold_face(flaps[0]));
    assert_eq!(app.resolve_numbered_steps(), vec![(flaps[1], 2)]);

    // Clearing all resets everything
    assert!(app.clear_all_numbered_folds());
    assert!(app.resolve_numbered_steps().is_empty());
}

#[test]
fn set_final_keyframe_stretches_numbered_and_track_animations_to_full_duration() {
    let mut app = CadApp::default();
    app.load_template_doc(
        templates::generate_tray(&templates::TrayParams::default()),
        "Bandeja",
    );
    app.planar
        .ensure_updated_with_auto_base(&app.doc, app.preferred_base_pt, true);
    let base_id = app.planar.base_face_id.expect("tray must have base");
    let flaps: Vec<usize> = (0..app.planar.faces.len())
        .filter(|&f| f != base_id && !app.planar.faces[f].is_hole)
        .collect();
    assert!(flaps.len() >= 3);

    let default_frames = app.fold_total_frames;
    assert!(app.assign_numbered_fold_face(flaps[0], 1));
    assert!(app.assign_numbered_fold_face(flaps[1], 2));

    // User scrubs to 90° (fold_progress = 1.0, halfway on the 0..180° bar) and locks it as final keyframe!
    app.fold_progress = 1.0;
    assert!(app.action_set_final_keyframe_3d());

    // Duration (total frames) must NOT shrink; playhead jumps to final frame (fold_progress = 2.0 -> 100%)
    assert_eq!(app.fold_total_frames, default_frames);
    assert!((app.fold_progress - 2.0).abs() < 1e-6);
    assert_eq!(app.fold_tracks.len(), 2, "Only the 2 numbered flaps should have tracks");

    let deg_at = |app: &CadApp, prog: f64, fid: usize| -> f64 {
        app.current_fold_angles_vec_at(prog)
            .iter()
            .find(|&&(f, _)| f == fid)
            .map(|&(_, r)| r.to_degrees())
            .unwrap_or(0.0)
    };

    // Stretched across full 0..2.0 (0%..100%):
    // - At 25% (prog = 0.5): flap 0 is halfway (45°), flap 1 is still 0°
    assert!((deg_at(&app, 0.5, flaps[0]) - 45.0).abs() < 0.5);
    assert!(deg_at(&app, 0.5, flaps[1]).abs() < 0.5);
    // - At 50% (prog = 1.0): flap 0 reached 90°, flap 1 is at 0° (about to start)
    assert!((deg_at(&app, 1.0, flaps[0]) - 90.0).abs() < 0.5);
    assert!(deg_at(&app, 1.0, flaps[1]).abs() < 0.5);
    // - At 75% (prog = 1.5): flap 0 holds 90°, flap 1 is halfway (45°)
    assert!((deg_at(&app, 1.5, flaps[0]) - 90.0).abs() < 0.5);
    assert!((deg_at(&app, 1.5, flaps[1]) - 45.0).abs() < 0.5);
    // - At 100% (prog = 2.0, final frame): BOTH locked at 90° (NO rotation past 90°!), unnumbered flap 2 stays 0°!
    assert!((deg_at(&app, 2.0, flaps[0]) - 90.0).abs() < 0.5);
    assert!((deg_at(&app, 2.0, flaps[1]) - 90.0).abs() < 0.5);
    assert!(deg_at(&app, 2.0, flaps[2]).abs() < 0.5);

    // Calling 'Fijar fotograma final' again on existing fold_tracks at 50% (prog = 1.0)
    // stretches 0..50% onto 0..100%, locking flap 0 at 90° and flap 1 at 0° at the final frame!
    app.fold_progress = 1.0;
    assert!(app.action_set_final_keyframe_3d());
    assert_eq!(app.fold_total_frames, default_frames);
    assert!((deg_at(&app, 1.0, flaps[0]) - 45.0).abs() < 0.5);
    assert!((deg_at(&app, 2.0, flaps[0]) - 90.0).abs() < 0.5);
    assert!(deg_at(&app, 2.0, flaps[1]).abs() < 0.5);
}

fn key_down(key: Key) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    }
}

fn cad_frame(app: &mut CadApp, ctx: &egui::Context, events: Vec<egui::Event>) -> egui::FullOutput {
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1640., 960.))),
        events, ..Default::default()
    };
    ctx.run(input, |ctx| app.draw_frame(ctx))
}

fn pointer_button(pos: Pos2, button: egui::PointerButton, pressed: bool) -> egui::Event {
    egui::Event::PointerButton { pos, button, pressed, modifiers: egui::Modifiers::NONE }
}

fn click_canvas(app: &mut CadApp, ctx: &egui::Context, pos: Pos2, button: egui::PointerButton) {
    cad_frame(app, ctx, vec![egui::Event::PointerMoved(pos), pointer_button(pos, button, true)]);
    cad_frame(app, ctx, vec![pointer_button(pos, button, false)]);
}

#[test]
fn canvas_input_stretch_middle_click_decimal_and_undo() {
    use egui::{Event::{PointerMoved, Text}, PointerButton::{Primary, Middle}};
    let mut app = CadApp::default();
    let ctx = egui::Context::default();
    app.set_tool(Tool::Stretch);
    let points = [Vec2::new(-40., -30.), Vec2::new(-40., 20.), Vec2::new(40., 20.), Vec2::new(40., -30.)];
    for pair in points.windows(2) {
        app.doc.add_segment(pair[0], pair[1], StrokeKind::Cut, None, None).unwrap();
    }
    app.pending_fit = false;
    app.cam.center = Vec2::ZERO;
    app.cam.zoom = 3.;
    cad_frame(&mut app, &ctx, vec![]);
    cad_frame(&mut app, &ctx, vec![]);
    let rect = app.last_canvas_rect.unwrap();
    let pos = |x,y| app.cam.world_to_screen(rect, Vec2::new(x,y));
    let (a,b,origin,aim) = (pos(-54., 31.), pos(52., 8.), pos(0., 20.), pos(10., 75.));
    cad_frame(&mut app, &ctx, vec![PointerMoved(a), pointer_button(a, Primary, true)]);
    cad_frame(&mut app, &ctx, vec![PointerMoved(b)]);
    cad_frame(&mut app, &ctx, vec![pointer_button(b, Primary, false)]);
    assert_eq!(app.selected.len(), 3, "{}", app.status);
    click_canvas(&mut app, &ctx, origin, Primary);
    click_canvas(&mut app, &ctx, aim, Middle);
    assert!(matches!(app.draft, Some(Draft::StretchReady { ortho_lock: true, drag_origin: Some(_), .. })), "{}", app.status);
    for digit in ["1", "2", ",", "2", "5"] {
        cad_frame(&mut app, &ctx, vec![Text(digit.into())]);
    }
    assert_eq!(app.typed_buf, "12,25");
    let frame = cad_frame(&mut app, &ctx, vec![]);
    assert!(frame.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t)
        if t.galley.text() == "12,25" && rect.contains(t.pos) && t.pos.y > rect.bottom() - 90. && s.clip_rect.contains(t.pos))));
    assert!(frame.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t)
        if t.galley.text().contains("ΔY +12.250 mm [Ortogonal]"))));
    assert_eq!(app.doc.segments[0].p2, points[1]);
    cad_frame(&mut app, &ctx, vec![PointerMoved(a), key_down(Key::Enter)]);
    assert!(app.draft.is_none(), "{}", app.status);
    assert_eq!(app.doc.segments[0].p1, points[0]);
    assert_eq!(app.doc.segments[0].p2, Vec2::new(-40., 32.25));
    assert_eq!(app.doc.segments[1].p1, app.doc.segments[0].p2);
    assert_eq!(app.doc.segments[1].p2, Vec2::new(40., 32.25));
    assert_eq!(app.doc.segments[2].p1, app.doc.segments[1].p2);
    assert_eq!(app.doc.segments[2].p2, points[3]);
    assert!(app.doc.undo());
    assert_eq!(app.doc.segments[0].p2, points[1]);
    assert_eq!(app.doc.segments[2].p1, points[2]);
    assert!(!app.doc.undo());
}

#[test]
fn canvas_input_rotate_with_signed_angle() {
    let ctx = egui::Context::default();
    let mut app = CadApp::default();
    let id = app.doc.add_segment(Vec2::ZERO, Vec2::new(40., 0.), StrokeKind::Cut, None, None).unwrap();
    app.set_tool(Tool::Array);
    app.draft = Some(Draft::ArrayCenter { center: Vec2::ZERO, ids: vec![id] });
    cad_frame(&mut app, &ctx, vec![]);
    cad_frame(&mut app, &ctx, vec![egui::Event::Text("-90".into())]);
    assert_eq!(app.array_angle_deg, -90.);
    cad_frame(&mut app, &ctx, vec![key_down(Key::Enter)]);
    assert!(app.doc.segments[0].p2.dist(Vec2::new(0., -40.)) < 1e-8);
    assert!(app.draft.is_none());
}

fn stretch_fixture(origin: Option<Vec2>, ortho: bool) -> (CadApp, egui::Context) {
    let mut app = CadApp::default();
    let ctx = egui::Context::default();
    app.set_tool(Tool::Stretch);
    let id = app.doc.add_segment(Vec2::ZERO, Vec2::new(40., 0.), StrokeKind::Cut, None, None).unwrap();
    let (min, max) = (Vec2::new(-1., -1.), Vec2::new(1., 1.));
    app.selected.insert(id);
    app.draft = Some(Draft::StretchReady {
        box_min: min, box_max: max, drag_origin: origin, ortho_lock: ortho, typed_direction: None,
        targets: geometry::collect_stretch_targets(&app.doc, min, max),
    });
    app.pending_fit = false;
    cad_frame(&mut app, &ctx, vec![]);
    cad_frame(&mut app, &ctx, vec![]);
    (app, ctx)
}

#[test]
fn canvas_input_stretch_xy_space_and_backspace_do_not_drop_selection() {
    use egui::Event::Text;
    let (mut app, ctx) = stretch_fixture(None, false);
    cad_frame(&mut app, &ctx, vec![key_down(Key::Backspace)]);
    assert_eq!(app.selected.len(), 1);
    cad_frame(&mut app, &ctx, vec![Text("10.75".into())]);
    cad_frame(&mut app, &ctx, vec![key_down(Key::Space), Text(" ".into())]);
    cad_frame(&mut app, &ctx, vec![Text("-2,57".into())]);
    cad_frame(&mut app, &ctx, vec![key_down(Key::Backspace)]);
    assert_eq!(app.typed_buf, "10.75 -2,5");
    cad_frame(&mut app, &ctx, vec![key_down(Key::Enter)]);
    assert_eq!(app.doc.segments[0].p1, Vec2::new(10.75, -2.5));
    assert_eq!(app.doc.segments[0].p2, Vec2::new(40., 0.));
}

#[test]
fn canvas_input_stretch_bad_distance_then_escape_preserves_geometry() {
    let (mut app, ctx) = stretch_fixture(Some(Vec2::ZERO), true);
    let pos = app.last_canvas_rect.unwrap().center() - egui::vec2(80., 2.);
    cad_frame(&mut app, &ctx, vec![egui::Event::PointerMoved(pos), egui::Event::Text("3..2".into())]);
    cad_frame(&mut app, &ctx, vec![key_down(Key::Enter)]);
    assert!(matches!(app.draft, Some(Draft::StretchReady { .. })));
    assert_eq!(app.doc.segments[0].p1, Vec2::ZERO);
    click_canvas(&mut app, &ctx, pos, egui::PointerButton::Primary);
    assert!(matches!(app.draft, Some(Draft::StretchReady { .. })));
    cad_frame(&mut app, &ctx, vec![key_down(Key::Escape)]);
    assert!(app.draft.is_none());
    assert!(app.typed_buf.is_empty());
    assert_eq!(app.doc.segments[0].p1, Vec2::ZERO);
    assert!(!app.doc.undo());
}

#[test]
fn canvas_input_stretch_signed_ortho_or_free_uses_same_delta_on_click() {
    for (ortho, cursor, input, delta) in [
        (true, Vec2::new(-8., 2.), "1.25", Vec2::new(-1.25, 0.)),
        (true, Vec2::new(8., 2.), "-1.25", Vec2::new(-1.25, 0.)),
        (true, Vec2::new(2., -8.), "1.25", Vec2::new(0., -1.25)),
        (false, Vec2::new(3., 4.), "10", Vec2::new(6., 8.)),
    ] {
        let (mut app, _) = stretch_fixture(Some(Vec2::ZERO), ortho);
        app.last_snap.point = cursor;
        app.typed_buf = input.into();
        assert!(app.stretch_delta(cursor, false).unwrap().dist(delta) < 1e-8);
        app.handle_canvas_click(cursor, cursor, 1., false, false);
        assert!(app.doc.segments[0].p1.dist(delta) < 1e-8);
        assert_eq!(app.doc.segments[0].p2, Vec2::new(40., 0.));
    }
}

#[test]
fn canvas_input_can_click_the_field_and_confirm_without_moving_the_aim() {
    let (mut app, ctx) = stretch_fixture(Some(Vec2::ZERO), true);
    let rect = app.last_canvas_rect.unwrap();
    let aim = app.cam.world_to_screen(rect, Vec2::new(-50., 4.));
    cad_frame(&mut app, &ctx, vec![egui::Event::PointerMoved(aim)]);
    let frame = cad_frame(&mut app, &ctx, vec![]);
    let control = |text: &str| frame.shapes.iter().find_map(|s| match &s.shape {
        egui::Shape::Text(t) if t.galley.text() == text && rect.contains(t.pos) => Some(t.pos + t.galley.size() * 0.5),
        _ => None,
    }).unwrap_or_else(|| panic!("Falta el control {text}"));
    click_canvas(&mut app, &ctx, control("Distancia o X Y"), egui::PointerButton::Primary);
    assert!(app.draft.is_some());
    assert!(ctx.wants_keyboard_input());
    cad_frame(&mut app, &ctx, vec![egui::Event::Text("22,25".into())]);
    click_canvas(&mut app, &ctx, control("↵"), egui::PointerButton::Primary);
    assert_eq!(app.doc.segments[0].p1, Vec2::new(-22.25, 0.));
}

#[test]
fn canvas_input_move_line_and_circle_keep_fractional_millimetres() {
    for tool in [Tool::Move, Tool::Line, Tool::Circle] {
        let ctx = egui::Context::default();
        let mut app = CadApp::default();
        app.set_tool(tool);
        match tool {
            Tool::Move => {
                let id = app.doc.add_segment(Vec2::ZERO, Vec2::new(20., 0.), StrokeKind::Fold, None, None).unwrap();
                app.selected.insert(id);
                app.start_move_at(Vec2::ZERO);
                app.move_copy = false;
            }
            Tool::Line => app.draft = Some(Draft::LineStart(Vec2::ZERO)),
            _ => app.draft = Some(Draft::CircleCenter(Vec2::ZERO)),
        }
        app.pending_fit = false;
        cad_frame(&mut app, &ctx, vec![]);
        let aim = app.cam.world_to_screen(app.last_canvas_rect.unwrap(), Vec2::new(0., 50.));
        cad_frame(&mut app, &ctx, vec![egui::Event::PointerMoved(aim)]);
        cad_frame(&mut app, &ctx, vec![egui::Event::Text("8,125".into())]);
        cad_frame(&mut app, &ctx, vec![key_down(Key::Enter)]);
        let s = &app.doc.segments[0];
        let length = if tool == Tool::Line { s.p2.len() } else { s.p1.len() };
        assert!((length - 8.125).abs() < 1e-8, "{tool:?} · {length} mm");
    }
}

#[test]
fn canvas_input_transform_handles_use_initial_geometry_and_one_undo() {
    for (handle, value, expected) in [
        (TransformHandle::Move, "2,75 -1", Vec2::new(22.75, -1.)),
        (TransformHandle::Rotate, "90", Vec2::new(10., 10.)),
        (TransformHandle::Right, "1,125", Vec2::new(22.5, 0.)),
    ] {
        let ctx = egui::Context::default();
        let mut app = CadApp::default();
        app.set_tool(Tool::Transform);
        let end = Vec2::new(20., 0.);
        let id = app.doc.add_segment(Vec2::ZERO, end, StrokeKind::Cut, None, None).unwrap();
        app.selected.insert(id);
        app.doc.push_undo();
        app.transform_drag = Some(TransformDragState {
            handle, orig_min: Vec2::ZERO, orig_max: end, orig_segs: vec![(id, Vec2::ZERO, end)],
            start_world: Vec2::ZERO, start_angle_rad: 0., last_angle_deg: 0.,
        });
        cad_frame(&mut app, &ctx, vec![]);
        cad_frame(&mut app, &ctx, vec![egui::Event::Text(value.into())]);
        assert!(app.doc.segments[0].p2.dist(expected) < 1e-8, "{handle:?}");
        cad_frame(&mut app, &ctx, vec![key_down(Key::Enter)]);
        assert!(app.transform_drag.is_none());
        assert!(app.doc.segments[0].p2.dist(expected) < 1e-8);
        assert!(app.doc.undo());
        assert_eq!(app.doc.segments[0].p2, end);
        assert!(!app.doc.undo());
    }
}

#[test]
fn canvas_input_scale_line_and_selected_vertex_take_exact_lengths() {
    for tool in [Tool::Scale, Tool::Select] {
        let ctx = egui::Context::default();
        let mut app = CadApp::default();
        let end = Vec2::new(20., 0.);
        let id = app.doc.add_segment(Vec2::ZERO, end, StrokeKind::Fold, None, None).unwrap();
        app.set_tool(tool);
        app.selected.insert(id);
        if tool == Tool::Scale {
            app.spatial.ensure_fresh(&app.doc);
            assert!(app.start_scale_extend_at(end));
        } else {
            app.draft = Some(Draft::SelectVertexMove { seg_id: id, move_p1: false, fixed_pt: Vec2::ZERO });
        }
        cad_frame(&mut app, &ctx, vec![]);
        let aim = app.cam.world_to_screen(app.last_canvas_rect.unwrap(), Vec2::new(0., 25.));
        cad_frame(&mut app, &ctx, vec![egui::Event::PointerMoved(aim)]);
        cad_frame(&mut app, &ctx, vec![egui::Event::Text("25.75".into()), key_down(Key::Enter)]);
        let expected = if tool == Tool::Scale { Vec2::new(25.75, 0.) } else { Vec2::new(0., 25.75) };
        assert!(app.doc.segments[0].p2.dist(expected) < 0.001, "{tool:?} · {:?}", app.doc.segments[0].p2);
    }
}

#[test]
fn canvas_input_does_not_steal_typing_from_another_editor() {
    let (mut app, ctx) = stretch_fixture(Some(Vec2::ZERO), true);
    let id = egui::Id::new("other_editor");
    let mut buffer = String::new();
    let input = egui::RawInput { events: vec![egui::Event::Text("35".into())], ..Default::default() };
    let _ = ctx.run(input, |ctx| {
        ctx.memory_mut(|m| m.request_focus(id));
        app.handle_shortcuts(ctx);
        egui::CentralPanel::default().show(ctx, |ui| {
            egui::TextEdit::singleline(&mut buffer).id(id).show(ui);
        });
    });
    assert_eq!(buffer, "35");
    assert!(app.typed_buf.is_empty());
    assert_eq!(app.doc.segments[0].p1, Vec2::ZERO);
}

fn shortcut_frame(app: &mut CadApp, ctx: &egui::Context, events: Vec<egui::Event>) {
    let input = egui::RawInput { events, ..Default::default() };
    let _ = ctx.run(input, |ctx| app.handle_shortcuts(ctx));
}

#[test]
fn selection_adds_by_default_and_space_toggles_removal_once_per_press() {
    let mut app = CadApp::default();
    let ctx = egui::Context::default();
    let a = app.doc.add_segment(Vec2::ZERO, Vec2::new(50., 0.), StrokeKind::Cut, None, None).unwrap();
    let b = app.doc.add_segment(Vec2::new(0., 40.), Vec2::new(50., 40.), StrokeKind::Fold, None, Some(99)).unwrap();
    let c = app.doc.add_segment(Vec2::new(0., 60.), Vec2::new(50., 60.), StrokeKind::Fold, None, Some(99)).unwrap();
    let text = app.doc.add_text(Vec2::new(25., 90.), "Caja".into(), 5., [0; 3]);
    let guide = app.doc.add_guide(GuideOrientation::Horizontal(110.));
    let click = |app: &mut CadApp, x, y| {
        let p = Vec2::new(x, y);
        app.handle_canvas_click(p, p, 2., false, false);
    };
    click(&mut app, 25., 0.);
    click(&mut app, 25., 40.);
    click(&mut app, 25., 40.);
    assert_eq!(app.selected, HashSet::from([a, b, c]));
    let (min, max) = (Vec2::new(10., 80.), Vec2::new(40., 120.));
    app.select_in_box(min, max, false);
    assert_eq!(app.selected, HashSet::from([a, b, c, text, guide]));

    shortcut_frame(&mut app, &ctx, vec![key_down(Key::Space)]);
    shortcut_frame(&mut app, &ctx, vec![key_down(Key::Space)]); // held, egui marks a repeat
    assert!(app.deselect_mode && app.tool == Tool::Select);
    click(&mut app, 0., 40.);
    assert!(app.draft.is_none());
    assert_eq!(app.selected, HashSet::from([a, text, guide]));
    click(&mut app, 25., 60.);
    app.select_in_box(min, max, false);
    click(&mut app, 25., -1000.);
    assert!(app.selected.is_empty());

    let mut release = key_down(Key::Space);
    if let egui::Event::Key { pressed, .. } = &mut release {
        *pressed = false;
    }
    shortcut_frame(&mut app, &ctx, vec![release, key_down(Key::Space)]);
    assert!(!app.deselect_mode);
    click(&mut app, 25., -1000.);
    assert_eq!(app.selected, HashSet::from([a]));
    click(&mut app, 25., 90.);
    click(&mut app, 1000., 1000.);
    assert_eq!(app.selected, HashSet::from([a, text, guide]));
}

#[test]
fn enter_focuses_offset_field_and_applies_decimal_xy_as_one_undo() {
    let mut app = CadApp::default();
    let ctx = egui::Context::default();
    let a = app.doc.add_segment(Vec2::ZERO, Vec2::new(50., 0.), StrokeKind::Cut, None, None).unwrap();
    let text = app.doc.add_text(Vec2::new(20., 30.), "Caja".into(), 5., [0; 3]);
    let guide = app.doc.add_guide(GuideOrientation::Vertical(10.));
    app.doc.add_guide(GuideOrientation::Horizontal(40.));
    app.selected.extend([a, text, guide]);
    let mut canvas = None;
    let mut frame = |app: &mut CadApp, events| {
        let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(900., 650.)));
        let _ = ctx.run(egui::RawInput { events, screen_rect, ..Default::default() }, |ctx| {
            app.handle_shortcuts(ctx);
            app.show_bottom_help(ctx, false, Color32::GRAY, Color32::WHITE);
            let area = ctx.available_rect();
            app.show_canvas_input(ctx, area);
            assert_eq!(area, *canvas.get_or_insert(area));
        });
    };
    let enter = || {
        let mut up = key_down(Key::Enter);
        if let egui::Event::Key { pressed, .. } = &mut up { *pressed = false; }
        vec![key_down(Key::Enter), up]
    };
    frame(&mut app, vec![]);
    frame(&mut app, enter());
    assert!(ctx.memory(|m| m.has_focus(egui::Id::new("selection_offset_xy"))));
    frame(&mut app, vec![egui::Event::Text("2.125".into())]);
    frame(&mut app, enter());
    assert_eq!(app.doc.segments[0].p1, Vec2::ZERO);
    frame(&mut app, vec![egui::Event::Text(" -3,75".into())]);
    frame(&mut app, enter());
    assert!(app.selection_offset_input.is_none());
    assert_eq!(app.doc.segments[0].p1, Vec2::new(2.125, -3.75));
    assert_eq!(app.doc.texts[0].pos, Vec2::new(22.125, 26.25));
    assert_eq!(app.doc.guides[0].orientation, GuideOrientation::Vertical(12.125));
    assert_eq!(app.doc.guides[1].orientation, GuideOrientation::Horizontal(40.));
    assert!(app.doc.undo());
    assert_eq!(app.doc.texts[0].pos, Vec2::new(20., 30.));
    assert_eq!(app.doc.segments[0].p1, Vec2::ZERO);
    frame(&mut app, enter());
    frame(&mut app, vec![key_down(Key::Escape)]);
    assert!(app.selection_offset_input.is_none());
    assert_eq!(app.selected.len(), 3);
    app.selected.clear();
    frame(&mut app, vec![]);
}

#[test]
fn p_centers_pointer_at_key_down_and_keeps_zoom_selection_and_line_draft() {
    let mut app = CadApp::default();
    let ctx = egui::Context::default();
    let rect = Rect::from_min_max(Pos2::new(60., 80.), Pos2::new(900., 650.));
    app.last_canvas_rect = Some(rect);
    app.cam.center = Vec2::new(35., -20.);
    app.cam.zoom = 3.75;
    app.set_tool(Tool::Line);
    app.draft = Some(Draft::LineStart(Vec2::ZERO));
    app.selected.insert(1);
    let at_press = Pos2::new(245., 516.);
    let later = Pos2::new(640., 256.);
    let target = app.cam.screen_to_world(rect, at_press);
    shortcut_frame(&mut app, &ctx, vec![
        egui::Event::PointerMoved(at_press), key_down(Key::P), egui::Event::PointerMoved(later),
    ]);
    assert_eq!(app.cam.world_to_screen(rect, target), rect.center());
    assert_eq!(app.cam.zoom, 3.75);
    assert!(app.tool == Tool::Line && matches!(app.draft, Some(Draft::LineStart(_))));
    assert!(app.selected.contains(&1));
    assert_eq!(Tool::Pen.shortcut_key(), None);
    shortcut_frame(&mut app, &ctx, vec![key_down(Key::P)]);
    assert_eq!(app.cam.world_to_screen(rect, target), rect.center());
}

#[test]
fn p_in_split_view_only_pans_the_view_under_the_pointer() {
    let mut app = CadApp::default();
    let ctx = egui::Context::default();
    app.view_mode = ViewMode::Split;
    app.last_canvas_rect = Some(Rect::from_min_max(Pos2::ZERO, Pos2::new(400., 400.)));
    app.cam_3d.last_viewport_rect = Some(Rect::from_min_max(Pos2::new(420., 0.), Pos2::new(820., 400.)));
    let before = app.cam_3d.target;
    shortcut_frame(&mut app, &ctx, vec![egui::Event::PointerMoved(Pos2::new(730., 185.))]);
    shortcut_frame(&mut app, &ctx, vec![key_down(Key::P)]);
    assert!((app.cam_3d.target - before).len() > 1.);
    assert_eq!(app.cam.center, Vec2::ZERO);
    assert_eq!(app.tool, Tool::Select);
    let after = app.cam_3d.target;
    app.center_view_at(Pos2::new(410., 80.)); // gap between views
    assert_eq!((app.cam_3d.target - after).len(), 0.);
    assert_eq!(app.cam.center, Vec2::ZERO);
}

#[test]
fn select_never_moves_vertices_and_move_tool_moves_single_selected_vertex() {
    let mut app = CadApp::default();
    app.doc.segments.clear();
    let seg_a = app
        .doc
        .add_segment(Vec2::new(0.0, 0.0), Vec2::new(0.0, 50.0), StrokeKind::Cut, None, None)
        .unwrap();
    app.cam.zoom = 2.0;
    app.tool = Tool::Select;

    // 1. Clicking top vertex (0, 50) in Tool::Select selects ONLY that vertex and NEVER starts moving.
    app.handle_canvas_click(Vec2::new(0.5, 49.5), Vec2::new(0.0, 50.0), 5.0, false, false);
    assert!(app.draft.is_none(), "Tool::Select must never move geometry");
    assert!(app.selected.is_empty());
    assert_eq!(
        app.selected_vertices,
        HashSet::from([geometry::VertexRef { seg_id: seg_a, is_p1: false }])
    );

    // Clicking again on the vertex in Tool::Select still does NOT move it.
    app.handle_canvas_click(Vec2::new(0.2, 49.8), Vec2::new(0.0, 50.0), 5.0, false, false);
    assert!(app.draft.is_none());

    // 2. Switch to Tool::Move -> moving moves ONLY the selected vertex (0, 50), keeping (0, 0) fixed.
    app.set_tool(Tool::Move);
    app.handle_canvas_click(Vec2::new(0.0, 50.0), Vec2::new(0.0, 50.0), 5.0, false, false);
    assert!(matches!(app.draft, Some(Draft::MoveVertices { .. })));
    app.handle_canvas_click(Vec2::new(15.0, 70.0), Vec2::new(15.0, 70.0), 5.0, false, false);
    assert!(app.draft.is_none());
    let s = &app.doc.segments[app.doc.find_segment_index(seg_a).unwrap()];
    assert!(s.p1.dist(Vec2::new(0.0, 0.0)) < 1e-6, "Opposite vertex must stay fixed");
    assert!(s.p2.dist(Vec2::new(15.0, 70.0)) < 1e-6, "Selected vertex must move to (15, 70), got {:?}", s.p2);
}

#[test]
fn scale_s_shortcut_and_second_s_extends_and_shortens_along_trajectory() {
    assert_eq!(Tool::Scale.shortcut_key(), Some("S"));
    assert_eq!(Tool::Select.shortcut_key(), Some("V"));

    let mut app = CadApp::default();
    app.doc.segments.clear();
    // 45-degree diagonal segment from (0,0) to (100,100)
    let seg_a = app
        .doc
        .add_segment(Vec2::new(0.0, 0.0), Vec2::new(100.0, 100.0), StrokeKind::Cut, None, None)
        .unwrap();
    // Remote horizontal segment whose vertex (-10, 140) creates a horizontal Smart Guide at Y = 140
    let _seg_guide = app
        .doc
        .add_segment(Vec2::new(-50.0, 140.0), Vec2::new(-10.0, 140.0), StrokeKind::Fold, None, None)
        .unwrap();
    // Crossing line at Y = 60 (intersects 45-degree trajectory at (60, 60))
    let _seg_cross = app
        .doc
        .add_segment(Vec2::new(0.0, 60.0), Vec2::new(200.0, 60.0), StrokeKind::Fold, None, None)
        .unwrap();
    app.cam.zoom = 2.0;
    app.set_tool(Tool::Scale);

    // 1. S×2 near (90, 90) grabs p2 = (100, 100), fixing p1 = (0, 0)
    assert!(app.start_scale_extend_at(Vec2::new(90.0, 90.0)));
    assert!(matches!(
        app.draft,
        Some(Draft::ScaleExtendLine {
            seg_id,
            move_p1: false,
            fixed_pt,
            ..
        }) if seg_id == seg_a && fixed_pt.dist(Vec2::new(0.0, 0.0)) < 1e-6
    ));

    // Stretch toward Y = 140 Smart Guide without Ctrl -> snaps to (140, 140) keeping 45° trajectory
    let (preview_pt, preview_snap, preview_sg) = app.spatial.snap_along_trajectory(
        &app.doc,
        seg_a,
        Vec2::new(0.0, 0.0),
        Vec2::new(1.0, 1.0).normalized().unwrap(),
        Vec2::new(139.0, 139.2),
        5.5,
        false,
    );
    assert!(preview_pt.dist(Vec2::new(140.0, 140.0)) < 1e-5);
    assert_eq!(preview_snap.kind, Some(SnapKind::SmartGuide));
    assert!(preview_sg.h_guide.is_some());

    app.handle_canvas_click(Vec2::new(139.0, 139.2), Vec2::new(139.0, 139.2), 5.0, false, false);
    assert!(app.draft.is_none());
    let s = &app.doc.segments[app.doc.find_segment_index(seg_a).unwrap()];
    assert!(s.p1.dist(Vec2::new(0.0, 0.0)) < 1e-6);
    assert!(
        s.p2.dist(Vec2::new(140.0, 140.0)) < 1e-5,
        "Expected Smart Guide stretch to (140, 140), got ({}, {})",
        s.p2.x,
        s.p2.y
    );

    // 2. S×2 again and shorten to crossing line at Y = 60 -> snaps to (60, 60) along trajectory
    assert!(app.start_scale_extend_at(Vec2::new(135.0, 135.0)));
    app.handle_canvas_click(Vec2::new(61.0, 60.5), Vec2::new(61.0, 60.5), 5.0, false, false);
    let s = &app.doc.segments[app.doc.find_segment_index(seg_a).unwrap()];
    assert!(s.p1.dist(Vec2::new(0.0, 0.0)) < 1e-6);
    assert!(
        s.p2.dist(Vec2::new(60.0, 60.0)) < 1e-5,
        "Expected shorten to crossing line (60, 60), got ({}, {})",
        s.p2.x,
        s.p2.y
    );

    // 3. S×2 again and click near Smart Guide Y = 140 WITH Ctrl -> ignores Smart Guide & snaps freely along trajectory
    assert!(app.start_scale_extend_at(Vec2::new(58.0, 58.0)));
    app.handle_canvas_click(Vec2::new(138.0, 140.0), Vec2::new(140.0, 140.0), 5.0, true, false);
    let s = &app.doc.segments[app.doc.find_segment_index(seg_a).unwrap()];
    assert!(s.p1.dist(Vec2::new(0.0, 0.0)) < 1e-6);
    // Projection of (138, 140) onto y = x is (139, 139)
    assert!(
        s.p2.dist(Vec2::new(139.0, 139.0)) < 1e-5,
        "With Ctrl, must ignore Smart Guide and stay at raw trajectory projection (139, 139), got ({}, {})",
        s.p2.x,
        s.p2.y
    );
}

#[test]
fn corner_widgets_and_smart_tangents_are_independent() {
    let mut app = CadApp::default();
    app.tool = Tool::Line;
    assert!(app.live_corners_active());
    app.show_corner_widgets = false;
    assert!(!app.live_corners_active());
    app.doc = Document::new();
    let center = Vec2::new(50.0, 50.0);
    geometry::add_circle(&mut app.doc, center, 20.0, StrokeKind::Cut, None).unwrap();
    let start = Vec2::new(0.0, 50.0);
    let raw = Vec2::new(42.0, 68.0);
    app.spatial.ensure_fresh(&app.doc);
    assert!(app.line_tangent(start, raw, false).is_some());
    app.cam.zoom = 2.0;
    app.smart_guides_enabled = false;
    assert!(app.line_tangent(start, raw, false).is_none());
    app.smart_guides_enabled = true;
    assert!(app.line_tangent(start, raw, true).is_none());
    app.smart_tangents = false;
    assert!(app.line_tangent(start, raw, false).is_none());
    app.smart_tangents = true;
    app.draft = Some(Draft::LineStart(start));
    app.handle_canvas_click(raw, raw, 5.0, false, false);
    let line = app.doc.segments.last().unwrap();
    assert!(line.p1.dist(start) < 1e-6);
    assert!(line.p2.sub(start).dot(line.p2.sub(center)).abs() < 1e-5);
}

#[test]
fn palette_paints_the_selection_and_switches_out_of_toggle_mode() {
    let mut app = CadApp::default();
    let id = app.doc.add_segment(Vec2::ZERO, Vec2::new(50., 0.), StrokeKind::Cut, None, None).unwrap();
    app.selected.insert(id);
    for (rgb, _) in PALETTE {
        app.stroke_color_toggle_mode = true;
        app.activate_paint(rgb);
        assert_eq!(app.tool, Tool::Paint);
        assert!(!app.stroke_color_toggle_mode);
        if rgb == geometry::GUIDE_RGB {
            assert!(app.doc.find_segment_index(id).is_none());
            assert_eq!(app.doc.guides[0].id, id);
            assert!(app.doc.undo());
        } else {
            assert_eq!(app.doc.segments[app.doc.find_segment_index(id).unwrap()].effective_rgb(), rgb);
        }
    }
}

#[test]
fn select_empty_marquee_clears_selection_and_stroke_color_hits_from_any_distance() {
    let mut app = CadApp::default();
    app.doc = Document::new();
    let s1 = app
        .doc
        .add_segment(Vec2::new(0.0, 0.0), Vec2::new(100.0, 0.0), StrokeKind::Cut, None, None)
        .unwrap();
    app.spatial.ensure_fresh(&app.doc);

    // 1. Select marquee in empty space clears previous selection
    app.tool = Tool::Select;
    app.selected.insert(s1);
    app.select_in_box(Vec2::new(500.0, 500.0), Vec2::new(600.0, 600.0), false);
    assert!(app.selected.is_empty(), "empty marquee should deselect all");

    // 2. Paint click far away (500 mm away) still paints nearest vector
    let fold_rgb = StrokeKind::Fold.default_rgb();
    app.activate_paint(fold_rgb);
    assert_eq!(app.tool, Tool::Paint);
    let far = Vec2::new(50.0, 500.0);
    app.handle_canvas_click(far, far, 5.0, false, false);
    assert_eq!(app.doc.segments[0].kind, StrokeKind::Fold);

    // Paint it yellow from even farther away
    let yellow = [0xfa, 0xcc, 0x15];
    app.activate_paint(yellow);
    let very_far = Vec2::new(50.0, -900.0);
    app.handle_canvas_click(very_far, very_far, 5.0, false, false);
    assert_eq!(app.doc.segments[0].effective_rgb(), yellow);
    shortcut_frame(&mut app, &egui::Context::default(), vec![key_down(Key::Escape)]);
    assert_eq!(app.tool, Tool::Select);
    assert_eq!(app.doc.segments[0].effective_rgb(), yellow);
}

#[test]
fn cambiar_piezas_face_targeted_cards_prompt_for_area_first() {
    let mut app = CadApp::default();
    app.doc = templates::generate_b1_sin_retranqueos(200.0, 300.0, 150.0);
    app.spatial.ensure_fresh(&app.doc);
    app.planar.ensure_updated_with_auto_base(&app.doc, None, true);

    for kind in [
        PartKind::ThumbNotch,
        PartKind::TabLock,
        PartKind::Handle,
        PartKind::TearStrip,
        PartKind::SideLocks,
        PartKind::Windows,
        PartKind::Chamfer,
    ] {
        app.select_part_card(kind);
        assert!(
            app.parts.picking_face,
            "{kind:?} must enter picking_face mode"
        );
        assert_eq!(
            app.parts.pending_kind,
            Some(kind),
            "{kind:?} must store pending_kind until user clicks a face"
        );
        assert!(
            app.parts.draft_op.is_none(),
            "{kind:?} must not apply before user clicks a face"
        );
    }

    // Global B1 adjustments still apply immediately without asking for a single face
    app.select_part_card(PartKind::NarrowFlaps);
    assert!(!app.parts.picking_face);
    assert_eq!(app.parts.pending_kind, None);
    assert!(app.parts.draft_op.is_some());
}

#[test]
fn repeat_move_shortcut_applies_one_exact_step_per_click_and_undo() {
    for copy in [false, true] {
        let mut app = CadApp::default();
        app.replace_document(Document::new());
        let id = app.doc.add_segment(Vec2::ZERO, Vec2::new(0., 20.), StrokeKind::Cut, None, None).unwrap();
        app.set_tool(Tool::Move);
        app.move_copy = copy;
        app.selected.insert(id);
        app.start_move_at(Vec2::ZERO);
        let step = Vec2::new(-8.5, 3.);
        app.handle_canvas_click(step, step, 0.1, false, false);
        assert_eq!(app.doc.segments.last().unwrap().p1, step);
        app.move_copy = !copy;
        let ctx = egui::Context::default();
        shortcut_frame(&mut app, &ctx, vec![egui::Event::Key {
            key: Key::S, physical_key: None, pressed: true, repeat: false,
            modifiers: egui::Modifiers::CTRL | egui::Modifiers::SHIFT,
        }]);
        assert!(matches!(app.draft, Some(Draft::MoveRepeat(_))));
        assert_eq!(app.move_copy, copy);
        assert_eq!(app.doc.segments.len(), if copy { 2 } else { 1 });
        for i in 2..=4 {
            let at = Vec2::new(300., -200. * i as f64);
            app.handle_canvas_click(at, at, 0.1, false, false);
            assert_eq!(app.doc.segments.len(), if copy { i + 1 } else { 1 });
            assert_eq!(app.doc.segments.last().unwrap().p1, step.scale(i as f64));
        }
        shortcut_frame(&mut app, &ctx, vec![key_down(Key::Escape)]);
        assert!(app.draft.is_none());
        assert!(app.doc.undo());
        assert_eq!(app.doc.segments.last().unwrap().p1, step.scale(3.));
    }
}

#[test]
fn repeat_typed_move_preserves_guide_and_segment_displacement() {
    let mut app = CadApp::default();
    app.replace_document(Document::new());
    let id = app.doc.add_segment(Vec2::ZERO, Vec2::new(10., 0.), StrokeKind::Fold, None, None).unwrap();
    let guide = app.doc.add_guide(GuideOrientation::Horizontal(10.));
    app.set_tool(Tool::Move);
    app.selected.extend([id, guide]);
    app.start_move_at(Vec2::ZERO);
    app.move_use_dist = true;
    app.move_dist_mm = 12.5;
    app.last_world_mouse = Vec2::new(0., -100.);
    app.confirm_active_draft_with_enter();
    app.toggle_move_repeat();
    app.handle_canvas_click(Vec2::ZERO, Vec2::ZERO, 1., false, false);
    assert_eq!(app.doc.segments[0].p1.y, -25.);
    assert_eq!(app.doc.guides[0].orientation, GuideOrientation::Horizontal(-15.));
    app.toggle_move_repeat();
    assert!(app.draft.is_none());
    app.replace_document(Document::new());
    app.toggle_move_repeat();
    assert!(app.draft.is_none());
}

#[test]
fn deleting_saved_stamp_keeps_placed_geometry() {
    let mut app = CadApp::default();
    app.replace_document(Document::new());
    let mut stamp = Document::new();
    stamp.add_segment(Vec2::ZERO, Vec2::new(12., 3.), StrokeKind::Cut, None, None).unwrap();
    let path = std::env::temp_dir().join(format!("stamp-test-{}.estampa.json", std::process::id()));
    let file = std::fs::File::create_new(&path).unwrap();
    serde_json::to_writer(file, &stamp).unwrap();
    app.saved_stamps = vec![("Prueba".into(), path.clone())];
    app.stamp_cards = vec![StampPreviewCard {
        name: "Prueba".into(), path: path.clone(), preview_segs: vec![],
    }];
    app.select_stamp_by_path("Prueba", &path);
    app.place_active_stamp_at(Vec2::new(40., 20.));
    let placed = app.doc.segments.clone();
    app.delete_saved_stamp("Prueba", &path);
    assert!(!path.exists());
    assert!(app.active_stamp.is_none() && app.saved_stamps.is_empty() && app.stamp_cards.is_empty());
    assert_eq!(placed.len(), 1);
    assert_eq!(app.doc.segments, placed);
}

#[test]
fn reapplying_troquel_replaces_legacy_board_after_reopening() {
    let mut doc = templates::generate_b1_sin_retranqueos(200., 300., 150.);
    let board = geometry::add_dieboard_template(&mut doc, &Default::default(), None).unwrap();
    let count = doc.segments.len();
    for s in &mut doc.segments {
        if s.group_id == Some(board.group_id) {
            s.stroke_color = Some([0xd9, 0x77, 0x06]);
        }
    }
    let mut app = CadApp::default();
    app.replace_document(doc);
    assert_eq!(app.dieboard_group_id, Some(board.group_id));
    app.apply_dieboard_template();
    assert_eq!(app.doc.segments.len(), count);
    assert!(!app.doc.segments.iter().any(|s| s.group_id == Some(board.group_id)));
    assert!(app.doc.segments.iter().filter(|s| s.group_id == app.dieboard_group_id)
        .all(|s| s.stroke_color == Some(geometry::DIEBOARD_RGB)));
}

#[test]
fn continuous_strip_preview_preserves_pitch_across_folds_and_cancels_cleanly() {
    let mut app = CadApp::default();
    app.load_template_doc(templates::generate_b1_sin_retranqueos(120., 160., 150.), "B1");
    let original = app.doc.segments.clone();
    let origin = original[0].p1;
    let centers: Vec<_> = [60., 200., 340.].into_iter().map(|x| {
        let id = app.planar.face_at_point(origin.add(Vec2::new(x, 75.))).unwrap();
        app.planar.faces[id].centroid
    }).collect();
    app.parts.selected_face_centroids = centers.clone();
    app.select_part_card(PartKind::TearStrip);
    assert!(app.parts.picking_face);
    let draft = app.parts.draft_op.as_mut().unwrap();
    assert!(!draft.params.rotate90);
    draft.params.length = 9.;
    draft.params.clearance = 3.;
    draft.params.width = 8.;
    draft.params.depth = 4.;
    draft.params.offset_y = 5.;
    app.apply_parts_rebuild();
    assert!(app.parts.error_msg.is_none(), "{:?}", app.parts.error_msg);
    let cuts = &app.doc.segments[original.len()..];
    assert_eq!(cuts.len(), 2 + 2 * 32);
    for (i,pair) in cuts[2..].chunks_exact(2).enumerate() {
        let x = 6. + i as f64 * 12.;
        assert!(pair[0].p1.dist(origin.add(Vec2::new(x, 76.))) < 1e-6);
        assert!(pair[1].p2.dist(origin.add(Vec2::new(x + 9., 84.))) < 1e-6);
    }
    assert_eq!((app.planar.solid_face_count(), app.planar.hinges.len()), (13,12));
    let ctx = egui::Context::default();
    let _ = ctx.run(Default::default(), |ctx| app.show_part_options_window(ctx));
    app.cancel_draft_part();
    assert_eq!(app.doc.segments, original);
    assert!(!app.parts.picking_face);
    app.parts.selected_face_centroids = vec![centers[0], centers[2]];
    app.select_part_card(PartKind::TearStrip);
    assert!(app.parts.error_msg.is_some());
    assert_eq!(app.doc.segments, original);
    app.cancel_draft_part();
    app.parts.selected_face_centroids = vec![centers[0], centers[1]];
    app.select_part_card(PartKind::TearStrip);
    let preview = app.doc.segments.clone();
    assert!(preview.len() > original.len());
    app.commit_draft_part();
    assert!(!app.parts.picking_face);
    assert_eq!(app.doc.segments, preview);
}

#[test]
fn vertical_strip_runs_in_reverse_from_bottom_flap_across_wall() {
    let mut app = CadApp::default();
    app.load_template_doc(templates::generate_b1_sin_retranqueos(120., 160., 150.), "B1");
    let n = app.doc.segments.len();
    let origin = app.doc.segments[0].p1;
    app.parts.selected_face_centroids = [-30., 75., 180.].into_iter().map(|y| {
        let id = app.planar.face_at_point(origin.add(Vec2::new(60., y))).unwrap();
        app.planar.faces[id].centroid
    }).collect();
    app.select_part_card(PartKind::TearStrip);
    let draft = app.parts.draft_op.as_mut().unwrap();
    assert!(draft.params.rotate90);
    draft.params.strip_reverse = true;
    draft.params.strip_notch = false;
    draft.params.width = 12.;
    draft.params.length = 6.;
    draft.params.clearance = 2.;
    app.apply_parts_rebuild();
    assert!(app.parts.error_msg.is_none(), "{:?}", app.parts.error_msg);
    let cuts = &app.doc.segments[n..];
    assert_eq!(cuts[0].p1.y - origin.y, -56.);
    assert!(cuts.last().unwrap().p2.y - origin.y > 195.);
    for pair in cuts.chunks_exact(2) {
        assert_eq!(pair[1].p1.x - pair[0].p1.x, 12.);
        assert_eq!(pair[0].p2.y - pair[0].p1.y, 6.);
    }
}

#[test]
fn merge_vertices_welds_shared_endpoints_when_on_and_detaches_when_off() {
    let mut app = CadApp::default();
    app.doc.segments.clear();
    let s1 = app
        .doc
        .add_segment(Vec2::new(0., 0.), Vec2::new(50., 0.), StrokeKind::Cut, None, None)
        .unwrap();
    let s2 = app
        .doc
        .add_segment(Vec2::new(50., 0.), Vec2::new(100., 30.), StrokeKind::Cut, None, None)
        .unwrap();
    app.cam.zoom = 2.0;

    // Merge OFF (red): moving s1's vertex at (50, 0) in Tool::Move leaves s2's endpoint at (50, 0).
    assert!(!app.merge_vertices);
    app.selected_vertices.insert(geometry::VertexRef { seg_id: s1, is_p1: false });
    app.set_tool(Tool::Move);
    app.handle_canvas_click(Vec2::new(50., 0.), Vec2::new(50., 0.), 5., false, false);
    assert!(matches!(app.draft, Some(Draft::MoveVertices { .. })));
    app.handle_canvas_click(Vec2::new(60., 10.), Vec2::new(60., 10.), 5., false, false);
    assert!(app.draft.is_none());
    let seg1 = &app.doc.segments[app.doc.find_segment_index(s1).unwrap()];
    let seg2 = &app.doc.segments[app.doc.find_segment_index(s2).unwrap()];
    assert!(seg1.p2.dist(Vec2::new(60., 10.)) < 1e-6);
    assert!(seg2.p1.dist(Vec2::new(50., 0.)) < 1e-6);

    // Undo and turn Merge ON (green): moving s1's vertex at (50, 0) moves s2's shared vertex too.
    assert!(app.doc.undo());
    app.merge_vertices = true;
    app.selected_vertices.clear();
    app.selected_vertices.insert(geometry::VertexRef { seg_id: s1, is_p1: false });
    app.handle_canvas_click(Vec2::new(50., 0.), Vec2::new(50., 0.), 5., false, false);
    assert!(matches!(app.draft, Some(Draft::MoveVertices { .. })));
    app.handle_canvas_click(Vec2::new(60., 10.), Vec2::new(60., 10.), 5., false, false);
    assert!(app.draft.is_none());
    let seg1 = &app.doc.segments[app.doc.find_segment_index(s1).unwrap()];
    let seg2 = &app.doc.segments[app.doc.find_segment_index(s2).unwrap()];
    assert!(seg1.p1.dist(Vec2::new(0., 0.)) < 1e-6);
    assert!(seg1.p2.dist(Vec2::new(60., 10.)) < 1e-6);
    assert!(seg2.p1.dist(Vec2::new(60., 10.)) < 1e-6);
    assert!(seg2.p2.dist(Vec2::new(100., 30.)) < 1e-6);
}

#[test]
fn select_vertex_vs_line_semantics() {
    let mut app = CadApp::default();
    app.doc.segments.clear();
    let s1 = app
        .doc
        .add_segment(Vec2::new(0., 0.), Vec2::new(100., 0.), StrokeKind::Cut, None, None)
        .unwrap();
    app.cam.zoom = 2.0;
    app.tool = Tool::Select;

    // Clicking directly on p2=(100, 0) selects ONLY that vertex, not the whole line or p1.
    app.handle_canvas_click(Vec2::new(100., 0.), Vec2::new(100., 0.), 5., false, false);
    assert!(app.selected.is_empty());
    assert_eq!(
        app.selected_vertices,
        HashSet::from([geometry::VertexRef { seg_id: s1, is_p1: false }])
    );

    // Offsetting the selected vertex moves ONLY p2, leaving p1 fixed.
    app.offset_selection(Vec2::new(10., 5.));
    let seg = &app.doc.segments[app.doc.find_segment_index(s1).unwrap()];
    assert!(seg.p1.dist(Vec2::new(0., 0.)) < 1e-6);
    assert!(seg.p2.dist(Vec2::new(110., 5.)) < 1e-6);

    // Clicking the middle of the line selects the whole line (both vertices) and clears the single VertexRef.
    app.handle_canvas_click(Vec2::new(55., 2.5), Vec2::new(55., 2.5), 5., false, false);
    assert_eq!(app.selected, HashSet::from([s1]));
    assert!(app.selected_vertices.is_empty());
}

#[test]
fn scale_tool_waits_for_selection_shows_guides_and_scales_vertices_and_lines_on_axis() {
    let mut app = CadApp::default();
    app.doc.segments.clear();
    let s_left = app
        .doc
        .add_segment(Vec2::new(0., 0.), Vec2::new(0., 40.), StrokeKind::Cut, None, None)
        .unwrap();
    let s_right = app
        .doc
        .add_segment(Vec2::new(100., 0.), Vec2::new(100., 40.), StrokeKind::Cut, None, None)
        .unwrap();
    let s_bridge = app
        .doc
        .add_segment(Vec2::new(0., 0.), Vec2::new(100., 0.), StrokeKind::Fold, None, None)
        .unwrap();
    app.cam.zoom = 2.0;
    app.set_tool(Tool::Scale);

    // Nothing selected: waiting for selection, no axis center yet.
    assert!(app.scale_selection_center().is_none());
    app.handle_canvas_click(Vec2::new(50., 200.), Vec2::new(50., 200.), 5., false, false);
    assert!(app.draft.is_none());
    assert!(app.scale_selection_center().is_none());

    // Select the two bottom vertices (0, 0) and (100, 0) with Merge ON so s_bridge stays welded.
    app.merge_vertices = true;
    app.handle_canvas_click(Vec2::new(0., 0.), Vec2::new(0., 0.), 5., false, false);
    app.handle_canvas_click(Vec2::new(100., 0.), Vec2::new(100., 0.), 5., false, false);
    assert!(app.selected.is_empty());
    assert!(app.selected_vertices.contains(&geometry::VertexRef { seg_id: s_left, is_p1: true }));
    assert!(app.selected_vertices.contains(&geometry::VertexRef { seg_id: s_right, is_p1: true }));

    // Center between selected vertices is (50, 0).
    let center = app.scale_selection_center().unwrap();
    assert!(center.dist(Vec2::new(50., 0.)) < 1e-6);

    // Click on the X-axis dashed guide at (80, 0) -> starts ScaleAxisDrag on X.
    app.handle_canvas_click(Vec2::new(80., 0.), Vec2::new(80., 0.), 5., false, false);
    assert!(matches!(
        app.draft,
        Some(Draft::ScaleAxisDrag {
            axis: geometry::ScaleAxis::X,
            ..
        })
    ));

    // Click at (110, 0) -> distance from center doubles (30 -> 60 => factor 2.0).
    app.handle_canvas_click(Vec2::new(110., 0.), Vec2::new(110., 0.), 5., false, false);
    assert!(app.draft.is_none());

    let left = &app.doc.segments[app.doc.find_segment_index(s_left).unwrap()];
    let right = &app.doc.segments[app.doc.find_segment_index(s_right).unwrap()];
    let bridge = &app.doc.segments[app.doc.find_segment_index(s_bridge).unwrap()];
    assert!(left.p1.dist(Vec2::new(-50., 0.)) < 1e-6, "got {:?}", left.p1);
    assert!(left.p2.dist(Vec2::new(0., 40.)) < 1e-6, "opposite vertex must stay fixed");
    assert!(right.p1.dist(Vec2::new(150., 0.)) < 1e-6, "got {:?}", right.p1);
    assert!(right.p2.dist(Vec2::new(100., 40.)) < 1e-6, "opposite vertex must stay fixed");
    assert!(bridge.p1.dist(Vec2::new(-50., 0.)) < 1e-6, "welded bridge must follow");
    assert!(bridge.p2.dist(Vec2::new(150., 0.)) < 1e-6, "welded bridge must follow");

    // Now test vertical axis scaling (Eje Y) on two vertical lines (like Foto 3)
    app.clear_all_selection();
    app.merge_vertices = false;
    app.selected.insert(s_left);
    app.selected.insert(s_right);
    let c_lines = app.scale_selection_center().unwrap();
    assert!((c_lines.y - 20.).abs() < 1e-6);
    // Click on Eje Y at (c_lines.x, 40) -> start_dist = 20; click at (c_lines.x, 60) -> factor = 2.0
    app.handle_canvas_click(Vec2::new(c_lines.x, 40.), Vec2::new(c_lines.x, 40.), 5., false, false);
    assert!(matches!(app.draft, Some(Draft::ScaleAxisDrag { axis: geometry::ScaleAxis::Y, .. })));
    app.handle_canvas_click(Vec2::new(c_lines.x, 60.), Vec2::new(c_lines.x, 60.), 5., false, false);
    assert!(app.draft.is_none());
    let left = &app.doc.segments[app.doc.find_segment_index(s_left).unwrap()];
    assert!((left.p1.y - (-20.)).abs() < 1e-6 && (left.p2.y - 60.).abs() < 1e-6);

    // And test vertical axis scaling (Eje Y) on two vertices at different heights (like Foto 4)
    let mut app2 = CadApp::default();
    app2.doc.segments.clear();
    let va = app2.doc.add_segment(Vec2::new(-80., -100.), Vec2::new(-80., 10.), StrokeKind::Cut, None, None).unwrap();
    let vb = app2.doc.add_segment(Vec2::new(80., -100.), Vec2::new(80., -10.), StrokeKind::Cut, None, None).unwrap();
    app2.cam.zoom = 2.0;
    app2.set_tool(Tool::Scale);
    app2.handle_canvas_click(Vec2::new(-80., 10.), Vec2::new(-80., 10.), 5., false, false);
    app2.handle_canvas_click(Vec2::new(80., -10.), Vec2::new(80., -10.), 5., false, false);
    assert!(app2.scale_selection_center().unwrap().dist(Vec2::ZERO) < 1e-6);
    app2.handle_canvas_click(Vec2::new(0., 30.), Vec2::new(0., 30.), 5., false, false);
    assert!(matches!(app2.draft, Some(Draft::ScaleAxisDrag { axis: geometry::ScaleAxis::Y, .. })));
    app2.handle_canvas_click(Vec2::new(0., 60.), Vec2::new(0., 60.), 5., false, false);
    assert!(app2.draft.is_none());
    let sa = &app2.doc.segments[app2.doc.find_segment_index(va).unwrap()];
    let sb = &app2.doc.segments[app2.doc.find_segment_index(vb).unwrap()];
    assert!((sa.p2.y - 20.).abs() < 1e-6 && (sa.p1.y - (-100.)).abs() < 1e-6);
    assert!((sb.p2.y - (-20.)).abs() < 1e-6 && (sb.p1.y - (-100.)).abs() < 1e-6);
}

#[test]
fn line_red_dot_snaps_0_45_90_and_move_is_always_free_and_select_picks_line_or_vertex() {
    let mut app = CadApp::default();
    app.doc.segments.clear();
    app.cam.zoom = 2.0;

    // 1. Clicking red dot on Line tool enables 0/45/90 mode.
    app.quick_action(Tool::Line);
    assert_eq!(app.tool, Tool::Line);
    assert!(app.ortho_mode);
    // Draw from (0, 0) toward (40, 35) -> snaps to 45 deg (40, 40) or equal dx/dy
    app.handle_canvas_click(Vec2::ZERO, Vec2::ZERO, 5., false, false);
    app.handle_canvas_click(Vec2::new(40., 35.), Vec2::new(40., 35.), 5., false, false);
    assert_eq!(app.doc.segments.len(), 1);
    let seg = &app.doc.segments[0];
    assert!((seg.p2.x - seg.p2.y).abs() < 0.6, "Expected 45° snap, got {:?}", seg.p2);

    // 2. Switching to Tool::Move resets ortho_mode and allows FREE movement (not locked to 0/45/90).
    let sid = seg.id;
    let orig_p1 = seg.p1;
    let orig_p2 = seg.p2;
    app.set_tool(Tool::Move);
    assert!(!app.ortho_mode);
    app.selected.insert(sid);
    app.handle_canvas_click(Vec2::ZERO, Vec2::ZERO, 5., false, false);
    app.handle_canvas_click(Vec2::new(17., 29.), Vec2::new(17., 29.), 5., false, false);
    let moved = &app.doc.segments[app.doc.find_segment_index(sid).unwrap()];
    let moved_p1 = moved.p1;
    let moved_p2 = moved.p2;
    assert!(
        (moved_p1.x - (orig_p1.x + 17.)).abs() < 0.6 && (moved_p1.y - (orig_p1.y + 29.)).abs() < 0.6,
        "Move must move freely to (+17, +29), got {:?}",
        moved_p1
    );
    assert!(
        (moved_p2.x - (orig_p2.x + 17.)).abs() < 0.6 && (moved_p2.y - (orig_p2.y + 29.)).abs() < 0.6,
        "Move must move freely to (+17, +29), got {:?}",
        moved_p2
    );

    // 3. Tool::Select selects a single vertex via box wrapping one endpoint, and the whole line via body click.
    app.set_tool(Tool::Select);
    app.clear_all_selection();
    let p1 = moved_p1;
    app.select_in_box(Vec2::new(p1.x - 3., p1.y - 3.), Vec2::new(p1.x + 3., p1.y + 3.), false);
    assert!(app.selected.is_empty());
    assert_eq!(
        app.selected_vertices,
        HashSet::from([geometry::VertexRef { seg_id: sid, is_p1: true }])
    );
    let mid = moved_p1.mid(moved_p2);
    app.handle_canvas_click(mid, mid, 5., false, false);
    assert_eq!(app.selected, HashSet::from([sid]));
    assert!(app.selected_vertices.is_empty());
}
