//! Portable `.blend` generation (via local Blender) and GitHub Web Viewer publishing
//! to `https://github.com/davidingles/TROQUELES-WEB` (`cajas_threejs-01/modelos/<clave>.glb`).

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::library;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x08000000;

pub const GITHUB_OWNER: &str = "davidingles";
pub const GITHUB_REPO: &str = "TROQUELES-WEB";
pub const GITHUB_BRANCH: &str = "main";
pub const GITHUB_MODELS_DIR: &str = "cajas_threejs-01/modelos";
pub const GITHUB_USER_MODELS_DIR: &str = "TROQUELES-VICENTE-2-NEON/assets/user-models";
pub const GITHUB_FAVORITES_PATH: &str = "TROQUELES-VICENTE-2-NEON/biblioteca_favoritos.json";
pub const GITHUB_CLONE_URL: &str = "https://github.com/davidingles/TROQUELES-WEB.git";
pub const VIEWER_BASE_URL: &str = "https://davidingles.github.io/TROQUELES-WEB/";

const CREATE_BLEND_PY: &str = include_str!("../assets/create_blend.py");

#[derive(Debug, Clone)]
pub struct PublishResult {
    pub key: String,
    pub file_name: String,
    pub viewer_url: String,
    pub repo_url: String,
    pub method: String,
}

impl PublishResult {
    pub fn share_text(&self) -> String {
        format!("Visor: {}\nClave: {}", self.viewer_url, self.key)
    }
}

fn hidden_cmd(program: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// Validates and normalizes a client key (with or without `.glb` suffix).
/// Returns `(key_without_ext, file_name_with_glb)`.
pub fn validate_client_key(raw: &str) -> Result<(String, String), String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Escribe una clave para el cliente (por ejemplo: cliente_01).".into());
    }
    let key = if trimmed.len() >= 4 && trimmed[trimmed.len() - 4..].eq_ignore_ascii_case(".glb") {
        &trimmed[..trimmed.len() - 4]
    } else {
        trimmed
    };
    if key.is_empty() || key.len() > 80 {
        return Err("La clave debe tener entre 1 y 80 caracteres.".into());
    }
    let bytes = key.as_bytes();
    if !bytes[0].is_ascii_alphanumeric() {
        return Err("La clave debe empezar por letra o número.".into());
    }
    if !bytes
        .iter()
        .all(|b| b.is_ascii_alphanumeric() || *b == b'_' || *b == b'-')
    {
        return Err("Usa solo letras, números, guiones (-) o guiones bajos (_).".into());
    }
    Ok((key.to_string(), format!("{key}.glb")))
}

/// Generates a clean, readable, collision-resistant default key from an optional document name.
pub fn generate_client_key(base_name: Option<&str>) -> String {
    let mut prefix = String::new();
    if let Some(raw) = base_name {
        let stem = Path::new(raw)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(raw);
        for ch in stem.chars() {
            if ch.is_ascii_alphanumeric() {
                prefix.push(ch.to_ascii_lowercase());
            } else if (ch == ' ' || ch == '-' || ch == '_') && !prefix.ends_with('-') && !prefix.is_empty() {
                prefix.push('-');
            }
            if prefix.len() >= 20 {
                break;
            }
        }
    }
    let prefix = prefix.trim_matches('-');
    let prefix = if prefix.is_empty() { "caja" } else { prefix };
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    let code = ((secs % 1_000_000) ^ ((nanos as u64) & 0xFFFF)) % 9999;
    let suffix = format!("{:04x}", (secs & 0xFFFF) as u16);
    format!("{prefix}-{code:04}-{suffix}")
}

pub fn base64_encode(input: &[u8]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(input)
}

pub fn token_config_path() -> PathBuf {
    if let Ok(appdata) = std::env::var("APPDATA") {
        PathBuf::from(appdata)
            .join("TroquelesVicente")
            .join("github_token.txt")
    } else if let Ok(home) = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")) {
        PathBuf::from(home)
            .join(".troqueles_vicente")
            .join("github_token.txt")
    } else {
        PathBuf::from("github_token.txt")
    }
}

pub fn load_github_token() -> Option<String> {
    if let Ok(t) = std::env::var("TROQUELES_GITHUB_TOKEN")
        .or_else(|_| std::env::var("GITHUB_TOKEN"))
        .or_else(|_| std::env::var("GH_TOKEN"))
    {
        let trimmed = t.trim().to_string();
        if !trimmed.is_empty() {
            return Some(trimmed);
        }
    }
    let path = token_config_path();
    if let Ok(raw) = fs::read_to_string(path) {
        let trimmed = raw.trim().to_string();
        if !trimmed.is_empty() {
            return Some(trimmed);
        }
    }
    None
}

pub fn save_github_token(token: &str) -> Result<(), String> {
    let path = token_config_path();
    let trimmed = token.trim();
    if trimmed.is_empty() {
        if path.exists() {
            let _ = fs::remove_file(&path);
        }
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("No se pudo crear carpeta de configuración: {e}"))?;
    }
    fs::write(&path, trimmed).map_err(|e| format!("No se pudo guardar el token: {e}"))
}

fn temp_work_dir(prefix: &str) -> Result<PathBuf, String> {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("{prefix}_{}_{}", std::process::id(), nanos));
    fs::create_dir_all(&dir).map_err(|e| format!("No se pudo crear carpeta temporal: {e}"))?;
    Ok(dir)
}

/// Strategy 1: Upload directly to GitHub Contents API via built-in `curl.exe` + PAT token.
/// Works on ANY Windows 10/11 machine without installing `git` or `gh`!
fn publish_via_token_curl(
    key: &str,
    file_name: &str,
    glb_bytes: &[u8],
    token: &str,
) -> Result<PublishResult, String> {
    let api_url = format!(
        "https://api.github.com/repos/{GITHUB_OWNER}/{GITHUB_REPO}/contents/{GITHUB_MODELS_DIR}/{file_name}"
    );
    let check_url = format!("{api_url}?ref={GITHUB_BRANCH}");

    // 1. Duplicate check (GET -> expect 404; 200 means key already exists!)
    let check_out = hidden_cmd("curl.exe")
        .args([
            "-sS",
            "-o",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
            "-w",
            "%{http_code}",
            "-H",
            &format!("Authorization: Bearer {token}"),
            "-H",
            "Accept: application/vnd.github+json",
            "-H",
            "X-GitHub-Api-Version: 2022-11-28",
            "-H",
            "User-Agent: TroquelesVicente2",
            &check_url,
        ])
        .output()
        .map_err(|e| format!("No se pudo ejecutar curl.exe: {e}"))?;
    let status_code = String::from_utf8_lossy(&check_out.stdout).trim().to_string();
    if status_code == "200" {
        return Err(format!(
            "Ya existe un modelo con la clave '{key}' en {GITHUB_MODELS_DIR}/. Elige otra clave o genera una nueva."
        ));
    }
    if status_code == "401" || status_code == "403" {
        return Err(
            "El token de GitHub no es válido o no tiene permiso 'Contents: Read and write' sobre TROQUELES-WEB."
                .into(),
        );
    }

    // 2. Write PUT JSON payload to temp file (avoids Windows command line length limit!)
    let tmp_dir = temp_work_dir("tv_gh_upload")?;
    let payload_path = tmp_dir.join("payload.json");
    let body = serde_json::json!({
        "message": format!("Publicar caja {key}"),
        "branch": GITHUB_BRANCH,
        "content": base64_encode(glb_bytes),
    });
    fs::write(&payload_path, body.to_string())
        .map_err(|e| format!("No se pudo preparar el archivo de subida: {e}"))?;

    let put_out = hidden_cmd("curl.exe")
        .args([
            "-sS",
            "-X",
            "PUT",
            "-w",
            "\nHTTP_STATUS:%{http_code}",
            "-H",
            &format!("Authorization: Bearer {token}"),
            "-H",
            "Accept: application/vnd.github+json",
            "-H",
            "X-GitHub-Api-Version: 2022-11-28",
            "-H",
            "User-Agent: TroquelesVicente2",
            "-H",
            "Content-Type: application/json",
            "--data-binary",
            &format!("@{}", payload_path.display()),
            &api_url,
        ])
        .output();
    let _ = fs::remove_dir_all(&tmp_dir);

    let out = put_out.map_err(|e| format!("Error de red con curl.exe: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let http_code = stdout
        .rsplit("HTTP_STATUS:")
        .next()
        .map(|s| s.trim())
        .unwrap_or("");
    if http_code == "201" || http_code == "200" {
        Ok(PublishResult {
            key: key.to_string(),
            file_name: file_name.to_string(),
            viewer_url: format!("{VIEWER_BASE_URL}?caja={key}"),
            repo_url: format!(
                "https://github.com/{GITHUB_OWNER}/{GITHUB_REPO}/blob/{GITHUB_BRANCH}/{GITHUB_MODELS_DIR}/{file_name}"
            ),
            method: "GitHub API (Token)".into(),
        })
    } else if http_code == "422" {
        Err(format!(
            "Ya existe un modelo con la clave '{key}' en el repositorio. Cambia la clave e inténtalo de nuevo."
        ))
    } else {
        let stderr = String::from_utf8_lossy(&out.stderr);
        let detail = stdout
            .split("HTTP_STATUS:")
            .next()
            .unwrap_or("")
            .trim()
            .chars()
            .take(260)
            .collect::<String>();
        Err(format!(
            "GitHub API devolvió HTTP {http_code}: {detail} {stderr}"
        ))
    }
}

/// Strategy 2: Upload via GitHub CLI (`gh api`) if installed & signed in.
fn publish_via_gh_cli(
    key: &str,
    file_name: &str,
    glb_bytes: &[u8],
) -> Result<PublishResult, String> {
    let gh_path = find_gh_executable().ok_or_else(|| "GitHub CLI (gh) no instalado".to_string())?;
    let endpoint = format!(
        "repos/{GITHUB_OWNER}/{GITHUB_REPO}/contents/{GITHUB_MODELS_DIR}/{file_name}"
    );
    let check = hidden_cmd(&gh_path)
        .args(["api", &format!("{endpoint}?ref={GITHUB_BRANCH}")])
        .output()
        .map_err(|e| format!("No se pudo ejecutar gh: {e}"))?;
    if check.status.success() {
        return Err(format!(
            "Ya existe un modelo con la clave '{key}' en {GITHUB_MODELS_DIR}/. Elige otra clave."
        ));
    }
    let check_err = String::from_utf8_lossy(&check.stderr);
    if !check_err.contains("404") && !check_err.contains("Not Found") {
        return Err(format!("gh no autenticado: {}", check_err.trim()));
    }

    let tmp_dir = temp_work_dir("tv_gh_cli")?;
    let payload_path = tmp_dir.join("payload.json");
    let body = serde_json::json!({
        "message": format!("Publicar caja {key}"),
        "branch": GITHUB_BRANCH,
        "content": base64_encode(glb_bytes),
    });
    fs::write(&payload_path, body.to_string())
        .map_err(|e| format!("Error creando payload JSON: {e}"))?;

    let put = hidden_cmd(&gh_path)
        .args(["api", "-X", "PUT", &endpoint, "--input"])
        .arg(&payload_path)
        .output();
    let _ = fs::remove_dir_all(&tmp_dir);

    let out = put.map_err(|e| format!("Error ejecutando gh api: {e}"))?;
    if out.status.success() {
        Ok(PublishResult {
            key: key.to_string(),
            file_name: file_name.to_string(),
            viewer_url: format!("{VIEWER_BASE_URL}?caja={key}"),
            repo_url: format!(
                "https://github.com/{GITHUB_OWNER}/{GITHUB_REPO}/blob/{GITHUB_BRANCH}/{GITHUB_MODELS_DIR}/{file_name}"
            ),
            method: "GitHub CLI (gh)".into(),
        })
    } else {
        Err(format!(
            "gh api falló: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ))
    }
}

fn find_gh_executable() -> Option<PathBuf> {
    for candidate in [
        PathBuf::from(r"C:\Program Files\GitHub CLI\gh.exe"),
        PathBuf::from(r"C:\Program Files (x86)\GitHub CLI\gh.exe"),
    ] {
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    if let Ok(out) = hidden_cmd("where").arg("gh").output() {
        if out.status.success() {
            if let Some(line) = String::from_utf8_lossy(&out.stdout).lines().next() {
                let p = PathBuf::from(line.trim());
                if p.is_file() {
                    return Some(p);
                }
            }
        }
    }
    None
}

fn run_git(repo: &Path, args: &[&str]) -> Result<String, String> {
    let out = hidden_cmd("git")
        .arg("-C")
        .arg(repo)
        .args(args)
        .output()
        .map_err(|e| format!("No se pudo ejecutar git: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
        Err(if !stderr.is_empty() { stderr } else { stdout })
    }
}

/// Strategy 3: Auto-cached shallow `git` clone in `%LOCALAPPDATA%\TroquelesVicente\TROQUELES-WEB`.
/// Uses Windows Git Credential Manager automatically!
fn publish_via_cached_git(
    key: &str,
    file_name: &str,
    glb_bytes: &[u8],
) -> Result<PublishResult, String> {
    let cache_dir = if let Ok(local_app) = std::env::var("LOCALAPPDATA") {
        PathBuf::from(local_app)
            .join("TroquelesVicente")
            .join(GITHUB_REPO)
    } else {
        std::env::temp_dir().join("TroquelesVicente").join(GITHUB_REPO)
    };

    if !cache_dir.join(".git").is_dir() {
        if let Some(parent) = cache_dir.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("No se pudo crear carpeta de caché git: {e}"))?;
        }
        let clone_out = hidden_cmd("git")
            .args([
                "clone",
                "--depth",
                "1",
                "--branch",
                GITHUB_BRANCH,
                GITHUB_CLONE_URL,
            ])
            .arg(&cache_dir)
            .output()
            .map_err(|e| format!("git no está instalado o no se pudo ejecutar: {e}"))?;
        if !clone_out.status.success() {
            return Err(format!(
                "No se pudo clonar {GITHUB_CLONE_URL}: {}",
                String::from_utf8_lossy(&clone_out.stderr).trim()
            ));
        }
    }

    // Sync cleanly with origin/main
    run_git(&cache_dir, &["fetch", "origin", GITHUB_BRANCH])?;
    run_git(&cache_dir, &["checkout", GITHUB_BRANCH])?;
    run_git(
        &cache_dir,
        &["reset", "--hard", &format!("origin/{GITHUB_BRANCH}")],
    )?;
    let _ = run_git(&cache_dir, &["clean", "-fd"]);

    let models_dir = cache_dir.join(GITHUB_MODELS_DIR);
    fs::create_dir_all(&models_dir)
        .map_err(|e| format!("No se pudo crear carpeta {GITHUB_MODELS_DIR}: {e}"))?;
    let dest = models_dir.join(file_name);
    if dest.exists() {
        return Err(format!(
            "Ya existe un modelo con la clave '{key}' en {GITHUB_MODELS_DIR}/. Elige otra clave o genera una nueva."
        ));
    }

    fs::write(&dest, glb_bytes).map_err(|e| format!("Error guardando GLB temporal: {e}"))?;
    let rel_path = format!("{GITHUB_MODELS_DIR}/{file_name}");
    run_git(&cache_dir, &["add", "--", &rel_path])?;
    // Ensure committer identity exists even on fresh machines
    let has_name = run_git(&cache_dir, &["config", "user.name"])
        .map(|s| !s.is_empty())
        .unwrap_or(false);
    if !has_name {
        let _ = run_git(&cache_dir, &["config", "user.name", "Troqueles Vicente"]);
        let _ = run_git(
            &cache_dir,
            &["config", "user.email", "troqueles-vicente@local"],
        );
    }
    run_git(
        &cache_dir,
        &["commit", "-m", &format!("Publicar caja {key}")],
    )?;
    run_git(&cache_dir, &["push", "origin", GITHUB_BRANCH])?;

    Ok(PublishResult {
        key: key.to_string(),
        file_name: file_name.to_string(),
        viewer_url: format!("{VIEWER_BASE_URL}?caja={key}"),
        repo_url: format!(
            "https://github.com/{GITHUB_OWNER}/{GITHUB_REPO}/blob/{GITHUB_BRANCH}/{GITHUB_MODELS_DIR}/{file_name}"
        ),
        method: "Git (origin/main)".into(),
    })
}

/// Publishes a `.glb` model to `https://github.com/davidingles/TROQUELES-WEB/tree/main/cajas_threejs-01/modelos`
/// trying portable strategies in order:
/// 1. Saved / provided GitHub Personal Access Token (via Windows built-in `curl.exe` — works on any PC!)
/// 2. GitHub CLI (`gh api`) if authenticated
/// 3. Cached local `git` clone using Windows Git Credential Manager
pub fn publish_glb_to_github(
    raw_key: &str,
    glb_bytes: &[u8],
    token_override: Option<&str>,
) -> Result<PublishResult, String> {
    if glb_bytes.len() < 32 {
        return Err("El archivo GLB generado está vacío.".into());
    }
    let (key, file_name) = validate_client_key(raw_key)?;

    let effective_token = token_override
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(load_github_token);

    let mut errors: Vec<String> = Vec::new();

    if let Some(tok) = effective_token {
        match publish_via_token_curl(&key, &file_name, glb_bytes, &tok) {
            Ok(res) => return Ok(res),
            Err(e) => {
                // Propagate duplicate-key error immediately!
                if e.contains("Ya existe un modelo") {
                    return Err(e);
                }
                errors.push(format!("Token API: {e}"));
            }
        }
    }

    match publish_via_gh_cli(&key, &file_name, glb_bytes) {
        Ok(res) => return Ok(res),
        Err(e) => {
            if e.contains("Ya existe un modelo") {
                return Err(e);
            }
            errors.push(format!("gh CLI: {e}"));
        }
    }

    match publish_via_cached_git(&key, &file_name, glb_bytes) {
        Ok(res) => return Ok(res),
        Err(e) => {
            if e.contains("Ya existe un modelo") {
                return Err(e);
            }
            errors.push(format!("Git: {e}"));
        }
    }

    Err(format!(
        "No se pudo subir al repositorio TROQUELES-WEB.\n\
         En equipos sin Git autenticado, configura un Token de GitHub (Fine-Grained PAT con permiso 'Contents: Read and write' sobre davidingles/TROQUELES-WEB) en la sección 'Configurar acceso GitHub' de esta ventana.\n\
         Detalles: {}",
        errors.join(" | ")
    ))
}

/// Searches for an installed `blender.exe` (preferring the newest version in `Blender Foundation`).
pub fn find_blender_executable() -> Option<PathBuf> {
    let mut found: Vec<PathBuf> = Vec::new();
    for base in [
        r"C:\Program Files\Blender Foundation",
        r"C:\Program Files (x86)\Blender Foundation",
    ] {
        if let Ok(entries) = fs::read_dir(base) {
            for entry in entries.flatten() {
                let exe = entry.path().join("blender.exe");
                if exe.is_file() {
                    found.push(exe);
                }
            }
        }
    }
    found.sort();
    if let Some(newest) = found.pop() {
        return Some(newest);
    }
    if let Ok(out) = hidden_cmd("where").arg("blender").output() {
        if out.status.success() {
            if let Some(line) = String::from_utf8_lossy(&out.stdout).lines().next() {
                let p = PathBuf::from(line.trim());
                if p.is_file() {
                    return Some(p);
                }
            }
        }
    }
    None
}

/// Converts an animated textured `.glb` buffer into a self-contained `.blend` scene using Blender
/// in headless background mode (`--background --factory-startup --python-exit-code 1`).
pub fn create_blend_file(glb_bytes: &[u8], dest_path: &Path) -> Result<PathBuf, String> {
    if glb_bytes.len() < 32 {
        return Err("No hay geometría 3D válida para exportar a Blender.".into());
    }
    let blender = find_blender_executable().ok_or_else(|| {
        "No se encontró Blender instalado en este equipo (se buscó en C:\\Program Files\\Blender Foundation y en PATH). Instala Blender desde blender.org para exportar en .blend."
            .to_string()
    })?;

    let tmp_dir = temp_work_dir("tv_blend")?;
    let glb_path = tmp_dir.join("modelo.glb");
    let script_path = tmp_dir.join("create_blend.py");
    fs::write(&glb_path, glb_bytes)
        .map_err(|e| format!("Error escribiendo GLB temporal: {e}"))?;
    fs::write(&script_path, CREATE_BLEND_PY)
        .map_err(|e| format!("Error escribiendo script create_blend.py: {e}"))?;

    let out = hidden_cmd(&blender)
        .args([
            "--background",
            "--factory-startup",
            "--python-exit-code",
            "1",
            "--python",
        ])
        .arg(&script_path)
        .arg("--")
        .arg(&glb_path)
        .arg(dest_path)
        .output();

    let _ = fs::remove_dir_all(&tmp_dir);

    let output = out.map_err(|e| format!("No se pudo ejecutar Blender ({}): {e}", blender.display()))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        let detail = if !stderr.trim().is_empty() {
            stderr.trim()
        } else {
            stdout.trim()
        };
        let short: String = detail.chars().rev().take(400).collect::<String>().chars().rev().collect();
        return Err(format!("Blender devolvió un error al crear .blend:\n{short}"));
    }

    let meta = fs::metadata(dest_path)
        .map_err(|_| "Blender terminó sin crear el archivo .blend.".to_string())?;
    if meta.len() < 1024 {
        return Err("El archivo .blend generado parece incompleto.".into());
    }
    Ok(dest_path.to_path_buf())
}

pub fn open_url_in_browser(url: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        hidden_cmd("rundll32")
            .args(["url.dll,FileProtocolHandler", url])
            .spawn()
            .map_err(|e| format!("No se pudo abrir el navegador: {e}"))?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = url;
        Err("Apertura directa de navegador no soportada en esta plataforma.".into())
    }
}

// ============================================================================
// SINCRONIZACIÓN DE BASE DE DATOS DE BIBLIOTECA (MIS MODELOS + PREFERIDOS)
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LibrarySyncMode {
    /// Download remote user models & favorites from GitHub and 3-way merge locally.
    PullOnly,
    /// Pull + 3-way merge, then push any new/modified local user models & favorites to GitHub.
    PushAndMerge,
}

#[derive(Debug, Clone)]
pub struct LibrarySyncResult {
    pub mode: LibrarySyncMode,
    pub pulled_models: usize,
    pub pushed_models: usize,
    pub favorites_updated_local: bool,
    pub favorites_pushed: bool,
    pub merged_favorites: HashSet<u64>,
    pub has_pending_local_push: bool,
    pub method: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct LibrarySyncMeta {
    last_synced_favorites: Option<Vec<u64>>,
    #[serde(default)]
    remote_model_shas: HashMap<String, String>,
}

fn load_sync_meta(path: &Path) -> LibrarySyncMeta {
    if let Ok(raw) = fs::read_to_string(path) {
        if let Ok(meta) = serde_json::from_str::<LibrarySyncMeta>(&raw) {
            return meta;
        }
    }
    LibrarySyncMeta::default()
}

fn save_sync_meta(path: &Path, meta: &LibrarySyncMeta) {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            let _ = fs::create_dir_all(parent);
        }
    }
    if let Ok(json) = serde_json::to_string_pretty(meta) {
        let _ = fs::write(path, json);
    }
}

fn is_safe_model_filename(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && name.ends_with(".json")
        && !name.contains('/')
        && !name.contains('\\')
        && !name.contains("..")
}

fn is_valid_user_model_json(bytes: &[u8]) -> bool {
    let Ok(v) = serde_json::from_slice::<Value>(bytes) else {
        return false;
    };
    v.get("num").and_then(|x| x.as_u64()).is_some()
        && v.get("name").and_then(|x| x.as_str()).is_some()
}

fn parse_favorites_bytes(bytes: &[u8]) -> Result<HashSet<u64>, String> {
    let ids: Vec<u64> = serde_json::from_slice(bytes)
        .map_err(|e| format!("biblioteca_favoritos.json inválido: {e}"))?;
    Ok(ids.into_iter().collect())
}

fn write_file_atomic(dest: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("No se pudo crear carpeta {}: {e}", parent.display()))?;
    }
    let tmp = dest.with_extension("json.tmp");
    fs::write(&tmp, bytes)
        .map_err(|e| format!("No se pudo escribir archivo temporal {}: {e}", tmp.display()))?;
    if dest.exists() {
        let _ = fs::remove_file(dest);
    }
    fs::rename(&tmp, dest).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("No se pudo actualizar {}: {e}", dest.display())
    })
}

fn decode_github_content_b64(encoded: &str) -> Result<Vec<u8>, String> {
    use base64::Engine;
    let cleaned: String = encoded.chars().filter(|c| !c.is_whitespace()).collect();
    base64::engine::general_purpose::STANDARD
        .decode(cleaned.as_bytes())
        .map_err(|e| format!("Base64 inválido desde GitHub API: {e}"))
}

fn effective_base_favorites(meta: &LibrarySyncMeta) -> HashSet<u64> {
    match &meta.last_synced_favorites {
        Some(ids) => ids.iter().copied().collect(),
        None => library::load_embedded_favorites(),
    }
}

fn curl_github_get(url: &str, token: Option<&str>) -> Result<(u16, Vec<u8>), String> {
    let mut cmd = hidden_cmd("curl.exe");
    cmd.args([
        "-sSL",
        "--connect-timeout",
        "8",
        "--max-time",
        "30",
        "-w",
        "\nHTTP_STATUS:%{http_code}",
        "-H",
        "Accept: application/vnd.github+json",
        "-H",
        "X-GitHub-Api-Version: 2022-11-28",
        "-H",
        "User-Agent: TroquelesVicente2",
    ]);
    if let Some(tok) = token {
        if !tok.is_empty() {
            cmd.args(["-H", &format!("Authorization: Bearer {tok}")]);
        }
    }
    cmd.arg(url);
    let out = cmd
        .output()
        .map_err(|e| format!("No se pudo ejecutar curl.exe: {e}"))?;
    if !out.status.success() && out.stdout.is_empty() {
        return Err(format!(
            "Error de red: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    let marker = b"\nHTTP_STATUS:";
    let Some(pos) = out
        .stdout
        .windows(marker.len())
        .rposition(|w| w == marker)
    else {
        return Err("Respuesta HTTP incompleta de GitHub.".into());
    };
    let body = out.stdout[..pos].to_vec();
    let code_str = String::from_utf8_lossy(&out.stdout[pos + marker.len()..]);
    let code = code_str.trim().parse::<u16>().unwrap_or(0);
    Ok((code, body))
}

fn curl_github_put_file(
    repo_rel_path: &str,
    bytes: &[u8],
    existing_sha: Option<&str>,
    commit_message: &str,
    token: &str,
) -> Result<String, String> {
    let api_url = format!(
        "https://api.github.com/repos/{GITHUB_OWNER}/{GITHUB_REPO}/contents/{repo_rel_path}"
    );
    let tmp_dir = temp_work_dir("tv_lib_put")?;
    let payload_path = tmp_dir.join("payload.json");
    let mut body = serde_json::json!({
        "message": commit_message,
        "branch": GITHUB_BRANCH,
        "content": base64_encode(bytes),
    });
    if let Some(sha) = existing_sha {
        body["sha"] = Value::String(sha.to_string());
    }
    fs::write(&payload_path, body.to_string())
        .map_err(|e| format!("Error preparando subida de biblioteca: {e}"))?;

    let put_out = hidden_cmd("curl.exe")
        .args([
            "-sS",
            "--connect-timeout",
            "8",
            "--max-time",
            "45",
            "-X",
            "PUT",
            "-w",
            "\nHTTP_STATUS:%{http_code}",
            "-H",
            &format!("Authorization: Bearer {token}"),
            "-H",
            "Accept: application/vnd.github+json",
            "-H",
            "X-GitHub-Api-Version: 2022-11-28",
            "-H",
            "User-Agent: TroquelesVicente2",
            "-H",
            "Content-Type: application/json",
            "--data-binary",
            &format!("@{}", payload_path.display()),
            &api_url,
        ])
        .output();
    let _ = fs::remove_dir_all(&tmp_dir);

    let out = put_out.map_err(|e| format!("Error de red con curl.exe: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let http_code = stdout
        .rsplit("HTTP_STATUS:")
        .next()
        .map(|s| s.trim())
        .unwrap_or("");
    if http_code == "200" || http_code == "201" {
        let body_json = stdout.split("\nHTTP_STATUS:").next().unwrap_or("");
        let new_sha = serde_json::from_str::<Value>(body_json)
            .ok()
            .and_then(|v| {
                v.get("content")
                    .and_then(|c| c.get("sha"))
                    .and_then(|s| s.as_str())
                    .map(|s| s.to_string())
            })
            .unwrap_or_default();
        Ok(new_sha)
    } else if http_code == "401" || http_code == "403" {
        Err("El token de GitHub no es válido o no tiene permiso 'Contents: Read and write' sobre TROQUELES-WEB.".into())
    } else {
        let detail: String = stdout
            .split("\nHTTP_STATUS:")
            .next()
            .unwrap_or("")
            .trim()
            .chars()
            .take(220)
            .collect();
        Err(format!("GitHub API devolvió HTTP {http_code} al subir {repo_rel_path}: {detail}"))
    }
}

struct RemoteModelInfo {
    name: String,
    sha: String,
    size: u64,
    download_url: String,
}

fn fetch_remote_models_list_curl(token: Option<&str>) -> Result<Vec<RemoteModelInfo>, String> {
    let url = format!(
        "https://api.github.com/repos/{GITHUB_OWNER}/{GITHUB_REPO}/contents/{GITHUB_USER_MODELS_DIR}?ref={GITHUB_BRANCH}"
    );
    let (code, body) = curl_github_get(&url, token)?;
    if code == 404 {
        return Ok(Vec::new());
    }
    if code != 200 {
        return Err(format!("GitHub API devolvió HTTP {code} al listar modelos."));
    }
    let arr: Vec<Value> = serde_json::from_slice(&body)
        .map_err(|e| format!("Respuesta inválida al listar modelos en GitHub: {e}"))?;
    let mut out = Vec::new();
    for item in arr {
        if item.get("type").and_then(|t| t.as_str()) != Some("file") {
            continue;
        }
        let Some(name) = item.get("name").and_then(|n| n.as_str()) else {
            continue;
        };
        if !is_safe_model_filename(name) {
            continue;
        }
        let sha = item
            .get("sha")
            .and_then(|s| s.as_str())
            .unwrap_or("")
            .to_string();
        let size = item.get("size").and_then(|s| s.as_u64()).unwrap_or(0);
        let download_url = item
            .get("download_url")
            .and_then(|u| u.as_str())
            .map(|s| s.to_string())
            .unwrap_or_else(|| {
                format!(
                    "https://raw.githubusercontent.com/{GITHUB_OWNER}/{GITHUB_REPO}/{GITHUB_BRANCH}/{GITHUB_USER_MODELS_DIR}/{name}"
                )
            });
        out.push(RemoteModelInfo {
            name: name.to_string(),
            sha,
            size,
            download_url,
        });
    }
    Ok(out)
}

fn fetch_remote_favorites_curl(
    token: Option<&str>,
) -> Result<(Option<String>, HashSet<u64>), String> {
    let url = format!(
        "https://api.github.com/repos/{GITHUB_OWNER}/{GITHUB_REPO}/contents/{GITHUB_FAVORITES_PATH}?ref={GITHUB_BRANCH}"
    );
    let (code, body) = curl_github_get(&url, token)?;
    if code == 404 {
        return Ok((None, HashSet::new()));
    }
    if code != 200 {
        return Err(format!("GitHub API devolvió HTTP {code} al leer preferidos."));
    }
    let v: Value = serde_json::from_slice(&body)
        .map_err(|e| format!("JSON inválido al leer preferidos desde GitHub: {e}"))?;
    let sha = v
        .get("sha")
        .and_then(|s| s.as_str())
        .map(|s| s.to_string());
    let encoded = v
        .get("content")
        .and_then(|c| c.as_str())
        .ok_or_else(|| "GitHub no devolvió contenido para biblioteca_favoritos.json.".to_string())?;
    let raw = decode_github_content_b64(encoded)?;
    let favs = parse_favorites_bytes(&raw)?;
    Ok((sha, favs))
}

fn sync_library_via_curl_api(
    mode: LibrarySyncMode,
    user_models_dir: &Path,
    favorites_path: &Path,
    local_favorites: &HashSet<u64>,
    meta_path: &Path,
    token: Option<&str>,
) -> Result<LibrarySyncResult, String> {
    if mode == LibrarySyncMode::PushAndMerge && token.is_none() {
        return Err("Sin token de GitHub para subida por API.".into());
    }

    let mut meta = load_sync_meta(meta_path);
    let base_favs = effective_base_favorites(&meta);

    let remote_models = fetch_remote_models_list_curl(token)?;
    let (remote_favs_sha, remote_favs) = fetch_remote_favorites_curl(token)?;

    fs::create_dir_all(user_models_dir)
        .map_err(|e| format!("No se pudo crear carpeta de modelos: {e}"))?;

    // 1. Pull new or updated remote models
    let mut pulled_models = 0usize;
    let mut remote_map: HashMap<String, (String, u64)> = HashMap::new();
    for info in &remote_models {
        remote_map.insert(info.name.clone(), (info.sha.clone(), info.size));
        let local_path = user_models_dir.join(&info.name);
        let local_len = fs::metadata(&local_path).ok().map(|m| m.len());
        let prev_sha = meta.remote_model_shas.get(&info.name).map(|s| s.as_str());
        let needs_download = match local_len {
            None => true,
            Some(len) => prev_sha != Some(info.sha.as_str()) && len != info.size,
        };
        if needs_download {
            let (dl_code, dl_bytes) = curl_github_get(&info.download_url, token)?;
            if dl_code == 200 && is_valid_user_model_json(&dl_bytes) {
                write_file_atomic(&local_path, &dl_bytes)?;
                pulled_models += 1;
            }
        }
        meta.remote_model_shas
            .insert(info.name.clone(), info.sha.clone());
    }

    // 2. 3-way merge favorites
    let merged_favs = library::merge_favorites_3way(Some(&base_favs), local_favorites, &remote_favs);
    let favorites_updated_local = merged_favs != *local_favorites;
    if favorites_updated_local {
        library::save_favorites_to_path(favorites_path, &merged_favs);
    }

    // 3. Detect local models that are missing or differ from remote
    let mut pending_models: Vec<(String, Vec<u8>, Option<String>)> = Vec::new();
    if let Ok(rd) = fs::read_dir(user_models_dir) {
        let mut names: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
        names.sort();
        for p in names {
            let Some(fname) = p.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if !is_safe_model_filename(fname) {
                continue;
            }
            let Ok(bytes) = fs::read(&p) else {
                continue;
            };
            if !is_valid_user_model_json(&bytes) {
                continue;
            }
            match remote_map.get(fname) {
                None => pending_models.push((fname.to_string(), bytes, None)),
                Some((sha, rsize)) if *rsize != bytes.len() as u64 => {
                    pending_models.push((fname.to_string(), bytes, Some(sha.clone())));
                }
                _ => {}
            }
        }
    }

    let favs_need_push = merged_favs != remote_favs;
    let mut pushed_models = 0usize;
    let mut favorites_pushed = false;

    if mode == LibrarySyncMode::PushAndMerge {
        let tok = token.unwrap();
        for (fname, bytes, sha) in &pending_models {
            let rel = format!("{GITHUB_USER_MODELS_DIR}/{fname}");
            let msg = format!("Sincronizar modelo de biblioteca {fname}");
            let new_sha = curl_github_put_file(&rel, bytes, sha.as_deref(), &msg, tok)?;
            if !new_sha.is_empty() {
                meta.remote_model_shas.insert(fname.clone(), new_sha);
            }
            pushed_models += 1;
        }
        if favs_need_push {
            let fav_json = library::serialize_favorites_json(&merged_favs);
            let _ = curl_github_put_file(
                GITHUB_FAVORITES_PATH,
                fav_json.as_bytes(),
                remote_favs_sha.as_deref(),
                "Sincronizar preferidos de biblioteca",
                tok,
            )?;
            favorites_pushed = true;
        }
    }

    let has_pending_local_push =
        mode == LibrarySyncMode::PullOnly && (!pending_models.is_empty() || favs_need_push);

    let mut synced_ids: Vec<u64> = if has_pending_local_push {
        remote_favs.iter().copied().collect()
    } else {
        merged_favs.iter().copied().collect()
    };
    synced_ids.sort_unstable();
    meta.last_synced_favorites = Some(synced_ids);
    save_sync_meta(meta_path, &meta);

    Ok(LibrarySyncResult {
        mode,
        pulled_models,
        pushed_models,
        favorites_updated_local,
        favorites_pushed,
        merged_favorites: merged_favs,
        has_pending_local_push,
        method: if token.is_some() {
            "GitHub API (Token)".into()
        } else {
            "GitHub API".into()
        },
    })
}

fn sync_library_via_gh_cli(
    mode: LibrarySyncMode,
    user_models_dir: &Path,
    favorites_path: &Path,
    local_favorites: &HashSet<u64>,
    meta_path: &Path,
) -> Result<LibrarySyncResult, String> {
    let gh_path = find_gh_executable().ok_or_else(|| "GitHub CLI (gh) no instalado".to_string())?;
    let mut meta = load_sync_meta(meta_path);
    let base_favs = effective_base_favorites(&meta);

    let list_ep = format!(
        "repos/{GITHUB_OWNER}/{GITHUB_REPO}/contents/{GITHUB_USER_MODELS_DIR}?ref={GITHUB_BRANCH}"
    );
    let list_out = hidden_cmd(&gh_path)
        .args(["api", &list_ep])
        .output()
        .map_err(|e| format!("No se pudo ejecutar gh: {e}"))?;
    let mut remote_models: Vec<RemoteModelInfo> = Vec::new();
    if list_out.status.success() {
        if let Ok(arr) = serde_json::from_slice::<Vec<Value>>(&list_out.stdout) {
            for item in arr {
                if item.get("type").and_then(|t| t.as_str()) != Some("file") {
                    continue;
                }
                let Some(name) = item.get("name").and_then(|n| n.as_str()) else {
                    continue;
                };
                if !is_safe_model_filename(name) {
                    continue;
                }
                remote_models.push(RemoteModelInfo {
                    name: name.to_string(),
                    sha: item
                        .get("sha")
                        .and_then(|s| s.as_str())
                        .unwrap_or("")
                        .to_string(),
                    size: item.get("size").and_then(|s| s.as_u64()).unwrap_or(0),
                    download_url: item
                        .get("download_url")
                        .and_then(|u| u.as_str())
                        .unwrap_or("")
                        .to_string(),
                });
            }
        }
    } else {
        let err = String::from_utf8_lossy(&list_out.stderr);
        if !err.contains("404") {
            return Err(format!("gh api falló: {}", err.trim()));
        }
    }

    let fav_ep = format!(
        "repos/{GITHUB_OWNER}/{GITHUB_REPO}/contents/{GITHUB_FAVORITES_PATH}?ref={GITHUB_BRANCH}"
    );
    let fav_out = hidden_cmd(&gh_path)
        .args(["api", &fav_ep])
        .output()
        .map_err(|e| format!("No se pudo ejecutar gh: {e}"))?;
    let (remote_favs_sha, remote_favs) = if fav_out.status.success() {
        let v: Value = serde_json::from_slice(&fav_out.stdout)
            .map_err(|e| format!("JSON inválido de gh api: {e}"))?;
        let sha = v
            .get("sha")
            .and_then(|s| s.as_str())
            .map(|s| s.to_string());
        let encoded = v.get("content").and_then(|c| c.as_str()).unwrap_or("");
        let raw = decode_github_content_b64(encoded)?;
        (sha, parse_favorites_bytes(&raw)?)
    } else {
        (None, HashSet::new())
    };

    fs::create_dir_all(user_models_dir)
        .map_err(|e| format!("No se pudo crear carpeta de modelos: {e}"))?;

    let mut pulled_models = 0usize;
    let mut remote_map: HashMap<String, (String, u64)> = HashMap::new();
    for info in &remote_models {
        remote_map.insert(info.name.clone(), (info.sha.clone(), info.size));
        let local_path = user_models_dir.join(&info.name);
        let local_len = fs::metadata(&local_path).ok().map(|m| m.len());
        let prev_sha = meta.remote_model_shas.get(&info.name).map(|s| s.as_str());
        let needs_download = match local_len {
            None => true,
            Some(len) => prev_sha != Some(info.sha.as_str()) && len != info.size,
        };
        if needs_download {
            let file_ep = format!(
                "repos/{GITHUB_OWNER}/{GITHUB_REPO}/contents/{GITHUB_USER_MODELS_DIR}/{}?ref={GITHUB_BRANCH}",
                info.name
            );
            let f_out = hidden_cmd(&gh_path)
                .args(["api", &file_ep, "-H", "Accept: application/vnd.github.raw"])
                .output();
            if let Ok(o) = f_out {
                if o.status.success() && is_valid_user_model_json(&o.stdout) {
                    write_file_atomic(&local_path, &o.stdout)?;
                    pulled_models += 1;
                }
            }
        }
        meta.remote_model_shas
            .insert(info.name.clone(), info.sha.clone());
    }

    let merged_favs = library::merge_favorites_3way(Some(&base_favs), local_favorites, &remote_favs);
    let favorites_updated_local = merged_favs != *local_favorites;
    if favorites_updated_local {
        library::save_favorites_to_path(favorites_path, &merged_favs);
    }

    let mut pending_models: Vec<(String, Vec<u8>, Option<String>)> = Vec::new();
    if let Ok(rd) = fs::read_dir(user_models_dir) {
        let mut names: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
        names.sort();
        for p in names {
            let Some(fname) = p.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if !is_safe_model_filename(fname) {
                continue;
            }
            let Ok(bytes) = fs::read(&p) else {
                continue;
            };
            if !is_valid_user_model_json(&bytes) {
                continue;
            }
            match remote_map.get(fname) {
                None => pending_models.push((fname.to_string(), bytes, None)),
                Some((sha, rsize)) if *rsize != bytes.len() as u64 => {
                    pending_models.push((fname.to_string(), bytes, Some(sha.clone())));
                }
                _ => {}
            }
        }
    }

    let favs_need_push = merged_favs != remote_favs;
    let mut pushed_models = 0usize;
    let mut favorites_pushed = false;

    if mode == LibrarySyncMode::PushAndMerge {
        let gh_put = |rel_path: &str, bytes: &[u8], sha: Option<&str>, msg: &str| -> Result<(), String> {
            let tmp_dir = temp_work_dir("tv_gh_lib")?;
            let payload_path = tmp_dir.join("payload.json");
            let mut body = serde_json::json!({
                "message": msg,
                "branch": GITHUB_BRANCH,
                "content": base64_encode(bytes),
            });
            if let Some(s) = sha {
                body["sha"] = Value::String(s.to_string());
            }
            fs::write(&payload_path, body.to_string())
                .map_err(|e| format!("Error creando payload JSON: {e}"))?;
            let ep = format!("repos/{GITHUB_OWNER}/{GITHUB_REPO}/contents/{rel_path}");
            let put = hidden_cmd(&gh_path)
                .args(["api", "-X", "PUT", &ep, "--input"])
                .arg(&payload_path)
                .output();
            let _ = fs::remove_dir_all(&tmp_dir);
            let out = put.map_err(|e| format!("Error ejecutando gh api: {e}"))?;
            if out.status.success() {
                Ok(())
            } else {
                Err(format!(
                    "gh api falló al subir {rel_path}: {}",
                    String::from_utf8_lossy(&out.stderr).trim()
                ))
            }
        };

        for (fname, bytes, sha) in &pending_models {
            let rel = format!("{GITHUB_USER_MODELS_DIR}/{fname}");
            gh_put(&rel, bytes, sha.as_deref(), &format!("Sincronizar modelo de biblioteca {fname}"))?;
            pushed_models += 1;
        }
        if favs_need_push {
            let fav_json = library::serialize_favorites_json(&merged_favs);
            gh_put(
                GITHUB_FAVORITES_PATH,
                fav_json.as_bytes(),
                remote_favs_sha.as_deref(),
                "Sincronizar preferidos de biblioteca",
            )?;
            favorites_pushed = true;
        }
    }

    let has_pending_local_push =
        mode == LibrarySyncMode::PullOnly && (!pending_models.is_empty() || favs_need_push);

    let mut synced_ids: Vec<u64> = if has_pending_local_push {
        remote_favs.iter().copied().collect()
    } else {
        merged_favs.iter().copied().collect()
    };
    synced_ids.sort_unstable();
    meta.last_synced_favorites = Some(synced_ids);
    save_sync_meta(meta_path, &meta);

    Ok(LibrarySyncResult {
        mode,
        pulled_models,
        pushed_models,
        favorites_updated_local,
        favorites_pushed,
        merged_favorites: merged_favs,
        has_pending_local_push,
        method: "GitHub CLI (gh)".into(),
    })
}

fn sync_library_via_cached_git(
    mode: LibrarySyncMode,
    user_models_dir: &Path,
    favorites_path: &Path,
    local_favorites: &HashSet<u64>,
    meta_path: &Path,
) -> Result<LibrarySyncResult, String> {
    let cache_dir = if let Ok(local_app) = std::env::var("LOCALAPPDATA") {
        PathBuf::from(local_app)
            .join("TroquelesVicente")
            .join(GITHUB_REPO)
    } else {
        std::env::temp_dir().join("TroquelesVicente").join(GITHUB_REPO)
    };

    if !cache_dir.join(".git").is_dir() {
        if let Some(parent) = cache_dir.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("No se pudo crear carpeta de caché git: {e}"))?;
        }
        let clone_out = hidden_cmd("git")
            .args([
                "clone",
                "--depth",
                "1",
                "--branch",
                GITHUB_BRANCH,
                GITHUB_CLONE_URL,
            ])
            .arg(&cache_dir)
            .output()
            .map_err(|e| format!("git no está instalado o no se pudo ejecutar: {e}"))?;
        if !clone_out.status.success() {
            return Err(format!(
                "No se pudo clonar {GITHUB_CLONE_URL}: {}",
                String::from_utf8_lossy(&clone_out.stderr).trim()
            ));
        }
    }

    run_git(&cache_dir, &["fetch", "origin", GITHUB_BRANCH])?;
    run_git(&cache_dir, &["checkout", GITHUB_BRANCH])?;
    run_git(
        &cache_dir,
        &["reset", "--hard", &format!("origin/{GITHUB_BRANCH}")],
    )?;
    let _ = run_git(&cache_dir, &["clean", "-fd"]);

    let mut meta = load_sync_meta(meta_path);
    let base_favs = effective_base_favorites(&meta);

    let repo_models_dir = cache_dir.join(GITHUB_USER_MODELS_DIR);
    let repo_favs_path = cache_dir.join(GITHUB_FAVORITES_PATH);
    fs::create_dir_all(user_models_dir)
        .map_err(|e| format!("No se pudo crear carpeta de modelos: {e}"))?;
    fs::create_dir_all(&repo_models_dir)
        .map_err(|e| format!("No se pudo crear carpeta remota de modelos: {e}"))?;

    // 1. Pull remote models missing locally
    let mut pulled_models = 0usize;
    if let Ok(rd) = fs::read_dir(&repo_models_dir) {
        for entry in rd.flatten() {
            let p = entry.path();
            let Some(fname) = p.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if !is_safe_model_filename(fname) {
                continue;
            }
            let local_dest = user_models_dir.join(fname);
            if !local_dest.is_file() {
                if let Ok(bytes) = fs::read(&p) {
                    if is_valid_user_model_json(&bytes) {
                        write_file_atomic(&local_dest, &bytes)?;
                        pulled_models += 1;
                    }
                }
            }
        }
    }

    // 2. 3-way merge favorites
    let remote_favs = fs::read(&repo_favs_path)
        .ok()
        .and_then(|b| parse_favorites_bytes(&b).ok())
        .unwrap_or_default();
    let merged_favs = library::merge_favorites_3way(Some(&base_favs), local_favorites, &remote_favs);
    let favorites_updated_local = merged_favs != *local_favorites;
    if favorites_updated_local {
        library::save_favorites_to_path(favorites_path, &merged_favs);
    }

    // 3. Stage local user models & merged favorites into cache repo if changed
    let mut changed_models = 0usize;
    if let Ok(rd) = fs::read_dir(user_models_dir) {
        for entry in rd.flatten() {
            let p = entry.path();
            let Some(fname) = p.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if !is_safe_model_filename(fname) {
                continue;
            }
            let Ok(local_bytes) = fs::read(&p) else {
                continue;
            };
            if !is_valid_user_model_json(&local_bytes) {
                continue;
            }
            let repo_dest = repo_models_dir.join(fname);
            let same = fs::read(&repo_dest).ok().as_deref() == Some(local_bytes.as_slice());
            if !same {
                if mode == LibrarySyncMode::PushAndMerge {
                    fs::write(&repo_dest, &local_bytes)
                        .map_err(|e| format!("Error copiando modelo a caché git: {e}"))?;
                }
                changed_models += 1;
            }
        }
    }

    let favs_need_push = merged_favs != remote_favs;
    let mut pushed_models = 0usize;
    let mut favorites_pushed = false;

    if mode == LibrarySyncMode::PushAndMerge && (changed_models > 0 || favs_need_push) {
        if favs_need_push {
            let fav_json = library::serialize_favorites_json(&merged_favs);
            fs::write(&repo_favs_path, fav_json)
                .map_err(|e| format!("Error guardando preferidos en caché git: {e}"))?;
        }
        let status = run_git(
            &cache_dir,
            &[
                "status",
                "--porcelain",
                "--",
                GITHUB_USER_MODELS_DIR,
                GITHUB_FAVORITES_PATH,
            ],
        )?;
        if !status.trim().is_empty() {
            run_git(
                &cache_dir,
                &[
                    "add",
                    "--",
                    GITHUB_USER_MODELS_DIR,
                    GITHUB_FAVORITES_PATH,
                ],
            )?;
            let has_name = run_git(&cache_dir, &["config", "user.name"])
                .map(|s| !s.is_empty())
                .unwrap_or(false);
            if !has_name {
                let _ = run_git(&cache_dir, &["config", "user.name", "Troqueles Vicente"]);
                let _ = run_git(
                    &cache_dir,
                    &["config", "user.email", "troqueles-vicente@local"],
                );
            }
            run_git(
                &cache_dir,
                &[
                    "commit",
                    "-m",
                    "Sincronizar biblioteca: Mis modelos y Preferidos",
                ],
            )?;
            run_git(&cache_dir, &["push", "origin", GITHUB_BRANCH])?;
            pushed_models = changed_models;
            favorites_pushed = favs_need_push;
        }
    }

    let has_pending_local_push =
        mode == LibrarySyncMode::PullOnly && (changed_models > 0 || favs_need_push);

    let mut synced_ids: Vec<u64> = if has_pending_local_push {
        remote_favs.iter().copied().collect()
    } else {
        merged_favs.iter().copied().collect()
    };
    synced_ids.sort_unstable();
    meta.last_synced_favorites = Some(synced_ids);
    save_sync_meta(meta_path, &meta);

    Ok(LibrarySyncResult {
        mode,
        pulled_models,
        pushed_models,
        favorites_updated_local,
        favorites_pushed,
        merged_favorites: merged_favs,
        has_pending_local_push,
        method: "Git (origin/main)".into(),
    })
}

/// Synchronizes the shared Biblioteca database (`Mis modelos` + `Preferidos`) with
/// `https://github.com/davidingles/TROQUELES-WEB` (`main`).
///
/// - `PullOnly`: fast GitHub API read (works on any Windows PC without Git or token),
///   falling back to `gh` CLI and cached `git` clone.
/// - `PushAndMerge`: tries Token API -> `gh` CLI -> cached `git` clone (same portable order as 3D publishing).
pub fn sync_library_database(
    mode: LibrarySyncMode,
    user_models_dir: &Path,
    favorites_path: &Path,
    local_favorites: &HashSet<u64>,
    token_override: Option<&str>,
) -> Result<LibrarySyncResult, String> {
    let meta_path = library::sync_meta_path();
    let effective_token = token_override
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(load_github_token);

    let mut errors: Vec<String> = Vec::new();

    match mode {
        LibrarySyncMode::PullOnly => {
            match sync_library_via_curl_api(
                mode,
                user_models_dir,
                favorites_path,
                local_favorites,
                &meta_path,
                effective_token.as_deref(),
            ) {
                Ok(res) => return Ok(res),
                Err(e) => errors.push(format!("API: {e}")),
            }
            match sync_library_via_gh_cli(
                mode,
                user_models_dir,
                favorites_path,
                local_favorites,
                &meta_path,
            ) {
                Ok(res) => return Ok(res),
                Err(e) => errors.push(format!("gh CLI: {e}")),
            }
            match sync_library_via_cached_git(
                mode,
                user_models_dir,
                favorites_path,
                local_favorites,
                &meta_path,
            ) {
                Ok(res) => return Ok(res),
                Err(e) => errors.push(format!("Git: {e}")),
            }
        }
        LibrarySyncMode::PushAndMerge => {
            if let Some(ref tok) = effective_token {
                match sync_library_via_curl_api(
                    mode,
                    user_models_dir,
                    favorites_path,
                    local_favorites,
                    &meta_path,
                    Some(tok.as_str()),
                ) {
                    Ok(res) => return Ok(res),
                    Err(e) => errors.push(format!("Token API: {e}")),
                }
            }
            match sync_library_via_gh_cli(
                mode,
                user_models_dir,
                favorites_path,
                local_favorites,
                &meta_path,
            ) {
                Ok(res) => return Ok(res),
                Err(e) => errors.push(format!("gh CLI: {e}")),
            }
            match sync_library_via_cached_git(
                mode,
                user_models_dir,
                favorites_path,
                local_favorites,
                &meta_path,
            ) {
                Ok(res) => return Ok(res),
                Err(e) => errors.push(format!("Git: {e}")),
            }
        }
    }

    Err(format!(
        "No se pudo sincronizar la biblioteca con GitHub (TROQUELES-WEB).\n\
         En equipos sin Git autenticado, configura un Token de GitHub en 'Configurar acceso GitHub' (Subir 3D al Visor Web).\n\
         Detalles: {}",
        errors.join(" | ")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_validate_and_generate_client_key() {
        let (k, f) = validate_client_key("  Caja_Cliente-01.glb ").unwrap();
        assert_eq!(k, "Caja_Cliente-01");
        assert_eq!(f, "Caja_Cliente-01.glb");

        let (k2, f2) = validate_client_key("pedido2026").unwrap();
        assert_eq!(k2, "pedido2026");
        assert_eq!(f2, "pedido2026.glb");

        assert!(validate_client_key("").is_err());
        assert!(validate_client_key("-malo").is_err());
        assert!(validate_client_key("con espacios").is_err());
        assert!(validate_client_key("../hack").is_err());

        let generated = generate_client_key(Some("Caja Especial #4.dxf"));
        let (gk, gf) = validate_client_key(&generated).unwrap();
        assert!(gk.starts_with("caja-especial-4-"));
        assert!(gf.ends_with(".glb"));
    }

    #[test]
    fn test_base64_encode_rfc4648() {
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert_eq!(base64_encode(b"foo"), "Zm9v");
        assert_eq!(base64_encode(b"foobar"), "Zm9vYmFy");
        assert_eq!(base64_encode(b"glTF"), "Z2xURg==");
    }

    #[test]
    fn test_library_sync_validation_helpers() {
        assert!(is_safe_model_filename("1797359012234.json"));
        assert!(!is_safe_model_filename("../evil.json"));
        assert!(!is_safe_model_filename("sub/123.json"));
        assert!(!is_safe_model_filename("notes.txt"));

        assert!(is_valid_user_model_json(
            br#"{"num": 123, "name": "Caja", "geometry": {}}"#
        ));
        assert!(!is_valid_user_model_json(b"<html>502 Bad Gateway</html>"));
        assert!(!is_valid_user_model_json(br#"{"only": "partial"}"#));

        let favs = parse_favorites_bytes(b"[1797359012234, 1795464023968639]").unwrap();
        assert!(favs.contains(&1797359012234));
        assert!(favs.contains(&1795464023968639));
        assert!(parse_favorites_bytes(b"not-json").is_err());

        let decoded = decode_github_content_b64("WzE3OTdd\n").unwrap();
        assert_eq!(decoded, b"[1797]");
    }

    #[test]
    fn test_end_to_end_blend_export_if_blender_installed() {
        let Some(_blender) = find_blender_executable() else {
            return; // Skip gracefully on CI machines without Blender
        };
        use crate::fold_3d::{export_animated_glb, BoardMaterial, FoldOptions};
        use crate::model::{Document, StrokeKind, Vec2};
        use crate::planar::build_planar_graph;

        let mut doc = Document::new();
        doc.add_segment(Vec2::new(0.0, 0.0), Vec2::new(100.0, 0.0), StrokeKind::Fold, None, None);
        doc.add_segment(Vec2::new(100.0, 0.0), Vec2::new(100.0, 80.0), StrokeKind::Fold, None, None);
        doc.add_segment(Vec2::new(100.0, 80.0), Vec2::new(0.0, 80.0), StrokeKind::Fold, None, None);
        doc.add_segment(Vec2::new(0.0, 80.0), Vec2::new(0.0, 0.0), StrokeKind::Fold, None, None);
        doc.add_segment(Vec2::new(0.0, 0.0), Vec2::new(0.0, -30.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(0.0, -30.0), Vec2::new(100.0, -30.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(100.0, -30.0), Vec2::new(100.0, 0.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(0.0, 80.0), Vec2::new(0.0, 110.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(0.0, 110.0), Vec2::new(100.0, 110.0), StrokeKind::Cut, None, None);
        doc.add_segment(Vec2::new(100.0, 110.0), Vec2::new(100.0, 80.0), StrokeKind::Cut, None, None);

        let graph = build_planar_graph(&doc, None);
        let glb = export_animated_glb(
            &graph,
            3.0,
            BoardMaterial::KraftKraft,
            FoldOptions::default(),
            1.0,
            None,
        );
        let out_dir = temp_work_dir("tv_blend_test").unwrap();
        let dest = out_dir.join("test_box.blend");
        let res = create_blend_file(&glb, &dest);
        let size = fs::metadata(&dest).map(|m| m.len()).unwrap_or(0);
        res.expect("Blender debe generar un .blend válido desde el GLB animado");
        assert!(size > 50_000, "El archivo .blend debe contener malla + rig + texturas empaquetadas (size={size})");

        // Verify inside real Blender 5.3+: skeleton deformation across frames, welded fold hinges,
        // Dual Quaternion Preserve Volume, packed textures, and zero glTF_not_exported junk!
        let dump_dir = std::env::var_os("BLEND_DUMP_DIR")
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let audit_py = r#"
import bpy, sys, os
from mathutils import Vector

dump_dir = sys.argv[sys.argv.index('--') + 1]
scene = bpy.context.scene
troquel = bpy.data.objects['Troquel_Malla_Unica']
rig = bpy.data.objects['Esqueleto_Plegado']

# 1. No glTF_not_exported leftovers, clean STICK rig, no NLA clutter, rig selected for Timeline keyframes
assert not any('glTF_not_exported' in c.name for c in bpy.data.collections), 'glTF_not_exported leaked!'
assert rig.data.display_type == 'STICK', f'Expected STICK bone display, got {rig.data.display_type}'
assert rig.animation_data is not None and rig.animation_data.action is not None, 'Missing active Action on rig!'
assert len(rig.animation_data.nla_tracks) == 0, f'Expected 0 NLA tracks, got {len(rig.animation_data.nla_tracks)}'
assert not rig.animation_data.use_nla, 'use_nla must be False so active Action drives Timeline directly!'
assert bpy.context.view_layer.objects.active == rig, 'Esqueleto_Plegado must be active so Timeline displays keyframes!'

# 2. Armature modifier with Dual Quaternion Preserve Volume enabled
arm_mods = [m for m in troquel.modifiers if m.type == 'ARMATURE']
assert len(arm_mods) == 1 and arm_mods[0].object == rig, 'Missing Armature modifier!'
assert arm_mods[0].use_deform_preserve_volume, 'Preserve Volume (Dual Quaternion) must be enabled!'

# 3. Welded dual-bone vertices along fold hinges (shared by >= 2 vertex groups!)
dual_verts = [v for v in troquel.data.vertices if len([g for g in v.groups if g.weight > 0.05]) >= 2]
assert len(dual_verts) >= 4, f'Expected welded dual-bone hinge vertices, found {len(dual_verts)}'

# 4. Verify animation actually folds from flat (frame 0) to 90 deg (frame 120) and back to flat (frame 270)
def eval_z_span(frame):
    scene.frame_set(frame)
    deps = bpy.context.evaluated_depsgraph_get()
    obj_eval = troquel.evaluated_get(deps)
    me = obj_eval.to_mesh()
    zs = [(obj_eval.matrix_world @ v.co).z for v in me.vertices]
    obj_eval.to_mesh_clear()
    return max(zs) - min(zs)

z0 = eval_z_span(0)
z120 = eval_z_span(120)
z270 = eval_z_span(270)
print(f'AUDIT_Z_SPANS f0={z0:.5f} f120={z120:.5f} f270={z270:.5f} dual_verts={len(dual_verts)} images={len(bpy.data.images)}')
assert z0 < 0.006, f'Frame 0 should be flat, got z_span={z0}'
assert z120 > 0.025, f'Frame 120 should be folded 90 deg, got z_span={z120}'
assert z270 < 0.006, f'Frame 270 should be flat again, got z_span={z270}'

# 5. All images packed
assert len(bpy.data.images) >= 1, 'Expected packed corrugated texture!'
for img in bpy.data.images:
    assert img.packed_file is not None, f'Image {img.name} is not packed!'

if dump_dir:
    os.makedirs(dump_dir, exist_ok=True)
    scene.frame_set(120)
    # Close-up camera aimed right at the folded 90-degree crease corner
    cam = scene.camera
    cam.data.type = 'PERSP'
    cam.data.lens = 65.0
    target = Vector((0.0, -0.04, 0.004))
    cam.location = target + Vector((0.045, -0.055, 0.032))
    cam.rotation_euler = (target - cam.location).to_track_quat('-Z', 'Y').to_euler()
    scene.render.engine = 'CYCLES'
    scene.cycles.device = 'CPU'
    scene.cycles.samples = 16
    scene.render.resolution_x = 960
    scene.render.resolution_y = 640
    scene.render.image_settings.file_format = 'JPEG'
    scene.render.filepath = os.path.join(dump_dir, 'blender53_closeup.jpg')
    bpy.ops.render.render(write_still=True)
print('BLENDER_AUDIT_OK')
"#;
        let audit_script = out_dir.join("audit_blend.py");
        fs::write(&audit_script, audit_py).unwrap();
        let output = hidden_cmd(&_blender)
            .arg("--background")
            .arg(&dest)
            .arg("--python-exit-code")
            .arg("1")
            .arg("--python")
            .arg(&audit_script)
            .arg("--")
            .arg(&dump_dir)
            .output()
            .expect("run blender audit");
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        let _ = fs::remove_dir_all(&out_dir);
        assert!(
            output.status.success() && stdout.contains("BLENDER_AUDIT_OK"),
            "Blender 5.3 audit failed!\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}"
        );
    }
}
