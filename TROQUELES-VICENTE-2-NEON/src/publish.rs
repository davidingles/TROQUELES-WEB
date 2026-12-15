//! Portable `.blend` generation (via local Blender) and GitHub Web Viewer publishing
//! to `https://github.com/davidingles/cajas_threejs-01` (`modelos/<clave>.glb`).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x08000000;

pub const GITHUB_OWNER: &str = "davidingles";
pub const GITHUB_REPO: &str = "cajas_threejs-01";
pub const GITHUB_BRANCH: &str = "main";
pub const GITHUB_MODELS_DIR: &str = "modelos";
pub const GITHUB_CLONE_URL: &str = "https://github.com/davidingles/cajas_threejs-01.git";
pub const VIEWER_BASE_URL: &str = "https://davidingles.github.io/cajas_threejs-01/";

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
            "El token de GitHub no es válido o no tiene permiso 'Contents: Read and write' sobre cajas_threejs-01."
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

/// Strategy 3: Auto-cached shallow `git` clone in `%LOCALAPPDATA%\TroquelesVicente\cajas_threejs-01`
/// (or existing Desktop `CAJAS_THREEJS-01`). Uses Windows Git Credential Manager automatically!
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

/// Publishes a `.glb` model to `https://github.com/davidingles/cajas_threejs-01/tree/main/modelos`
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
        "No se pudo subir al repositorio cajas_threejs-01.\n\
         En equipos sin Git autenticado, configura un Token de GitHub (Fine-Grained PAT con permiso 'Contents: Read and write' sobre davidingles/cajas_threejs-01) en la sección 'Configurar acceso GitHub' de esta ventana.\n\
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
