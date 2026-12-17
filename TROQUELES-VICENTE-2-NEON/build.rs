use flate2::{write::ZlibEncoder, Compression};
use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

// Keep the factory catalogue plus the shared library database ("Mis modelos" and "Preferidos")
// bundled inside the executable so a standalone copy still opens with the full database.
// Never bundle local session history (recent_files.json), stamps, or credentials/tokens.
fn main() -> io::Result<()> {
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let folder = "assets/pacdora-catalog";
    let user_models_dir = "assets/user-models";
    let favorites_file = "biblioteca_favoritos.json";

    println!("cargo:rerun-if-changed={folder}");
    println!("cargo:rerun-if-changed=assets/automount-trays.js");
    println!("cargo:rerun-if-changed={user_models_dir}");
    println!("cargo:rerun-if-changed={favorites_file}");

    let mut entries: Vec<(String, PathBuf)> = vec![(
        "automount-trays.js".to_string(),
        PathBuf::from("assets/automount-trays.js"),
    )];

    let mut catalog_files = Vec::new();
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        if path.extension().is_some_and(|ext| ext == "js") {
            catalog_files.push(path);
        }
    }
    catalog_files.sort();
    for path in catalog_files {
        let key = path
            .strip_prefix("assets")
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        entries.push((key, path));
    }

    let mut user_model_keys: Vec<String> = Vec::new();
    if Path::new(user_models_dir).is_dir() {
        let mut user_files = Vec::new();
        for entry in fs::read_dir(user_models_dir)? {
            let path = entry?.path();
            if path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
            {
                user_files.push(path);
            }
        }
        user_files.sort();
        for path in user_files {
            println!("cargo:rerun-if-changed={}", path.display());
            let key = path
                .strip_prefix("assets")
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            user_model_keys.push(key.clone());
            entries.push((key, path));
        }
    }

    if Path::new(favorites_file).is_file() {
        entries.push((favorites_file.to_string(), PathBuf::from(favorites_file)));
    }

    let mut table = String::from("static CATALOG: &[(&str, &[u8])] = &[\n");
    for (i, (key, path)) in entries.iter().enumerate() {
        let file = format!("catalog-{i}.z");
        let mut writer = ZlibEncoder::new(fs::File::create(out.join(&file))?, Compression::fast());
        io::copy(&mut fs::File::open(path)?, &mut writer)?;
        writer.finish()?;
        table.push_str(&format!("({key:?}, include_bytes!({file:?})),\n"));
    }
    table.push_str("];\n");

    table.push_str("static EMBEDDED_USER_MODEL_KEYS: &[&str] = &[\n");
    for key in &user_model_keys {
        table.push_str(&format!("    {key:?},\n"));
    }
    table.push_str("];\n");

    fs::write(out.join("catalog.rs"), table)
}
