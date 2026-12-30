//! The window around the picture: menus, toolbar, status bar.
use crate::batch::{FileFacts, fill_pattern, fill_text};
use crate::conf::{Conf, Fit, Look, Sort};
use crate::dialogs::Dialog;
use crate::img::JpegTurn;
use crate::keys::label;
use crate::lang::{mark, tf, tr, tr_any};
use crate::sys::WallpaperMode;
use crate::{App, Command, ops, plugin};
use eframe::egui::{
    self, Align, Align2, Color32, FocusDirection, FontId, Id, Key, LayerId, Layout, Modifiers, Order, RichText, Vec2,
    pos2, vec2,
};
use rust_bausteine::look::{self, icon, step};
use std::path::{Path, PathBuf};
use std::time::Duration;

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

pub fn style(ctx: &egui::Context, conf: &Conf) {
    look::set_up(ctx, look::Density::Compact);
    choose_look(ctx, conf.look);
}

pub fn choose_look(ctx: &egui::Context, look: Look) {
    ctx.set_theme(match look {
        Look::System => egui::ThemePreference::System,
        Look::Light => egui::ThemePreference::Light,
        Look::Dark => egui::ThemePreference::Dark,
    });
}

/// The button Enter presses. It takes the focus whenever nothing else has it, so what Enter does can be seen.
pub fn main_button(ui: &mut egui::Ui, text: &str) -> bool {
    let response = look::main_button(ui, text);
    let (ctx, layer) = (ui.ctx(), ui.layer_id());
    let free = ctx.memory(|memory| memory.focused().is_none() && memory.allows_interaction(layer));
    if !free || ctx.any_popup_open() {
        return response.clicked();
    }
    response.request_focus();
    // Enter in a field of one line gives up its focus; taken out, it does not also close the message this may lead to
    response.clicked() || ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Enter))
}

/// The keyboard stays in a window: Tab goes round in it, and an arrow key does not lead out. `last` had the focus before.
fn keep_focus_inside(ctx: &egui::Context, layer: LayerId, last: &mut Option<Id>) {
    // a message or a job stands in front of it
    if !ctx.memory(|memory| memory.allows_interaction(layer)) {
        return;
    }
    let inside: Vec<Id> = ctx.viewport(|viewport| {
        let widgets = viewport.prev_pass.widgets.get_layer(layer);
        widgets.filter(|widget| widget.enabled && widget.sense.is_focusable()).map(|widget| widget.id).collect()
    });
    let (Some(&first), Some(&end), false) = (inside.first(), inside.last(), egui::Popup::is_any_open(ctx)) else {
        return;
    };
    let tab = |modifiers| ctx.input(|input| input.key_pressed(Key::Tab) && input.modifiers == modifiers);
    let (next, previous) = (tab(Modifiers::NONE), tab(Modifiers::SHIFT));
    ctx.memory_mut(|memory| {
        if memory.focused().is_some_and(|id| !inside.contains(&id)) {
            match last.filter(|id| inside.contains(id)) {
                Some(id) => memory.request_focus(id),
                None => memory.stop_text_input(),
            }
        }
        let now = memory.focused();
        if next && now.is_none_or(|id| id == end) {
            memory.stop_text_input();
            // as if it was the first one behind the last
            memory.interested_in_focus(first, layer);
        } else if previous && now.is_none_or(|id| id == first) {
            memory.request_focus(end);
            memory.move_focus(FocusDirection::None);
        }
        *last = memory.focused();
    });
}

pub fn dialog_id(dialog: &dyn Dialog) -> Id {
    Id::unique(("dialog", dialog.title()))
}

/// The width of a small window in the middle, less when the program has less.
fn message_width(ctx: &egui::Context, usual: f32) -> f32 {
    usual.min(ctx.content_rect().width() - 2.0 * (look::sizes(ctx).dialog + step::S))
}

/// egui does not scroll to what Tab has just reached. To be called at the end of what scrolls.
fn scroll_to_focus(ui: &egui::Ui) {
    let ctx = ui.ctx();
    let (id, moved) = ctx.memory(|memory| (memory.focused(), memory.focused_via() != Some(FocusDirection::None)));
    if let Some(id) = id.filter(|id| moved && ctx.viewport(|viewport| viewport.this_pass.widgets.contains(*id)))
        && let Some(response) = ctx.read_response(id)
        && response.layer_id == ui.layer_id()
        && response.gained_focus()
    {
        ui.scroll_to_rect(response.rect, None);
    }
}

pub fn button(ui: &mut egui::Ui, text: &str) -> bool {
    look::button(ui, text).clicked()
}

/// Text that stands out: it is as dark as it gets already, so the letters are bolder.
pub fn bold(text: impl Into<String>) -> egui::RichText {
    egui::RichText::new(text).font(look::bold(look::Density::Compact.sizes().text))
}

/// A button that shows a colour, with a line around it: white is not to be seen on white otherwise.
pub fn color_field(ui: &mut egui::Ui, name: &str, add: impl FnOnce(&mut egui::Ui) -> egui::Response) -> egui::Response {
    ui.scope(|ui| {
        // egui paints the line with the fill
        let inactive = &mut ui.visuals_mut().widgets.inactive;
        inactive.bg_fill = inactive.bg_stroke.color;
        with_spoken_name(add(ui), name)
    })
    .inner
}

/// Gives a field a name for programs that read the screen aloud.
pub fn with_spoken_name(response: egui::Response, name: &str) -> egui::Response {
    response.ctx.accesskit_node_builder(response.id, |node| node.set_label(name));
    response
}

/// A framed button that is only a sign; `name` is its tooltip, and what programs that read the screen say.
pub fn sign_button(ui: &mut egui::Ui, on: bool, sign: &str, name: &str) -> bool {
    with_spoken_name(ui.add_enabled(on, egui::Button::new(sign)), name).on_hover_text(name).clicked()
}

/// A menu of the menu bar, also for programs that read the screen aloud.
fn menu(ui: &mut egui::Ui, name: &str, content: impl FnOnce(&mut egui::Ui)) {
    let response = look::menu_button(ui, name, content).response;
    response.ctx.accesskit_node_builder(response.id, |node| node.set_role(egui::accesskit::Role::MenuItem));
}

/// What the zoom box offers.
const ZOOMS: &[f32] = &[10.0, 25.0, 33.0, 50.0, 66.0, 75.0, 100.0, 125.0, 150.0, 200.0, 300.0, 500.0];

pub const FITS: &[(Fit, &str)] = &[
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
        if self.message.is_some() {
            keep_focus_inside(ui.ctx(), LayerId::new(Order::Foreground, Id::unique("message")), &mut self.last_focus);
        } else if let Some(dialog) = &self.dialog {
            keep_focus_inside(ui.ctx(), LayerId::new(Order::Middle, dialog_id(&**dialog)), &mut self.last_focus);
        }
        if !self.fullscreen {
            self.bars(ui);
        }
        if self.player.is_some() && !self.in_thumbs && !self.fullscreen {
            egui::Panel::bottom("media").show(ui, |ui| self.media_bar(ui));
        }
        if self.in_thumbs {
            self.thumbs_ui(ui);
        } else {
            if !self.fullscreen {
                self.page_bar(ui);
            }
            egui::CentralPanel::no_frame().show(ui, |ui| {
                self.canvas(ui);
                self.draw_fullscreen_text(ui);
            });
        }
        self.overlays();
    }

    /// The menu, toolbar, paint bar and status bar around the picture.
    fn bars(&mut self, ui: &mut egui::Ui) {
        if self.conf.menu_bar {
            let frame =
                egui::Frame::side_top_panel(ui.style()).inner_margin(egui::Margin::symmetric(step::XS as i8, 0));
            egui::Panel::top("menu").frame(frame).show(ui, |ui| self.menu_bar(ui));
        }
        if self.conf.toolbar {
            let frame = egui::Frame::side_top_panel(ui.style()).inner_margin(egui::Margin::same(step::XS as i8));
            egui::Panel::top("toolbar").frame(frame).show(ui, |ui| self.toolbar(ui));
        }
        if self.paint.is_some() && !self.in_thumbs {
            egui::Panel::top("paint").show(ui, |ui| self.paint_bar(ui));
        }
        if self.conf.status_bar {
            egui::Panel::bottom("status").show(ui, |ui| self.status(ui));
        }
    }

    fn overlays(&mut self) {
        let ctx = self.ctx.clone();
        self.job_overlay(&ctx);
        self.dialog_window(&ctx);
        self.message_box(&ctx);
        self.update_window(&ctx);
        if ctx.input(|input| !input.raw.hovered_files.is_empty()) {
            let area = ctx.content_rect();
            let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("drop")));
            // look: a shade over the whole window
            painter.rect_filled(area, 0.0, Color32::from_black_alpha(150));
            // look: on that shade
            painter.text(
                area.center(),
                Align2::CENTER_CENTER,
                tr("Drop to open"),
                FontId::proportional(24.0),
                Color32::WHITE,
            );
        }
    }

    /// A job that takes a while shows its progress, with a button to cancel when it can.
    fn job_overlay(&mut self, ctx: &egui::Context) {
        if let Some(job) = self.job.as_ref().filter(|job| job.since.elapsed() > Duration::from_millis(250)) {
            let mut stop = false;
            egui::Modal::new(egui::Id::unique("job")).frame(look::dialog_frame(ctx)).show(ctx, |ui| {
                ui.set_width(message_width(ctx, 300.0));
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(&job.title);
                });
                if let Some((progress, total)) = &job.progress {
                    let done = progress.done.load(std::sync::atomic::Ordering::Relaxed);
                    ui.add(
                        egui::ProgressBar::new(done as f32 / (*total).max(1) as f32).text(format!("{done} / {total}")),
                    );
                    stop = button(ui, tr("Cancel"));
                }
            });
            if let (true, Some((progress, _))) = (stop, &job.progress) {
                progress.stop.store(true, std::sync::atomic::Ordering::Relaxed);
            }
            ctx.request_repaint_after(Duration::from_millis(50));
        } else if self.job.is_some() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }

    /// The open dialog, in a window of its own; it closes when it says so, or with Escape. Its buttons stay in sight
    /// while the rest scrolls.
    fn dialog_window(&mut self, ctx: &egui::Context) {
        if let Some(mut dialog) = self.dialog.take() {
            let mut open = true;
            let mut stay = true;
            let title = dialog.title();
            let place = ctx.content_rect();
            let (pivot, position) = Self::dialog_spot(dialog.at_side(), place);
            let max_size = vec2((place.width() - 40.0).max(200.0), (place.height() - 90.0).max(120.0));
            egui::Window::new(RichText::new(&title).font(look::bold(16.0))) // look: beside the cross
                .frame(egui::Frame::window(&ctx.global_style()).inner_margin(step::M))
                .id(dialog_id(&*dialog))
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .pivot(pivot)
                .default_pos(position)
                .default_height(max_size.y)
                .show(ctx, |ui| {
                    ui.set_width(dialog.width().min(max_size.x));
                    // as high as they were in the last frame: they take a second line in a narrow window
                    let row = ui.scope_id().with("buttons");
                    let height = ui.data(|data| data.get_temp(row)).unwrap_or(look::sizes(ctx).height + step::L);
                    egui::ScrollArea::vertical().max_height(max_size.y - height).show(ui, |ui| {
                        dialog.show(self, ui);
                        scroll_to_focus(ui);
                    });
                    let buttons = ui.scope(|ui| {
                        ui.add_space(step::S);
                        ui.horizontal_wrapped(|ui| stay = dialog.buttons(self, ui));
                    });
                    let height = buttons.response.rect.height() + ui.spacing().item_spacing.y;
                    ui.data_mut(|data| data.insert_temp(row, height));
                });
            let escape_pressed =
                self.message.is_none() && ctx.input(|input| input.key_pressed(Key::Escape)) && !ctx.any_popup_open();
            if !stay || !open || escape_pressed {
                dialog.closed(self);
                // a dialog may have opened the next one
                if self.dialog.is_none() {
                    self.preview = None;
                }
            } else if self.dialog.is_none() {
                self.dialog = Some(dialog);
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

    /// The message of an error or of a finished job.
    fn message_box(&mut self, ctx: &egui::Context) {
        if let Some((title, text)) = self.message.clone() {
            let mut close = false;
            let height = (ctx.content_rect().height() - 150.0).clamp(60.0, 300.0);
            let response =
                egui::Modal::new(egui::Id::unique("message")).frame(look::dialog_frame(ctx)).show(ctx, |ui| {
                    ui.set_width(message_width(ctx, 400.0));
                    ui.heading(title);
                    egui::ScrollArea::vertical().max_height(height).show(ui, |ui| ui.label(text));
                    look::buttons(ui, |ui| close = main_button(ui, tr("OK")));
                });
            if close || response.should_close() {
                self.message = None;
            }
        }
    }

    // ---- menus ----

    /// A command under the name it has in the list of the keys.
    pub fn entry(&mut self, ui: &mut egui::Ui, command: Command) {
        self.item(ui, label(command), command);
    }

    /// The same with a check mark while `on`.
    fn switch(&mut self, ui: &mut egui::Ui, command: Command, on: bool) {
        self.item_on(ui, label(command), command, Some(on));
    }

    fn item(&mut self, ui: &mut egui::Ui, text: &str, command: Command) {
        self.item_on(ui, text, command, None);
    }

    fn item_on(&mut self, ui: &mut egui::Ui, text: &str, command: Command, on: Option<bool>) {
        let shortcut = self.conf.keys.text(command);
        let one_of_several = matches!(command, Command::Fit(_) | Command::Sort(_));
        let entry = |ui: &mut egui::Ui| match on {
            Some(on) if one_of_several => look::menu_radio(ui, on, text, &shortcut.unwrap_or_default()),
            Some(mut on) => look::menu_check(ui, &mut on, text, &shortcut.unwrap_or_default()),
            None => {
                let button = egui::Button::new(text);
                ui.add(if let Some(shortcut) = shortcut { button.shortcut_text(shortcut) } else { button })
            }
        };
        if with_spoken_name(ui.add_enabled_ui(self.allowed(command), entry).inner, text).clicked() {
            ui.close();
            self.run(command);
        }
    }

    /// The menus take a second line in a narrow window: every one of them has to be in reach.
    fn menu_bar(&mut self, ui: &mut egui::Ui) {
        look::menu_bar(ui, |ui| ui.horizontal_wrapped(|ui| self.menus(ui)));
    }

    fn menus(&mut self, ui: &mut egui::Ui) {
        menu(ui, tr("File"), |ui| self.menu_file(ui));
        menu(ui, tr("Edit"), |ui| self.menu_edit(ui));
        menu(ui, tr("Image"), |ui| self.menu_image(ui));
        menu(ui, tr("Options"), |ui| self.menu_options(ui));
        menu(ui, tr("View"), |ui| self.menu_view(ui));
        menu(ui, tr("Help"), |ui| self.menu_help(ui));
        // as wide as it was in the last frame: it must not stand on the menus
        let id = ui.scope_id().with("update");
        let width: f32 = ui.data(|data| data.get_temp(id)).unwrap_or_default();
        if ui.available_size_before_wrap().x < width {
            ui.end_row();
        }
        let button = ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            self.update.button(ui, &self.conf.update);
            ui.min_rect().width()
        });
        ui.data_mut(|data| data.insert_temp(id, button.inner));
    }

    fn menu_help(&mut self, ui: &mut egui::Ui) {
        ui.set_min_width(200.0);
        self.entry(ui, Command::Help);
        self.entry(ui, Command::CommandLine);
        ui.separator();
        self.entry(ui, Command::Update);
        self.entry(ui, Command::WhatsNew);
        self.entry(ui, Command::About);
    }

    fn recent(&mut self, ui: &mut egui::Ui, folders: bool) {
        let list = if folders { &self.conf.recent_folders } else { &self.conf.recent_files };
        let mut pick: Option<PathBuf> = None;
        for path in list {
            let text = path.display().to_string();
            // the end says more than the beginning
            let short: String = if text.chars().count() > 70 {
                "…".chars().chain(text.chars().skip(text.chars().count() - 69)).collect()
            } else {
                text
            };
            if ui.button(short).clicked() {
                pick = Some(path.clone());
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
        if let Some(path) = pick {
            self.save_changes_then(move |app| app.open(&path));
        }
    }

    fn menu_file(&mut self, ui: &mut egui::Ui) {
        ui.set_min_width(290.0);
        self.entry(ui, Command::Open);
        self.entry(ui, Command::Reopen);
        ui.add_enabled_ui(!self.conf.recent_files.is_empty(), |ui| {
            look::menu_button(ui, tr("Recent files"), |ui| self.recent(ui, false))
        });
        ui.add_enabled_ui(!self.conf.recent_folders.is_empty(), |ui| {
            look::menu_button(ui, tr("Recent folders"), |ui| self.recent(ui, true))
        });
        ui.separator();
        self.entry(ui, Command::Thumbs);
        self.entry(ui, Command::Slideshow);
        self.entry(ui, Command::SlideshowNow);
        self.entry(ui, Command::Batch);
        self.entry(ui, Command::Search);
        self.entry(ui, Command::Scan);
        ui.separator();
        self.entry(ui, Command::Rename);
        self.entry(ui, Command::MoveTo);
        self.entry(ui, Command::CopyTo);
        self.entry(ui, Command::Delete);
        self.entry(ui, Command::ShowInFolder);
        ui.separator();
        self.entry(ui, Command::Save);
        self.entry(ui, Command::SaveAs);
        self.entry(ui, Command::Print);
        look::menu_button(ui, tr("Set as wallpaper"), |ui| {
            ui.set_min_width(220.0);
            self.entry(ui, Command::Wall(WallpaperMode::Center));
            self.entry(ui, Command::Wall(WallpaperMode::Tile));
            self.entry(ui, Command::Wall(WallpaperMode::Stretch));
            self.entry(ui, Command::Wall(WallpaperMode::Fit));
            self.entry(ui, Command::Wall(WallpaperMode::Fill));
            ui.separator();
            self.entry(ui, Command::Wall(WallpaperMode::Previous));
        });
        ui.separator();
        self.entry(ui, Command::Exit);
    }

    fn menu_edit(&mut self, ui: &mut egui::Ui) {
        ui.set_min_width(260.0);
        self.entry(ui, Command::Undo);
        self.entry(ui, Command::Redo);
        ui.separator();
        self.entry(ui, Command::SelectAll);
        self.entry(ui, Command::CustomSelection);
        ui.add_enabled_ui(!self.frames.is_empty(), |ui| {
            look::menu_button(ui, tr("Largest selection with ratio"), |ui| {
                for &(width, height) in RATIOS {
                    self.item(ui, &format!("{width} : {height}"), Command::Ratio(width, height));
                }
            })
        });
        ui.separator();
        self.entry(ui, Command::Crop);
        self.entry(ui, Command::Cut);
        self.entry(ui, Command::Trim);
        ui.separator();
        self.entry(ui, Command::InsertText);
        self.entry(ui, Command::InsertPicture);
        self.switch(ui, Command::Paint, self.paint.is_some());
        ui.separator();
        self.entry(ui, Command::Copy);
        self.entry(ui, Command::CopyPath);
        self.entry(ui, Command::Paste);
        self.entry(ui, Command::Clear);
    }

    fn menu_image(&mut self, ui: &mut egui::Ui) {
        ui.set_min_width(270.0);
        let open = !self.frames.is_empty() && !self.in_thumbs;
        self.entry(ui, Command::Info);
        self.entry(ui, Command::Histogram);
        ui.separator();
        self.entry(ui, Command::New);
        self.entry(ui, Command::Panorama);
        ui.separator();
        self.entry(ui, Command::Left);
        self.entry(ui, Command::Right);
        self.entry(ui, Command::Turn);
        self.entry(ui, Command::FlipV);
        self.entry(ui, Command::FlipH);
        look::menu_button(ui, tr("Turn the JPG file without loss"), |ui| {
            ui.set_min_width(220.0);
            self.entry(ui, Command::Lossless(JpegTurn::Left));
            self.entry(ui, Command::Lossless(JpegTurn::Right));
            self.entry(ui, Command::Lossless(JpegTurn::Half));
            self.entry(ui, Command::Lossless(JpegTurn::FlipV));
            self.entry(ui, Command::Lossless(JpegTurn::FlipH));
        });
        ui.separator();
        self.entry(ui, Command::Resize);
        self.entry(ui, Command::Canvas);
        self.entry(ui, Command::Frame);
        ui.separator();
        self.entry(ui, Command::Depth);
        self.entry(ui, Command::Gray);
        ui.add_enabled_ui(open, |ui| {
            look::menu_button(ui, tr("Negative"), |ui| {
                self.item(ui, tr("All channels"), Command::Negative(None));
                self.item(ui, tr("Red"), Command::Negative(Some(0)));
                self.item(ui, tr("Green"), Command::Negative(Some(1)));
                self.item(ui, tr("Blue"), Command::Negative(Some(2)));
            });
            look::menu_button(ui, tr("Swap colours"), |ui| {
                for (name, order) in
                    [("RBG", [0, 2, 1]), ("BGR", [2, 1, 0]), ("BRG", [2, 0, 1]), ("GRB", [1, 0, 2]), ("GBR", [1, 2, 0])]
                {
                    self.item(ui, name, Command::Swap(order));
                }
            });
            look::menu_button(ui, tr("Show one channel"), |ui| {
                self.item(ui, tr("Red"), Command::Channel(0));
                self.item(ui, tr("Green"), Command::Channel(1));
                self.item(ui, tr("Blue"), Command::Channel(2));
                self.item(ui, tr("Transparency"), Command::Channel(3));
            });
        });
        self.entry(ui, Command::Replace);
        ui.separator();
        self.entry(ui, Command::Colors);
        self.entry(ui, Command::Auto);
        self.entry(ui, Command::Sharpen);
        self.entry(ui, Command::RedEye);
        self.entry(ui, Command::Effects);
    }

    fn menu_options(&mut self, ui: &mut egui::Ui) {
        ui.set_min_width(260.0);
        self.entry(ui, Command::Settings);
        self.entry(ui, Command::Types);
        self.entry(ui, Command::Plugins);
        look::menu_button(ui, format!("{}  {}", icon::TRANSLATE, tr("Language")), |ui| {
            let now = self.conf.language();
            for (code, name) in crate::lang::available() {
                if look::menu_radio(ui, now == code, &name, "").clicked() {
                    crate::lang::set_language(&code);
                    self.conf.language_code = code;
                    ui.close();
                }
            }
        });
        ui.separator();
        self.entry(ui, Command::Capture);
        self.entry(ui, Command::Ocr);
        self.entry(ui, Command::Hex);
    }

    fn menu_view(&mut self, ui: &mut egui::Ui) {
        ui.set_min_width(280.0);
        self.switch(ui, Command::Status, self.conf.status_bar);
        self.switch(ui, Command::Toolbar, self.conf.toolbar);
        self.switch(ui, Command::Menu, self.conf.menu_bar);
        self.switch(ui, Command::PageBar, self.conf.page_bar);
        ui.separator();
        for (fit, _) in FITS {
            self.switch(ui, Command::Fit(*fit), self.conf.fit == *fit);
        }
        ui.separator();
        self.switch(ui, Command::Fullscreen, self.fullscreen);
        self.entry(ui, Command::ZoomIn);
        self.entry(ui, Command::ZoomOut);
        self.entry(ui, Command::Original);
        self.switch(ui, Command::LockZoom, self.conf.zoom_lock);
        self.switch(ui, Command::Checkers, self.conf.checkers);
        ui.separator();
        self.entry(ui, Command::Next);
        self.entry(ui, Command::Previous);
        self.entry(ui, Command::First);
        self.entry(ui, Command::Last);
        self.entry(ui, Command::Random);
        look::menu_button(ui, tr("Sort files by"), |ui| {
            for (sort, name) in SORTS {
                self.item_on(ui, tr(name), Command::Sort(*sort), Some(self.conf.sort == *sort));
            }
            ui.separator();
            self.item_on(ui, tr("Descending"), Command::SortDown, Some(self.conf.sort_descending));
        });
        self.switch(ui, Command::AutoView, self.slideshow.is_some());
        look::menu_button(ui, tr("Pages and frames"), |ui| {
            ui.set_min_width(230.0);
            self.entry(ui, Command::NextPage);
            self.entry(ui, Command::PreviousPage);
            self.entry(ui, Command::FirstPage);
            self.entry(ui, Command::LastPage);
            ui.separator();
            self.entry(ui, Command::Play);
            self.entry(ui, Command::Extract);
        });
        ui.separator();
        self.entry(ui, Command::Refresh);
        self.entry(ui, Command::Minimize);
    }

    pub fn canvas_menu(&mut self, ui: &mut egui::Ui) {
        ui.set_min_width(230.0);
        if self.selection.is_some() {
            self.entry(ui, Command::Crop);
            self.entry(ui, Command::Cut);
        }
        self.entry(ui, Command::Copy);
        self.entry(ui, Command::Paste);
        ui.separator();
        self.entry(ui, Command::Left);
        self.entry(ui, Command::Right);
        self.entry(ui, Command::Resize);
        self.entry(ui, Command::Colors);
        ui.separator();
        self.entry(ui, Command::Fullscreen);
        self.entry(ui, Command::Info);
        self.entry(ui, Command::ShowInFolder);
        self.entry(ui, Command::SaveAs);
    }

    // ---- bars ----

    fn icon_size(&self) -> f32 {
        self.conf.icon_size.clamp(12.0, 64.0)
    }

    fn tool_size(&self) -> Vec2 {
        Vec2::splat(self.icon_size()) + vec2(12.0, 14.0)
    }

    fn tool(&mut self, ui: &mut egui::Ui, sign: &str, text: &str, command: Command) {
        let text = text.trim_end_matches(" …");
        let tool_button = egui::Button::new(RichText::new(sign).size(self.icon_size()))
            .frame_when_inactive(false)
            .min_size(self.tool_size());
        let response = with_spoken_name(ui.add_enabled(self.allowed(command), tool_button), text);
        let tip = self.conf.keys.text(command).map_or(text.to_string(), |shortcut| format!("{text}  ({shortcut})"));
        if response.on_hover_text(&tip).on_disabled_hover_text(&tip).clicked() {
            self.run(command);
        }
    }

    /// The toolbar takes more lines in a narrow window, but in a low one the picture needs the room: there it scrolls.
    fn toolbar(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().button_padding = Vec2::splat(step::XS);
        if ui.ctx().content_rect().height() >= 300.0 {
            ui.horizontal_wrapped(|ui| self.tools(ui));
        } else {
            egui::ScrollArea::horizontal().show(ui, |ui| ui.horizontal(|ui| self.tools(ui)));
        }
    }

    fn tools(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing.x = 0.0; // look: the signs bring their own room
        self.tool(ui, icon::FOLDER_OPEN, tr("Open …"), Command::Open);
        self.tool(ui, icon::SQUARES_FOUR, tr("Thumbnails"), Command::Thumbs);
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
    }

    fn zoom_box(&mut self, ui: &mut egui::Ui) {
        let open = !self.frames.is_empty() && !self.in_thumbs;
        let now = if open { format!("{:.0} %", self.view.zoom * 100.0) } else { String::new() };
        const WIDTH: f32 = 72.0;
        // unlike a button it would not go to the next line by itself
        if ui.available_size_before_wrap().x < WIDTH + 2.0 * step::XS {
            ui.end_row();
            // as high as the buttons that follow, or it would stand above their middle
            ui.allocate_space(vec2(0.0, self.tool_size().y));
        }
        ui.add_space(step::XS);
        let combo = ui.add_enabled_ui(open, |ui| {
            egui::ComboBox::from_id_salt("zoom")
                .width(WIDTH)
                .selected_text(now)
                .height(500.0)
                .show_ui(ui, |ui| self.zoom_menu(ui))
        });
        with_spoken_name(combo.inner.response, tr("Zoom"));
        ui.add_space(step::XS);
    }

    /// The entries of the zoom box: the percentages, then the ways to fit.
    fn zoom_menu(&mut self, ui: &mut egui::Ui) {
        ui.set_min_width(190.0);
        for percent in ZOOMS {
            if ui.selectable_label((self.view.zoom * 100.0 - percent).abs() < 0.5, format!("{percent:.0} %")).clicked()
            {
                self.zoom_to(percent / 100.0, None);
            }
        }
        ui.separator();
        for (fit, name) in &FITS[..4] {
            if ui.selectable_label(self.view.fit == Some(*fit), tr(name)).clicked() {
                self.run(Command::Fit(*fit));
            }
        }
    }

    fn status(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = step::XS;
            let parts = self.status_parts();
            for (index, part) in parts.iter().enumerate() {
                if index > 0 {
                    ui.separator();
                }
                ui.add(egui::Label::new(part).truncate());
            }
            let (Some(picture), false) = (self.image(), self.in_thumbs) else { return };
            let right = self.selection_text(picture);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add(egui::Label::new(right).truncate());
            });
        });
    }

    /// Which file of the list is shown, such as 3/12.
    pub fn place(&self) -> String {
        format!("{}/{}", self.position + 1, self.files.len().max(1))
    }

    /// The texts at the left of the status bar: the folder list, or the picture shown.
    fn status_parts(&self) -> Vec<String> {
        if let Some(path) = self.slow_load() {
            vec![tf("Loading {} …", &[&file_name(path)])]
        } else if self.in_thumbs {
            self.thumbs.status()
        } else if let (Some(doc), Some(picture)) = (&self.doc, self.image()) {
            let (page, pages) = self.page_and_count();
            let facts = FileFacts::of_doc(doc, self.position, self.files.len().max(1), 0);
            let mut parts = vec![format!("{} × {} × {} BPP", picture.width(), picture.height(), doc.bpp)];
            parts.push(fill_pattern("$X", &facts));
            if pages > 1 {
                parts.push(tf("Page {}", &[&format!("{}/{pages}", page + 1)]));
            }
            parts.push(format!("{:.0} %", self.view.zoom * 100.0));
            if doc.bytes > 0 {
                parts.push(format!(
                    "{} / {}",
                    crate::batch::file_size(doc.bytes),
                    crate::batch::file_size(picture.len() as u64)
                ));
                parts.push(fill_pattern(&format!("$T({})", tr("%Y-%m-%d %H:%M")), &facts));
            }
            if self.dirty {
                parts.push(tr("changed").into());
            }
            parts
        } else if let Some(player) = &self.player {
            vec![file_name(&player.path), self.place(), crate::batch::file_size(player.bytes)]
        } else if self.loading() {
            // a quick load shows a blank line of text; "No file is open" would only flicker
            vec![" ".into()]
        } else if let Some((path, _)) = self.failed() {
            vec![file_name(path), self.place()]
        } else {
            vec![tr("No file is open (menu File, Open)").into()]
        }
    }

    /// The text at the right of the status bar: the selection, or the pixel under the pointer.
    fn selection_text(&self, picture: &image::RgbaImage) -> String {
        match (self.selection, self.view.hover) {
            (Some([x, y, width, height]), _) => {
                let ratio = width as f32 / height.max(1) as f32;
                tf("Selection {}", &[&format!("{x}, {y};  {width} × {height};  {ratio:.3}")])
            }
            (_, Some([x, y])) => picture.get_pixel_checked(x, y).map_or(String::new(), |pixel| {
                let [r, g, b, _] = pixel.0;
                format!("{x}, {y}   RGB {r}, {g}, {b}   #{r:02X}{g:02X}{b:02X}")
            }),
            _ => String::new(),
        }
    }

    /// The line about the picture in full screen and in the slideshow.
    fn draw_fullscreen_text(&self, ui: &egui::Ui) {
        let Some(doc) = self.doc.as_ref().filter(|_| self.fullscreen) else { return };
        let pattern = match &self.slideshow {
            Some(_) if !self.conf.slideshow.show_text => return,
            Some(_) => &self.conf.slideshow_text,
            None => &self.conf.fullscreen_text,
        };
        let mut text = fill_text(pattern, &FileFacts::of_doc(doc, self.position, self.files.len().max(1), 0));
        if self.slideshow.as_ref().is_some_and(|slideshow| slideshow.paused) {
            text = format!("{}  {text}", icon::PAUSE);
        }
        let top_left = self.view.area.left_top() + vec2(12.0, 10.0);
        // look: on the picture
        let (green, black) = (Color32::from_rgb(120, 230, 120), Color32::from_black_alpha(200));
        // a long name goes on in the next line
        let galley = ui.painter().layout(text, FontId::proportional(15.0), green, self.view.area.width() - 24.0);
        // readable on bright and dark pictures
        for offset in [vec2(1.0, 1.0), vec2(-1.0, -1.0), vec2(1.0, -1.0), vec2(-1.0, 1.0)] {
            ui.painter().galley_with_override_text_color(top_left + offset, galley.clone(), black);
        }
        ui.painter().galley(top_left, galley, green);
    }
}

/// All effects: those of the program and those of plugins, with the range of their strength.
pub fn effects() -> Vec<(String, ops::Op, i32, i32)> {
    let own = ops::EFFECTS
        .iter()
        .map(|&(effect, name, low, high, usual)| (tr(name).to_string(), ops::Op::Effect(effect, usual), low, high));
    let more = plugin::effects().into_iter().map(|name| (tr_any(&name), ops::Op::Plugin(name, 50), 1, 100));
    own.chain(more).collect()
}

/// A short name for a list.
pub fn file_name(path: &Path) -> String {
    path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned()
}
