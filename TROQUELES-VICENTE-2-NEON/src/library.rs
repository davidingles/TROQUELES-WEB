use std::collections::{HashMap, HashSet};
use std::f64::consts::PI;
use std::fs;
use std::path::{Path, PathBuf};

use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke};
use serde_json::Value;

use crate::io_cad;
use crate::model::{Document, Segment, StrokeKind, Vec2};

include!(concat!(env!("OUT_DIR"), "/catalog.rs"));

fn read_embedded_catalog(key: &str) -> Option<String> {
    use std::io::Read;
    let (_, bytes) = CATALOG.iter().find(|(name, _)| *name == key)?;
    let mut text = String::new();
    flate2::read::ZlibDecoder::new(*bytes)
        .read_to_string(&mut text)
        .ok()?;
    Some(text)
}

fn read_catalog(dir: &Path, key: &str) -> std::io::Result<String> {
    match fs::read_to_string(dir.join(key)) {
        Ok(text) => Ok(text),
        Err(error) => read_embedded_catalog(key).ok_or(error),
    }
}

pub fn load_embedded_favorites() -> HashSet<u64> {
    if let Some(txt) = read_embedded_catalog("biblioteca_favoritos.json") {
        if let Ok(ids) = serde_json::from_str::<Vec<u64>>(&txt) {
            return ids.into_iter().collect();
        }
    }
    HashSet::new()
}

/// 3-way set merge for favorites (`Preferidos`):
/// preserves both additions and removals performed locally since `base` while incorporating remote changes.
pub fn merge_favorites_3way(
    base: Option<&HashSet<u64>>,
    local: &HashSet<u64>,
    remote: &HashSet<u64>,
) -> HashSet<u64> {
    match base {
        Some(base_set) => {
            let mut merged = remote.clone();
            for &id in local {
                if !base_set.contains(&id) {
                    merged.insert(id);
                }
            }
            for &id in base_set {
                if !local.contains(&id) {
                    merged.remove(&id);
                }
            }
            merged
        }
        None => {
            let mut merged = remote.clone();
            merged.extend(local.iter().copied());
            merged
        }
    }
}

pub fn serialize_favorites_json(favs: &HashSet<u64>) -> String {
    let mut ids: Vec<u64> = favs.iter().copied().collect();
    ids.sort_unstable();
    serde_json::to_string(&ids).unwrap_or_else(|_| "[]".to_string())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoardCode {
    C1,
    C3,
    C5,
    C8,
}

impl BoardCode {
    pub const ALL: [BoardCode; 4] = [BoardCode::C1, BoardCode::C3, BoardCode::C5, BoardCode::C8];

    pub fn code(self) -> &'static str {
        match self {
            BoardCode::C1 => "C1",
            BoardCode::C3 => "C3",
            BoardCode::C5 => "C5",
            BoardCode::C8 => "C8",
        }
    }

    pub fn thickness_mm(self) -> f64 {
        match self {
            BoardCode::C1 => 1.5,
            BoardCode::C3 => 3.0,
            BoardCode::C5 => 4.5,
            BoardCode::C8 => 7.0,
        }
    }

    pub fn thickness_label(self) -> &'static str {
        match self {
            BoardCode::C1 => "1,5 mm",
            BoardCode::C3 => "3 mm",
            BoardCode::C5 => "4,5 mm",
            BoardCode::C8 => "7 mm",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s.trim().to_uppercase().as_str() {
            "C3" => BoardCode::C3,
            "C5" => BoardCode::C5,
            "C8" => BoardCode::C8,
            _ => BoardCode::C1,
        }
    }
}

pub const LIBRARY_CATEGORIES: [(&str, &str); 11] = [
    ("ALL", "Todos"),
    ("FAVORITES", "Preferidos"),
    ("proyectos", "Proyectos"),
    ("user-models", "Mis modelos"),
    ("folding-box-dielines", "Estuches"),
    ("tray-box-dielines", "Bandejas"),
    ("fefco-box-templates", "Cajas FEFCO"),
    ("automount-trays", "Automontables"),
    ("display-box-dielines", "Pack Master"),
    ("tuck-end-box-dielines", "Con lengüeta"),
    ("mailer-box-dielines", "Cajas envío"),
];

/// Writable target libraries for the "+ AÑADIR" button.
pub const LIBRARY_SAVE_TARGETS: [(&str, &str); 9] = [
    ("proyectos", "Proyectos"),
    ("user-models", "Mis modelos"),
    ("folding-box-dielines", "Estuches"),
    ("tray-box-dielines", "Bandejas"),
    ("fefco-box-templates", "Cajas FEFCO"),
    ("automount-trays", "Automontables"),
    ("display-box-dielines", "Pack Master"),
    ("tuck-end-box-dielines", "Con lengüeta"),
    ("mailer-box-dielines", "Cajas envío"),
];

#[derive(Debug, Clone)]
pub enum LibrarySource {
    PacdoraShard(String),
    UserJson(PathBuf),
    EmbeddedUserJson(String),
    AutomountSvg(String),
}

#[derive(Debug, Clone)]
pub struct LibraryEntry {
    pub num: u64,
    pub name: String,
    pub display_name: String,
    pub fefco_code: String,
    pub board_code: BoardCode,
    pub length: f64,
    pub width: f64,
    pub height: f64,
    pub flat_dims: Option<(f64, f64)>,
    pub is_user_or_bundled: bool,
    pub categories: Vec<String>,
    pub search_haystack: String,
    pub source: LibrarySource,
}

impl LibraryEntry {
    pub fn subtitle(&self) -> String {
        let dims = if let Some((fw, fh)) = self.flat_dims {
            format!("Plano {:.0}×{:.0} mm", fw, fh)
        } else {
            format!(
                "{}×{}×{} mm",
                fmt_dim(self.length),
                fmt_dim(self.width),
                fmt_dim(self.height)
            )
        };
        let prefix = if self.is_user_or_bundled {
            String::new()
        } else {
            format!("#{} · ", self.num)
        };
        format!(
            "{}{} · {} · {}",
            prefix,
            dims,
            self.board_code.code(),
            self.board_code.thickness_label()
        )
    }
}

fn fmt_dim(v: f64) -> String {
    if (v - v.round()).abs() < 0.05 {
        format!("{:.0}", v.round())
    } else {
        format!("{:.1}", v)
    }
}

/// Lightweight cached 2D thumbnail geometry in normalized [-1..1] coords.
#[derive(Debug, Clone)]
pub struct CachedThumb {
    /// 2D dieline segments normalized to [-1..1] box: (x1, y1, x2, y2, kind)
    pub segs_2d: Vec<(f32, f32, f32, f32, StrokeKind)>,
    pub aspect: f32,
}

pub struct LibraryState {
    pub assets_dir: Option<PathBuf>,
    pub user_models_dir: PathBuf,
    pub favorites_path: PathBuf,
    pub entries: Vec<LibraryEntry>,
    pub shard_paths: HashMap<String, String>,
    pub shard_cache: HashMap<String, HashMap<u64, Document>>,
    pub thumb_cache: HashMap<u64, CachedThumb>,
    pub favorites: HashSet<u64>,
    pub active_board: BoardCode,
    pub active_category: String,
    pub search: String,
    pub active_model_num: Option<u64>,
    pub visible_limit: usize,
    pub initialized: bool,
}

impl Default for LibraryState {
    fn default() -> Self {
        Self {
            assets_dir: None,
            user_models_dir: PathBuf::from("assets/user-models"),
            favorites_path: PathBuf::from("biblioteca_favoritos.json"),
            entries: Vec::new(),
            shard_paths: HashMap::new(),
            shard_cache: HashMap::new(),
            thumb_cache: HashMap::new(),
            favorites: HashSet::new(),
            active_board: BoardCode::C1,
            active_category: "ALL".to_string(),
            search: String::new(),
            active_model_num: None,
            visible_limit: 36,
            initialized: false,
        }
    }
}

impl LibraryState {
    pub fn ensure_loaded(&mut self) {
        if self.initialized {
            return;
        }
        self.initialized = true;
        let (assets, user_dir, fav_path) = resolve_library_storage_paths();
        self.assets_dir = Some(assets.clone());
        self.user_models_dir = user_dir;
        self.favorites_path = fav_path;
        self.favorites = load_favorites_from_path(&self.favorites_path);

        // 1. User models (local disk user-models/*.json merged with embedded models in the .exe)
        let user_entries = collect_user_model_entries(&self.user_models_dir);
        self.entries.extend(user_entries);

        // 2. Automount trays (assets/automount-trays.js)
        if let Ok(text) = read_catalog(&assets, "automount-trays.js") {
            self.entries.extend(parse_automount_trays(&text));
        }

        // 3. Pacdora master index (assets/pacdora-catalog/catalog-index.js)
        if let Ok(text) = read_catalog(&assets, "pacdora-catalog/catalog-index.js") {
            if let Some((shards, models)) = parse_pacdora_index(&text) {
                self.shard_paths = shards;
                self.entries.extend(models);
            }
        }
    }

    /// Reloads user models (`Mis modelos` / `Proyectos`) and optionally updates `Preferidos`
    /// in place after a GitHub database synchronization without reloading the Pacdora catalog.
    pub fn reload_user_database(&mut self, merged_favorites: Option<HashSet<u64>>) {
        if let Some(favs) = merged_favorites {
            self.favorites = favs;
            save_favorites_to_path(&self.favorites_path, &self.favorites);
        } else {
            self.favorites = load_favorites_from_path(&self.favorites_path);
        }

        let old_user_nums: HashSet<u64> = self
            .entries
            .iter()
            .filter(|e| {
                matches!(
                    e.source,
                    LibrarySource::UserJson(_) | LibrarySource::EmbeddedUserJson(_)
                )
            })
            .map(|e| e.num)
            .collect();

        self.entries.retain(|e| {
            !matches!(
                e.source,
                LibrarySource::UserJson(_) | LibrarySource::EmbeddedUserJson(_)
            )
        });

        let fresh_user = collect_user_model_entries(&self.user_models_dir);
        for e in &fresh_user {
            if !old_user_nums.contains(&e.num) {
                self.thumb_cache.remove(&e.num);
            }
        }
        // Keep user models at the front (same order as initial load)
        let mut combined = fresh_user;
        combined.append(&mut self.entries);
        self.entries = combined;
    }

    pub fn toggle_favorite(&mut self, num: u64) {
        if self.favorites.contains(&num) {
            self.favorites.remove(&num);
        } else {
            self.favorites.insert(num);
        }
        save_favorites_to_path(&self.favorites_path, &self.favorites);
    }

    /// Counts entries matching `cat_slug` on the active board (used for badges on category cards).
    pub fn count_for_category(&self, cat_slug: &str) -> usize {
        let board = self.active_board;
        self.entries
            .iter()
            .filter(|m| {
                if m.board_code != board && !m.is_user_or_bundled {
                    return false;
                }
                match cat_slug {
                    "FAVORITES" => self.favorites.contains(&m.num),
                    "ALL" => true,
                    other => m.categories.iter().any(|c| c == other),
                }
            })
            .count()
    }

    /// Saves the current CAD document into `assets/user-models/<num>.json` tagged with `category_slug`
    /// and immediately inserts it at the top of the in-memory library.
    pub fn add_current_document(
        &mut self,
        doc: &Document,
        name: &str,
        category_slug: &str,
        board: BoardCode,
    ) -> Result<u64, String> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err("Escribe un nombre para guardar el diseño en la biblioteca.".into());
        }
        if doc.segments.is_empty() && doc.bezier_paths.is_empty() {
            return Err("El lienzo está vacío; dibuja algo antes de añadirlo a la biblioteca.".into());
        }
        let user_dir = self.user_models_dir.clone();
        fs::create_dir_all(&user_dir)
            .map_err(|e| format!("No se pudo crear carpeta de modelos: {e}"))?;

        let num = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(1_790_000_000_000);

        let mut min_x = f64::INFINITY;
        let mut min_y = f64::INFINITY;
        let mut max_x = f64::NEG_INFINITY;
        let mut max_y = f64::NEG_INFINITY;
        for s in doc.segments.iter().filter(|s| s.kind != StrokeKind::Reference) {
            for pt in [s.p1, s.p2] {
                min_x = min_x.min(pt.x);
                min_y = min_y.min(pt.y);
                max_x = max_x.max(pt.x);
                max_y = max_y.max(pt.y);
            }
        }
        let fw = if min_x.is_finite() { (max_x - min_x).max(1.0) } else { 100.0 };
        let fh = if min_y.is_finite() { (max_y - min_y).max(1.0) } else { 100.0 };

        let mut cut_segs = Vec::new();
        let mut fold_segs = Vec::new();
        for s in &doc.segments {
            let target = match s.kind {
                StrokeKind::Cut => &mut cut_segs,
                StrokeKind::Fold => &mut fold_segs,
                StrokeKind::Reference => continue,
            };
            let obj = serde_json::json!({
                "x1": s.p1.x - min_x,
                "y1": max_y - s.p1.y,
                "x2": s.p2.x - min_x,
                "y2": max_y - s.p2.y,
            });
            target.push(obj);
        }

        let mut cats = vec![category_slug.to_string()];
        if category_slug != "user-models" && category_slug != "proyectos" {
            cats.push("user-models".to_string());
        }

        let payload = serde_json::json!({
            "num": num,
            "name": trimmed,
            "boardCode": board.code(),
            "flatWidth": fw,
            "flatHeight": fh,
            "categories": cats,
            "geometry": {
                "cutSegments": cut_segs,
                "foldSegments": fold_segs,
            },
            "document": doc.snapshot(),
        });

        let out_path = user_dir.join(format!("{num}.json"));
        let json_str = serde_json::to_string_pretty(&payload)
            .map_err(|e| format!("Error serializando diseño: {e}"))?;
        fs::write(&out_path, json_str)
            .map_err(|e| format!("Error guardando archivo {}: {e}", out_path.display()))?;

        let hay = normalize_search(&format!("{num} {trimmed} {}", board.code()));
        let entry = LibraryEntry {
            num,
            display_name: trimmed.to_string(),
            name: trimmed.to_string(),
            fefco_code: String::new(),
            board_code: board,
            length: fw,
            width: fh,
            height: 0.0,
            flat_dims: Some((fw, fh)),
            is_user_or_bundled: true,
            categories: cats,
            search_haystack: hay,
            source: LibrarySource::UserJson(out_path),
        };
        self.entries.insert(0, entry);
        self.thumb_cache.remove(&num);
        self.active_category = category_slug.to_string();
        self.active_model_num = Some(num);
        Ok(num)
    }

    /// Returns indices into `self.entries` matching current board, category, and search query.
    pub fn filtered_indices(&self) -> Vec<usize> {
        let q = normalize_search(&self.search);
        let cat = self.active_category.as_str();
        let board = self.active_board;

        self.entries
            .iter()
            .enumerate()
            .filter(|(_, m)| {
                if m.board_code != board && !m.is_user_or_bundled {
                    return false;
                }
                let cat_ok = match cat {
                    "FAVORITES" => self.favorites.contains(&m.num),
                    "ALL" => true,
                    other => m.categories.iter().any(|c| c == other),
                };
                if !cat_ok {
                    return false;
                }
                if q.is_empty() {
                    true
                } else {
                    m.search_haystack.contains(&q)
                }
            })
            .map(|(i, _)| i)
            .collect()
    }

    /// Loads the full 1:1 mm Document for `entry_idx`, using shard cache when applicable.
    pub fn load_document(&mut self, entry_idx: usize) -> Result<Document, String> {
        let entry = self
            .entries
            .get(entry_idx)
            .ok_or_else(|| "Modelo no encontrado.".to_string())?
            .clone();

        match &entry.source {
            LibrarySource::UserJson(path) => load_user_model_doc(path),
            LibrarySource::EmbeddedUserJson(key) => {
                let text = read_embedded_catalog(key)
                    .ok_or_else(|| format!("No se encontró el modelo integrado {key}."))?;
                load_user_model_doc_from_str(&text)
            }
            LibrarySource::AutomountSvg(svg_text) => io_cad::import_svg(svg_text),
            LibrarySource::PacdoraShard(shard_key) => {
                self.ensure_shard_loaded(shard_key)?;
                self.shard_cache
                    .get(shard_key)
                    .and_then(|map| map.get(&entry.num))
                    .cloned()
                    .ok_or_else(|| format!("No se encontró la geometría del modelo #{}.", entry.num))
            }
        }
    }

    fn ensure_shard_loaded(&mut self, shard_key: &str) -> Result<(), String> {
        if self.shard_cache.contains_key(shard_key) {
            return Ok(());
        }
        let assets = self
            .assets_dir
            .as_ref()
            .ok_or_else(|| "No se encontró la carpeta de biblioteca.".to_string())?;
        let rel = self
            .shard_paths
            .get(shard_key)
            .cloned()
            .unwrap_or_else(|| format!("assets/pacdora-catalog/{shard_key}.js"));
        let rel_clean = rel.strip_prefix("assets/").unwrap_or(&rel);
        let full_path = assets.join(rel_clean);
        let text = read_catalog(assets, rel_clean)
            .map_err(|e| format!("Error leyendo catálogo {}: {e}", full_path.display()))?;
        let map = parse_pacdora_shard(&text)?;
        self.shard_cache.insert(shard_key.to_string(), map);
        Ok(())
    }

    /// Ensures a thumbnail is cached for `entry_idx`. Returns true if newly built this frame.
    pub fn ensure_thumb(&mut self, entry_idx: usize) -> bool {
        let Some(entry) = self.entries.get(entry_idx).cloned() else {
            return false;
        };
        if self.thumb_cache.contains_key(&entry.num) {
            return false;
        }
        let thumb = match self.load_document(entry_idx) {
            Ok(doc) => build_thumb_from_doc(&doc),
            Err(_) => CachedThumb {
                segs_2d: Vec::new(),
                aspect: 1.0,
            },
        };
        self.thumb_cache.insert(entry.num, thumb);
        true
    }
}

fn locate_legacy_assets_dir() -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("assets"));
            candidates.push(dir.join("..").join("..").join("assets"));
            candidates.push(dir.join("..").join("OBTENIENDO-EL-MOTOR-GRAFICO-DE-ARTIOS-CAD").join("assets"));
            candidates.push(dir.join("..").join("..").join("..").join("OBTENIENDO-EL-MOTOR-GRAFICO-DE-ARTIOS-CAD").join("assets"));
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("assets"));
        candidates.push(cwd.join("..").join("OBTENIENDO-EL-MOTOR-GRAFICO-DE-ARTIOS-CAD").join("assets"));
        candidates.push(cwd.join("OBTENIENDO-EL-MOTOR-GRAFICO-DE-ARTIOS-CAD").join("assets"));
    }
    candidates.push(PathBuf::from(
        r"D:\MIS PROYECTOS\TROQUELES VICENTE\OBTENIENDO EL MOTOR GRAFICO DE ARTIOS CAD\assets",
    ));
    candidates.push(PathBuf::from(
        r"C:\Users\DISEÑO2\Desktop\TROQUELES VICENTE\OBTENIENDO-EL-MOTOR-GRAFICO-DE-ARTIOS-CAD\assets",
    ));

    candidates
        .into_iter()
        .find(|p| p.join("user-models").is_dir() || p.join("pacdora-catalog").join("catalog-index.js").is_file())
}

#[test]
fn embedded_catalog_works_without_assets_folder() {
    let dir = Path::new("target/no-external-catalog");
    let index = read_catalog(dir, "pacdora-catalog/catalog-index.js").unwrap();
    let (shards, entries) = parse_pacdora_index(&index).unwrap();
    assert!(!entries.is_empty());
    let mut loaded = HashSet::new();
    for path in shards.values() {
        let text = read_catalog(dir, path.trim_start_matches("assets/")).unwrap();
        let models = parse_pacdora_shard(&text).unwrap();
        loaded.extend(models.keys().copied());
    }
    let missing: Vec<_> = entries.iter().filter(|e| !loaded.contains(&e.num)).map(|e| e.num).collect();
    println!("Catálogo integrado: {} modelos, {} archivos", entries.len(), shards.len());
    assert!(missing.is_empty(), "Modelos sin geometría: {missing:?}");
    let trays = parse_automount_trays(&read_catalog(dir, "automount-trays.js").unwrap());
    assert!(!trays.is_empty());
    for entry in &trays {
        if let LibrarySource::AutomountSvg(svg) = &entry.source {
            io_cad::import_svg(svg).unwrap_or_else(|e| panic!("{}: {e}", entry.name));
        }
    }
    println!("Bandejas integradas: {}", trays.len());
}

#[test]
fn embedded_user_models_and_favorites_work_without_disk_files() {
    let empty_dir = std::env::temp_dir().join(format!(
        "tv_empty_user_models_{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&empty_dir);

    let embedded_entries = collect_user_model_entries(&empty_dir);
    assert!(
        !embedded_entries.is_empty(),
        "Debe haber modelos de usuario empaquetados en el ejecutable"
    );
    for entry in &embedded_entries {
        assert!(
            matches!(entry.source, LibrarySource::EmbeddedUserJson(_)),
            "Sin carpeta en disco, cada modelo debe venir integrado: {}",
            entry.name
        );
        if let LibrarySource::EmbeddedUserJson(ref key) = entry.source {
            let text = read_embedded_catalog(key).expect("clave integrada válida");
            let doc = load_user_model_doc_from_str(&text)
                .unwrap_or_else(|e| panic!("Modelo integrado {} inválido: {e}", entry.name));
            assert!(
                !doc.segments.is_empty() || !doc.bezier_paths.is_empty(),
                "Modelo integrado {} sin geometría",
                entry.name
            );
        }
    }

    let missing_fav_path = empty_dir.join("biblioteca_favoritos.json");
    let favs = load_favorites_from_path(&missing_fav_path);
    assert!(
        !favs.is_empty(),
        "Sin archivo en disco, Preferidos debe cargarse desde la base integrada"
    );
    assert_eq!(favs, load_embedded_favorites());
}

#[test]
fn favorites_3way_merge_preserves_additions_and_removals() {
    let base: HashSet<u64> = [10, 20].into_iter().collect();
    // Locally removed 20 and added 30
    let local: HashSet<u64> = [10, 30].into_iter().collect();
    // Remotely kept 10 & 20 and added 40
    let remote: HashSet<u64> = [10, 20, 40].into_iter().collect();

    let merged = merge_favorites_3way(Some(&base), &local, &remote);
    assert_eq!(merged, [10, 30, 40].into_iter().collect());

    // Remote removal when local did not touch favorites
    let local_unchanged = base.clone();
    let remote_removed: HashSet<u64> = [10].into_iter().collect();
    let merged2 = merge_favorites_3way(Some(&base), &local_unchanged, &remote_removed);
    assert_eq!(merged2, [10].into_iter().collect());

    // Without base, union preserves both local and remote
    let merged_no_base = merge_favorites_3way(None, &local, &remote);
    assert_eq!(merged_no_base, [10, 20, 30, 40].into_iter().collect());
}

#[test]
fn reload_user_database_picks_up_disk_models_and_favorites() {
    let tmp = std::env::temp_dir().join(format!(
        "tv_reload_user_db_{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&tmp);
    let user_dir = tmp.join("user-models");
    let fav_path = tmp.join("biblioteca_favoritos.json");
    fs::create_dir_all(&user_dir).unwrap();

    let mut lib = LibraryState::default();
    lib.user_models_dir = user_dir.clone();
    lib.favorites_path = fav_path.clone();
    lib.reload_user_database(Some([999999u64].into_iter().collect()));
    assert!(lib.favorites.contains(&999999));

    let sample_model = serde_json::json!({
        "num": 999999u64,
        "name": "Modelo Sync Test",
        "boardCode": "C1",
        "flatWidth": 200.0,
        "flatHeight": 100.0,
        "categories": ["user-models"],
        "geometry": {
            "cutSegments": [{"x1": 0.0, "y1": 0.0, "x2": 200.0, "y2": 0.0}],
            "foldSegments": []
        }
    });
    fs::write(user_dir.join("999999.json"), sample_model.to_string()).unwrap();

    lib.reload_user_database(None);
    assert!(
        lib.entries.iter().any(|e| e.num == 999999 && e.name == "Modelo Sync Test"),
        "reload_user_database debe cargar modelos recién sincronizados en disco"
    );
    let idx = lib.entries.iter().position(|e| e.num == 999999).unwrap();
    let doc = lib.load_document(idx).unwrap();
    assert_eq!(doc.segments.len(), 1);

    let _ = fs::remove_dir_all(&tmp);
}

fn appdata_library_dir() -> PathBuf {
    if let Ok(appdata) = std::env::var("APPDATA") {
        PathBuf::from(appdata)
            .join("TroquelesVicente")
            .join("biblioteca")
    } else if let Ok(home) = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")) {
        PathBuf::from(home)
            .join(".troqueles_vicente")
            .join("biblioteca")
    } else {
        PathBuf::from("biblioteca_local")
    }
}

pub fn sync_meta_path() -> PathBuf {
    if let Ok(appdata) = std::env::var("APPDATA") {
        PathBuf::from(appdata)
            .join("TroquelesVicente")
            .join("library_sync_meta.json")
    } else if let Ok(home) = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")) {
        PathBuf::from(home)
            .join(".troqueles_vicente")
            .join("library_sync_meta.json")
    } else {
        PathBuf::from("library_sync_meta.json")
    }
}

/// Resolves `(assets_dir, user_models_dir, favorites_path)`:
/// - Inside a repository / folder that ships `assets/`, stores editable user models in `assets/user-models`
///   and favorites in `<project_root>/biblioteca_favoritos.json` so `git push` always includes them.
/// - For a standalone copied `.exe` without `assets/`, stores editable/synced database files in
///   `%APPDATA%\TroquelesVicente\biblioteca` (unless `<exe_dir>/biblioteca_favoritos.json` already exists).
fn resolve_library_storage_paths() -> (PathBuf, PathBuf, PathBuf) {
    if let Some(assets) = locate_legacy_assets_dir() {
        let user_dir = assets.join("user-models");
        let fav_path = assets
            .parent()
            .map(|p| p.join("biblioteca_favoritos.json"))
            .unwrap_or_else(|| PathBuf::from("biblioteca_favoritos.json"));
        return (assets, user_dir, fav_path);
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            if dir.join("biblioteca_favoritos.json").is_file()
                || dir.join("assets").join("user-models").is_dir()
            {
                let assets = dir.join("assets");
                return (
                    assets.clone(),
                    assets.join("user-models"),
                    dir.join("biblioteca_favoritos.json"),
                );
            }
        }
    }
    let base = appdata_library_dir();
    (
        base.clone(),
        base.join("user-models"),
        base.join("biblioteca_favoritos.json"),
    )
}

fn collect_user_model_entries(user_dir: &Path) -> Vec<LibraryEntry> {
    let mut by_num: HashMap<u64, LibraryEntry> = HashMap::new();

    if let Ok(rd) = fs::read_dir(user_dir) {
        for entry in rd.flatten() {
            let p = entry.path();
            if p.extension()
                .and_then(|e| e.to_str())
                .map(|s| s.eq_ignore_ascii_case("json"))
                == Some(true)
            {
                if let Some(le) = parse_user_model_meta(&p) {
                    by_num.insert(le.num, le);
                }
            }
        }
    }

    for &key in EMBEDDED_USER_MODEL_KEYS {
        if let Some(text) = read_embedded_catalog(key) {
            if let Some(le) =
                parse_user_model_meta_from_str(&text, LibrarySource::EmbeddedUserJson(key.to_string()))
            {
                by_num.entry(le.num).or_insert(le);
            }
        }
    }

    let mut user_entries: Vec<LibraryEntry> = by_num.into_values().collect();
    user_entries.sort_by(|a, b| b.num.cmp(&a.num));
    user_entries
}

fn load_favorites_from_path(path: &Path) -> HashSet<u64> {
    if let Ok(txt) = fs::read_to_string(path) {
        if let Ok(ids) = serde_json::from_str::<Vec<u64>>(&txt) {
            return ids.into_iter().collect();
        }
    }
    load_embedded_favorites()
}

pub fn save_favorites_to_path(path: &Path, favs: &HashSet<u64>) {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            let _ = fs::create_dir_all(parent);
        }
    }
    let json = serialize_favorites_json(favs);
    let _ = fs::write(path, json);
}

fn normalize_search(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'ä' => 'a',
            'é' | 'è' | 'ë' => 'e',
            'í' | 'ì' | 'ï' => 'i',
            'ó' | 'ò' | 'ö' => 'o',
            'ú' | 'ù' | 'ü' => 'u',
            'ñ' => 'n',
            _ => c,
        })
        .collect()
}

fn translate_model_name(raw_name: &str, fefco_code: &str, is_user_or_bundled: bool) -> String {
    if is_user_or_bundled {
        return raw_name.to_string();
    }
    if !fefco_code.is_empty() {
        return format!("Caja {fefco_code}");
    }
    let text = raw_name.to_lowercase();
    if text.contains("mailer") || text.contains("shipping") {
        "Caja de envío".into()
    } else if text.contains("tuck end") || text.contains("tuck top") {
        "Caja con lengüeta".into()
    } else if text.contains("display") {
        "Caja expositora".into()
    } else if text.contains("window") {
        "Caja con ventana".into()
    } else if text.contains("gift") {
        "Caja de regalo".into()
    } else if text.contains("drawer") || text.contains("sleeve") {
        "Caja deslizante".into()
    } else if text.contains("tray") {
        "Bandeja".into()
    } else if text.contains("envelope") {
        "Sobre".into()
    } else if text.contains("bag") || text.contains("pouch") {
        "Bolsa".into()
    } else if text.contains("insert") {
        "Separador".into()
    } else if text.contains("lid") || text.contains("flip top") {
        "Caja con tapa".into()
    } else if text.contains("box") {
        "Caja".into()
    } else {
        "Troquel".into()
    }
}

fn parse_user_model_meta(path: &Path) -> Option<LibraryEntry> {
    let text = fs::read_to_string(path).ok()?;
    parse_user_model_meta_from_str(&text, LibrarySource::UserJson(path.to_path_buf()))
}

fn parse_user_model_meta_from_str(text: &str, source: LibrarySource) -> Option<LibraryEntry> {
    let v: Value = serde_json::from_str(text).ok()?;
    let num = v.get("num")?.as_u64()?;
    let name = v.get("name")?.as_str()?.trim().to_string();
    let board_code = BoardCode::from_str(v.get("boardCode").and_then(|b| b.as_str()).unwrap_or("C1"));
    let length = v.get("length").and_then(|x| x.as_f64()).unwrap_or(200.0);
    let width = v.get("width").and_then(|x| x.as_f64()).unwrap_or(150.0);
    let height = v.get("height").and_then(|x| x.as_f64()).unwrap_or(80.0);
    let flat_dims = match (
        v.get("flatWidth").and_then(|x| x.as_f64()),
        v.get("flatHeight").and_then(|x| x.as_f64()),
    ) {
        (Some(fw), Some(fh)) if fw > 0.1 && fh > 0.1 => Some((fw, fh)),
        _ => None,
    };
    let categories: Vec<String> = v
        .get("categories")
        .and_then(|c| c.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str().map(|s| s.to_string()))
                .collect::<Vec<_>>()
        })
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| vec!["user-models".into()]);
    let hay = normalize_search(&format!("{} {} {}", num, name, board_code.code()));
    Some(LibraryEntry {
        num,
        display_name: name.clone(),
        name,
        fefco_code: String::new(),
        board_code,
        length,
        width,
        height,
        flat_dims,
        is_user_or_bundled: true,
        categories,
        search_haystack: hay,
        source,
    })
}

fn load_user_model_doc(path: &Path) -> Result<Document, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("Error leyendo modelo: {e}"))?;
    load_user_model_doc_from_str(&text)
}

fn load_user_model_doc_from_str(text: &str) -> Result<Document, String> {
    let v: Value = serde_json::from_str(text).map_err(|e| format!("JSON inválido: {e}"))?;
    if let Some(snap_val) = v.get("document") {
        if let Ok(snap) = serde_json::from_value::<crate::model::DocumentSnapshot>(snap_val.clone()) {
            let mut doc = Document::new();
            doc.carton = snap.carton;
            doc.segments = snap.segments;
            doc.guides = snap.guides;
            doc.bezier_paths = snap.bezier_paths;
            doc.dimensions = snap.dimensions;
            doc.fills = snap.fills;
            doc.texts = snap.texts;
            doc.next_id = snap.next_id;
            doc.mark_changed();
            return Ok(doc);
        }
    }
    let g = v.get("geometry").ok_or("El modelo no contiene geometría.")?;
    let mut doc = Document::new();

    let mut max_y = 0.0_f64;
    for key in ["cutSegments", "foldSegments"] {
        if let Some(arr) = g.get(key).and_then(|a| a.as_array()) {
            for s in arr {
                if let (Some(y1), Some(y2)) = (
                    s.get("y1").and_then(|x| x.as_f64()),
                    s.get("y2").and_then(|x| x.as_f64()),
                ) {
                    max_y = max_y.max(y1).max(y2);
                }
            }
        }
    }

    for (key, kind) in [("cutSegments", StrokeKind::Cut), ("foldSegments", StrokeKind::Fold)] {
        if let Some(arr) = g.get(key).and_then(|a| a.as_array()) {
            for s in arr {
                let (Some(x1), Some(y1), Some(x2), Some(y2)) = (
                    s.get("x1").and_then(|x| x.as_f64()),
                    s.get("y1").and_then(|x| x.as_f64()),
                    s.get("x2").and_then(|x| x.as_f64()),
                    s.get("y2").and_then(|x| x.as_f64()),
                ) else {
                    continue;
                };
                let p1 = Vec2::new(x1, max_y - y1);
                let p2 = Vec2::new(x2, max_y - y2);
                if p1.dist(p2) > 1e-4 {
                    let id = doc.alloc_id();
                    doc.segments.push(Segment {
                        id,
                        p1,
                        p2,
                        kind,
                        stroke_color: None,
                        group_id: None,
                    });
                }
            }
        }
    }
    doc.mark_changed();
    Ok(doc)
}

fn parse_automount_trays(text: &str) -> Vec<LibraryEntry> {
    let Some(start_eq) = text.find("window.AUTOMOUNT_TRAYS = ") else {
        return Vec::new();
    };
    let rest = &text[start_eq + "window.AUTOMOUNT_TRAYS = ".len()..];
    let Some(end_idx) = rest.find(";\r\n").or_else(|| rest.find(";\n")) else {
        return Vec::new();
    };
    let json_slice = &rest[..end_idx];
    let Ok(Value::Array(arr)) = serde_json::from_str::<Value>(json_slice) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in arr {
        let Some(num) = item.get("num").and_then(|x| x.as_u64()) else {
            continue;
        };
        let name = item
            .get("name")
            .and_then(|x| x.as_str())
            .unwrap_or("Bandeja")
            .to_string();
        let board_code = BoardCode::from_str(
            item.get("boardCode").and_then(|x| x.as_str()).unwrap_or("C1"),
        );
        let fw = item.get("flatWidth").and_then(|x| x.as_f64()).unwrap_or(300.0);
        let fh = item.get("flatHeight").and_then(|x| x.as_f64()).unwrap_or(200.0);
        let Some(svg) = item.get("svgText").and_then(|x| x.as_str()) else {
            continue;
        };
        let cats: Vec<String> = item
            .get("modelCategories")
            .and_then(|x| x.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|s| s.as_str().map(|s| s.to_string()))
                    .collect()
            })
            .unwrap_or_else(|| vec!["automount-trays".into(), "tray-box-dielines".into()]);
        let hay = normalize_search(&format!("{} {} {}", num, name, board_code.code()));
        out.push(LibraryEntry {
            num,
            display_name: name.clone(),
            name,
            fefco_code: String::new(),
            board_code,
            length: fw,
            width: fh,
            height: 50.0,
            flat_dims: Some((fw, fh)),
            is_user_or_bundled: true,
            categories: cats,
            search_haystack: hay,
            source: LibrarySource::AutomountSvg(svg.to_string()),
        });
    }
    out
}

fn parse_pacdora_index(text: &str) -> Option<(HashMap<String, String>, Vec<LibraryEntry>)> {
    let start_eq = text.find("window.PACDORA_CATALOG_INDEX = ")?;
    let json_slice = text[start_eq + "window.PACDORA_CATALOG_INDEX = ".len()..]
        .trim()
        .trim_end_matches(';');
    let v: Value = serde_json::from_str(json_slice).ok()?;

    let mut shards = HashMap::new();
    if let Some(obj) = v.get("shards").and_then(|s| s.as_object()) {
        for (k, val) in obj {
            if let Some(path_str) = val.as_str() {
                shards.insert(k.clone(), path_str.to_string());
            }
        }
    }

    let mut entries = Vec::new();
    if let Some(models) = v.get("models").and_then(|m| m.as_array()) {
        entries.reserve(models.len());
        for m in models {
            let Some(num) = m.get("num").and_then(|x| x.as_u64()) else {
                continue;
            };
            let name = m.get("name").and_then(|x| x.as_str()).unwrap_or("").to_string();
            let fefco_code = m
                .get("fefcoCode")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            let shard = m
                .get("shard")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            if shard.is_empty() {
                continue;
            }
            let length = m.get("length").and_then(|x| x.as_f64()).unwrap_or(200.0);
            let width = m.get("width").and_then(|x| x.as_f64()).unwrap_or(120.0);
            let height = m.get("height").and_then(|x| x.as_f64()).unwrap_or(80.0);
            let mut categories = Vec::new();
            for cat_key in ["modelCategories", "useCategories"] {
                if let Some(arr) = m.get(cat_key).and_then(|x| x.as_array()) {
                    for c in arr {
                        if let Some(s) = c.as_str() {
                            categories.push(s.to_string());
                        }
                    }
                }
            }
            let display_name = translate_model_name(&name, &fefco_code, false);
            let hay = normalize_search(&format!(
                "{} {} {} {} c1",
                fefco_code, num, name, display_name
            ));
            entries.push(LibraryEntry {
                num,
                name,
                display_name,
                fefco_code,
                board_code: BoardCode::C1,
                length,
                width,
                height,
                flat_dims: None,
                is_user_or_bundled: false,
                categories,
                search_haystack: hay,
                source: LibrarySource::PacdoraShard(shard),
            });
        }
    }

    Some((shards, entries))
}

fn parse_pacdora_shard(text: &str) -> Result<HashMap<u64, Document>, String> {
    let eq_pos = text
        .find("] = [")
        .ok_or_else(|| "Formato de shard Pacdora no reconocido.".to_string())?;
    let json_slice = text[eq_pos + 4..].trim().trim_end_matches(';');
    let arr: Vec<Value> = serde_json::from_str(json_slice)
        .map_err(|e| format!("Error parseando shard Pacdora: {e}"))?;

    let mut map = HashMap::with_capacity(arr.len());
    for item in arr {
        let Some(num) = item.get("num").and_then(|x| x.as_u64()) else {
            continue;
        };
        if let Some(kd) = item.get("knifeData") {
            let doc = build_doc_from_knife_data(kd);
            if !doc.segments.is_empty() {
                map.insert(num, doc);
            }
        }
    }
    Ok(map)
}

/// Converts Pacdora `knifeData` (`cuts`, `holes`, `folds`) into a 1:1 mm `Document` (+Y up).
fn build_doc_from_knife_data(kd: &Value) -> Document {
    let mut raw_segs: Vec<(Vec2, Vec2, StrokeKind)> = Vec::new();

    if let Some(cuts) = kd.get("cuts").and_then(|c| c.as_array()) {
        tessellate_dlist(cuts, &mut raw_segs);
    }
    if let Some(holes) = kd.get("holes").and_then(|h| h.as_array()) {
        for hole in holes {
            if let Some(dlist) = hole.as_array() {
                tessellate_dlist(dlist, &mut raw_segs);
            }
        }
    }
    if let Some(folds) = kd.get("folds").and_then(|f| f.as_array()) {
        for f in folds {
            if let (Some(x1), Some(y1), Some(x2), Some(y2)) = (
                f.get("x1").and_then(|x| x.as_f64()),
                f.get("y1").and_then(|x| x.as_f64()),
                f.get("x2").and_then(|x| x.as_f64()),
                f.get("y2").and_then(|x| x.as_f64()),
            ) {
                let a = Vec2::new(x1, y1);
                let b = Vec2::new(x2, y2);
                if a.dist(b) > 1e-4 {
                    raw_segs.push((a, b, StrokeKind::Fold));
                }
            }
        }
    }

    // Flip Y so CAD +Y-up matches Pacdora +Y-down cleanly
    let mut max_y = 0.0_f64;
    for &(a, b, _) in &raw_segs {
        max_y = max_y.max(a.y).max(b.y);
    }

    let mut doc = Document::new();
    for (a, b, kind) in raw_segs {
        let p1 = Vec2::new(a.x, max_y - a.y);
        let p2 = Vec2::new(b.x, max_y - b.y);
        if p1.dist(p2) > 1e-4 {
            let id = doc.alloc_id();
            doc.segments.push(Segment {
                id,
                p1,
                p2,
                kind,
                stroke_color: None,
                group_id: None,
            });
        }
    }
    doc.mark_changed();
    doc
}

fn tessellate_dlist(dlist: &[Value], out: &mut Vec<(Vec2, Vec2, StrokeKind)>) {
    let mut cur = Vec2::ZERO;
    let mut start = Vec2::ZERO;
    let mut has_cur = false;

    for cmd in dlist {
        let mtd = cmd.get("mtd").and_then(|m| m.as_str()).unwrap_or("");
        let x = cmd.get("x").and_then(|v| v.as_f64());
        let y = cmd.get("y").and_then(|v| v.as_f64());

        match mtd {
            "M" => {
                if let (Some(nx), Some(ny)) = (x, y) {
                    cur = Vec2::new(nx, ny);
                    start = cur;
                    has_cur = true;
                }
            }
            "L" => {
                if let (Some(nx), Some(ny)) = (x, y) {
                    let next = Vec2::new(nx, ny);
                    if has_cur && cur.dist(next) > 1e-4 {
                        // Skip segments explicitly flagged as foldline in cuts array
                        if cmd.get("foldline").and_then(|f| f.as_str()).is_none() {
                            out.push((cur, next, StrokeKind::Cut));
                        }
                    }
                    cur = next;
                    has_cur = true;
                }
            }
            "Q" => {
                if let (Some(nx), Some(ny)) = (x, y) {
                    let next = Vec2::new(nx, ny);
                    let cx = cmd.get("cx").and_then(|v| v.as_f64()).unwrap_or((cur.x + nx) * 0.5);
                    let cy = cmd.get("cy").and_then(|v| v.as_f64()).unwrap_or((cur.y + ny) * 0.5);
                    if has_cur {
                        let steps = 8;
                        let mut prev = cur;
                        for i in 1..=steps {
                            let t = i as f64 / steps as f64;
                            let mt = 1.0 - t;
                            let p = Vec2::new(
                                mt * mt * cur.x + 2.0 * mt * t * cx + t * t * nx,
                                mt * mt * cur.y + 2.0 * mt * t * cy + t * t * ny,
                            );
                            if prev.dist(p) > 1e-4 {
                                out.push((prev, p, StrokeKind::Cut));
                            }
                            prev = p;
                        }
                    }
                    cur = next;
                    has_cur = true;
                }
            }
            "C" => {
                if let (Some(nx), Some(ny)) = (x, y) {
                    let next = Vec2::new(nx, ny);
                    let c1x = cmd.get("cx1").or_else(|| cmd.get("x1")).and_then(|v| v.as_f64()).unwrap_or(cur.x);
                    let c1y = cmd.get("cy1").or_else(|| cmd.get("y1")).and_then(|v| v.as_f64()).unwrap_or(cur.y);
                    let c2x = cmd.get("cx2").or_else(|| cmd.get("x2")).and_then(|v| v.as_f64()).unwrap_or(nx);
                    let c2y = cmd.get("cy2").or_else(|| cmd.get("y2")).and_then(|v| v.as_f64()).unwrap_or(ny);
                    if has_cur {
                        let steps = 10;
                        let mut prev = cur;
                        for i in 1..=steps {
                            let t = i as f64 / steps as f64;
                            let mt = 1.0 - t;
                            let p = Vec2::new(
                                mt * mt * mt * cur.x
                                    + 3.0 * mt * mt * t * c1x
                                    + 3.0 * mt * t * t * c2x
                                    + t * t * t * nx,
                                mt * mt * mt * cur.y
                                    + 3.0 * mt * mt * t * c1y
                                    + 3.0 * mt * t * t * c2y
                                    + t * t * t * ny,
                            );
                            if prev.dist(p) > 1e-4 {
                                out.push((prev, p, StrokeKind::Cut));
                            }
                            prev = p;
                        }
                    }
                    cur = next;
                    has_cur = true;
                }
            }
            "A" => {
                if let (Some(nx), Some(ny)) = (x, y) {
                    let next = Vec2::new(nx, ny);
                    let rx = cmd.get("rx").and_then(|v| v.as_f64()).unwrap_or(0.0).abs();
                    let ry = cmd.get("ry").and_then(|v| v.as_f64()).unwrap_or(rx).abs();
                    let sweep = cmd.get("dir").and_then(|v| v.as_i64()).unwrap_or(0) != 0;
                    let large = cmd.get("large").and_then(|v| v.as_i64()).unwrap_or(0) != 0;
                    if has_cur && cur.dist(next) > 1e-4 {
                        tessellate_svg_arc(cur, next, rx, ry, large, sweep, out);
                    }
                    cur = next;
                    has_cur = true;
                }
            }
            "Z" => {
                if has_cur && cur.dist(start) > 1e-4 {
                    out.push((cur, start, StrokeKind::Cut));
                }
                cur = start;
            }
            _ => {}
        }
    }
}

fn tessellate_svg_arc(
    p1: Vec2,
    p2: Vec2,
    mut rx: f64,
    mut ry: f64,
    large_arc: bool,
    sweep: bool,
    out: &mut Vec<(Vec2, Vec2, StrokeKind)>,
) {
    if rx < 1e-4 || ry < 1e-4 {
        out.push((p1, p2, StrokeKind::Cut));
        return;
    }
    let dx2 = (p1.x - p2.x) * 0.5;
    let dy2 = (p1.y - p2.y) * 0.5;
    let lambda = (dx2 * dx2) / (rx * rx) + (dy2 * dy2) / (ry * ry);
    if lambda > 1.0 {
        let s = lambda.sqrt();
        rx *= s;
        ry *= s;
    }
    let rx2 = rx * rx;
    let ry2 = ry * ry;
    let num = (rx2 * ry2 - rx2 * dy2 * dy2 - ry2 * dx2 * dx2).max(0.0);
    let den = (rx2 * dy2 * dy2 + ry2 * dx2 * dx2).max(1e-12);
    let sign = if large_arc == sweep { -1.0 } else { 1.0 };
    let coef = sign * (num / den).sqrt();
    let cxp = coef * (rx * dy2 / ry);
    let cyp = coef * (-ry * dx2 / rx);
    let cx = cxp + (p1.x + p2.x) * 0.5;
    let cy = cyp + (p1.y + p2.y) * 0.5;

    let ux = (dx2 - cxp) / rx;
    let uy = (dy2 - cyp) / ry;
    let vx = (-dx2 - cxp) / rx;
    let vy = (-dy2 - cyp) / ry;

    let ang1 = uy.atan2(ux);
    let mut dang = (ux * vy - uy * vx).atan2(ux * vx + uy * vy);
    if !sweep && dang > 0.0 {
        dang -= 2.0 * PI;
    } else if sweep && dang < 0.0 {
        dang += 2.0 * PI;
    }

    let steps = ((dang.abs() / (PI / 10.0)).ceil() as usize).clamp(4, 18);
    let mut prev = p1;
    for i in 1..=steps {
        let a = ang1 + dang * (i as f64 / steps as f64);
        let pt = Vec2::new(cx + rx * a.cos(), cy + ry * a.sin());
        if prev.dist(pt) > 1e-4 {
            out.push((prev, pt, StrokeKind::Cut));
        }
        prev = pt;
    }
}

/// Builds a normalized 2D thumbnail cache entry from a full Document.
fn build_thumb_from_doc(doc: &Document) -> CachedThumb {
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
    let bw = (max_x - min_x).max(1.0);
    let bh = (max_y - min_y).max(1.0);
    let cx = 0.5 * (min_x + max_x);
    let cy = 0.5 * (min_y + max_y);

    // Normalize coordinates so X in [-bw/bh .. bw/bh] or Y in [-1..1] using max dim,
    // actually normalize by half-width & half-height via single uniform scale in draw.
    let half_w = bw * 0.5;
    let half_h = bh * 0.5;

    let stride = if doc.segments.len() > 700 { 2 } else { 1 };
    let mut segs_2d = Vec::with_capacity(doc.segments.len() / stride + 1);
    for (i, s) in doc.segments.iter().enumerate() {
        if stride > 1 && s.kind == StrokeKind::Cut && i % stride != 0 && s.length() < 3.0 {
            continue;
        }
        segs_2d.push((
            ((s.p1.x - cx) / half_w) as f32,
            ((s.p1.y - cy) / half_h) as f32,
            ((s.p2.x - cx) / half_w) as f32,
            ((s.p2.y - cy) / half_h) as f32,
            s.kind,
        ));
    }

    CachedThumb {
        segs_2d,
        aspect: (bw / bh) as f32,
    }
}

/// Renders the crisp 2D dieline preview centered across the card preview rect (no 3D preview).
pub fn draw_library_card_preview_2d(
    painter: &Painter,
    rect: Rect,
    thumb: Option<&CachedThumb>,
) {
    let Some(t) = thumb else {
        return;
    };
    if t.segs_2d.is_empty() {
        return;
    }
    let [cr, cg, cb] = StrokeKind::Cut.default_rgb();
    let [fr, fg, fb] = StrokeKind::Fold.default_rgb();
    let cut_s = Stroke::new(1.15_f32, Color32::from_rgb(cr, cg, cb));
    let fold_s = Stroke::new(1.0_f32, Color32::from_rgb(fr, fg, fb));

    let avail_w = (rect.width() - 8.0).max(8.0);
    let avail_h = (rect.height() - 4.0).max(8.0);
    let aspect = t.aspect.clamp(0.15, 8.0);
    let (draw_w, draw_h) = if avail_w / avail_h > aspect {
        (avail_h * aspect, avail_h)
    } else {
        (avail_w, avail_w / aspect)
    };
    let hx = draw_w * 0.5;
    let hy = draw_h * 0.5;
    let c = rect.center();
    let p2d = painter.with_clip_rect(rect);

    for &(x1, y1, x2, y2, kind) in &t.segs_2d {
        let a = Pos2::new(c.x + x1 * hx, c.y - y1 * hy);
        let b = Pos2::new(c.x + x2 * hx, c.y - y2 * hy);
        p2d.line_segment(
            [a, b],
            match kind {
                StrokeKind::Cut => cut_s,
                StrokeKind::Fold => fold_s,
                StrokeKind::Reference => Stroke::new(1.0_f32, Color32::from_rgb(22, 163, 120)),
            },
        );
    }
}

/// Draws a crisp heart icon (filled crimson when favorite, gray outline when not).
pub fn draw_heart_icon(painter: &Painter, center: Pos2, size: f32, active: bool, muted: Color32) {
    let s = size * 0.5;
    let pts = vec![
        Pos2::new(center.x, center.y + s * 0.95),
        Pos2::new(center.x - s * 0.95, center.y - s * 0.05),
        Pos2::new(center.x - s * 0.85, center.y - s * 0.65),
        Pos2::new(center.x - s * 0.35, center.y - s * 0.85),
        Pos2::new(center.x, center.y - s * 0.42),
        Pos2::new(center.x + s * 0.35, center.y - s * 0.85),
        Pos2::new(center.x + s * 0.85, center.y - s * 0.65),
        Pos2::new(center.x + s * 0.95, center.y - s * 0.05),
    ];
    if active {
        let col = Color32::from_rgb(0xb9, 0x38, 0x4e);
        // Two convex halves so concave top notch renders cleanly
        let left_half = vec![pts[0], pts[1], pts[2], pts[3], pts[4]];
        let right_half = vec![pts[0], pts[4], pts[5], pts[6], pts[7]];
        painter.add(Shape::convex_polygon(left_half, col, Stroke::NONE));
        painter.add(Shape::convex_polygon(right_half, col, Stroke::NONE));
    } else {
        painter.add(Shape::closed_line(pts, Stroke::new(1.3_f32, muted)));
    }
}
