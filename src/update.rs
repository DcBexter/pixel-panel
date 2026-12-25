//! Updates and the window about the program come from rust-bausteine. Here is what this program tells it.
use crate::App;
use crate::lang::{mark, tr};
use eframe::egui;
use rust_bausteine::update::{Event, Program};

pub const PROGRAM: Program = Program {
    name: crate::sys::NAME,
    about: mark("Fast picture viewer, editor and converter for Windows and Linux."),
    repo: env!("CARGO_PKG_REPOSITORY"),
    version: env!("CARGO_PKG_VERSION"),
    licence: include_str!("../LICENSE"),
    exe: "Pixel-Panel.exe",
    tar_gz: "Pixel-Panel-Linux-x86_64.tar.gz",
    deb: "Pixel-Panel-Linux-amd64.deb",
    rpm: "Pixel-Panel-Linux-x86_64.rpm",
    licences: "LIZENZEN.txt",
    in_archive: "bin/pixel-panel",
    packaged: "/usr/bin/pixel-panel",
    companions: &[],
    start_args: &["--updated"],
    terminal: false,
    special: || None,
    translate: tr,
};

impl App {
    /// The windows for updates and about the program, drawn last.
    pub fn update_window(&mut self, ctx: &egui::Context) {
        let logo = self.logo();
        match self.update.show(ctx, logo, &mut self.conf.update) {
            Some(Event::Save) => self.store_settings(),
            // changes are saved or given up first, because the program starts again
            Some(Event::Install(version)) => self.save_changes_then(move |app| {
                app.store_settings();
                app.update.install(&app.ctx.clone(), version);
            }),
            None => {}
        }
    }
}
