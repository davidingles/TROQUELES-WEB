//! Persistence for editable .tv2.json files.
use crate::app::{ArtworkSnapshot, FoldStateSnapshot};
use crate::fold_3d::BoardMaterial;
use crate::model::{Document, Vec2};
use crate::renderer_2d::DimsMode;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{BufWriter, Write};
use std::path::Path;

// Keep CAD fields at the root for compatibility with existing .tv2.json files.
#[derive(Serialize, Deserialize)]
pub struct Project<D> {
    #[serde(flatten)]
    pub document: D,
    pub workspace: Option<Workspace>,
}

#[derive(Serialize, Deserialize)]
pub struct Workspace {
    #[serde(default)]
    pub layers: crate::app::layers::Layers,
    pub base: Option<Vec2>,
    pub folds: FoldStateSnapshot,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub gallery: Vec<crate::app::gallery::Render>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pair: Option<crate::app::instances::SavedPair>,
    pub frames: u32,
    pub material: BoardMaterial,
    pub thickness_mm: f64,
    pub dims_mode: DimsMode,
    pub show_area_names: bool,
    pub artwork: Option<ArtworkSnapshot>,
}

pub mod compressed_pixels {
    use base64::{engine::general_purpose::STANDARD, Engine};
    use flate2::{read::ZlibDecoder, write::ZlibEncoder, Compression};
    use serde::{Deserialize, Deserializer, Serializer};
    use std::io::{Read, Write};

    pub const MAX_BYTES: usize = 256 * 1024 * 1024;

    pub fn serialize<S: Serializer>(bytes: &[u8], serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::Error;
        if bytes.len() > MAX_BYTES {
            return Err(S::Error::custom("La imagen supera 256 MiB sin comprimir."));
        }
        let mut writer = ZlibEncoder::new(Vec::new(), Compression::fast());
        writer.write_all(bytes).map_err(S::Error::custom)?;
        let compressed = writer.finish().map_err(S::Error::custom)?;
        serializer.serialize_str(&STANDARD.encode(compressed))
    }

    pub fn deserialize<'de, D: Deserializer<'de>, T: From<Vec<u8>>>(
        deserializer: D,
    ) -> Result<T, D::Error> {
        use serde::de::Error;
        let encoded = String::deserialize(deserializer)?;
        let compressed = STANDARD.decode(encoded).map_err(D::Error::custom)?;
        let mut pixels = Vec::new();
        ZlibDecoder::new(&compressed[..])
            .take(MAX_BYTES as u64 + 1)
            .read_to_end(&mut pixels)
            .map_err(D::Error::custom)?;
        if pixels.len() > MAX_BYTES {
            return Err(D::Error::custom("Imagen demasiado grande."));
        }
        Ok(pixels.into())
    }
}

// Validate dimensions before handing buffers to egui, which expects exact sizes.
fn validate_workspace(state: &Workspace, max_side: usize) -> Result<(), String> {
    if !(20..=600).contains(&state.frames)
        || !(0.01..=100.0).contains(&state.thickness_mm)
        || !(0.0..=2.0).contains(&state.folds.fold_progress)
        || state.pair.as_ref().is_some_and(|p| !(0.0..=2.0).contains(&p.other.fold_progress))
    {
        return Err("Valores de plegado o cartón fuera de rango.".into());
    }
    if let Some(art) = &state.artwork {
        let valid = |w: usize, h: usize, pixels: &[u8]| {
            w > 0
                && h > 0
                && w <= max_side
                && h <= max_side
                && w.checked_mul(h).and_then(|n| n.checked_mul(4)) == Some(pixels.len())
        };
        if art.tex_w < 3
            || art.tex_h < 3
            || !valid(art.tex_w, art.tex_h, &art.pixels)
            || art.base_pixels.len() != art.pixels.len()
            || art.width_mm <= 0.0
            || art.height_mm <= 0.0
            || art.photo.as_ref().is_some_and(|p| {
                !valid(p.orig_w, p.orig_h, &p.raw_rgba) || p.width_mm <= 0.0 || p.height_mm <= 0.0
                    || p.illustrator.as_ref().is_some_and(|s| {
                        s.die >= s.names.len() || s.names.len() != s.visible.len()
                            || s.visible[s.die] || s.geometry.is_empty()
                    })
            })
        {
            return Err("La textura del proyecto está dañada o excede el tamaño admitido.".into());
        }
    }
    Ok(())
}

fn next_id(doc: &Document) -> Result<u64, String> {
    let ids = doc
        .segments
        .iter()
        .map(|s| s.id)
        .chain(doc.guides.iter().map(|s| s.id))
        .chain(doc.bezier_paths.iter().map(|s| s.id))
        .chain(doc.dimensions.iter().map(|s| s.id))
        .chain(doc.fills.iter().map(|s| s.id))
        .chain(doc.texts.iter().map(|s| s.id));
    let mut seen = std::collections::HashSet::new();
    let mut max = doc
        .segments
        .iter()
        .filter_map(|s| s.group_id)
        .max()
        .unwrap_or(0);
    for id in ids {
        if !seen.insert(id) {
            return Err(format!("Identificador duplicado en el proyecto: {id}."));
        }
        max = max.max(id);
    }
    let next = doc.next_id.max(max.saturating_add(1));
    if next > u64::MAX / 2 {
        return Err("Identificadores de proyecto fuera de rango.".into());
    }
    Ok(next)
}

pub fn load(path: &Path, max_side: usize) -> Result<Project<Document>, String> {
    let bytes = fs::read(path).map_err(|e| format!("Error leyendo el proyecto: {e}"))?;
    let mut project: Project<Document> =
        serde_json::from_slice(&bytes).map_err(|e| format!("Archivo de proyecto inválido: {e}"))?;
    if let Some(state) = &project.workspace {
        validate_workspace(state, max_side)?;
    }
    project.document.next_id = next_id(&project.document)?;
    crate::io_cad::normalize_project(&mut project.document);
    Ok(project)
}

pub fn save(path: &Path, project: &Project<&Document>) -> Result<(), String> {
    next_id(project.document)?;
    if let Some(state) = &project.workspace {
        validate_workspace(state, usize::MAX)?;
    }
    write_atomic(path, |writer| {
        serde_json::to_writer(writer, project).map_err(std::io::Error::other)
    })
    .map_err(|e| format!("No se pudo guardar el proyecto: {e}"))
}

// A failed serialization, flush or rename leaves the last saved file intact.
pub(crate) fn write_atomic(
    path: &Path,
    write: impl FnOnce(&mut BufWriter<fs::File>) -> std::io::Result<()>,
) -> std::io::Result<()> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SERIAL: AtomicU64 = AtomicU64::new(0);
    let serial = SERIAL.fetch_add(1, Ordering::Relaxed);
    let tmp = path.with_file_name(format!(".tv2-{}-{serial}.tmp", std::process::id()));
    let file = fs::File::create_new(&tmp)?;
    let result = (|| {
        let mut writer = BufWriter::new(file);
        write(&mut writer)?;
        writer.flush()?;
        writer.get_ref().sync_all()?;
        drop(writer);
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::StrokeKind;

    #[test]
    fn interrupted_write_preserves_previous_project() {
        let path = std::env::temp_dir().join(format!("tv2-{}-atomic.json", std::process::id()));
        fs::write(&path, b"previous").unwrap();
        let result = write_atomic(&path, |writer| {
            writer.write_all(b"partial")?;
            Err(std::io::Error::other("simulated failure"))
        });
        assert!(result.is_err());
        assert_eq!(fs::read(&path).unwrap(), b"previous");
        write_atomic(&path, |writer| writer.write_all(b"new")).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"new");
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn legacy_ids_are_repaired_or_rejected_on_collision() {
        let path = std::env::temp_dir().join(format!("tv2-{}-old.json", std::process::id()));
        let mut doc = Document::new();
        doc.add_segment(
            Vec2::ZERO,
            Vec2::new(12.0, 0.0),
            StrokeKind::Cut,
            None,
            Some(99),
        );
        doc.next_id = 1;
        fs::write(&path, serde_json::to_vec(&doc).unwrap()).unwrap();
        let project = load(&path, 8192).unwrap();
        assert!(project.workspace.is_none());
        assert_eq!(project.document.next_id, 100);
        doc.segments.push(doc.segments[0].clone());
        fs::write(&path, serde_json::to_vec(&doc).unwrap()).unwrap();
        assert!(load(&path, 8192).is_err());
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn undo_redo_round_trip_restores_entities_and_id_counter() {
        let mut doc = Document::new();
        let start = doc.snapshot();
        doc.push_undo();
        doc.add_text(Vec2::ZERO, "Texto".into(), 5.0, [0; 3]);
        doc.add_segment(
            Vec2::ZERO,
            Vec2::new(10.0, 0.0),
            StrokeKind::Fold,
            None,
            None,
        );
        let end = doc.snapshot();
        for _ in 0..3 {
            assert!(doc.undo());
            assert_eq!(start, doc.snapshot());
            assert!(doc.redo());
            assert_eq!(end, doc.snapshot());
        }
    }
}
