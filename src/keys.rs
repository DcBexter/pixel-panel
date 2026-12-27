//! The keys: what they do, what the commands are called, and what the person changed.
use crate::Command;
use crate::conf::Fit;
use crate::img::JpegTurn;
use crate::lang::{mark, tr};
use crate::sys::WallpaperMode;
use eframe::egui::{Event, Key, Modifiers, Ui};
use rust_bausteine::look::icon;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const CTRL: u8 = 1;
const SHIFT: u8 = 2;
const ALT: u8 = 4;

/// What is held, and the key.
pub type Shortcut = (u8, Key);

/// The usual keys. The first one for a command is shown in the menu.
const KEYS: &[(u8, Key, Command)] = &[
    (0, Key::O, Command::Open),
    (SHIFT, Key::R, Command::Reopen),
    (0, Key::T, Command::Thumbs),
    (0, Key::W, Command::Slideshow),
    (CTRL, Key::W, Command::SlideshowNow),
    (0, Key::B, Command::Batch),
    (CTRL, Key::F, Command::Search),
    (0, Key::F2, Command::Rename),
    (0, Key::F7, Command::MoveTo),
    (0, Key::F8, Command::CopyTo),
    (0, Key::Delete, Command::Delete),
    (CTRL, Key::S, Command::Save),
    (0, Key::S, Command::SaveAs),
    (CTRL, Key::P, Command::Print),
    (CTRL | SHIFT, Key::C, Command::Wall(WallpaperMode::Center)),
    (CTRL | SHIFT, Key::T, Command::Wall(WallpaperMode::Tile)),
    (CTRL | SHIFT, Key::S, Command::Wall(WallpaperMode::Stretch)),
    (CTRL | SHIFT, Key::X, Command::Wall(WallpaperMode::Fit)),
    (CTRL | SHIFT, Key::F, Command::Wall(WallpaperMode::Fill)),
    (CTRL | SHIFT, Key::P, Command::Wall(WallpaperMode::Previous)),
    (0, Key::Escape, Command::Exit),
    (CTRL, Key::Z, Command::Undo),
    (CTRL, Key::J, Command::Redo),
    (SHIFT, Key::C, Command::CustomSelection),
    (CTRL, Key::A, Command::SelectAll),
    (CTRL, Key::T, Command::InsertText),
    (0, Key::F12, Command::Paint),
    (CTRL, Key::X, Command::Cut),
    (CTRL, Key::Y, Command::Crop),
    (CTRL | SHIFT, Key::Y, Command::Trim),
    (CTRL, Key::C, Command::Copy),
    (CTRL, Key::V, Command::Paste),
    (0, Key::D, Command::Clear),
    (0, Key::I, Command::Info),
    (SHIFT, Key::H, Command::Histogram),
    (SHIFT, Key::N, Command::New),
    (0, Key::L, Command::Left),
    (0, Key::R, Command::Right),
    (CTRL, Key::U, Command::Turn),
    (0, Key::V, Command::FlipV),
    (0, Key::H, Command::FlipH),
    (CTRL | SHIFT, Key::L, Command::Lossless(JpegTurn::Left)),
    (CTRL | SHIFT, Key::R, Command::Lossless(JpegTurn::Right)),
    (CTRL, Key::R, Command::Resize),
    (SHIFT, Key::V, Command::Canvas),
    (CTRL, Key::D, Command::Frame),
    (CTRL, Key::G, Command::Gray),
    (CTRL | SHIFT, Key::N, Command::Negative(None)),
    (SHIFT, Key::G, Command::Colors),
    (SHIFT, Key::U, Command::Auto),
    (SHIFT, Key::S, Command::Sharpen),
    (SHIFT, Key::Y, Command::RedEye),
    (CTRL, Key::E, Command::Effects),
    (0, Key::P, Command::Settings),
    (0, Key::C, Command::Capture),
    (0, Key::F9, Command::Ocr),
    (0, Key::F3, Command::Hex),
    (ALT | SHIFT, Key::S, Command::Status),
    (ALT | SHIFT, Key::T, Command::Toolbar),
    (ALT | SHIFT, Key::P, Command::PageBar),
    (ALT | SHIFT, Key::M, Command::Menu),
    (0, Key::F, Command::Fit(Fit::Window)),
    (SHIFT, Key::F, Command::Fit(Fit::Height)),
    (SHIFT, Key::W, Command::Fit(Fit::Width)),
    (SHIFT, Key::O, Command::Fit(Fit::OnlyBig)),
    (0, Key::Enter, Command::Fullscreen),
    (0, Key::Plus, Command::ZoomIn),
    (0, Key::Equals, Command::ZoomIn),
    (SHIFT, Key::Plus, Command::ZoomIn),
    (SHIFT, Key::Equals, Command::ZoomIn),
    (CTRL, Key::Plus, Command::ZoomIn),
    (0, Key::Minus, Command::ZoomOut),
    (CTRL, Key::Minus, Command::ZoomOut),
    (CTRL, Key::H, Command::Original),
    (CTRL, Key::Num0, Command::Original),
    (SHIFT, Key::L, Command::LockZoom),
    (0, Key::Space, Command::Next),
    (0, Key::ArrowRight, Command::Next),
    (0, Key::Backspace, Command::Previous),
    (0, Key::ArrowLeft, Command::Previous),
    (CTRL, Key::Home, Command::First),
    (CTRL, Key::End, Command::Last),
    (CTRL, Key::M, Command::Random),
    (0, Key::PageDown, Command::NextPage),
    (CTRL, Key::PageDown, Command::NextPage),
    (0, Key::PageUp, Command::PreviousPage),
    (CTRL, Key::PageUp, Command::PreviousPage),
    (SHIFT, Key::Home, Command::FirstPage),
    (SHIFT, Key::End, Command::LastPage),
    (0, Key::G, Command::Play),
    (SHIFT, Key::A, Command::AutoView),
    (0, Key::M, Command::Minimize),
    (0, Key::F5, Command::Refresh),
    (0, Key::U, Command::Refresh),
    (0, Key::F1, Command::Help),
    (0, Key::A, Command::About),
];

/// All commands that can have keys, under the names of their menus.
pub const GROUPS: &[(&str, &[(&str, Command)])] = &[
    (
        mark("File"),
        &[
            (mark("Open …"), Command::Open),
            (mark("Reopen"), Command::Reopen),
            (mark("Thumbnails"), Command::Thumbs),
            (mark("Slideshow …"), Command::Slideshow),
            (mark("Slideshow with this list"), Command::SlideshowNow),
            (mark("Convert or rename many …"), Command::Batch),
            (mark("Search files …"), Command::Search),
            (mark("Scan …"), Command::Scan),
            (mark("Rename …"), Command::Rename),
            (mark("Move to folder …"), Command::MoveTo),
            (mark("Copy to folder …"), Command::CopyTo),
            (mark("Delete"), Command::Delete),
            (mark("Show in folder"), Command::ShowInFolder),
            (mark("Save"), Command::Save),
            (mark("Save as …"), Command::SaveAs),
            (mark("Print …"), Command::Print),
            (mark("Exit"), Command::Exit),
        ],
    ),
    (
        mark("Set as wallpaper"),
        &[
            (mark("Centred"), Command::Wall(WallpaperMode::Center)),
            (mark("Tiled"), Command::Wall(WallpaperMode::Tile)),
            (mark("Stretched"), Command::Wall(WallpaperMode::Stretch)),
            (mark("Whole picture"), Command::Wall(WallpaperMode::Fit)),
            (mark("Fill the screen"), Command::Wall(WallpaperMode::Fill)),
            (mark("The one before"), Command::Wall(WallpaperMode::Previous)),
        ],
    ),
    (
        mark("Edit"),
        &[
            (mark("Undo"), Command::Undo),
            (mark("Redo"), Command::Redo),
            (mark("Select all"), Command::SelectAll),
            (mark("Selection by numbers …"), Command::CustomSelection),
            (mark("Crop to selection"), Command::Crop),
            (mark("Cut selection"), Command::Cut),
            (mark("Crop borders by itself"), Command::Trim),
            (mark("Insert text …"), Command::InsertText),
            (mark("Insert picture …"), Command::InsertPicture),
            (mark("Draw"), Command::Paint),
            (mark("Copy"), Command::Copy),
            (mark("Copy file name"), Command::CopyPath),
            (mark("Paste"), Command::Paste),
            (mark("Close picture"), Command::Clear),
        ],
    ),
    (
        mark("Image"),
        &[
            (mark("Information …"), Command::Info),
            (mark("Histogram …"), Command::Histogram),
            (mark("New picture …"), Command::New),
            (mark("Join pictures …"), Command::Panorama),
            (mark("Rotate left"), Command::Left),
            (mark("Rotate right"), Command::Right),
            (mark("Rotate by angle …"), Command::Turn),
            (mark("Flip vertically"), Command::FlipV),
            (mark("Flip horizontally"), Command::FlipH),
            (mark("Resize …"), Command::Resize),
            (mark("Canvas size …"), Command::Canvas),
            (mark("Add frame …"), Command::Frame),
            (mark("Fewer colours …"), Command::Depth),
            (mark("Greyscale"), Command::Gray),
            (mark("Negative"), Command::Negative(None)),
            (mark("Replace colour …"), Command::Replace),
            (mark("Adjust colours …"), Command::Colors),
            (mark("Adjust by itself"), Command::Auto),
            (mark("Sharpen"), Command::Sharpen),
            (mark("Remove red eyes in selection"), Command::RedEye),
            (mark("Effects …"), Command::Effects),
        ],
    ),
    (
        mark("Turn the JPG file without loss"),
        &[
            (mark("Rotate left"), Command::Lossless(JpegTurn::Left)),
            (mark("Rotate right"), Command::Lossless(JpegTurn::Right)),
            ("180°", Command::Lossless(JpegTurn::Half)),
            (mark("Flip vertically"), Command::Lossless(JpegTurn::FlipV)),
            (mark("Flip horizontally"), Command::Lossless(JpegTurn::FlipH)),
        ],
    ),
    (
        mark("Options"),
        &[
            (mark("Settings …"), Command::Settings),
            (mark("Open file types with Pixel Panel …"), Command::Types),
            (mark("Plugins …"), Command::Plugins),
            (mark("Take a screenshot …"), Command::Capture),
            (mark("Recognize text"), Command::Ocr),
            (mark("Show the bytes of the file …"), Command::Hex),
        ],
    ),
    (
        mark("View"),
        &[
            (mark("Status bar"), Command::Status),
            (mark("Toolbar"), Command::Toolbar),
            (mark("Page previews"), Command::PageBar),
            (mark("Menu bar"), Command::Menu),
            (mark("Fit to window"), Command::Fit(Fit::Window)),
            (mark("Fit only large pictures"), Command::Fit(Fit::OnlyBig)),
            (mark("Fit to width"), Command::Fit(Fit::Width)),
            (mark("Fit to height"), Command::Fit(Fit::Height)),
            (mark("Original size"), Command::Fit(Fit::Off)),
            (mark("Full screen"), Command::Fullscreen),
            (mark("Zoom in"), Command::ZoomIn),
            (mark("Zoom out"), Command::ZoomOut),
            (mark("100 %"), Command::Original),
            (mark("Keep the zoom for the next picture"), Command::LockZoom),
            (mark("Show transparency as squares"), Command::Checkers),
            (mark("Next file"), Command::Next),
            (mark("Previous file"), Command::Previous),
            (mark("First file"), Command::First),
            (mark("Last file"), Command::Last),
            (mark("Random file"), Command::Random),
            (mark("Browse by itself"), Command::AutoView),
            (mark("Refresh"), Command::Refresh),
            (mark("Minimize"), Command::Minimize),
        ],
    ),
    (
        mark("Pages and frames"),
        &[
            (mark("Next page"), Command::NextPage),
            (mark("Previous page"), Command::PreviousPage),
            (mark("First page"), Command::FirstPage),
            (mark("Last page"), Command::LastPage),
            (mark("Stop or go on with the animation"), Command::Play),
            (mark("Save all as single files …"), Command::Extract),
        ],
    ),
    (
        mark("Help"),
        &[
            (mark("Keys and mouse"), Command::Help),
            (mark("Command line"), Command::CommandLine),
            (mark("Look for updates"), Command::Update),
            (mark("What is new?"), Command::WhatsNew),
            (mark("About Pixel Panel"), Command::About),
        ],
    ),
];

fn commands() -> impl Iterator<Item = &'static (&'static str, Command)> {
    GROUPS.iter().flat_map(|(_, commands)| commands.iter())
}

/// What a command is called in the chosen language.
pub fn label(command: Command) -> &'static str {
    commands().find(|entry| entry.1 == command).map_or("", |entry| tr(entry.0))
}

fn usual(command: Command) -> Vec<Shortcut> {
    KEYS.iter().filter(|entry| entry.2 == command).map(|entry| (entry.0, entry.1)).collect()
}

fn held(modifiers: Modifiers) -> u8 {
    (if modifiers.ctrl || modifiers.command { CTRL } else { 0 })
        | if modifiers.shift { SHIFT } else { 0 }
        | if modifiers.alt { ALT } else { 0 }
}

/// Esc always leads back, and the system itself turns Ctrl+V into what is pasted.
pub fn is_fixed(shortcut: Shortcut) -> bool {
    shortcut.1 == Key::Escape || shortcut == (CTRL, Key::V)
}

fn join(modifiers: u8, ctrl: &str, shift: &str, key: &str) -> String {
    let mut text = String::new();
    for (bit, name) in [(CTRL, ctrl), (ALT, "Alt"), (SHIFT, shift)] {
        if modifiers & bit != 0 {
            text += name;
            text.push('+');
        }
    }
    text + key
}

/// "Ctrl+Shift+Y" for the settings, the same in every language.
fn write((modifiers, key): Shortcut) -> String {
    join(modifiers, "Ctrl", "Shift", key.name())
}

fn read(text: &str) -> Option<Shortcut> {
    let (held, key) = text.rsplit_once('+').unwrap_or(("", text));
    let mut modifiers = 0;
    for name in held.split('+').filter(|name| !name.is_empty()) {
        modifiers |= match name {
            "Ctrl" => CTRL,
            "Shift" => SHIFT,
            "Alt" => ALT,
            _ => return None,
        };
    }
    Some((modifiers, Key::from_name(key)?))
}

/// "Ctrl+Shift+Y" in the chosen language.
pub fn text((modifiers, key): Shortcut) -> String {
    let name = match key {
        Key::Escape => "Esc",
        Key::Delete => tr("Del"),
        Key::Enter => tr("Enter"),
        Key::Space => tr("Space"),
        Key::Backspace => tr("Backspace"),
        Key::PageDown => tr("PgDn"),
        Key::PageUp => tr("PgUp"),
        Key::Home => tr("Home"),
        Key::End => tr("End"),
        // the letters of the system do not have arrows everywhere
        Key::ArrowLeft => icon::ARROW_LEFT,
        Key::ArrowRight => icon::ARROW_RIGHT,
        Key::ArrowUp => icon::ARROW_UP,
        Key::ArrowDown => icon::ARROW_DOWN,
        key => key.symbol_or_name(),
    };
    join(modifiers, tr("Ctrl"), tr("Shift"), name)
}

/// The key that is pressed now. All keys are taken out of the input, so that nothing else in the window reacts to them.
pub fn take_pressed(ui: &Ui) -> Option<Shortcut> {
    use Key::{AltLeft, AltRight, CapsLock, ControlLeft, ControlRight, Fn, NumLock};
    use Key::{ShiftLeft, ShiftRight, SuperLeft, SuperRight};
    let mut pressed = None;
    ui.input_mut(|input| {
        input.events.retain(|event| {
            let shortcut = match event {
                Event::Copy => (CTRL, Key::C),
                Event::Cut => (CTRL, Key::X),
                Event::Key {
                    key:
                        AltLeft | AltRight | CapsLock | ControlLeft | ControlRight | Fn | NumLock | ShiftLeft | ShiftRight
                        | SuperLeft | SuperRight,
                    ..
                } => return false,
                Event::Key { key, pressed: true, repeat: false, modifiers, .. } => (held(*modifiers), *key),
                Event::Key { .. } | Event::Paste(_) | Event::PasteImage(_) => return false,
                _ => return true,
            };
            pressed.get_or_insert(shortcut);
            false
        })
    });
    pressed
}

/// What the person changed: the name of a command with all its keys, such as "Crop": ["Ctrl+Y"]. As texts, so that a
/// name this version does not know is passed over and the other settings stay.
#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub struct Keys(BTreeMap<String, Vec<String>>);

impl Keys {
    /// The keys of a command; the first one is shown in the menu.
    pub fn of(&self, command: Command) -> Vec<Shortcut> {
        match self.0.get(&format!("{command:?}")) {
            Some(own) => own.iter().filter_map(|text| read(text)).collect(),
            None => usual(command).into_iter().filter(|&shortcut| !self.is_given(shortcut)).collect(),
        }
    }

    /// Whether the person gave this key to a command.
    fn is_given(&self, shortcut: Shortcut) -> bool {
        self.0.iter().any(|(name, own)| {
            own.iter().any(|text| read(text) == Some(shortcut))
                && commands().any(|(_, command)| format!("{command:?}") == *name)
        })
    }

    /// Gives a command these keys; the others lose them.
    pub fn set(&mut self, command: Command, shortcuts: &[Shortcut]) {
        for own in self.0.values_mut() {
            own.retain(|text| read(text).is_none_or(|shortcut| !shortcuts.contains(&shortcut)));
        }
        let name = format!("{command:?}");
        if usual(command) == shortcuts {
            self.0.remove(&name);
        } else {
            self.0.insert(name, shortcuts.iter().map(|&shortcut| write(shortcut)).collect());
        }
    }

    pub fn reset(&mut self, command: Command) {
        self.set(command, &usual(command));
    }

    pub fn is_changed(&self, command: Command) -> bool {
        self.of(command) != usual(command)
    }

    pub fn command_of(&self, shortcut: Shortcut) -> Option<Command> {
        commands().map(|entry| entry.1).find(|&command| self.of(command).contains(&shortcut))
    }

    /// What a pressed key asks for; `show` while the slideshow runs.
    pub fn command(&self, key: Key, modifiers: Modifiers, show: bool) -> Option<Command> {
        let shortcut = (held(modifiers), key);
        if show && matches!(shortcut, (0, Key::P | Key::Pause)) {
            return Some(Command::Play);
        }
        self.command_of(shortcut)
    }

    /// Whether a key of this command was pressed just now.
    pub fn is_pressed(&self, ui: &Ui, command: Command) -> bool {
        let own = self.of(command);
        ui.input(|input| {
            own.iter().any(|&(modifiers, key)| held(input.modifiers) == modifiers && input.key_pressed(key))
        })
    }

    /// The first key of a command in the chosen language.
    pub fn text(&self, command: Command) -> Option<String> {
        self.of(command).first().map(|&shortcut| text(shortcut))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_key_does_two_things() {
        for (index, a) in KEYS.iter().enumerate() {
            assert!(!KEYS[index + 1..].iter().any(|b| (a.0, a.1) == (b.0, b.1)), "{a:?}");
            assert_ne!(label(a.2), "", "{a:?} is missing in the list");
            assert_eq!(read(&write((a.0, a.1))), Some((a.0, a.1)));
        }
        let keys = Keys::default();
        assert_eq!(keys.command(Key::Y, Modifiers::CTRL | Modifiers::SHIFT, false), Some(Command::Trim));
        assert_eq!(keys.command(Key::Y, Modifiers::NONE, false), None);
    }

    #[test]
    fn a_changed_key_moves_and_comes_back() {
        let (r, y) = ((0, Key::R), (0, Key::Y));
        let mut keys = Keys::default();
        // R goes from turning to cropping
        keys.set(Command::Crop, &[r, y]);
        assert_eq!((keys.command_of(r), keys.command_of(y)), (Some(Command::Crop), Some(Command::Crop)));
        assert!(keys.of(Command::Right).is_empty() && keys.is_changed(Command::Right));
        assert_eq!(keys.command_of((CTRL, Key::Y)), None);
        let stored = serde_json::to_string(&keys).unwrap();
        assert_eq!(stored, r#"{"Crop":["R","Y"]}"#);
        assert_eq!(serde_json::from_str::<Keys>(&stored).unwrap().command_of(r), Some(Command::Crop));
        // turning takes its key back, cropping keeps the other one
        keys.reset(Command::Right);
        assert_eq!((keys.command_of(r), keys.of(Command::Crop)), (Some(Command::Right), vec![y]));
        keys.reset(Command::Crop);
        assert!(keys.0.is_empty());
    }

    #[test]
    fn unknown_names_do_no_harm() {
        let keys: Keys = serde_json::from_str(r#"{"Gone": ["R"], "Crop": ["Hyper+Q", "Nothing", "Ctrl+Q"]}"#).unwrap();
        assert_eq!(keys.command_of((0, Key::R)), Some(Command::Right));
        assert_eq!(keys.of(Command::Crop), [(CTRL, Key::Q)]);
    }
}
