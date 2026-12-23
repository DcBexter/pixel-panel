//! Settings, kept as JSON. A `settings.json` beside the program makes it portable.
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Fit {
    Window,
    OnlyBig,
    Width,
    Height,
    Off,
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Sort {
    Name,
    Date,
    Taken,
    Size,
    Ending,
    Off,
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Look {
    System,
    Light,
    Dark,
}

/// How the slideshow goes on.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Advance {
    Timer,
    Random,
    ByHand,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Show {
    pub advance: Advance,
    pub seconds: f32,
    pub again: bool,
    pub text: bool,
    pub fullscreen: bool,
}

impl Default for Show {
    fn default() -> Self {
        Self { advance: Advance::Timer, seconds: 5.0, again: false, text: true, fullscreen: true }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Conf {
    /// empty: the system's language
    pub lang: String,
    pub look: Look,
    pub fit: Fit,
    pub zoom_lock: bool,
    pub smooth: bool,
    pub checkers: bool,
    pub back: [u8; 3],
    pub wheel_browses: bool,
    pub centered: bool,
    pub loop_folder: bool,
    pub sort: Sort,
    pub sort_down: bool,
    pub rotate_exif: bool,
    pub undo: usize,
    pub ask_delete: bool,
    pub toolbar: bool,
    pub status: bool,
    pub menu: bool,
    pub icon_size: f32,
    pub thumb_size: f32,
    /// percent for each step; 0 uses the table
    pub zoom_step: f32,
    pub full_text: String,
    pub show_text: String,
    pub show: Show,
    pub save: crate::img::SaveOpt,
    pub resize: crate::ops::Resize,
    pub batch: crate::batch::Batch,
    pub capture: crate::dialogs::CaptureOpt,
    pub recent: Vec<PathBuf>,
    pub folders: Vec<PathBuf>,
    pub plugins_off: Vec<String>,
    pub window: Option<[f32; 4]>,
    pub maximized: bool,
    pub update_off: bool,
    pub update_last: i64,
    pub update_found: String,
}

impl Default for Conf {
    fn default() -> Self {
        Self {
            lang: String::new(),
            look: Look::Light,
            fit: Fit::OnlyBig,
            zoom_lock: false,
            smooth: true,
            checkers: false,
            back: [0; 3],
            wheel_browses: true,
            centered: true,
            loop_folder: false,
            sort: Sort::Name,
            sort_down: false,
            rotate_exif: true,
            undo: 5,
            ask_delete: true,
            toolbar: true,
            status: true,
            menu: true,
            icon_size: 24.0,
            thumb_size: 140.0,
            zoom_step: 0.0,
            full_text: "$D$F  $X  |  $W x $H  |  $S  |  $T".into(),
            show_text: "$D$F  $X".into(),
            show: Show::default(),
            save: Default::default(),
            resize: Default::default(),
            batch: Default::default(),
            capture: Default::default(),
            recent: Vec::new(),
            folders: Vec::new(),
            plugins_off: Vec::new(),
            window: None,
            maximized: false,
            update_off: false,
            update_last: 0,
            update_found: String::new(),
        }
    }
}

pub fn exe_dir() -> PathBuf {
    std::env::current_exe().ok().and_then(|e| e.parent().map(PathBuf::from)).unwrap_or_default()
}

/// Where the settings are.
pub fn dir() -> PathBuf {
    let here = exe_dir();
    if here.join("settings.json").exists() {
        return here;
    }
    let env = |k: &str| std::env::var_os(k).map(PathBuf::from).filter(|p| p.is_absolute());
    if cfg!(windows) {
        env("APPDATA").unwrap_or(here).join("Pixel Panel")
    } else {
        env("XDG_CONFIG_HOME").or_else(|| env("HOME").map(|h| h.join(".config"))).unwrap_or(here).join("pixel-panel")
    }
}

/// The folders that can hold plugins or languages: beside the program, of the package, of the person.
pub fn data_dirs(name: &str) -> Vec<PathBuf> {
    let here = exe_dir();
    let mut dirs = vec![here.join(name), dir().join(name)];
    if !cfg!(windows) {
        dirs.push(here.join("../lib/pixel-panel").join(name));
    }
    dirs.dedup();
    dirs
}

pub fn load() -> Conf {
    let file = dir().join("settings.json");
    let mut c: Conf = match std::fs::read(&file) {
        Ok(t) => serde_json::from_slice(&t).unwrap_or_else(|e| {
            // the next change writes the file again, so the damaged one is kept beside it
            let kept = file.with_extension("damaged.json");
            let _ = std::fs::copy(&file, &kept);
            eprintln!("{}: {e} ({})", file.display(), kept.display());
            Conf::default()
        }),
        Err(_) => Conf::default(),
    };
    c.undo = c.undo.min(20);
    if c.lang.is_empty() {
        // the language chosen in the setup counts until another one is chosen in the program
        let setup = std::fs::read_to_string(exe_dir().join("setup.ini")).unwrap_or_default();
        c.lang = setup.lines().find_map(|l| l.strip_prefix("Language=")).unwrap_or_default().trim().to_string();
    }
    c
}

impl Conf {
    pub fn language(&self) -> String {
        if self.lang.is_empty() { crate::lang::system() } else { self.lang.clone() }
    }

    pub fn store(&self) {
        // tests must not change the settings of the person
        if cfg!(test) {
            return;
        }
        let dir = dir();
        let (file, part) = (dir.join("settings.json"), dir.join("settings.json.part"));
        let write = || {
            std::fs::create_dir_all(&dir)?;
            std::fs::write(&part, serde_json::to_vec_pretty(self)?)?;
            std::fs::rename(&part, &file)
        };
        if let Err(e) = write() {
            eprintln!("{}: {e}", file.display());
        }
    }

    pub fn remember(&mut self, file: &std::path::Path) {
        let put = |list: &mut Vec<PathBuf>, p: PathBuf| {
            list.retain(|x| *x != p);
            list.insert(0, p);
            list.truncate(15);
        };
        put(&mut self.recent, file.to_path_buf());
        if let Some(d) = file.parent() {
            put(&mut self.folders, d.to_path_buf());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_and_new_settings_can_be_read() {
        let c: Conf = serde_json::from_str(r#"{"undo": 3, "gone": 1, "show": {"seconds": 2.0}}"#).unwrap();
        assert_eq!((c.undo, c.show.seconds, c.show.again), (3, 2.0, false));
        let back: Conf = serde_json::from_slice(&serde_json::to_vec(&Conf::default()).unwrap()).unwrap();
        assert_eq!(back.fit, Fit::OnlyBig);
    }
}
