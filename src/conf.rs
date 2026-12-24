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
pub struct SlideshowOptions {
    pub advance: Advance,
    pub seconds: f32,
    #[serde(alias = "again")]
    pub repeat: bool,
    #[serde(alias = "text")]
    pub show_text: bool,
    pub fullscreen: bool,
}

impl Default for SlideshowOptions {
    fn default() -> Self {
        Self { advance: Advance::Timer, seconds: 5.0, repeat: false, show_text: true, fullscreen: true }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Conf {
    /// empty: the system's language
    #[serde(alias = "lang")]
    pub language_code: String,
    pub look: Look,
    pub fit: Fit,
    pub zoom_lock: bool,
    pub smooth: bool,
    pub checkers: bool,
    #[serde(alias = "back")]
    pub background: [u8; 3],
    pub wheel_browses: bool,
    pub centered: bool,
    pub loop_folder: bool,
    pub sort: Sort,
    #[serde(alias = "sort_down")]
    pub sort_descending: bool,
    pub rotate_exif: bool,
    #[serde(alias = "undo")]
    pub undo_steps: usize,
    pub ask_delete: bool,
    pub toolbar: bool,
    #[serde(alias = "status")]
    pub status_bar: bool,
    #[serde(alias = "menu")]
    pub menu_bar: bool,
    pub icon_size: f32,
    pub thumb_size: f32,
    /// of video and sound, 1 is as loud as the file
    pub volume: f32,
    /// percent for each step; 0 uses the table
    pub zoom_step: f32,
    #[serde(alias = "full_text")]
    pub fullscreen_text: String,
    #[serde(alias = "show_text")]
    pub slideshow_text: String,
    #[serde(alias = "show")]
    pub slideshow: SlideshowOptions,
    #[serde(alias = "save")]
    pub save_options: crate::img::SaveOptions,
    pub resize: crate::ops::Resize,
    pub batch: crate::batch::Batch,
    pub capture: crate::dialogs::CaptureOptions,
    #[serde(alias = "recent")]
    pub recent_files: Vec<PathBuf>,
    #[serde(alias = "folders")]
    pub recent_folders: Vec<PathBuf>,
    pub plugins_off: Vec<String>,
    pub keys: crate::keys::Keys,
    #[serde(alias = "window")]
    pub window_rect: Option<[f32; 4]>,
    pub maximized: bool,
    #[serde(flatten)]
    pub update: rust_bausteine::update::Settings,
}

impl Default for Conf {
    fn default() -> Self {
        Self {
            language_code: String::new(),
            look: Look::System,
            fit: Fit::OnlyBig,
            zoom_lock: false,
            smooth: true,
            checkers: false,
            background: [0; 3],
            wheel_browses: true,
            centered: true,
            loop_folder: false,
            sort: Sort::Name,
            sort_descending: false,
            rotate_exif: true,
            undo_steps: 5,
            ask_delete: true,
            toolbar: true,
            status_bar: true,
            menu_bar: true,
            icon_size: 24.0,
            thumb_size: 140.0,
            volume: 1.0,
            zoom_step: 0.0,
            fullscreen_text: "$D$F  $X  |  $W x $H  |  $S  |  $T".into(),
            slideshow_text: "$D$F  $X".into(),
            slideshow: SlideshowOptions::default(),
            save_options: Default::default(),
            resize: Default::default(),
            batch: Default::default(),
            capture: Default::default(),
            recent_files: Vec::new(),
            recent_folders: Vec::new(),
            plugins_off: Vec::new(),
            keys: Default::default(),
            window_rect: None,
            maximized: false,
            update: Default::default(),
        }
    }
}

pub fn exe_dir() -> PathBuf {
    std::env::current_exe().ok().and_then(|exe| exe.parent().map(PathBuf::from)).unwrap_or_default()
}

/// Where the settings are.
pub fn settings_dir() -> PathBuf {
    let here = exe_dir();
    if here.join("settings.json").exists() {
        return here;
    }
    let env = |key: &str| std::env::var_os(key).map(PathBuf::from).filter(|path| path.is_absolute());
    if cfg!(windows) {
        env("APPDATA").unwrap_or(here).join("Pixel Panel")
    } else {
        env("XDG_CONFIG_HOME")
            .or_else(|| env("HOME").map(|home| home.join(".config")))
            .unwrap_or(here)
            .join("pixel-panel")
    }
}

/// The folders that can hold plugins or languages: beside the program, of the package, of the person.
pub fn data_dirs(name: &str) -> Vec<PathBuf> {
    let here = exe_dir();
    let mut dirs = vec![here.join(name), settings_dir().join(name)];
    if !cfg!(windows) {
        dirs.push(here.join("../lib/pixel-panel").join(name));
    }
    dirs.dedup();
    dirs
}

pub fn load() -> Conf {
    let file = settings_dir().join("settings.json");
    let mut conf: Conf = match std::fs::read(&file) {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            // the next change writes the file again, so the damaged one is kept beside it
            let kept = file.with_extension("damaged.json");
            let _ = std::fs::copy(&file, &kept);
            eprintln!("{}: {error} ({})", file.display(), kept.display());
            Conf::default()
        }),
        Err(_) => Conf::default(),
    };
    conf.undo_steps = conf.undo_steps.min(20);
    conf
}

impl Conf {
    pub fn language(&self) -> String {
        if self.language_code.is_empty() { crate::lang::system_language() } else { self.language_code.clone() }
    }

    pub fn store(&self) {
        // tests must not change the settings of the person
        if cfg!(test) {
            return;
        }
        let dir = settings_dir();
        let (file, part) = (dir.join("settings.json"), dir.join("settings.json.part"));
        let write = || {
            std::fs::create_dir_all(&dir)?;
            std::fs::write(&part, serde_json::to_vec_pretty(self)?)?;
            std::fs::rename(&part, &file)
        };
        if let Err(error) = write() {
            eprintln!("{}: {error}", file.display());
        }
    }

    pub fn remember(&mut self, file: &std::path::Path) {
        let put = |list: &mut Vec<PathBuf>, path: PathBuf| {
            list.retain(|entry| *entry != path);
            list.insert(0, path);
            list.truncate(15);
        };
        put(&mut self.recent_files, file.to_path_buf());
        if let Some(folder) = file.parent() {
            put(&mut self.recent_folders, folder.to_path_buf());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_and_new_settings_can_be_read() {
        let settings: Conf = serde_json::from_str(r#"{"undo": 3, "gone": 1, "show": {"seconds": 2.0}}"#).unwrap();
        assert_eq!((settings.undo_steps, settings.slideshow.seconds, settings.slideshow.repeat), (3, 2.0, false));
        let back: Conf = serde_json::from_slice(&serde_json::to_vec(&Conf::default()).unwrap()).unwrap();
        assert_eq!(back.fit, Fit::OnlyBig);
        let mut changed = Conf::default();
        changed.keys.set(crate::Command::Open, &[(0, eframe::egui::Key::K)]);
        let back: Conf = serde_json::from_slice(&serde_json::to_vec(&changed).unwrap()).unwrap();
        assert_eq!(back.keys.text(crate::Command::Open).as_deref(), Some("K"));
        // the names of version 0.1.0
        let old =
            r#"{"undo": 4, "show_text": "$N", "show": {"again": true}, "save": {"png": 2}, "resize": {"w": 7.0}}"#;
        let settings: Conf = serde_json::from_str(old).unwrap();
        assert_eq!((settings.undo_steps, settings.slideshow_text.as_str(), settings.slideshow.repeat), (4, "$N", true));
        assert_eq!((settings.save_options.png_level, settings.resize.width), (2, 7.0));
    }
}
