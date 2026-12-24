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
            Some(Event::Save) => self.conf.store(),
            // changes are saved or given up first, because the program starts again
            Some(Event::Install(version)) => self.save_changes_then(move |app| {
                app.conf.store();
                app.update.install(&app.ctx.clone(), version);
            }),
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    /// The news that go out next are under the headings the program looks for.
    #[test]
    fn the_news_have_their_headings() {
        let news = include_str!("../packaging/neuerungen.md");
        for heading in ["## Neu in ", "## New in "] {
            let (_, rest) = news.split_once(heading).unwrap();
            let (version, text) = rest.split_once('\n').unwrap();
            assert!(version.split('.').count() == 3 && text.trim_start().starts_with("- "), "{heading}{version}");
        }
    }
}
