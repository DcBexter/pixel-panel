//! Settings, kept as JSON. A `settings.json` beside the program makes it portable.
use rust_bausteine::settings::{self, Problem};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::OnceLock;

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

/// What the mouse wheel does.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Wheel {
    /// a picture larger than the window moves instead
    Browse,
    Zoom,
    Move,
}

/// What dragging with a mouse button does.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum MouseDrag {
    Select,
    Move,
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum DoubleClick {
    Fullscreen,
    Original,
    FitWindow,
    Thumbs,
    Nothing,
}

/// What the mouse does over a picture. What the wheel does without ctrl is in `Conf::wheel`.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Mouse {
    pub ctrl_wheel: Wheel,
    pub left_drag: MouseDrag,
    pub right_drag: MouseDrag,
    /// a click into the selection makes it as large as the window
    pub click_fits_selection: bool,
    pub double_click: DoubleClick,
}

impl Default for Mouse {
    fn default() -> Self {
        Self {
            ctrl_wheel: Wheel::Zoom,
            left_drag: MouseDrag::Select,
            right_drag: MouseDrag::Move,
            click_fits_selection: true,
            double_click: DoubleClick::Fullscreen,
        }
    }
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

impl SlideshowOptions {
    /// How long a picture stays.
    pub fn stay(&self) -> std::time::Duration {
        std::time::Duration::from_secs_f32(self.seconds.max(0.1))
    }
}

impl Default for SlideshowOptions {
    fn default() -> Self {
        Self { advance: Advance::Timer, seconds: 5.0, repeat: false, show_text: true, fullscreen: true }
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct CaptureOptions {
    #[serde(alias = "what")]
    pub target: u8,
    pub seconds: f32,
    #[serde(alias = "hide")]
    pub hide_window: bool,
    /// empty: open it in the window
    pub folder: PathBuf,
    pub name: String,
}

impl Default for CaptureOptions {
    fn default() -> Self {
        Self {
            target: 0,
            seconds: 2.0,
            hide_window: true,
            folder: PathBuf::new(),
            name: "capture_$U(%Y%m%d_%H%M%S)".into(),
        }
    }
}

/// What was chosen last in the window for scanning.
#[cfg(not(windows))]
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ScanChoice {
    /// as SANE calls it
    pub scanner: String,
    /// for the person
    pub name: String,
    pub source: String,
    pub mode: String,
    pub resolution: u32,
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
    /// without ctrl too
    pub wheel_zooms: bool,
    pub centered: bool,
    /// not one below the other
    pub pages_one_by_one: bool,
    pub loop_folder: bool,
    pub sort: Sort,
    #[serde(alias = "sort_down")]
    pub sort_descending: bool,
    pub rotate_exif: bool,
    #[serde(alias = "undo")]
    pub undo_steps: usize,
    pub ask_delete: bool,
    pub toolbar: bool,
    /// the small pages at the left of a file with several
    pub page_bar: bool,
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
    pub capture: CaptureOptions,
    #[cfg(not(windows))]
    pub scan: ScanChoice,
    #[serde(alias = "recent")]
    pub recent_files: Vec<PathBuf>,
    #[serde(alias = "folders")]
    pub recent_folders: Vec<PathBuf>,
    pub plugins_off: Vec<String>,
    pub keys: crate::keys::Keys,
    pub mouse: Mouse,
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
            wheel_zooms: false,
            centered: true,
            pages_one_by_one: false,
            loop_folder: false,
            sort: Sort::Name,
            sort_descending: false,
            rotate_exif: true,
            undo_steps: 5,
            ask_delete: true,
            toolbar: true,
            page_bar: true,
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
            capture: CaptureOptions::default(),
            #[cfg(not(windows))]
            scan: Default::default(),
            recent_files: Vec::new(),
            recent_folders: Vec::new(),
            plugins_off: Vec::new(),
            keys: Default::default(),
            mouse: Mouse::default(),
            window_rect: None,
            maximized: false,
            update: Default::default(),
        }
    }
}

pub fn exe_dir() -> PathBuf {
    std::env::current_exe().ok().and_then(|exe| exe.parent().map(PathBuf::from)).unwrap_or_default()
}

/// Where the settings are. Asked only once: a damaged `settings.json` gets another name, and the program stays portable.
pub fn settings_dir() -> PathBuf {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(find_settings_dir).clone()
}

fn find_settings_dir() -> PathBuf {
    let here = exe_dir();
    if here.join("settings.json").exists() {
        return here;
    }
    settings::folder("Pixel Panel", "pixel-panel").unwrap_or(here)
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

/// The settings and why there are none although there is a file.
pub fn load() -> (Conf, Option<Problem>) {
    let (mut conf, problem) = match settings::load::<Conf>(&settings_dir().join("settings.json")) {
        Ok(found) => (found.unwrap_or_default(), None),
        Err(problem) => (Conf::default(), Some(problem)),
    };
    conf.undo_steps = conf.undo_steps.min(20);
    (conf, problem)
}

impl Conf {
    pub fn language(&self) -> String {
        if self.language_code.is_empty() { crate::lang::system_language() } else { self.language_code.clone() }
    }

    /// What the wheel does without ctrl.
    pub fn wheel(&self) -> Wheel {
        match (self.wheel_zooms, self.wheel_browses) {
            (true, _) => Wheel::Zoom,
            (_, true) => Wheel::Browse,
            _ => Wheel::Move,
        }
    }

    pub fn set_wheel(&mut self, wheel: Wheel) {
        self.wheel_zooms = wheel == Wheel::Zoom;
        self.wheel_browses = wheel == Wheel::Browse;
    }

    pub fn store(&self) -> std::io::Result<()> {
        // tests must not change the settings of the person
        if cfg!(test) { Ok(()) } else { settings::save(&settings_dir().join("settings.json"), self) }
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

    #[test]
    fn the_file_of_version_0_18_is_read_and_written_the_same() {
        let old = r#"{
            "capture": {"target": 2, "seconds": 7.5, "hide_window": false, "folder": "shots", "name": "x_$T"},
            "scan": {"scanner": "test:0", "name": "Test", "source": "Flatbed", "mode": "Gray", "resolution": 150}
        }"#;
        let settings: Conf = serde_json::from_str(old).unwrap();
        assert_eq!((settings.capture.target, settings.capture.folder.as_path()), (2, std::path::Path::new("shots")));
        let (old, new): (serde_json::Value, _) =
            (serde_json::from_str(old).unwrap(), serde_json::to_value(&settings).unwrap());
        assert_eq!(new["capture"], old["capture"]);
        #[cfg(not(windows))]
        assert_eq!(new["scan"], old["scan"]);
        // the names of version 0.1.0
        let older: Conf = serde_json::from_str(r#"{"capture": {"what": 3, "hide": false}}"#).unwrap();
        assert_eq!((older.capture.target, older.capture.hide_window, older.capture.seconds), (3, false, 2.0));
    }
}
