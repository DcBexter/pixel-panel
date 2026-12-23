//! The window around the picture: menus, toolbar, status bar, keys.
use crate::batch::{FileFacts, fill_pattern};
use crate::conf::{Conf, Fit, Look, Sort};
use crate::lang::{mark, tf, tr, tr_any};
use crate::sys::WallpaperMode;
use crate::{App, Command, ops, plugin};
use eframe::egui::{self, Align, Align2, Color32, FontId, Key, Layout, Modifiers, RichText, pos2, vec2};
use egui_phosphor::regular as icon;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const BLUE: Color32 = Color32::from_rgb(0, 103, 192);

const CTRL: u8 = 1;
const SHIFT: u8 = 2;
const ALT: u8 = 4;

/// The keys. The first one for a command is shown in the menu.
pub const KEYS: &[(u8, Key, Command)] = &[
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
    (0, Key::F3, Command::Hex),
    (ALT | SHIFT, Key::S, Command::Status),
    (ALT | SHIFT, Key::T, Command::Toolbar),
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
    (0, Key::PageDown, Command::Next),
    (0, Key::Backspace, Command::Previous),
    (0, Key::ArrowLeft, Command::Previous),
    (0, Key::PageUp, Command::Previous),
    (CTRL, Key::Home, Command::First),
    (CTRL, Key::End, Command::Last),
    (CTRL, Key::M, Command::Random),
    (CTRL, Key::PageDown, Command::NextPage),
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

/// The windows that can be named on the command line for a picture of them.
pub const MENU_COMMANDS: &[Command] = &[
    Command::Thumbs,
    Command::Slideshow,
    Command::Batch,
    Command::Search,
    Command::SaveAs,
    Command::CustomSelection,
    Command::InsertText,
    Command::Info,
    Command::Histogram,
    Command::New,
    Command::Panorama,
    Command::Turn,
    Command::Resize,
    Command::Canvas,
    Command::Frame,
    Command::Depth,
    Command::Colors,
    Command::Effects,
    Command::Replace,
    Command::Settings,
    Command::Types,
    Command::Plugins,
    Command::Capture,
    Command::Hex,
    Command::Help,
    Command::CommandLine,
    Command::About,
];

pub fn command(key: Key, m: Modifiers, show: bool) -> Option<Command> {
    let mods =
        if m.ctrl || m.command { CTRL } else { 0 } | if m.shift { SHIFT } else { 0 } | if m.alt { ALT } else { 0 };
    if show && mods == 0 && matches!(key, Key::P | Key::Pause) {
        return Some(Command::Play);
    }
    KEYS.iter().find(|k| k.0 == mods && k.1 == key).map(|k| k.2)
}

/// "Ctrl+Shift+Y" in the chosen language.
pub fn key_text(c: Command) -> Option<String> {
    let (m, k, _) = KEYS.iter().find(|k| k.2 == c)?;
    let mut t = String::new();
    for (bit, name) in [(CTRL, tr("Ctrl")), (ALT, "Alt"), (SHIFT, tr("Shift"))] {
        if m & bit != 0 {
            t += name;
            t.push('+');
        }
    }
    Some(
        t + match k {
            Key::Escape => "Esc",
            Key::Delete => tr("Del"),
            Key::Enter => tr("Enter"),
            Key::Space => tr("Space"),
            Key::Backspace => tr("Backspace"),
            Key::PageDown => tr("PgDn"),
            Key::PageUp => tr("PgUp"),
            Key::Home => tr("Home"),
            Key::End => tr("End"),
            Key::Plus => "+",
            Key::Minus => "−",
            k => k.name(),
        },
    )
}

pub fn style(ctx: &egui::Context, conf: &Conf) {
    let mut fonts = egui::FontDefinitions::default();
    // the letters of Windows itself; they also have those of all languages here
    if cfg!(windows)
        && let Ok(f) = std::fs::read(r"C:\Windows\Fonts\segoeui.ttf")
    {
        fonts.font_data.insert("ui".into(), std::sync::Arc::new(egui::FontData::from_owned(f)));
        fonts.families.entry(egui::FontFamily::Proportional).or_default().insert(0, "ui".into());
    }
    // for file names in letters the built-in font does not have
    for (i, f) in ["dejavu/DejaVuSans.ttf", "noto/NotoSans-Regular.ttf"].iter().enumerate() {
        if cfg!(target_os = "linux")
            && let Ok(f) = std::fs::read(format!("/usr/share/fonts/truetype/{f}"))
        {
            fonts.font_data.insert(format!("more{i}"), std::sync::Arc::new(egui::FontData::from_owned(f)));
            fonts.families.entry(egui::FontFamily::Proportional).or_default().push(format!("more{i}"));
        }
    }
    egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);
    ctx.set_fonts(fonts);
    ctx.all_styles_mut(|s| {
        use egui::TextStyle::{Body, Button, Heading, Monospace, Small};
        s.text_styles = [(Small, 11.0), (Body, 13.5), (Button, 13.5), (Heading, 19.0)]
            .into_iter()
            .map(|(t, n)| (t, FontId::proportional(n)))
            .collect();
        s.text_styles.insert(Monospace, FontId::monospace(12.5));
        s.spacing.button_padding = vec2(8.0, 4.0);
        s.spacing.item_spacing = vec2(8.0, 6.0);
        s.spacing.interact_size.y = 24.0;
        s.interaction.selectable_labels = false;
    });
    look(ctx, conf.look);
}

pub fn look(ctx: &egui::Context, look: Look) {
    ctx.set_theme(match look {
        Look::System => egui::ThemePreference::System,
        Look::Light => egui::ThemePreference::Light,
        Look::Dark => egui::ThemePreference::Dark,
    });
}

/// The button Enter presses.
pub fn main_button(ui: &mut egui::Ui, text: &str) -> bool {
    let b = egui::Button::new(RichText::new(text).color(Color32::WHITE)).fill(BLUE).min_size(vec2(96.0, 28.0));
    // in a row of its own the text stays in the middle
    ui.horizontal(|ui| ui.add(b).clicked()).inner
}

pub fn button(ui: &mut egui::Ui, text: &str) -> bool {
    ui.add(egui::Button::new(text).min_size(vec2(80.0, 28.0))).clicked()
}

/// Gives a field a name for programs that read the screen aloud.
pub fn with_spoken_name(r: egui::Response, name: &str) -> egui::Response {
    r.ctx.accesskit_node_builder(r.id, |n| n.set_label(name));
    r
}

/// A menu of the menu bar, also for programs that read the screen aloud.
fn menu(ui: &mut egui::Ui, name: &str, content: impl FnOnce(&mut egui::Ui)) {
    let r = ui.menu_button(name, content).response;
    r.ctx.accesskit_node_builder(r.id, |n| n.set_role(egui::accesskit::Role::MenuItem));
}

/// What the zoom box offers.
const ZOOMS: &[f32] = &[10.0, 25.0, 33.0, 50.0, 66.0, 75.0, 100.0, 125.0, 150.0, 200.0, 300.0, 500.0];

const FITS: &[(Fit, &str)] = &[
    (Fit::Window, mark("Fit to window")),
    (Fit::OnlyBig, mark("Fit only large pictures")),
    (Fit::Width, mark("Fit to width")),
    (Fit::Height, mark("Fit to height")),
    (Fit::Off, mark("Original size")),
];

const SORTS: &[(Sort, &str)] = &[
    (Sort::Name, mark("Name")),
    (Sort::Date, mark("Date changed")),
    (Sort::Taken, mark("Date taken")),
    (Sort::Size, mark("File size")),
    (Sort::Ending, mark("File type")),
    (Sort::Off, mark("Not sorted")),
];

const RATIOS: &[(u32, u32)] = &[(1, 1), (3, 2), (4, 3), (16, 9), (16, 10), (21, 9), (2, 3), (3, 4), (9, 16), (10, 16)];

impl App {
    pub fn draw(&mut self, ui: &mut egui::Ui) {
        if !self.fullscreen {
            if self.conf.menu_bar {
                let frame = egui::Frame::side_top_panel(ui.style()).inner_margin(egui::Margin::symmetric(6, 0));
                egui::Panel::top("menu").frame(frame).show(ui, |ui| self.menu_bar(ui));
            }
            if self.conf.toolbar {
                let frame = egui::Frame::side_top_panel(ui.style()).inner_margin(egui::Margin::symmetric(2, 3));
                egui::Panel::top("toolbar").frame(frame).show(ui, |ui| self.toolbar(ui));
            }
            if self.conf.status_bar {
                egui::Panel::bottom("status").show(ui, |ui| self.status(ui));
            }
        }
        if self.in_thumbs {
            self.thumbs_ui(ui);
        } else {
            egui::CentralPanel::no_frame().show(ui, |ui| {
                self.canvas(ui);
                self.draw_fullscreen_text(ui);
            });
        }
        self.overlays();
    }

    fn overlays(&mut self) {
        let ctx = self.ctx.clone();
        self.job_overlay(&ctx);
        self.dialog_window(&ctx);
        self.message_box(&ctx);
        if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            let r = ctx.content_rect();
            let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("drop")));
            p.rect_filled(r, 0.0, Color32::from_black_alpha(150));
            p.text(r.center(), Align2::CENTER_CENTER, tr("Drop to open"), FontId::proportional(24.0), Color32::WHITE);
        }
    }

    /// A job that takes a while shows its progress, with a button to cancel when it can.
    fn job_overlay(&mut self, ctx: &egui::Context) {
        if let Some(j) = self.job.as_ref().filter(|j| j.since.elapsed() > Duration::from_millis(250)) {
            let mut stop = false;
            egui::Modal::new(egui::Id::unique("job")).show(ctx, |ui| {
                ui.set_width(300.0);
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(&j.title);
                });
                if let Some((p, n)) = &j.progress {
                    let done = p.done.load(std::sync::atomic::Ordering::Relaxed);
                    ui.add(egui::ProgressBar::new(done as f32 / (*n).max(1) as f32).text(format!("{done} / {n}")));
                    stop = button(ui, tr("Cancel"));
                }
            });
            if let (true, Some((p, _))) = (stop, &j.progress) {
                p.stop.store(true, std::sync::atomic::Ordering::Relaxed);
            }
            ctx.request_repaint_after(Duration::from_millis(50));
        } else if self.job.is_some() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }

    /// The open dialog, in a window of its own; it closes when it says so, or with Escape.
    fn dialog_window(&mut self, ctx: &egui::Context) {
        if let Some(mut d) = self.dialog.take() {
            let mut open = true;
            let mut stay = true;
            let title = d.title();
            let place = ctx.content_rect();
            let (pivot, at) = Self::dialog_spot(d.at_side(), place);
            let most = vec2((place.width() - 40.0).max(200.0), (place.height() - 90.0).max(120.0));
            egui::Window::new(RichText::new(&title).strong())
                .id(egui::Id::unique(("dialog", &title)))
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .pivot(pivot)
                .default_pos(at)
                .default_height(most.y)
                .show(ctx, |ui| {
                    ui.set_width(d.width().min(most.x));
                    egui::ScrollArea::vertical().max_height(most.y).show(ui, |ui| stay = d.show(self, ui));
                });
            let esc = self.message.is_none() && ctx.input(|i| i.key_pressed(Key::Escape)) && !ctx.any_popup_open();
            if !stay || !open || esc {
                // a dialog may have opened the next one
                if self.dialog.is_none() {
                    self.preview = None;
                }
            } else if self.dialog.is_none() {
                self.dialog = Some(d);
            }
        }
    }

    /// Where the window of a dialog stands: at the side when it has a preview, so that the picture can be seen.
    fn dialog_spot(at_side: bool, place: egui::Rect) -> (Align2, egui::Pos2) {
        if at_side {
            (Align2::RIGHT_TOP, pos2(place.right() - 16.0, place.top() + 90.0))
        } else {
            (Align2::CENTER_CENTER, place.center())
        }
    }

    /// The message of an error or of a finished job, closed with OK or Enter.
    fn message_box(&mut self, ctx: &egui::Context) {
        if let Some((title, text)) = self.message.clone() {
            let mut close = ctx.input(|i| i.key_pressed(Key::Enter));
            let r = egui::Modal::new(egui::Id::unique("message")).show(ctx, |ui| {
                ui.set_width(400.0);
                ui.heading(title);
                egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| ui.label(text));
                ui.add_space(8.0);
                close |= main_button(ui, tr("OK"));
            });
            if close || r.should_close() {
                self.message = None;
            }
        }
    }

    // ---- menus ----

    fn item(&mut self, ui: &mut egui::Ui, text: &str, c: Command) {
        self.item_on(ui, text, c, None);
    }

    fn item_on(&mut self, ui: &mut egui::Ui, text: &str, c: Command, on: Option<bool>) {
        let text = match on {
            Some(true) => format!("{}  {text}", icon::CHECK),
            Some(false) => format!("      {text}"),
            None => text.to_string(),
        };
        let mut b = egui::Button::new(text);
        if let Some(k) = key_text(c) {
            b = b.shortcut_text(k);
        }
        if ui.add_enabled(self.allowed(c), b).clicked() {
            ui.close();
            self.run(c);
        }
    }

    fn menu_bar(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().interact_size.y = 20.0;
        egui::MenuBar::new().ui(ui, |ui| {
            ui.spacing_mut().button_padding.y = 0.0;
            menu(ui, tr("File"), |ui| self.menu_file(ui));
            menu(ui, tr("Edit"), |ui| self.menu_edit(ui));
            menu(ui, tr("Image"), |ui| self.menu_image(ui));
            menu(ui, tr("Options"), |ui| self.menu_options(ui));
            menu(ui, tr("View"), |ui| self.menu_view(ui));
            menu(ui, tr("Help"), |ui| {
                ui.set_min_width(200.0);
                self.item(ui, tr("Keys and mouse"), Command::Help);
                self.item(ui, tr("Command line"), Command::CommandLine);
                ui.separator();
                self.item(ui, tr("Look for updates"), Command::Update);
                self.item(ui, tr("About Pixel Panel"), Command::About);
            });
            if let Some(v) = self.update_found().map(String::from) {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let text = RichText::new(tf("Version {} is here", &[&v])).color(Color32::WHITE);
                    if ui.add(egui::Button::new(text).fill(BLUE)).clicked() {
                        self.open_dialog(crate::update::NewVersion(v));
                    }
                });
            }
        });
    }

    fn recent(&mut self, ui: &mut egui::Ui, folders: bool) {
        let list = if folders { &self.conf.recent_folders } else { &self.conf.recent_files };
        let mut pick: Option<PathBuf> = None;
        for p in list {
            let text = p.display().to_string();
            // the end says more than the beginning
            let short: String = if text.chars().count() > 70 {
                "…".chars().chain(text.chars().skip(text.chars().count() - 69)).collect()
            } else {
                text
            };
            if ui.button(short).clicked() {
                pick = Some(p.clone());
                ui.close();
            }
        }
        ui.separator();
        if ui.button(tr("Clear the list")).clicked() {
            if folders {
                self.conf.recent_folders.clear()
            } else {
                self.conf.recent_files.clear()
            }
            ui.close();
        }
        if let Some(p) = pick {
            self.save_changes_then(move |app| app.open(&p));
        }
    }

    fn menu_file(&mut self, ui: &mut egui::Ui) {
        ui.set_min_width(290.0);
        self.item(ui, tr("Open …"), Command::Open);
        self.item(ui, tr("Reopen"), Command::Reopen);
        ui.add_enabled_ui(!self.conf.recent_files.is_empty(), |ui| {
            ui.menu_button(tr("Recent files"), |ui| self.recent(ui, false))
        });
        ui.add_enabled_ui(!self.conf.recent_folders.is_empty(), |ui| {
            ui.menu_button(tr("Recent folders"), |ui| self.recent(ui, true))
        });
        ui.separator();
        self.item(ui, tr("Thumbnails"), Command::Thumbs);
        self.item(ui, tr("Slideshow …"), Command::Slideshow);
        self.item(ui, tr("Slideshow with this list"), Command::SlideshowNow);
        self.item(ui, tr("Convert or rename many …"), Command::Batch);
        self.item(ui, tr("Search files …"), Command::Search);
        ui.separator();
        self.item(ui, tr("Rename …"), Command::Rename);
        self.item(ui, tr("Move to folder …"), Command::MoveTo);
        self.item(ui, tr("Copy to folder …"), Command::CopyTo);
        self.item(ui, tr("Delete"), Command::Delete);
        self.item(ui, tr("Show in folder"), Command::ShowInFolder);
        ui.separator();
        self.item(ui, tr("Save"), Command::Save);
        self.item(ui, tr("Save as …"), Command::SaveAs);
        self.item(ui, tr("Print …"), Command::Print);
        ui.menu_button(tr("Set as wallpaper"), |ui| {
            ui.set_min_width(220.0);
            self.item(ui, tr("Centred"), Command::Wall(WallpaperMode::Center));
            self.item(ui, tr("Tiled"), Command::Wall(WallpaperMode::Tile));
            self.item(ui, tr("Stretched"), Command::Wall(WallpaperMode::Stretch));
            self.item(ui, tr("Whole picture"), Command::Wall(WallpaperMode::Fit));
            self.item(ui, tr("Fill the screen"), Command::Wall(WallpaperMode::Fill));
            ui.separator();
            self.item(ui, tr("The one before"), Command::Wall(WallpaperMode::Previous));
        });
        ui.separator();
        self.item(ui, tr("Exit"), Command::Exit);
    }

    fn menu_edit(&mut self, ui: &mut egui::Ui) {
        ui.set_min_width(260.0);
        self.item(ui, tr("Undo"), Command::Undo);
        self.item(ui, tr("Redo"), Command::Redo);
        ui.separator();
        self.item(ui, tr("Select all"), Command::SelectAll);
        self.item(ui, tr("Selection by numbers …"), Command::CustomSelection);
        ui.add_enabled_ui(!self.frames.is_empty(), |ui| {
            ui.menu_button(tr("Largest selection with ratio"), |ui| {
                for &(w, h) in RATIOS {
                    self.item(ui, &format!("{w} : {h}"), Command::Ratio(w, h));
                }
            })
        });
        ui.separator();
        self.item(ui, tr("Crop to selection"), Command::Crop);
        self.item(ui, tr("Cut selection"), Command::Cut);
        self.item(ui, tr("Crop borders by itself"), Command::Trim);
        ui.separator();
        self.item(ui, tr("Insert text …"), Command::InsertText);
        self.item(ui, tr("Insert picture …"), Command::InsertPicture);
        ui.separator();
        self.item(ui, tr("Copy"), Command::Copy);
        self.item(ui, tr("Copy file name"), Command::CopyPath);
        self.item(ui, tr("Paste"), Command::Paste);
        self.item(ui, tr("Close picture"), Command::Clear);
    }

    fn menu_image(&mut self, ui: &mut egui::Ui) {
        ui.set_min_width(270.0);
        let open = !self.frames.is_empty() && !self.in_thumbs;
        self.item(ui, tr("Information …"), Command::Info);
        self.item(ui, tr("Histogram …"), Command::Histogram);
        ui.separator();
        self.item(ui, tr("New picture …"), Command::New);
        self.item(ui, tr("Join pictures …"), Command::Panorama);
        ui.separator();
        self.item(ui, tr("Rotate left"), Command::Left);
        self.item(ui, tr("Rotate right"), Command::Right);
        self.item(ui, tr("Rotate by angle …"), Command::Turn);
        self.item(ui, tr("Flip vertically"), Command::FlipV);
        self.item(ui, tr("Flip horizontally"), Command::FlipH);
        ui.separator();
        self.item(ui, tr("Resize …"), Command::Resize);
        self.item(ui, tr("Canvas size …"), Command::Canvas);
        self.item(ui, tr("Add frame …"), Command::Frame);
        ui.separator();
        self.item(ui, tr("Fewer colours …"), Command::Depth);
        self.item(ui, tr("Greyscale"), Command::Gray);
        ui.add_enabled_ui(open, |ui| {
            ui.menu_button(tr("Negative"), |ui| {
                self.item(ui, tr("All channels"), Command::Negative(None));
                self.item(ui, tr("Red"), Command::Negative(Some(0)));
                self.item(ui, tr("Green"), Command::Negative(Some(1)));
                self.item(ui, tr("Blue"), Command::Negative(Some(2)));
            });
            ui.menu_button(tr("Swap colours"), |ui| {
                for (t, s) in
                    [("RBG", [0, 2, 1]), ("BGR", [2, 1, 0]), ("BRG", [2, 0, 1]), ("GRB", [1, 0, 2]), ("GBR", [1, 2, 0])]
                {
                    self.item(ui, t, Command::Swap(s));
                }
            });
            ui.menu_button(tr("Show one channel"), |ui| {
                self.item(ui, tr("Red"), Command::Channel(0));
                self.item(ui, tr("Green"), Command::Channel(1));
                self.item(ui, tr("Blue"), Command::Channel(2));
                self.item(ui, tr("Transparency"), Command::Channel(3));
            });
        });
        self.item(ui, tr("Replace colour …"), Command::Replace);
        ui.separator();
        self.item(ui, tr("Adjust colours …"), Command::Colors);
        self.item(ui, tr("Adjust by itself"), Command::Auto);
        self.item(ui, tr("Sharpen"), Command::Sharpen);
        self.item(ui, tr("Remove red eyes in selection"), Command::RedEye);
        self.item(ui, tr("Effects …"), Command::Effects);
    }

    fn menu_options(&mut self, ui: &mut egui::Ui) {
        ui.set_min_width(260.0);
        self.item(ui, tr("Settings …"), Command::Settings);
        self.item(ui, tr("Open file types with Pixel Panel …"), Command::Types);
        self.item(ui, tr("Plugins …"), Command::Plugins);
        ui.menu_button(format!("{}  {}", icon::TRANSLATE, tr("Language")), |ui| {
            let now = self.conf.language();
            for (code, name) in crate::lang::available() {
                if ui.radio(now == code, name).clicked() {
                    crate::lang::set_language(&code);
                    self.conf.language_code = code;
                    ui.close();
                }
            }
        });
        ui.separator();
        self.item(ui, tr("Take a screenshot …"), Command::Capture);
        self.item(ui, tr("Show the bytes of the file …"), Command::Hex);
    }

    fn menu_view(&mut self, ui: &mut egui::Ui) {
        ui.set_min_width(280.0);
        self.item_on(ui, tr("Status bar"), Command::Status, Some(self.conf.status_bar));
        self.item_on(ui, tr("Toolbar"), Command::Toolbar, Some(self.conf.toolbar));
        self.item_on(ui, tr("Menu bar"), Command::Menu, Some(self.conf.menu_bar));
        ui.separator();
        for (f, name) in FITS {
            self.item_on(ui, tr(name), Command::Fit(*f), Some(self.conf.fit == *f));
        }
        ui.separator();
        self.item_on(ui, tr("Full screen"), Command::Fullscreen, Some(self.fullscreen));
        self.item(ui, tr("Zoom in"), Command::ZoomIn);
        self.item(ui, tr("Zoom out"), Command::ZoomOut);
        self.item(ui, tr("100 %"), Command::Original);
        self.item_on(ui, tr("Keep the zoom for the next picture"), Command::LockZoom, Some(self.conf.zoom_lock));
        self.item_on(ui, tr("Show transparency as squares"), Command::Checkers, Some(self.conf.checkers));
        ui.separator();
        self.item(ui, tr("Next file"), Command::Next);
        self.item(ui, tr("Previous file"), Command::Previous);
        self.item(ui, tr("First file"), Command::First);
        self.item(ui, tr("Last file"), Command::Last);
        self.item(ui, tr("Random file"), Command::Random);
        ui.menu_button(tr("Sort files by"), |ui| {
            for (s, name) in SORTS {
                self.item_on(ui, tr(name), Command::Sort(*s), Some(self.conf.sort == *s));
            }
            ui.separator();
            self.item_on(ui, tr("Descending"), Command::SortDown, Some(self.conf.sort_descending));
        });
        self.item_on(ui, tr("Browse by itself"), Command::AutoView, Some(self.slideshow.is_some()));
        ui.menu_button(tr("Pages and frames"), |ui| {
            ui.set_min_width(230.0);
            self.item(ui, tr("Next page"), Command::NextPage);
            self.item(ui, tr("Previous page"), Command::PreviousPage);
            self.item(ui, tr("First page"), Command::FirstPage);
            self.item(ui, tr("Last page"), Command::LastPage);
            ui.separator();
            self.item(ui, tr("Stop or go on with the animation"), Command::Play);
            self.item(ui, tr("Save all as single files …"), Command::Extract);
        });
        ui.separator();
        self.item(ui, tr("Refresh"), Command::Refresh);
        self.item(ui, tr("Minimize"), Command::Minimize);
    }

    pub fn canvas_menu(&mut self, ui: &mut egui::Ui) {
        ui.set_min_width(230.0);
        if self.selection.is_some() {
            self.item(ui, tr("Crop to selection"), Command::Crop);
            self.item(ui, tr("Cut selection"), Command::Cut);
        }
        self.item(ui, tr("Copy"), Command::Copy);
        self.item(ui, tr("Paste"), Command::Paste);
        ui.separator();
        self.item(ui, tr("Rotate left"), Command::Left);
        self.item(ui, tr("Rotate right"), Command::Right);
        self.item(ui, tr("Resize …"), Command::Resize);
        self.item(ui, tr("Adjust colours …"), Command::Colors);
        ui.separator();
        self.item(ui, tr("Full screen"), Command::Fullscreen);
        self.item(ui, tr("Information …"), Command::Info);
        self.item(ui, tr("Show in folder"), Command::ShowInFolder);
        self.item(ui, tr("Save as …"), Command::SaveAs);
    }

    // ---- bars ----

    fn tool(&mut self, ui: &mut egui::Ui, sign: &str, text: &str, c: Command) {
        let (n, text) = (self.conf.icon_size.clamp(12.0, 64.0), text.trim_end_matches(" …"));
        let b = egui::Button::new(RichText::new(sign).size(n))
            .frame_when_inactive(false)
            .min_size(vec2(n + 12.0, n + 14.0));
        let r = with_spoken_name(ui.add_enabled(self.allowed(c), b), text);
        let tip = key_text(c).map_or(text.to_string(), |k| format!("{text}  ({k})"));
        if r.on_hover_text(&tip).on_disabled_hover_text(&tip).clicked() {
            self.run(c);
        }
    }

    fn toolbar(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().button_padding = vec2(4.0, 2.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            self.tool(ui, icon::FOLDER_OPEN, tr("Open …"), Command::Open);
            self.tool(ui, icon::PRESENTATION, tr("Slideshow …"), Command::Slideshow);
            self.tool(ui, icon::FLOPPY_DISK, tr("Save as …"), Command::SaveAs);
            self.tool(ui, icon::PRINTER, tr("Print …"), Command::Print);
            self.tool(ui, icon::TRASH, tr("Delete file"), Command::Delete);
            self.tool(ui, icon::SCISSORS, tr("Cut selection"), Command::Cut);
            self.tool(ui, icon::COPY, tr("Copy"), Command::Copy);
            self.tool(ui, icon::CLIPBOARD_TEXT, tr("Paste"), Command::Paste);
            self.tool(ui, icon::ARROW_U_UP_LEFT, tr("Undo"), Command::Undo);
            self.tool(ui, icon::INFO, tr("Image information"), Command::Info);
            self.zoom_box(ui);
            self.tool(ui, icon::MAGNIFYING_GLASS_PLUS, tr("Zoom in"), Command::ZoomIn);
            self.tool(ui, icon::MAGNIFYING_GLASS_MINUS, tr("Zoom out"), Command::ZoomOut);
            self.tool(ui, icon::ARROW_LEFT, tr("Previous file of the folder or list"), Command::Previous);
            self.tool(ui, icon::ARROW_RIGHT, tr("Next file of the folder or list"), Command::Next);
            self.tool(ui, icon::ARROW_UP, tr("Previous page"), Command::PreviousPage);
            self.tool(ui, icon::ARROW_DOWN, tr("Next page"), Command::NextPage);
            self.tool(ui, icon::GEAR, tr("Properties/Settings"), Command::Settings);
            self.tool(ui, icon::QUESTION, tr("About Pixel Panel"), Command::About);
        });
    }

    fn zoom_box(&mut self, ui: &mut egui::Ui) {
        let open = !self.frames.is_empty() && !self.in_thumbs;
        ui.add_enabled_ui(open, |ui| {
            let now = if open { format!("{:.0} %", self.view.zoom * 100.0) } else { String::new() };
            ui.add_space(4.0);
            // a white field, so that it does not look like a button
            let v = ui.visuals_mut();
            for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.open] {
                w.weak_bg_fill = v.extreme_bg_color;
                w.bg_stroke = v.widgets.noninteractive.bg_stroke;
            }
            ui.spacing_mut().interact_size.y = 32.0;
            let r = egui::ComboBox::from_id_salt("zoom")
                .width(72.0)
                .selected_text(now)
                .height(500.0)
                .show_ui(ui, |ui| self.zoom_menu(ui));
            with_spoken_name(r.response, tr("Zoom"));
            ui.add_space(4.0);
        });
    }

    /// The entries of the zoom box: the percentages, then the ways to fit.
    fn zoom_menu(&mut self, ui: &mut egui::Ui) {
        ui.set_min_width(190.0);
        for z in ZOOMS {
            if ui.selectable_label((self.view.zoom * 100.0 - z).abs() < 0.5, format!("{z:.0} %")).clicked() {
                self.zoom_to(z / 100.0, None);
            }
        }
        ui.separator();
        for (f, name) in &FITS[..4] {
            if ui.selectable_label(self.view.fit == Some(*f), tr(name)).clicked() {
                self.run(Command::Fit(*f));
            }
        }
    }

    fn status(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            let parts = self.status_parts();
            for (i, t) in parts.iter().enumerate() {
                if i > 0 {
                    ui.separator();
                }
                ui.label(t);
            }
            let (Some(i), false) = (self.image(), self.in_thumbs) else { return };
            let right = self.selection_text(i);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add(egui::Label::new(right).truncate());
            });
        });
    }

    /// The texts at the left of the status bar: the folder list, or the picture shown.
    fn status_parts(&self) -> Vec<String> {
        if self.in_thumbs {
            self.thumbs.status()
        } else if let (Some(d), Some(i)) = (&self.doc, self.image()) {
            let (page, pages) = self.page_and_count();
            let a = FileFacts::of_doc(d, self.position, self.files.len().max(1), 0);
            let mut p = vec![format!("{} × {} × {} BPP", i.width(), i.height(), d.bpp)];
            p.push(fill_pattern("$X", &a));
            if pages > 1 {
                p.push(tf("Page {}", &[&format!("{}/{pages}", page + 1)]));
            }
            p.push(format!("{:.0} %", self.view.zoom * 100.0));
            if d.bytes > 0 {
                p.push(format!("{} / {}", crate::batch::file_size(d.bytes), crate::batch::file_size(i.len() as u64)));
                p.push(fill_pattern(&format!("$T({})", tr("%Y-%m-%d %H:%M")), &a));
            }
            if self.dirty {
                p.push(tr("changed").into());
            }
            p
        } else {
            vec![tr("No file is open (menu File, Open)").into()]
        }
    }

    /// The text at the right of the status bar: the selection, or the pixel under the pointer.
    fn selection_text(&self, i: &image::RgbaImage) -> String {
        match (self.selection, self.view.hover) {
            (Some([x, y, w, h]), _) => {
                let ratio = w as f32 / h.max(1) as f32;
                tf("Selection {}", &[&format!("{x}, {y};  {w} × {h};  {ratio:.3}")])
            }
            (_, Some([x, y])) => i.get_pixel_checked(x, y).map_or(String::new(), |p| {
                let [r, g, b, _] = p.0;
                format!("{x}, {y}   RGB {r}, {g}, {b}   #{r:02X}{g:02X}{b:02X}")
            }),
            _ => String::new(),
        }
    }

    /// The line about the picture in full screen and in the slideshow.
    fn draw_fullscreen_text(&self, ui: &egui::Ui) {
        let Some(d) = self.doc.as_ref().filter(|_| self.fullscreen) else { return };
        let pattern = match &self.slideshow {
            Some(_) if !self.conf.slideshow.show_text => return,
            Some(_) => &self.conf.slideshow_text,
            None => &self.conf.fullscreen_text,
        };
        let mut text = fill_pattern(pattern, &FileFacts::of_doc(d, self.position, self.files.len().max(1), 0));
        if self.slideshow.as_ref().is_some_and(|s| s.paused) {
            text = format!("{}  {text}", icon::PAUSE);
        }
        let at = self.view.area.left_top() + vec2(12.0, 10.0);
        let font = FontId::proportional(15.0);
        // readable on bright and dark pictures
        for d in [vec2(1.0, 1.0), vec2(-1.0, -1.0), vec2(1.0, -1.0), vec2(-1.0, 1.0)] {
            ui.painter().text(at + d, Align2::LEFT_TOP, &text, font.clone(), Color32::from_black_alpha(200));
        }
        ui.painter().text(at, Align2::LEFT_TOP, &text, font, Color32::from_rgb(120, 230, 120));
    }
}

/// All effects: those of the program and those of plugins, with the range of their strength.
pub fn effects() -> Vec<(String, ops::Op, i32, i32)> {
    let own = ops::EFFECTS
        .iter()
        .map(|&(e, name, low, high, usual)| (tr(name).to_string(), ops::Op::Effect(e, usual), low, high));
    let more = plugin::effects().into_iter().map(|n| (tr_any(&n), ops::Op::Plugin(n, 50), 1, 100));
    own.chain(more).collect()
}

/// A short name for a list.
pub fn file_name(p: &Path) -> String {
    p.file_name().unwrap_or(p.as_os_str()).to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_key_does_two_things() {
        for (i, a) in KEYS.iter().enumerate() {
            assert!(!KEYS[i + 1..].iter().any(|b| (a.0, a.1) == (b.0, b.1)), "{a:?}");
        }
        assert_eq!(command(Key::Y, Modifiers::CTRL | Modifiers::SHIFT, false), Some(Command::Trim));
        assert_eq!(command(Key::Y, Modifiers::NONE, false), None);
    }
}
