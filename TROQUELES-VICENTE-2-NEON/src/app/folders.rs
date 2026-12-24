use rfd::FileDialog;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(super) struct Folders {
    open: Option<PathBuf>,
    save: Option<PathBuf>,
    #[serde(skip)]
    settings: Option<PathBuf>,
}

#[derive(Clone, Copy)]
enum Action {
    Open,
    Save,
}

impl Folders {
    pub fn load() -> Self {
        let path = std::env::var_os("APPDATA")
            .or_else(|| std::env::var_os("LOCALAPPDATA"))
            .map(|dir| {
                PathBuf::from(dir)
                    .join("TroquelesVicente")
                    .join("carpetas.json")
            });
        Self::from_file(path)
    }

    fn from_file(settings: Option<PathBuf>) -> Self {
        let mut folders: Self = settings
            .as_ref()
            .and_then(|path| fs::read(path).ok())
            .and_then(|data| serde_json::from_slice(&data).ok())
            .unwrap_or_default();
        folders.settings = settings;
        folders
    }

    fn initial(&self, action: Action) -> Option<&Path> {
        let dirs = match action {
            Action::Open => [&self.open, &self.save],
            Action::Save => [&self.save, &self.open],
        };
        dirs.into_iter()
            .filter_map(|dir| dir.as_deref())
            .find(|dir| dir.is_dir())
    }

    fn remember(&mut self, action: Action, file: &Path) -> std::io::Result<()> {
        let Some(dir) = file.parent().filter(|dir| dir.is_absolute()) else {
            return Ok(());
        };
        self.remember_dir(action, dir)
    }

    fn remember_dir(&mut self, action: Action, dir: &Path) -> std::io::Result<()> {
        if !dir.is_absolute() {
            return Ok(());
        }
        let slot = match action {
            Action::Open => &mut self.open,
            Action::Save => &mut self.save,
        };
        *slot = Some(dir.to_owned());
        if let Some(path) = &self.settings {
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(path, serde_json::to_vec(self)?)?;
        }
        Ok(())
    }

    fn show(&mut self, action: Action, mut dialog: FileDialog) -> Option<PathBuf> {
        if let Some(dir) = self.initial(action) {
            dialog = dialog.set_directory(dir);
        }
        let file = match action {
            Action::Open => dialog.pick_file(),
            Action::Save => dialog.save_file(),
        }?;
        // A preferences write failure must never prevent opening or saving the design.
        if let Err(err) = self.remember(action, &file) {
            eprintln!("No se pudo guardar la carpeta del diálogo ({err}).");
        }
        Some(file)
    }

    pub fn open(&mut self, dialog: FileDialog) -> Option<PathBuf> {
        self.show(Action::Open, dialog)
    }

    pub fn save(&mut self, dialog: FileDialog) -> Option<PathBuf> {
        self.show(Action::Save, dialog)
    }

    pub fn save_folder(&mut self, mut dialog: FileDialog) -> Option<PathBuf> {
        if let Some(dir) = self.initial(Action::Save) {
            dialog = dialog.set_directory(dir);
        }
        let folder = dialog.pick_folder()?;
        if let Err(err) = self.remember_dir(Action::Save, &folder) {
            eprintln!("No se pudo guardar la carpeta del diálogo ({err}).");
        }
        Some(folder)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_survive_restart_independently_and_fall_back_when_missing() {
        let root = std::env::temp_dir().join(format!("troqueles-carpetas-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let config = root.join("carpetas.json");
        let source = root.join("Diseños de prueba");
        let dest = root.join("Exportación");
        fs::create_dir(&source).unwrap();
        fs::create_dir(&dest).unwrap();
        let mut folders = Folders::from_file(Some(config.clone()));
        assert!(folders.initial(Action::Open).is_none());
        folders
            .remember(Action::Open, &source.join("plano.ai"))
            .unwrap();
        assert_eq!(folders.initial(Action::Save), Some(source.as_path()));
        folders
            .remember(Action::Save, &dest.join("caja.tv2.json"))
            .unwrap();
        let restored = Folders::from_file(Some(config.clone()));
        assert_eq!(restored.initial(Action::Open), Some(source.as_path()));
        assert_eq!(restored.initial(Action::Save), Some(dest.as_path()));
        fs::remove_dir(&dest).unwrap();
        assert_eq!(restored.initial(Action::Save), Some(source.as_path()));
        fs::remove_dir(&source).unwrap();
        assert!(restored.initial(Action::Open).is_none());
        fs::write(&config, b"{").unwrap();
        assert!(Folders::from_file(Some(config.clone())).save.is_none());
        fs::remove_file(config).unwrap();
        fs::remove_dir(root).unwrap();
    }
}
