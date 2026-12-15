use flate2::{write::ZlibEncoder, Compression};
use std::{env, fs, io, path::PathBuf};

// Keep the factory catalogue available when only the executable is copied.
// Never bundle local settings, user designs, stamps or credentials.
fn main() -> io::Result<()> {
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let folder = "assets/pacdora-catalog";
    println!("cargo:rerun-if-changed={folder}");
    println!("cargo:rerun-if-changed=assets/automount-trays.js");
    let mut files = vec![PathBuf::from("assets/automount-trays.js")];
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        if path.extension().is_some_and(|ext| ext == "js") {
            files.push(path);
        }
    }
    files.sort();
    let mut table = String::from("static CATALOG: &[(&str, &[u8])] = &[\n");
    for (i, path) in files.iter().enumerate() {
        let key = path
            .strip_prefix("assets")
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        let file = format!("catalog-{i}.z");
        let mut writer = ZlibEncoder::new(fs::File::create(out.join(&file))?, Compression::fast());
        io::copy(&mut fs::File::open(path)?, &mut writer)?;
        writer.finish()?;
        table.push_str(&format!("({key:?}, include_bytes!({file:?})),\n"));
    }
    table.push_str("];\n");
    fs::write(out.join("catalog.rs"), table)
}
