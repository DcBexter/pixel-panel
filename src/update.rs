//! Updates from the GitHub releases: look for one, check it, swap the program file and start the new one. Any older
//! version is put back the same way. The window about the program is here too.
use crate::dialogs::Dialog;
use crate::lang::{tf, tr};
use crate::ui::{button, main_button};
use crate::{App, sys};
use eframe::egui::{self, RichText, vec2};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

/// `https://github.com/<owner>/<repo>`
const REPO: &str = env!("CARGO_PKG_REPOSITORY");
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// The program looks by itself every six hours at most.
const CHECK_INTERVAL: i64 = 6 * 60 * 60;
/// Given to the new version, which starts while the old one still runs.
const UPDATED_FLAG: &str = "--updated";
/// Where the packages for Linux put the program.
const PACKAGED_PATH: &str = "/usr/bin/pixel-panel";

/// A version that can be installed on this system.
#[derive(Clone, Debug, PartialEq)]
struct Release {
    version: String,
    date: String,
    url: String,
    /// "sha256:…", which GitHub works out when a file is uploaded
    digest: String,
}

/// The state kept while the program runs.
#[derive(Default)]
pub struct State {
    started: bool,
    rx: Option<Receiver<Result<Found, String>>>,
}

/// How this program got here.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    /// a file of the person, which the program replaces itself
    Own,
    Deb,
    Rpm,
}

impl Kind {
    fn of(exe: &Path) -> Kind {
        if cfg!(windows) || exe != Path::new(PACKAGED_PATH) {
            return Kind::Own;
        }
        // Debian can have `rpm` too, but there it knows of no package
        match Command::new("rpm").arg("-qf").arg(exe).output() {
            Ok(output) if output.status.success() => Kind::Rpm,
            _ => Kind::Deb,
        }
    }

    fn file_name(self) -> &'static str {
        match self {
            Kind::Own if cfg!(windows) => "Pixel-Panel.exe",
            Kind::Own => "Pixel-Panel-Linux-x86_64.tar.gz",
            Kind::Deb => "Pixel-Panel-Linux-amd64.deb",
            Kind::Rpm => "Pixel-Panel-Linux-x86_64.rpm",
        }
    }
}

fn is_due(last: i64, now: i64) -> bool {
    // a last look in the future means the clock was wrong once
    !(0..CHECK_INTERVAL).contains(&(now - last))
}

fn is_newer(version: &str, than: &str) -> bool {
    let parts = |text: &str| -> Option<Vec<u32>> {
        let numbers: Vec<u32> =
            text.trim_start_matches('v').split('.').map(|part| part.parse().ok()).collect::<Option<_>>()?;
        (numbers.len() == 3).then_some(numbers)
    };
    matches!((parts(version), parts(than)), (Some(a), Some(b)) if a > b)
}

/// The version a release stands for, with the file `name` of it; None when it has no such file.
fn parse_release(release: &Value, name: &str) -> Option<Release> {
    let text = |json: &Value, key: &str| json[key].as_str().unwrap_or_default().to_string();
    let file = release["assets"].as_array()?.iter().find(|asset| asset["name"] == name)?;
    let date = chrono::DateTime::parse_from_rfc3339(release["published_at"].as_str().unwrap_or_default());
    Some(Release {
        version: release["tag_name"].as_str()?.trim_start_matches('v').to_string(),
        date: date.map(|parsed| parsed.format("%d.%m.%Y").to_string()).unwrap_or_default(),
        url: text(file, "browser_download_url"),
        digest: text(file, "digest"),
    })
}

pub fn download(url: &str, minutes: u64) -> Result<Vec<u8>, String> {
    use ureq::tls::{RootCerts, TlsConfig};
    // the system's certificates, or it fails behind virus scanners that read HTTPS
    let tls = TlsConfig::builder().root_certs(RootCerts::PlatformVerifier).build();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .https_only(true)
        .timeout_global(Some(Duration::from_secs(minutes * 60)))
        .user_agent(concat!("PixelPanel/", env!("CARGO_PKG_VERSION")))
        .tls_config(tls)
        .build()
        .into();
    let mut answer = agent.get(url).call().map_err(|error| match error {
        ureq::Error::StatusCode(404) => tr("No version has been published yet.").to_string(),
        ureq::Error::StatusCode(403 | 429) => {
            tr("GitHub takes no requests at the moment. Please try again later.").into()
        }
        error => format!("{} ({error})", tr("No connection to GitHub. Is the computer connected to the internet?")),
    })?;
    let mut data = Vec::new();
    let mut body = answer.body_mut().with_config().limit(200 << 20).reader();
    body.read_to_end(&mut data).map_err(|error| format!("{} {error}", tr("The download broke off:")))?;
    Ok(data)
}

fn github_api(what: &str) -> Result<Value, String> {
    let url = format!("{}/{what}", REPO.replace("https://github.com/", "https://api.github.com/repos/"));
    serde_json::from_slice(&download(&url, 1)?)
        .map_err(|error| format!("{} {error}", tr("Unexpected answer from GitHub:")))
}

/// The newer version and what is new since this one, when there is one.
type Found = Option<(String, String)>;

fn find_newer_version(language: &str) -> Result<Found, String> {
    let latest_release = github_api("releases/latest")?;
    let version = latest_release["tag_name"].as_str().unwrap_or_default().trim_start_matches('v').to_string();
    if !is_newer(&version, VERSION) {
        return Ok(None);
    }
    // the versions left out in between too; if that fails, the newest is enough
    let all = github_api("releases?per_page=100").unwrap_or_else(|_| vec![latest_release].into());
    let notes = whats_new(&all, VERSION, &version, language);
    Ok(Some((version, notes)))
}

/// The news of all versions after `from` up to `to`. They are written in German and English, each under a heading
/// of its own, see packaging/neuerungen.md.
fn whats_new(releases: &Value, from: &str, to: &str, language: &str) -> String {
    let heading = if language == "de" { "## Neu in " } else { "## New in " };
    let mut text = String::new();
    for release in releases.as_array().into_iter().flatten() {
        let version = release["tag_name"].as_str().unwrap_or_default();
        if !is_newer(version, from) || is_newer(version, to) {
            continue;
        }
        let lines = release["body"].as_str().unwrap_or_default().lines();
        let mut lines = lines.skip_while(|line| !line.starts_with(heading));
        for line in lines.next().into_iter().chain(lines.take_while(|line| !line.starts_with("## "))) {
            text += &format!("{}\n", line.trim_end());
        }
    }
    text
}

/// Shows such a text.
// ponytail: headings, lists and bold only; nothing else is in the news
fn show_notes(ui: &mut egui::Ui, text: &str) {
    let paragraph = |ui: &mut egui::Ui, line: &str| {
        let mut job = egui::text::LayoutJob::default();
        // every other part stands between two **
        for (index, part) in line.replace('`', "").split("**").enumerate() {
            let part = if index % 2 == 1 { RichText::new(part).strong() } else { RichText::new(part) };
            part.append_to(&mut job, ui.style(), egui::FontSelection::Default, egui::Align::BOTTOM);
        }
        ui.add(egui::Label::new(job).wrap());
    };
    for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
        if line.starts_with('#') {
            ui.add_space(4.0);
            ui.label(RichText::new(line.trim_start_matches('#').trim()).strong().size(16.0));
        } else if let Some(point) = line.strip_prefix("- ") {
            ui.horizontal_top(|ui| {
                ui.label("•");
                paragraph(ui, point);
            });
        } else {
            paragraph(ui, line);
        }
    }
}

/// All versions for this system, the newest first.
fn all_versions() -> Result<Vec<Release>, String> {
    let name = std::env::current_exe().map_or(Kind::Own, |exe| Kind::of(&exe)).file_name();
    let releases = github_api("releases?per_page=100")?;
    Ok(releases.as_array().into_iter().flatten().filter_map(|release| parse_release(release, name)).collect())
}

fn with_ending(path: &Path, ending: &str) -> PathBuf {
    let mut combined = path.as_os_str().to_owned();
    combined.push(ending);
    combined.into()
}

pub fn checksum_matches(data: &[u8], digest: &str) -> bool {
    let actual: String = Sha256::digest(data).iter().map(|byte| format!("{byte:02x}")).collect();
    digest.strip_prefix("sha256:").is_some_and(|want| want.eq_ignore_ascii_case(&actual))
}

/// Loads the version, checks it and puts it in the place of this program. Returns the file to start.
fn install(version: &str) -> Result<PathBuf, String> {
    // asked before the swap: Linux names a replaced program "… (deleted)"
    let exe = std::env::current_exe().map_err(|error| error.to_string())?;
    let kind = Kind::of(&exe);
    let release = parse_release(&github_api(&format!("releases/tags/v{version}"))?, kind.file_name())
        .ok_or_else(|| tf("Version {} has no file for this system.", &[&version]))?;
    let data = download(&release.url, 15)?;
    if !checksum_matches(&data, &release.digest) {
        return Err(tr("The file loaded is damaged. Nothing was changed.").into());
    }
    let done = if kind == Kind::Own { replace_program(&exe, &data) } else { install_package(kind, &data) };
    done.map_err(|error| format!("{} {error}\n{}", tr("The program cannot be replaced:"), exe.display()))?;
    Ok(exe)
}

/// A package belongs to the system: its package manager installs it once the person gave the password.
fn install_package(kind: Kind, data: &[u8]) -> io::Result<()> {
    let folder = tempfile::tempdir()?;
    let file = folder.path().join(kind.file_name());
    std::fs::write(&file, data)?;
    let command: &[&str] = match kind {
        // Fedora refuses packages without a signature; the checksum from GitHub was compared before
        Kind::Rpm => &["rpm", "-U", "--oldpackage", "--replacepkgs", "--nosignature"],
        _ => &["apt-get", "install", "-y", "--allow-downgrades"],
    };
    let out = Command::new("pkexec").args(command).arg(&file).output()?;
    if out.status.success() {
        return Ok(());
    }
    let text = String::from_utf8_lossy(&out.stderr);
    Err(io::Error::other(text.trim().lines().last().unwrap_or("pkexec").to_string()))
}

fn replace_program(exe: &Path, data: &[u8]) -> io::Result<()> {
    let (new, old) = (with_ending(exe, ".neu"), with_ending(exe, ".alt"));
    let done = write_program(&new, data).and_then(|()| {
        // the same rights as before; on Linux running it is one of them
        #[cfg(unix)]
        std::fs::set_permissions(&new, std::fs::metadata(exe)?.permissions())?;
        // Windows lets a running file be renamed, but not overwritten
        let _ = std::fs::remove_file(&old);
        std::fs::rename(exe, &old)?;
        std::fs::rename(&new, exe).inspect_err(|_| _ = std::fs::rename(&old, exe))
    });
    done.inspect_err(|_| _ = std::fs::remove_file(&new))
}

#[cfg(windows)]
fn write_program(to: &Path, data: &[u8]) -> io::Result<()> {
    if !data.starts_with(b"MZ") {
        return Err(io::Error::other("not a Windows program"));
    }
    std::fs::write(to, data)
}

#[cfg(unix)]
fn write_program(to: &Path, data: &[u8]) -> io::Result<()> {
    let archive = with_ending(to, ".tar.gz");
    std::fs::write(&archive, data)?;
    let out = Command::new("tar").arg("-xzOf").arg(&archive).arg("bin/pixel-panel").output();
    let _ = std::fs::remove_file(&archive);
    let out = out?;
    if !out.status.success() || !out.stdout.starts_with(b"\x7fELF") {
        return Err(io::Error::other("no program in the archive"));
    }
    std::fs::write(to, out.stdout)
}

/// Starts the new version. Virus scanners often hold a fresh file for some seconds. If it does not start at all,
/// the one before comes back, or there would be no program left.
fn start_or_restore(exe: &Path) -> Result<(), String> {
    start_with(exe, 15, Duration::from_secs(1)).map_err(|error| match restore_old_version(exe) {
        Ok(()) => format!("{} ({error})", tr("The version before stays.")),
        Err(restore_error) => format!("{} ({error}; {restore_error})", tr("Please download the program again.")),
    })
}

fn restore_old_version(exe: &Path) -> io::Result<()> {
    let old = with_ending(exe, ".alt");
    // without the file before nothing is deleted; the scanner may have taken the new one away already
    std::fs::metadata(&old)?;
    // moved away and not deleted: if the one before cannot come back, there is still a program
    let bad = with_ending(exe, ".neu");
    let _ = std::fs::rename(exe, &bad);
    std::fs::rename(old, exe).inspect_err(|_| _ = std::fs::rename(&bad, exe))?;
    let _ = std::fs::remove_file(bad);
    Ok(())
}

fn start_with(exe: &Path, tries: u32, pause: Duration) -> Result<(), String> {
    let mut last = String::new();
    for _ in 0..tries {
        match Command::new(exe).arg(UPDATED_FLAG).spawn() {
            Ok(mut child) => {
                // if it ends at once with an error, the old window stays open
                let until = Instant::now() + pause * 3;
                while Instant::now() < until {
                    match child.try_wait() {
                        Ok(Some(end)) if !end.success() => return Err(end.to_string()),
                        Ok(Some(_)) => break,
                        _ => std::thread::sleep(Duration::from_millis(20)),
                    }
                }
                return Ok(());
            }
            Err(error) => last = error.to_string(),
        }
        std::thread::sleep(pause);
    }
    Err(last)
}

/// Removes the program file before; right after the new start it can still be held for a moment.
fn clean_up() {
    let Ok(old) = std::env::current_exe().map(|exe| with_ending(&exe, ".alt")) else { return };
    if old.exists() {
        std::thread::spawn(move || {
            for _ in 0..20 {
                if std::fs::remove_file(&old).is_ok() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(500));
            }
        });
    }
}

impl App {
    /// The newer version found last, for the button in the menu bar.
    pub fn update_found(&self) -> Option<&str> {
        Some(self.conf.update_found.as_str()).filter(|version| is_newer(version, VERSION))
    }

    /// Looks for an update once after the start, unseen, and takes in what it found.
    pub fn update_step(&mut self) {
        if self.screenshot.is_some() || cfg!(test) {
            return;
        }
        if !std::mem::replace(&mut self.update.started, true) {
            clean_up();
            if !self.conf.update_off && is_due(self.conf.update_last, chrono::Utc::now().timestamp()) {
                let ((tx, rx), ctx, language) = (channel(), self.ctx.clone(), self.conf.language());
                self.update.rx = Some(rx);
                std::thread::spawn(move || {
                    let _ = tx.send(find_newer_version(&language));
                    ctx.request_repaint();
                });
            }
        }
        // without the internet the start must not begin with an error
        if let Some(found) = self.update.rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.update.rx = None;
            if let Ok(version) = found {
                self.update_note(version);
            }
        }
    }

    fn update_note(&mut self, found: Found) {
        self.conf.update_last = chrono::Utc::now().timestamp();
        (self.conf.update_found, self.conf.update_notes) = found.unwrap_or_default();
        self.conf.store();
    }

    pub fn look_for_update(&mut self) {
        let language = self.conf.language();
        self.run_in_background(tr("Looking for updates"), move || {
            let result = find_newer_version(&language);
            Box::new(move |app| match result {
                Ok(found) => {
                    app.update_note(found.clone());
                    match found {
                        Some((version, _)) => app.open_dialog(NewVersion(version)),
                        None => {
                            app.message =
                                Some((tr("Up to date").into(), tf("Version {} is the newest one.", &[&VERSION])))
                        }
                    }
                }
                Err(error) => app.error(error),
            })
        });
    }

    fn list_versions(&mut self) {
        self.run_in_background(tr("Loading the versions"), || {
            let result = all_versions();
            Box::new(move |app| match result {
                Ok(versions) => app.open_dialog(Versions(versions)),
                Err(error) => app.error(error),
            })
        });
    }

    fn update_install(&mut self, version: String) {
        // changes are saved or given up first, because the program starts again
        self.save_changes_then(move |app| {
            app.conf.store();
            app.run_in_background(tf("Installing version {}", &[&version]), move || {
                let result = install(&version).and_then(|exe| start_or_restore(&exe));
                Box::new(move |app| match result {
                    Ok(()) => app.ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                    Err(error) => app.error(error),
                })
            });
        });
    }

    fn web(&mut self, url: &str) {
        if self.screenshot.is_none()
            && let Err(error) = open::that_detached(url)
        {
            self.error(error.to_string());
        }
    }
}

/// A newer version is there.
pub struct NewVersion(pub String);

impl Dialog for NewVersion {
    fn title(&self) -> String {
        tf("Version {} is here", &[&self.0])
    }

    fn show(&mut self, app: &mut App, ui: &mut egui::Ui) -> bool {
        ui.label(tf("Installed is version {}.", &[&VERSION]));
        ui.label(tr("The program loads the new version and then starts again by itself. All settings are kept."));
        let notes = &app.conf.update_notes;
        if !notes.is_empty() {
            ui.add_space(8.0);
            egui::Frame::new().fill(ui.visuals().extreme_bg_color).corner_radius(6).inner_margin(12).show(ui, |ui| {
                // in a small window the buttons below have to stay in sight
                let height = (ui.ctx().content_rect().height() - 340.0).clamp(80.0, 300.0);
                let area = egui::ScrollArea::vertical().max_height(height).auto_shrink([false, true]);
                area.show(ui, |ui| show_notes(ui, notes));
            });
        }
        ui.add_space(10.0);
        let mut stay = true;
        ui.horizontal(|ui| {
            if main_button(ui, tr("Install now")) {
                app.update_install(self.0.clone());
                stay = false;
            }
            stay &= !button(ui, tr("Later"));
            // found by a version before 0.4.2, which did not load the news
            if app.conf.update_notes.is_empty() && button(ui, tr("What is new?")) {
                app.web(&format!("{REPO}/releases"));
            }
        });
        stay
    }
}

/// All versions, to go back to an older one.
struct Versions(Vec<Release>);

impl Dialog for Versions {
    fn title(&self) -> String {
        tr("Install another version").into()
    }

    fn show(&mut self, app: &mut App, ui: &mut egui::Ui) -> bool {
        let mut pick = None;
        ui.label(tr("If a new version causes trouble, an earlier one can be installed here. All settings are kept."));
        ui.add_space(6.0);
        egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
            egui::Grid::new("versions").num_columns(3).striped(true).spacing([32.0, 8.0]).show(ui, |ui| {
                for release in &self.0 {
                    ui.strong(&release.version);
                    ui.label(&release.date);
                    if release.version == VERSION {
                        ui.label(tr("is installed"));
                    } else if button(ui, tr("Install")) {
                        pick = Some(release.version.clone());
                    }
                    ui.end_row();
                }
            });
        });
        ui.add_space(10.0);
        let close = main_button(ui, tr("Cancel"));
        let picked = pick.is_some();
        if let Some(version) = pick {
            app.update_install(version);
        }
        !close && !picked
    }
}

/// The window about the program.
pub struct About;

impl Dialog for About {
    fn title(&self) -> String {
        tr("About Pixel Panel").into()
    }

    fn width(&self) -> f32 {
        460.0
    }

    fn show(&mut self, app: &mut App, ui: &mut egui::Ui) -> bool {
        ui.horizontal(|ui| {
            ui.add(egui::Image::new((app.logo(), vec2(64.0, 64.0))).alt_text(sys::NAME));
            ui.add_space(6.0);
            ui.vertical(|ui| {
                ui.add_space(8.0);
                ui.label(RichText::new(sys::NAME).size(25.0).strong());
                ui.label(tf("Version {}", &[&VERSION]));
            });
        });
        ui.add_space(6.0);
        ui.label(tr("Fast picture viewer, editor and converter for Windows and Linux."));
        ui.add_space(4.0);
        let mut link = None;
        egui::Grid::new("about").num_columns(2).spacing([20.0, 6.0]).show(ui, |ui| {
            for (what, text, url) in [
                (tr("Made by"), "DcBexter", "https://github.com/DcBexter".to_string()),
                (tr("Source code"), REPO, REPO.to_string()),
                (tr("Report a bug"), tr("On GitHub"), format!("{REPO}/issues")),
                (
                    tr("Libraries"),
                    tr("Download the licence texts"),
                    format!("{REPO}/releases/download/v{VERSION}/LIZENZEN.txt"),
                ),
            ] {
                ui.label(what);
                if ui.link(text).clicked() {
                    link = Some(url);
                }
                ui.end_row();
            }
            ui.label(tr("Licence"));
            ui.label("MIT, Open Source");
            ui.end_row();
        });
        if let Some(url) = link {
            app.web(&url);
        }
        ui.add_space(4.0);
        ui.label(tr("Everyone may use, change and pass on the program free of charge. There is no warranty."));
        ui.collapsing(tr("Show the licence text"), |ui| {
            egui::ScrollArea::vertical()
                .id_salt("licence")
                .max_height(180.0)
                .show(ui, |ui| ui.label(include_str!("../LICENSE")));
        });
        let mut looks = !app.conf.update_off;
        if ui.checkbox(&mut looks, tr("Look for updates at start (every 6 hours at most)")).changed() {
            app.conf.update_off = !looks;
        }
        ui.add_space(8.0);
        let mut stay = !ui.input(|input| input.key_pressed(egui::Key::Enter));
        ui.horizontal(|ui| {
            stay &= !main_button(ui, tr("Close"));
            if button(ui, tr("Look for updates")) {
                app.look_for_update();
                stay = false;
            }
            if button(ui, tr("Another version …")) {
                app.list_versions();
                stay = false;
            }
        });
        stay
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("pixel-panel-{name}-{}", std::process::id()))
    }

    #[test]
    fn versions_and_pause() {
        assert!(is_newer("v1.10.0", "1.9.9") && is_newer("2.0.0", "1.9.9"));
        for old in ["v1.0.0", "1.0.1", "v1.0", "abc", "", "v2.0.0-beta.1"] {
            assert!(!is_newer(old, "1.0.1"), "{old}");
        }
        assert!(
            is_due(0, 1_800_000_000)
                && !is_due(1000, 1000 + CHECK_INTERVAL - 1)
                && is_due(1000, 1000 + CHECK_INTERVAL)
                && is_due(2000, 1000)
        );
    }

    #[test]
    fn a_release_needs_the_file_for_this_system() {
        let release = serde_json::json!({ "tag_name": "v0.3.0", "published_at": "2027-01-02T10:00:00Z", "assets": [
            { "name": "Pixel-Panel.exe", "browser_download_url": "https://x/y", "digest": "sha256:ab", "size": 5 },
        ] });
        let parsed = parse_release(&release, "Pixel-Panel.exe").unwrap();
        assert_eq!((parsed.version.as_str(), parsed.date.as_str()), ("0.3.0", "02.01.2027"));
        assert_eq!(parse_release(&release, "Pixel-Panel-Linux-amd64.deb"), None);
        assert_eq!(parse_release(&serde_json::json!({ "message": "Not Found" }), "Pixel-Panel.exe"), None);
    }

    #[test]
    fn the_news_of_all_versions_since() {
        let news = |version: &str| {
            format!(
                "## Neu in {version}\r\n\r\n- **A:** de{version}\r\n\r\n## New in {version}\r\n\r\n- en{version}\r\n\r\n## What's Changed\r\n* x"
            )
        };
        let release = |version: &str| serde_json::json!({ "tag_name": format!("v{version}"), "body": news(version) });
        let mut all = serde_json::json!([release("1.4.0"), release("1.3.0"), release("1.2.0"), release("1.1.0")]);
        all[2]["body"] = Value::Null;
        assert_eq!(whats_new(&all, "1.1.0", "1.3.0", "de").trim(), "## Neu in 1.3.0\n\n- **A:** de1.3.0");
        let two = whats_new(&all, "1.1.0", "1.4.0", "fr");
        assert_eq!(
            two.split_whitespace().collect::<Vec<_>>().join(" "),
            "## New in 1.4.0 - en1.4.0 ## New in 1.3.0 - en1.3.0"
        );
        assert_eq!(whats_new(&Value::Null, "1.1.0", "1.4.0", "de"), "");
        // and the ones that go out next are found
        let next = serde_json::json!([{ "tag_name": "v99.0.0", "body": include_str!("../packaging/neuerungen.md") }]);
        assert!(["de", "en"].iter().all(|language| whats_new(&next, VERSION, "99.0.0", language).contains("\n- ")));
    }

    #[test]
    fn only_with_the_right_sum() {
        let want = "sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert!(checksum_matches(b"abc", want));
        assert!(
            !checksum_matches(b"abd", want) && !checksum_matches(b"abc", "") && !checksum_matches(b"abc", "sha256:")
        );
    }

    #[test]
    fn a_failure_leaves_the_program_alone() {
        let exe = temp("update");
        std::fs::write(&exe, "old").unwrap();
        assert!(replace_program(&exe, b"<html>").is_err());
        assert_eq!(std::fs::read(&exe).unwrap(), b"old");
        assert!(!with_ending(&exe, ".neu").exists());
        std::fs::remove_file(&exe).unwrap();
    }

    #[test]
    fn a_failed_start_is_told() {
        assert!(start_with(Path::new("no-such-pixel-panel"), 2, Duration::ZERO).is_err());
        // starts, but ends at once with an error
        let bad = if cfg!(windows) { "where.exe" } else { "false" };
        assert!(start_with(Path::new(bad), 1, Duration::from_secs(10)).is_err());
    }

    #[test]
    fn the_version_before_comes_back() {
        let exe = temp("back");
        std::fs::write(&exe, "new").unwrap();
        assert!(restore_old_version(&exe).is_err() && exe.exists());
        for new_there in [true, false] {
            std::fs::write(with_ending(&exe, ".alt"), "old").unwrap();
            if !new_there {
                std::fs::remove_file(&exe).unwrap();
            }
            restore_old_version(&exe).unwrap();
            assert_eq!(std::fs::read(&exe).unwrap(), b"old");
        }
        std::fs::remove_file(&exe).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn swapping_keeps_the_old_file() {
        let exe = temp("swap");
        std::fs::write(&exe, "old").unwrap();
        replace_program(&exe, b"MZ new").unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"MZ new");
        restore_old_version(&exe).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"old");
        std::fs::remove_file(&exe).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn swapping_keeps_the_rights() {
        use std::os::unix::fs::PermissionsExt;
        let folder = temp("swap");
        std::fs::create_dir_all(folder.join("bin")).unwrap();
        let exe = folder.join("bin/pixel-panel");
        std::fs::write(&exe, b"\x7fELF new").unwrap();
        let archive = Command::new("tar").arg("-czC").arg(&folder).arg("bin").output().unwrap().stdout;
        std::fs::write(&exe, "old").unwrap();
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o700)).unwrap();
        replace_program(&exe, &archive).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"\x7fELF new");
        assert_eq!(std::fs::metadata(&exe).unwrap().permissions().mode() & 0o777, 0o700);
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
