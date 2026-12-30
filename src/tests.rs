//! The whole window without a screen: keys, mouse, dialogs.
use super::*;
use egui::{Modifiers, PointerButton};
use egui_kittest::Harness;

struct Rig {
    h: Harness<'static, Option<App>>,
    dir: tempfile::TempDir,
}

impl Rig {
    /// A window with a folder of pictures: p1 is 100 x 80, p2 is 110 x 80 …
    fn new(count: u32) -> Self {
        let dir = tempfile::tempdir().unwrap();
        for number in 1..=count {
            let picture = RgbaImage::from_fn(90 + number * 10, 80, |x, y| image::Rgba([x as u8, y as u8, 60, 255]));
            img::save(&[(Arc::new(picture), 0)], &dir.path().join(format!("p{number}.png")), &Default::default(), None)
                .unwrap();
        }
        let draw = |ui: &mut egui::Ui, app: &mut Option<App>| {
            let app = app.get_or_insert_with(|| {
                let (tx, rx) = channel();
                App::new(ui.ctx(), Conf::default(), cli::Args::default(), tx, rx)
            });
            app.step_and_draw(ui);
        };
        let harness =
            Harness::builder().with_size([1000.0, 700.0]).with_accessibility_check(false).build_ui_state(draw, None);
        let mut rig = Self { h: harness, dir };
        if count > 0 {
            let path = rig.file("p1.png");
            rig.app().open(&path);
            rig.wait(|app| app.files.len() == count as usize && app.doc.is_some());
        }
        rig
    }

    fn file(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn app(&mut self) -> &mut App {
        self.h.state_mut().as_mut().unwrap()
    }

    fn wait(&mut self, ready: impl Fn(&App) -> bool) {
        let begin = Instant::now();
        loop {
            self.h.step();
            if ready(self.app()) {
                return;
            }
            assert!(begin.elapsed() < Duration::from_secs(20), "waited too long");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn wait_for_label(&mut self, label: &str) {
        use egui_kittest::kittest::Queryable;
        let begin = Instant::now();
        while self.h.query_by_label(label).is_none() {
            assert!(begin.elapsed() < Duration::from_secs(20), "waited too long");
            self.h.step();
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn key(&mut self, modifiers: Modifiers, key: Key) {
        self.h.key_press_modifiers(modifiers, key);
        self.h.step();
        self.wait(|app| app.job.is_none() && !app.loading());
    }

    fn size(&mut self) -> (u32, u32) {
        self.app().image().map_or((0, 0), |picture| picture.dimensions())
    }
}

/// A link to a folder that needs no rights of an administrator on Windows.
pub fn link_folder(from: &Path, to: &Path) {
    #[cfg(windows)]
    {
        let mut command = std::process::Command::new("cmd");
        assert!(command.args(["/c", "mklink", "/J"]).args([from, to]).output().unwrap().status.success());
    }
    #[cfg(not(windows))]
    std::os::unix::fs::symlink(to, from).unwrap();
}

/// False: Windows lets only administrators and developers make links to files.
pub fn link_file(from: &Path, to: &Path) -> bool {
    #[cfg(windows)]
    let made = std::os::windows::fs::symlink_file(to, from);
    #[cfg(not(windows))]
    let made = std::os::unix::fs::symlink(to, from);
    if let Err(error) = &made {
        eprintln!("nothing checked, no link: {error}");
    }
    made.is_ok()
}

/// Takes away the right to read what is in a folder, or gives it back. False: the person can read it all the same.
pub fn lock_folder(folder: &Path, lock: bool) -> bool {
    #[cfg(windows)]
    {
        // everybody, whatever that is called in the language of the system
        let right: &[&str] = if lock { &["/deny", "*S-1-1-0:(RD)"] } else { &["/remove:d", "*S-1-1-0"] };
        assert!(std::process::Command::new("icacls").arg(folder).args(right).output().unwrap().status.success());
    }
    #[cfg(not(windows))]
    {
        let mode = std::os::unix::fs::PermissionsExt::from_mode(if lock { 0o000 } else { 0o700 });
        std::fs::set_permissions(folder, mode).unwrap();
    }
    let locked = std::fs::read_dir(folder).is_err();
    if lock && !locked {
        eprintln!("nothing checked, the folder can be read");
    }
    locked
}

const NONE: Modifiers = Modifiers::NONE;
const CTRL: Modifiers = Modifiers::CTRL;

#[test]
fn natural_order() {
    let mut names = vec!["b10", "B2", "a", "b1", "b02x", "", "ä"];
    names.sort_by(|a, b| compare_natural(a, b));
    assert_eq!(names, ["", "a", "b1", "B2", "b02x", "b10", "ä"]);
}

#[test]
fn browsing_with_keys() {
    let mut rig = Rig::new(4);
    assert_eq!(rig.size(), (100, 80));
    rig.key(NONE, Key::Space);
    assert_eq!((rig.size(), rig.app().position), ((110, 80), 1));
    // these are for pages, and a picture has none
    rig.key(NONE, Key::PageDown);
    rig.key(NONE, Key::PageUp);
    assert_eq!(rig.app().position, 1);
    rig.key(CTRL, Key::End);
    rig.key(NONE, Key::ArrowRight);
    assert_eq!(rig.app().position, 3, "it stops at the last one");
    rig.app().conf.loop_folder = true;
    rig.key(NONE, Key::ArrowRight);
    assert_eq!(rig.app().position, 0);
    rig.key(NONE, Key::Backspace);
    assert_eq!(rig.size(), (130, 80));
}

#[test]
fn a_file_that_is_no_picture_does_not_stop_browsing() {
    let mut rig = Rig::new(2);
    std::fs::write(rig.file("p1a.png"), "nothing").unwrap();
    rig.key(NONE, Key::F5);
    rig.wait(|app| app.files.len() == 3);
    rig.key(NONE, Key::Space);
    assert!(rig.app().failed().is_some() && rig.app().doc.is_none());
    rig.key(NONE, Key::Space);
    assert_eq!((rig.size(), rig.app().failed()), ((110, 80), None));
}

#[test]
fn a_pasted_address_of_a_file_opens_it() {
    let mut rig = Rig::new(2);
    for (name, sign) in [("a größer.png", "a%20gr%C3%B6%C3%9Fer.png"), ("p2.png", "p2.png"), ("9% x.png", "9% x.png")]
    {
        let path = rig.file(name);
        if name != "p2.png" {
            std::fs::copy(rig.file("p1.png"), &path).unwrap();
        }
        let folder = rig.dir.path().to_str().unwrap().replace('\\', "/");
        // a sign that is not written as one is only understood where the address is the path itself
        let slash = if cfg!(windows) && !sign.contains("% ") { "/" } else { "" };
        rig.h.event(egui::Event::Paste(format!("file://{slash}{folder}/{sign}\n")));
        rig.h.step();
        rig.wait(|app| app.path() == Some(&path));
    }
}

#[test]
fn editing_undo_and_saving() {
    let mut rig = Rig::new(1);
    rig.key(NONE, Key::R);
    assert_eq!(rig.size(), (80, 100));
    assert!(rig.app().dirty);
    rig.key(CTRL, Key::Z);
    assert_eq!(rig.size(), (100, 80));
    rig.key(CTRL, Key::J);
    assert_eq!(rig.size(), (80, 100));
    rig.app().selection = Some([10, 20, 30, 40]);
    rig.key(CTRL, Key::Y);
    assert_eq!((rig.size(), rig.app().selection), ((30, 40), None));
    let to = rig.file("new.png");
    rig.app().save_to(to.clone(), Default::default(), None);
    rig.wait(|app| app.job.is_none());
    assert_eq!(image::image_dimensions(to).unwrap(), (30, 40));
    assert!(!rig.app().dirty && rig.app().message.is_none());
    // only so many steps are kept
    for _ in 0..8 {
        rig.key(NONE, Key::H);
    }
    assert_eq!(rig.app().undo.len(), 5);
}

#[test]
fn a_change_keeps_to_the_selection() {
    let mut rig = Rig::new(1);
    let before = rig.app().image().unwrap().clone();
    rig.app().selection = Some([10, 20, 30, 40]);
    rig.app().apply(ops::Op::Negative(None));
    rig.wait(|app| app.job.is_none());
    let after = rig.app().image().unwrap().clone();
    let changed = before.enumerate_pixels().filter(|&(x, y, pixel)| after[(x, y)] != *pixel).map(|(x, y, _)| (x, y));
    let selected = (20..60).flat_map(|y| (10..40).map(move |x| (x, y)));
    assert!(changed.eq(selected));
}

#[test]
fn changes_do_not_get_lost() {
    let mut rig = Rig::new(2);
    rig.key(NONE, Key::R);
    rig.key(NONE, Key::Space);
    assert!(rig.app().dialog.is_some() && rig.app().position == 0);
    // Esc leaves everything as it is
    rig.h.key_press(Key::Escape);
    rig.h.step();
    rig.h.step();
    assert!(rig.app().dialog.is_none() && rig.app().dirty);
    rig.app().dirty = false;
    rig.key(NONE, Key::Space);
    assert_eq!(rig.app().position, 1);
}

fn mouse(rig: &mut Rig, pos: egui::Pos2, pressed: Option<bool>) {
    rig.h.event(egui::Event::PointerMoved(pos));
    if let Some(pressed) = pressed {
        rig.h.event(egui::Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: NONE });
    }
    rig.h.step();
}

#[test]
fn selecting_with_the_mouse() {
    let mut rig = Rig::new(1);
    let mid = rig.app().view.area.center();
    // at 100 % the picture is 100 x 80 around the middle
    mouse(&mut rig, mid - vec2(30.0, 20.0), Some(true));
    mouse(&mut rig, mid, None);
    mouse(&mut rig, mid + vec2(20.0, 10.0), None);
    mouse(&mut rig, mid + vec2(20.0, 10.0), Some(false));
    assert_eq!(rig.app().selection, Some([20, 20, 50, 30]));
    // dragged from the inside it moves, but not out of the picture
    mouse(&mut rig, mid, Some(true));
    mouse(&mut rig, mid + vec2(50.0, 0.0), None);
    mouse(&mut rig, mid + vec2(400.0, 0.0), None);
    mouse(&mut rig, mid + vec2(400.0, 0.0), Some(false));
    assert_eq!(rig.app().selection, Some([50, 20, 50, 30]));
}

#[test]
fn zoom_keeps_the_point_under_the_pointer() {
    let mut rig = Rig::new(1);
    let mid = rig.app().view.area.center();
    rig.app().zoom_to(20.0, None);
    rig.h.step();
    let point = mid + vec2(100.0, 50.0);
    let before = rig.app().view.center + (point - mid) / 20.0;
    rig.app().zoom_to(30.0, Some(point));
    rig.h.step();
    let after = rig.app().view.center + (point - mid) / 30.0;
    assert!((before - after).length() < 0.01);
    rig.key(NONE, Key::F);
    assert!(rig.app().view.zoom > 5.0);
    rig.key(NONE, Key::Minus);
    assert!(rig.app().view.fit.is_none());
}

#[test]
fn the_wheel_browses_or_zooms() {
    use egui_kittest::kittest::Queryable;
    let _language = LANGUAGE.lock();
    let mut rig = Rig::new(3);
    let turn = |rig: &mut Rig, lines: f32| {
        rig.h.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: vec2(0.0, lines),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            modifiers: NONE,
        });
        // the smooth scrolling goes on for some frames
        rig.h.run_steps(20);
        rig.wait(|app| app.job.is_none() && !app.loading());
    };
    let point = rig.app().view.area.center() + vec2(30.0, 20.0);
    mouse(&mut rig, point, None);
    turn(&mut rig, -1.0);
    assert_eq!((rig.app().position, rig.app().view.zoom), (1, 1.0));

    rig.app().run(Command::Settings);
    for label in ["Browsing", "The mouse wheel zooms without Ctrl"] {
        rig.h.run_steps(3);
        rig.h.get_by_label(label).click();
        rig.h.run_steps(2);
    }
    rig.h.key_press(Key::Escape);
    rig.h.run_steps(3);
    assert!(rig.app().dialog.is_none() && rig.app().conf.wheel_zooms && !rig.app().conf.wheel_browses);

    mouse(&mut rig, point, None);
    // larger than the window it still zooms, around the pointer, and does not move
    rig.app().zoom_to(20.0, None);
    rig.h.step();
    let before = rig.app().to_image(point);
    turn(&mut rig, 1.0);
    assert!(rig.app().view.zoom > 20.0);
    assert!((rig.app().to_image(point) - before).length() < 0.01);
    turn(&mut rig, -1.0);
    turn(&mut rig, -1.0);
    assert!(rig.app().view.zoom < 20.0);
    // two fingers on a touchpad zoom as before
    let zoom = rig.app().view.zoom;
    rig.h.event(egui::Event::Zoom(1.5));
    rig.h.step();
    assert!(rig.app().view.zoom > zoom);
    assert_eq!(rig.app().position, 1);
}

#[test]
fn slideshow_runs_and_ends() {
    let mut rig = Rig::new(3);
    rig.app().conf.slideshow.seconds = 0.1;
    rig.key(CTRL, Key::W);
    assert!(rig.app().slideshow.is_some() && rig.app().fullscreen);
    rig.wait(|app| app.position == 2);
    rig.wait(|app| app.slideshow.is_none());
    assert!(!rig.app().fullscreen);
}

#[test]
fn pages_and_animation() {
    let mut rig = Rig::new(1);
    let frames: Frames = (0..3).map(|index| (Arc::new(RgbaImage::new(20 + index, 20)), 40)).collect();
    let path = rig.file("pages.tif");
    img::save(&frames, &path, &Default::default(), None).unwrap();
    rig.app().open(&path);
    rig.wait(|app| !app.loading());
    rig.key(NONE, Key::PageDown);
    assert_eq!((rig.size(), rig.app().page_and_count()), ((21, 20), (1, 3)));
    rig.key(NONE, Key::PageUp);
    // there is none before the first page
    rig.key(NONE, Key::PageUp);
    assert_eq!(rig.app().page_and_count(), (0, 3));
    rig.key(CTRL, Key::PageDown);
    assert_eq!(rig.app().page_and_count(), (1, 3));
    rig.key(Modifiers::SHIFT, Key::End);
    assert_eq!(rig.size(), (22, 20));
    // saving one changed page keeps the others
    rig.key(NONE, Key::R);
    rig.app().save_to(path.clone(), Default::default(), None);
    rig.wait(|app| app.job.is_none());
    let sizes: Vec<_> = (0..3).map(|page| img::load(&path, page, true).unwrap().frames[0].0.dimensions()).collect();
    assert_eq!(sizes, [(20, 20), (21, 20), (20, 22)]);

    let same: Frames = (0..3).map(|_| (Arc::new(RgbaImage::new(20, 20)), 30)).collect();
    let path = rig.file("moves.gif");
    img::save(&same, &path, &Default::default(), None).unwrap();
    rig.app().dirty = false;
    rig.app().open(&path);
    rig.wait(|app| app.frames.len() == 3);
    rig.wait(|app| app.frame == 2);
    rig.key(NONE, Key::G);
    assert!(!rig.app().playing);
}

#[test]
fn drawing_with_the_mouse() {
    let mut rig = Rig::new(1);
    rig.key(NONE, Key::F12);
    rig.h.run_steps(2);
    assert_eq!(rig.h.unnamed_widgets(), Vec::<String>::new());
    let mid = rig.app().view.area.center();
    mouse(&mut rig, mid - vec2(20.0, 0.0), Some(true));
    mouse(&mut rig, mid + vec2(20.0, 0.0), None);
    mouse(&mut rig, mid + vec2(20.0, 0.0), Some(false));
    let color = rig.app().paint.as_ref().unwrap().color;
    let pixel = |rig: &mut Rig, x, y| rig.app().image().unwrap()[(x, y)].0;
    assert_eq!((pixel(&mut rig, 50, 40), pixel(&mut rig, 50, 60)), (color, [50, 60, 60, 255]));
    assert!(rig.app().selection.is_none() && rig.app().dirty && rig.app().undo.len() == 1);
    // the colour of the picture into the hand
    rig.app().paint.as_mut().unwrap().tool = paint::Tool::Pick;
    mouse(&mut rig, mid + vec2(10.5, 20.5), Some(true));
    mouse(&mut rig, mid + vec2(10.5, 20.5), Some(false));
    assert_eq!((rig.app().paint.as_ref().unwrap().color, rig.app().undo.len()), ([60, 60, 60, 255], 1));
    rig.key(CTRL, Key::Z);
    assert_eq!(pixel(&mut rig, 50, 40), [50, 40, 60, 255]);
    rig.key(NONE, Key::Escape);
    assert!(rig.app().paint.is_none() && rig.app().doc.is_some());
}

#[test]
fn a_jpg_file_is_turned_from_the_keys() {
    let mut rig = Rig::new(1);
    let path = rig.file("photo.jpg");
    let picture = RgbaImage::from_pixel(64, 32, image::Rgba([90, 90, 90, 255]));
    img::save(&[(Arc::new(picture), 0)], &path, &Default::default(), None).unwrap();
    assert!(!rig.app().allowed(Command::Lossless(img::JpegTurn::Left)), "a PNG");
    rig.app().open(&path);
    rig.wait(|app| app.path().is_some_and(|shown| shown.ends_with("photo.jpg")));
    rig.key(CTRL | Modifiers::SHIFT, Key::R);
    rig.wait(|app| !app.loading());
    assert_eq!((rig.size(), rig.app().dirty), ((32, 64), false));
}

/// Held while a test plays something: without a sound card libmpv tries SDL, which cannot start twice at once.
pub fn one_player() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// A second of silence as a WAV file.
pub fn silence() -> Vec<u8> {
    let mut wav =
        b"RIFF\x64\x1f\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x40\x1f\0\0\x40\x1f\0\0\x01\0\x08\0data\x40\x1f\0\0".to_vec();
    wav.resize(wav.len() + 8000, 128);
    wav
}

/// A server plays nothing. There the message takes the place of the sound, and everything else is the same.
#[test]
fn a_sound_between_pictures() {
    use egui_kittest::kittest::Queryable;
    let _one = one_player();
    let mut rig = Rig::new(2);
    let (sound, moved) = (rig.file("p1a.wav"), rig.file("p3.wav"));
    std::fs::write(&sound, silence()).unwrap();
    rig.key(NONE, Key::F5);
    rig.wait(|app| app.files.len() == 3);
    rig.key(NONE, Key::Space);
    assert!(rig.app().doc.is_none() && (rig.app().player.is_some() || rig.app().failed().is_some()));
    if rig.app().player.is_some() {
        rig.h.run_steps(2);
        assert_eq!(rig.h.unnamed_widgets(), Vec::<String>::new());
        // the painted name is told to a screen reader too
        rig.h.get_by_role_and_label(egui::accesskit::Role::Image, "p1a.wav");
        assert_eq!(rig.app().path(), Some(&*sound));
        // closed for as long as another name takes
        rig.app().release(std::slice::from_ref(&sound));
        assert!(rig.app().player.is_none());
        std::fs::rename(&sound, &moved).unwrap();
        rig.app().files_changed(&[], &[(sound, moved.clone())]);
        rig.app().show_again();
        rig.wait(|app| app.player.is_some() || app.failed().is_some());
        // gone, so the next one is shown
        rig.app().release(std::slice::from_ref(&moved));
        rig.app().files_changed(&[moved], &[]);
        rig.app().show_again();
    } else {
        rig.key(NONE, Key::Space);
    }
    rig.wait(|app| app.doc.is_some());
    assert_eq!((rig.size(), rig.app().player.is_none()), ((110, 80), true));
}

#[test]
fn files_that_disappear_or_change_their_name() {
    let mut rig = Rig::new(3);
    rig.key(NONE, Key::Space);
    let (gone, old, new) = (rig.file("p1.png"), rig.file("p2.png"), rig.file("q.png"));
    std::fs::rename(&old, &new).unwrap();
    rig.app().files_changed(&[], &[(old, new.clone())]);
    assert_eq!(rig.app().path(), Some(&*new));
    rig.app().files_changed(&[gone], &[]);
    assert_eq!((rig.app().position, rig.app().files.len()), (0, 2));
    rig.app().files_changed(&[new], &[]);
    rig.wait(|app| !app.loading());
    assert_eq!(rig.size(), (120, 80));
}

#[test]
fn overview() {
    let mut rig = Rig::new(5);
    rig.key(NONE, Key::T);
    assert!(rig.app().in_thumbs);
    rig.wait(|app| app.thumbs.files.len() == 5);
    rig.key(NONE, Key::End);
    assert_eq!(rig.app().picked(), [rig.file("p5.png")]);
    rig.h.key_press(Key::Enter);
    rig.h.step();
    rig.h.step();
    rig.wait(|app| !app.in_thumbs && !app.loading());
    assert_eq!(rig.size(), (140, 80));
}

/// The language is one for all tests: held by those that change it or look for texts.
pub static LANGUAGE: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Opens every window in every language. The test library stops at letters the font does not have.
#[test]
fn every_dialog_in_every_language() {
    use egui_kittest::kittest::Queryable;
    let _language = LANGUAGE.lock();
    let mut rig = Rig::new(2);
    rig.app().conf.batch.changes =
        batch::Changes { on: true, resize: true, crop: true, canvas: true, text: true, ..Default::default() };
    rig.app().conf.plugins_off.clear();
    for (code, ..) in lang::BUILT_IN {
        lang::set_language(code);
        for &command in ui::MENU_COMMANDS {
            if command == Command::Thumbs {
                continue;
            }
            rig.app().run(command);
            assert!(rig.app().dialog.is_some() || rig.app().update.is_open(), "{command:?}");
            rig.h.run_steps(2);
            // every field has a name for programs that read the screen aloud
            assert_eq!(rig.h.unnamed_widgets(), Vec::<String>::new(), "{command:?}");
            // its buttons say what they do
            let ok = rig.h.query_all_by_role_and_label(egui::accesskit::Role::Button, tr("OK"));
            assert_eq!(ok.count(), 0, "{command:?}");
            rig.app().close_dialog();
            if rig.app().update.is_open() {
                rig.h.key_press(Key::Escape);
            }
            rig.h.step();
            assert!(!rig.app().update.is_open());
        }
    }
    lang::set_language("en");
}

#[test]
fn a_preview_ends_with_its_window() {
    let mut rig = Rig::new(1);
    rig.app().run(Command::Effects);
    rig.h.run_steps(3);
    assert!(rig.app().preview.is_some());
    rig.h.key_press(Key::Escape);
    rig.h.run_steps(2);
    assert!(rig.app().preview.is_none() && rig.app().dialog.is_none() && !rig.app().dirty);
    rig.app().run(Command::Effects);
    rig.h.run_steps(3);
    rig.h.key_press(Key::Enter);
    rig.h.step();
    rig.wait(|app| app.job.is_none());
    assert!(rig.app().dirty && rig.app().undo.len() == 1 && rig.app().preview.is_none());
}

#[test]
fn the_look_follows_the_system() {
    let mut rig = Rig::new(0);
    rig.h.step();
    for theme in [egui::Theme::Dark, egui::Theme::Light] {
        rig.h.input_mut().system_theme = Some(theme);
        rig.h.step();
        assert_eq!(rig.app().ctx.theme(), theme);
    }
    let ctx = rig.app().ctx.clone();
    ui::choose_look(&ctx, conf::Look::Dark);
    rig.h.step();
    assert_eq!(ctx.theme(), egui::Theme::Dark);
}

#[test]
fn distances_and_colours_come_from_the_shared_look() {
    rust_bausteine::look::check::sources(concat!(env!("CARGO_MANIFEST_DIR"), "/src"));
}

/// A click on a key in the list, then the new key: Esc and Enter reach the list and do not close the window.
#[test]
fn a_key_is_changed_by_clicks() {
    let _language = LANGUAGE.lock();
    use egui_kittest::kittest::Queryable;
    let mut rig = Rig::new(2);
    let click = |rig: &mut Rig, name: &str| {
        rig.h.run_steps(3);
        rig.h.get_by_label(name).click();
        rig.h.run_steps(2);
    };
    rig.key(NONE, Key::F1);
    // Esc ends the waiting only
    click(&mut rig, "Open …: O");
    rig.h.key_press(Key::Escape);
    rig.h.run_steps(2);
    assert!(rig.app().dialog.is_some() && !rig.app().conf.keys.is_changed(Command::Open));
    // Enter belongs to the full screen before
    click(&mut rig, "Thumbnails: T");
    rig.h.key_press(Key::Enter);
    rig.h.run_steps(2);
    assert!(rig.app().dialog.is_some() && !rig.app().in_thumbs);
    assert_eq!(rig.app().conf.keys.text(Command::Thumbs).as_deref(), Some("Enter"));
    assert_eq!(rig.app().conf.keys.text(Command::Fullscreen), None);
    // a key more, and one less
    click(&mut rig, "Reopen: Add a key");
    rig.h.key_press(Key::K);
    click(&mut rig, "Reopen: Shift+R");
    click(&mut rig, "Reopen: Remove");
    assert_eq!(rig.app().conf.keys.text(Command::Reopen).as_deref(), Some("K"));
    rig.h.key_press(Key::Escape);
    rig.h.run_steps(2);
    assert!(rig.app().dialog.is_none());
    rig.key(NONE, Key::T);
    assert!(!rig.app().in_thumbs);
    rig.key(NONE, Key::Enter);
    assert!(rig.app().in_thumbs && !rig.app().fullscreen);
    rig.key(NONE, Key::F1);
    click(&mut rig, "Reset all keys");
    rig.h.run_steps(3);
    rig.h.get_by_role_and_label(egui::accesskit::Role::Button, "Reset all keys").click();
    rig.h.run_steps(3);
    assert!(!rig.app().conf.keys.is_changed(Command::Thumbs) && !rig.app().conf.keys.is_changed(Command::Reopen));
}

/// A notch of the wheel is one step, with ctrl too: egui makes a pinch of it that would zoom on.
#[test]
fn a_notch_of_the_wheel_is_one_step() {
    let mut rig = Rig::new(1);
    let point = rig.app().view.area.center() + vec2(30.0, 20.0);
    mouse(&mut rig, point, None);
    let mut zooms = Vec::new();
    for (wheel_zooms, modifiers) in [(true, NONE), (false, CTRL)] {
        rig.app().conf.wheel_zooms = wheel_zooms;
        for lines in [1.0, -1.0] {
            rig.app().zoom_to(1.0, None);
            rig.h.event(egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Line,
                delta: vec2(0.0, lines),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Wheel,
                modifiers,
            });
            // the smooth scrolling goes on for some frames
            rig.h.run_steps(20);
            zooms.push(rig.app().view.zoom);
        }
    }
    let (up, down) = (view::next_zoom(1.0, true, 0.0), view::next_zoom(1.0, false, 0.0));
    assert_eq!(zooms, [up, down, up, down]);
}

/// One at a time: the wheel goes through the pages, and never on to the next file.
#[test]
fn the_wheel_goes_through_pages() {
    let mut rig = Rig::new(2);
    rig.app().conf.pages_one_by_one = true;
    let turn = |rig: &mut Rig, lines: f32, modifiers: Modifiers| {
        rig.h.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: vec2(0.0, lines),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            modifiers,
        });
        // the smooth scrolling goes on for some frames
        rig.h.run_steps(20);
        rig.wait(|app| app.job.is_none() && !app.loading());
    };
    let page = |rig: &mut Rig| rig.app().page_and_count().0;
    // the edges of what is seen, in pixels of the picture
    let seen = |rig: &mut Rig| {
        let points = rig.h.ctx.pixels_per_point();
        let view = &rig.app().view;
        let half = view.area.height() * points / view.zoom / 2.0;
        (view.center.y - half, view.center.y + half)
    };
    // between the two pictures, so that both have a neighbour
    let frames: Frames = (0..3).map(|index| (Arc::new(RgbaImage::new(100 + index, 2000)), 0)).collect();
    let path = rig.file("p1a.tif");
    img::save(&frames, &path, &Default::default(), None).unwrap();
    rig.app().open(&path);
    rig.key(NONE, Key::F5);
    rig.wait(|app| app.files.len() == 3 && app.position == 1 && app.has_pages());
    let point = rig.app().view.area.center();
    mouse(&mut rig, point, None);

    // the page fits: a notch is a page, and it stops at both ends
    let mut pages = Vec::new();
    for lines in [1.0, -1.0, -1.0, -1.0, 1.0, 1.0, 1.0] {
        turn(&mut rig, lines, NONE);
        pages.push(page(&mut rig));
    }
    assert_eq!((pages, rig.app().position), (vec![0, 1, 2, 2, 1, 0, 0], 1));
    // small steps of a touchpad add up
    for expected in [0, 0, 1] {
        turn(&mut rig, -0.4, NONE);
        assert_eq!(page(&mut rig), expected);
    }
    turn(&mut rig, 1.0, NONE);

    // larger than the window it moves to the edge first
    rig.app().zoom_to(1.0, None);
    rig.app().view.center.y = 0.0;
    rig.h.step();
    turn(&mut rig, -1.0, NONE);
    assert!(page(&mut rig) == 0 && seen(&mut rig).0 > 1.0);
    turn(&mut rig, -100.0, NONE);
    assert!(page(&mut rig) == 0 && seen(&mut rig).1 > 1999.0);
    turn(&mut rig, -1.0, NONE);
    assert!(page(&mut rig) == 1 && seen(&mut rig).0.abs() < 0.1, "on at the top, {:?}", seen(&mut rig));
    turn(&mut rig, 1.0, NONE);
    assert!(page(&mut rig) == 0 && seen(&mut rig).1 > 1999.9, "back at the bottom, {:?}", seen(&mut rig));
    assert_eq!(rig.app().view.zoom, 1.0);

    // when the wheel zooms, it goes on zooming, and ctrl goes through the pages
    rig.app().conf.set_wheel(conf::Wheel::Zoom);
    turn(&mut rig, -1.0, CTRL);
    assert_eq!((page(&mut rig), rig.app().view.zoom), (1, 1.0));
    turn(&mut rig, 1.0, NONE);
    assert_eq!((page(&mut rig), rig.app().view.zoom), (1, view::next_zoom(1.0, true, 0.0)));
}

#[test]
fn with_shift_the_wheel_goes_from_side_to_side() {
    let mut rig = Rig::new(1);
    rig.app().conf.pages_one_by_one = true;
    let frames: Frames = (0..2).map(|index| (Arc::new(RgbaImage::new(3000 + index, 100)), 0)).collect();
    let path = rig.file("wide.tif");
    img::save(&frames, &path, &Default::default(), None).unwrap();
    rig.app().open(&path);
    rig.wait(App::has_pages);
    let point = rig.app().view.area.center();
    mouse(&mut rig, point, None);
    let turn = |rig: &mut Rig| {
        let event = egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: vec2(0.0, -1.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            modifiers: Modifiers::SHIFT,
        };
        rig.h.event_modifiers(event, Modifiers::SHIFT);
        // the smooth scrolling goes on for some frames
        rig.h.run_steps(20);
        rig.wait(|app| app.job.is_none() && !app.loading());
        (rig.app().page_and_count().0, rig.app().view.center.x)
    };
    // wider than the window, and its lower edge is in sight
    rig.app().zoom_to(1.0, None);
    rig.h.step();
    let before = rig.app().view.center.x;
    let (page, after) = turn(&mut rig);
    assert!(page == 0 && after > before + 10.0, "{page} {before} {after}");
    // there is no side to go to
    rig.app().zoom_to(0.1, None);
    rig.h.step();
    assert_eq!(turn(&mut rig).0, 1);
}

/// The pages are one below the other, and the wheel moves them without a jump.
#[test]
fn pages_scroll_one_below_the_other() {
    let mut rig = Rig::new(1);
    let notch = |rig: &mut Rig, lines: f32, modifiers: Modifiers| {
        rig.h.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: vec2(0.0, lines),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            modifiers,
        });
    };
    let turn = |rig: &mut Rig, lines: f32| {
        notch(rig, lines, NONE);
        rig.h.run_steps(30);
        rig.wait(|app| app.job.is_none() && !app.loading() && app.loading.is_empty());
    };
    let page = |rig: &mut Rig| rig.app().page_and_count().0;
    // where the top of the first page is, in points; all pages have the same height
    let top = |rig: &mut Rig| {
        let zoom = rig.app().view.zoom;
        let page = rig.app().page_and_count().0 as f32;
        rig.app().to_screen(egui::Pos2::ZERO).y - page * (1000.0 * zoom + 10.0)
    };
    let frames: Frames = (0..5).map(|index| (Arc::new(RgbaImage::new(300 + index, 1000)), 0)).collect();
    let path = rig.file("pages.tif");
    img::save(&frames, &path, &Default::default(), None).unwrap();
    rig.app().open(&path);
    rig.wait(|app| app.pages_flow() && app.loading.is_empty());
    let area = rig.app().view.area;
    mouse(&mut rig, area.center(), None);
    rig.app().zoom_to(0.5, None);
    rig.h.run_steps(3);

    // every frame goes on by a little, also where the next page becomes the picture
    let begin = top(&mut rig);
    let mut last = begin;
    for _ in 0..8 {
        notch(&mut rig, -1.0, NONE);
        for _ in 0..12 {
            rig.h.step();
            let now = top(&mut rig);
            assert!(now <= last + 0.01 && last - now < 100.0, "{last} {now}");
            last = now;
        }
        rig.wait(|app| app.loading.is_empty());
    }
    rig.h.run_steps(30);
    assert!((begin - top(&mut rig) - 800.0).abs() < 1.0, "{begin} {}", top(&mut rig));
    assert_eq!((page(&mut rig), rig.app().view.zoom), (2, 0.5));
    // more than one page is on the screen
    let seen = rig.app().sheets().into_iter().filter(|(_, sheet)| {
        let half = area.height() / rig.app().view.zoom / 2.0;
        let y = rig.app().view.center.y;
        sheet.top() < y + half && sheet.bottom() > y - half
    });
    assert!(seen.count() > 1);

    // far beyond both ends it stays at the first and the last one, in the middle of the window
    for (lines, expected) in [(-100.0, 4), (100.0, 0)] {
        turn(&mut rig, lines);
        rig.wait(|app| app.page_and_count().0 == expected);
        assert_eq!(rig.app().view.center.y, 500.0);
    }

    // a selection stays while its page is seen
    rig.app().selection = Some([10, 900, 50, 50]);
    turn(&mut rig, -4.0);
    assert!(page(&mut rig) == 0 && rig.app().selection.is_some());
    turn(&mut rig, -3.0);
    assert!(page(&mut rig) == 1 && rig.app().selection.is_none());

    // a press on the page below is meant for that one
    let below = rig.app().sheets().iter().find(|(page, _)| *page == 2).unwrap().1;
    let point = rig.app().to_screen(below.center_top()) + vec2(0.0, 20.0);
    assert!(area.contains(point));
    mouse(&mut rig, point, Some(true));
    mouse(&mut rig, point + vec2(20.0, 10.0), None);
    mouse(&mut rig, point + vec2(30.0, 10.0), Some(false));
    let selection = rig.app().selection.unwrap();
    assert!(page(&mut rig) == 2 && selection[1].abs_diff(40) < 3, "{selection:?}");

    // changes keep the page, and who goes on is asked
    rig.key(NONE, Key::H);
    assert!(rig.app().dirty);
    turn(&mut rig, -50.0);
    assert!(page(&mut rig) == 2 && rig.app().dialog.is_none());
    turn(&mut rig, -1.0);
    assert!(page(&mut rig) == 2 && rig.app().dialog.is_some() && rig.app().dirty);
    rig.app().close_dialog();
    rig.app().dirty = false;

    // when the wheel zooms, ctrl scrolls
    rig.app().conf.set_wheel(conf::Wheel::Zoom);
    let before = top(&mut rig);
    notch(&mut rig, 1.0, CTRL);
    rig.h.run_steps(30);
    assert!((top(&mut rig) - before - 100.0).abs() < 1.0 && rig.app().view.zoom == 0.5);

    // the keys go to the top of a page
    let now = page(&mut rig);
    rig.app().zoom_to(1.0, None);
    rig.key(CTRL, Key::PageDown);
    assert_eq!(page(&mut rig), now + 1);
    let edge = rig.app().to_screen(egui::Pos2::ZERO).y;
    assert!((edge - area.top()).abs() < 0.1, "{edge}");
}

/// Each is work that the window waits for.
#[test]
fn no_frame_makes_more_than_one_page_ready() {
    let mut rig = Rig::new(1);
    let frames: Frames = (0..9).map(|index| (Arc::new(RgbaImage::new(300 + index, 200)), 0)).collect();
    let path = rig.file("pages.tif");
    img::save(&frames, &path, &Default::default(), None).unwrap();
    rig.app().open(&path);
    rig.wait(|app| app.pages_flow() && app.loading.is_empty());
    // the first ones are seen, and one more is made ready below the window
    rig.app().zoom_to(0.5, None);
    rig.wait(|app| app.loading.is_empty() && app.view.textures.len() > 3);
    rig.h.run_steps(20);
    let all = rig.app().view.textures.len();
    rig.app().view.textures.clear();
    for made in 1..=all {
        rig.h.step();
        assert_eq!(rig.app().view.textures.len(), made);
    }
}

/// The small pages and the scroll bar lead to every page.
#[test]
fn small_pages_and_the_scroll_bar_lead_through_the_file() {
    use egui_kittest::kittest::Queryable;
    let _language = LANGUAGE.lock();
    let mut rig = Rig::new(1);
    let plain = rig.app().view.area;
    let frames: Frames = (0..30).map(|index| (Arc::new(RgbaImage::new(300 + index, 400)), 0)).collect();
    let path = rig.file("pages.tif");
    img::save(&frames, &path, &Default::default(), None).unwrap();
    rig.app().open(&path);
    rig.wait(|app| app.pages_flow() && app.loading.is_empty() && app.view.pages.small.count() > 2);
    rig.h.run_steps(3);
    assert_eq!(rig.h.unnamed_widgets(), Vec::<String>::new());
    rig.h.get_by_label("Page 1");
    let area = rig.app().view.area;
    assert!(area.left() > plain.left() + 80.0 && area.right() < plain.right() - 8.0, "{area} {plain}");

    // to the top of the page that was clicked
    rig.app().zoom_to(2.0, None);
    rig.h.get_by_label("Page 3").click();
    rig.wait(|app| app.page_and_count().0 == 2 && !app.loading());
    rig.h.run_steps(3);
    assert!((rig.app().to_screen(egui::Pos2::ZERO).y - area.top()).abs() < 0.1);

    // the handle goes to the end and back, and the small page of the last one comes into sight
    let x = plain.right() - 5.0;
    assert!(rig.h.query_by_label("Page 30").is_none());
    let (_, _, part) = rig.app().place_in_file();
    assert!(part < 0.1);
    rig.app().run(Command::FirstPage);
    rig.wait(|app| app.page_and_count().0 == 0 && !app.loading());
    rig.h.run_steps(3);
    mouse(&mut rig, egui::pos2(x, area.top() + 5.0), Some(true));
    let mut places = Vec::new();
    for step in 1..=10 {
        mouse(&mut rig, egui::pos2(x, area.top() + 5.0 + area.height() * step as f32 / 10.0), None);
        rig.h.step();
        let (now, last, _) = rig.app().place_in_file();
        places.push(now / last);
    }
    assert!(places.is_sorted() && places[4] > 0.4 && places[4] < 0.6 && places[9] > 0.999, "{places:?}");
    mouse(&mut rig, egui::pos2(x, area.bottom()), Some(false));
    rig.wait(|app| app.page_and_count().0 == 29);
    rig.h.run_steps(3);
    rig.h.get_by_label("Page 30");
    // a press on the free part of the bar jumps there
    mouse(&mut rig, egui::pos2(x, area.top() + 1.0), Some(true));
    mouse(&mut rig, egui::pos2(x, area.top() + 1.0), Some(false));
    rig.wait(|app| app.page_and_count().0 == 0);

    // changes stay, and who goes on is asked
    rig.key(NONE, Key::H);
    mouse(&mut rig, egui::pos2(x, area.bottom() - 1.0), Some(true));
    mouse(&mut rig, egui::pos2(x, area.bottom() - 1.0), Some(false));
    assert!(rig.app().dialog.is_some() && rig.app().dirty && rig.app().page_and_count().0 == 0);
    rig.app().close_dialog();
    rig.app().dirty = false;

    rig.key(Modifiers { alt: true, shift: true, ..NONE }, Key::P);
    rig.h.run_steps(3);
    assert!(!rig.app().conf.page_bar && rig.app().view.area.left() == plain.left());
}

#[test]
fn a_page_saved_as_a_picture_has_no_other_pages() {
    let mut rig = Rig::new(1);
    let frames: Frames = (0..3).map(|index| (Arc::new(RgbaImage::new(20 + index, 30)), 0)).collect();
    let path = rig.file("pages.tif");
    img::save(&frames, &path, &Default::default(), None).unwrap();
    rig.app().open(&path);
    rig.wait(App::has_pages);
    let copy = rig.file("copy.png");
    rig.app().save_to(copy, Default::default(), None);
    rig.wait(|app| app.job.is_none());
    assert_eq!(rig.app().page_and_count(), (0, 1));
}

/// Not all pages are in the memory while the file they come from is written again.
#[test]
fn a_file_with_pages_is_saved_over_itself_a_few_at_a_time() {
    let _language = LANGUAGE.lock();
    let mut rig = Rig::new(1);
    // more than there are cores, so that they come in several parts
    let count = rayon::current_num_threads() as u32 * 2 + 3;
    let color = |page: u32| image::Rgba([page as u8, 200, 9, 255]);
    let frames: Frames =
        (0..count).map(|page| (Arc::new(RgbaImage::from_pixel(20 + page, 30, color(page))), 0)).collect();
    std::fs::create_dir(rig.file("scans")).unwrap();
    let path = rig.file("scans/many.tif");
    img::save(&frames, &path, &Default::default(), None).unwrap();
    rig.app().open(&path);
    rig.wait(App::has_pages);
    rig.app().set_page(count as usize - 2);
    rig.wait(|app| !app.loading());
    rig.key(NONE, Key::R);
    rig.key(CTRL, Key::S);
    assert!(rig.app().message.is_none() && !rig.app().dirty);
    for page in 0..count {
        let img = img::load(&path, page as usize, false).unwrap().frames[0].0.clone();
        let size = if page == count - 2 { (30, 20 + page) } else { (20 + page, 30) };
        assert_eq!((img.dimensions(), *img.get_pixel(5, 5)), (size, color(page)), "page {page}");
    }

    // nothing is lost when a page cannot be read; this one would never fit into the memory
    let (_, data) = img::tests::pages_with(&rig.file("scans"), &[0x101, 0x116], 4_000_000_000);
    let path = rig.file("scans/pages.tif");
    rig.app().open(&path);
    rig.wait(|app| app.path() == Some(&path) && app.has_pages());
    rig.key(NONE, Key::R);
    rig.key(CTRL, Key::S);
    let told = rig.app().message.take().unwrap().1;
    assert!(told.starts_with(img::TOO_LARGE), "{told}");
    assert!(rig.app().dirty && std::fs::read(&path).unwrap() == data);
    assert_eq!(std::fs::read_dir(rig.file("scans")).unwrap().count(), 2);
}

#[test]
fn another_page_does_not_lose_changes() {
    use egui_kittest::kittest::Queryable;
    let _language = LANGUAGE.lock();
    let mut rig = Rig::new(1);
    let frames: Frames = (0..3).map(|index| (Arc::new(RgbaImage::new(20 + index, 30)), 0)).collect();
    let path = rig.file("pages.tif");
    img::save(&frames, &path, &Default::default(), None).unwrap();
    rig.app().open(&path);
    rig.wait(App::has_pages);
    // the next page is there before it is asked for
    rig.wait(|app| app.loaded.iter().any(|loaded| loaded.0 == path && loaded.1 == 1));
    rig.key(NONE, Key::R);
    rig.key(CTRL, Key::PageDown);
    assert!(rig.app().dialog.is_some() && rig.app().dirty && rig.app().page_and_count() == (0, 3));
    // saved as another file, it goes on in the one with the pages
    let copy = rig.file("copy.png");
    rig.app().saved(copy);
    rig.h.run_steps(3);
    rig.h.get_by_label("Do not save").click();
    rig.wait(|app| app.dialog.is_none() && !app.loading() && app.page_and_count().0 == 1);
    assert_eq!((rig.size(), rig.app().path() == Some(path.as_path())), ((21, 30), true));
}

/// Each thing the mouse does can be another one.
#[test]
fn the_mouse_does_what_is_chosen() {
    use conf::{DoubleClick, Fit, MouseDrag, Wheel};
    use egui_kittest::kittest::Queryable;
    let _language = LANGUAGE.lock();
    let mut rig = Rig::new(3);
    let mid = rig.app().view.area.center();
    let button = |rig: &mut Rig, pos: egui::Pos2, button: PointerButton, pressed: bool| {
        rig.h.event(egui::Event::PointerMoved(pos));
        rig.h.event(egui::Event::PointerButton { pos, button, pressed, modifiers: NONE });
        rig.h.step();
    };
    let drag = |rig: &mut Rig, which: PointerButton| {
        button(rig, mid - vec2(30.0, 20.0), which, true);
        mouse(rig, mid, None);
        button(rig, mid + vec2(20.0, 10.0), which, false);
        // so that the next press is no double click
        rig.h.run_steps(60);
    };
    let turn_with_ctrl = |rig: &mut Rig, lines: f32| {
        rig.h.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: vec2(0.0, lines),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            modifiers: CTRL,
        });
        rig.h.run_steps(20);
        rig.wait(|app| app.job.is_none() && !app.loading());
    };

    // the choice in the settings is kept, the wheel too
    rig.app().run(Command::Settings);
    for label in ["Key bindings", "Wheel", "Move the picture", "Drag with the left button", "Move the picture"] {
        rig.h.run_steps(3);
        // the open list is the last one drawn
        rig.h.get_all_by_label(label).last().unwrap().click();
        rig.h.run_steps(3);
    }
    assert_eq!((rig.app().conf.wheel(), rig.app().conf.mouse.left_drag), (Wheel::Move, MouseDrag::Move));
    rig.app().close_dialog();
    rig.h.run_steps(3);

    rig.app().conf.mouse.right_drag = MouseDrag::Select;
    rig.app().zoom_to(20.0, None);
    rig.h.step();
    let before = rig.app().view.center;
    drag(&mut rig, PointerButton::Primary);
    assert!(rig.app().selection.is_none() && (rig.app().view.center - before).length() > 1.0);
    let before = rig.app().view.center;
    drag(&mut rig, PointerButton::Secondary);
    assert!(rig.app().selection.is_some() && rig.app().view.center == before);

    // a click into the selection only takes it away
    rig.app().conf.mouse.click_fits_selection = false;
    button(&mut rig, mid, PointerButton::Primary, true);
    button(&mut rig, mid, PointerButton::Primary, false);
    assert!(rig.app().selection.is_none() && rig.app().view.zoom == 20.0);
    rig.h.run_steps(60);

    rig.app().conf.mouse.ctrl_wheel = Wheel::Move;
    let before = rig.app().view.center;
    turn_with_ctrl(&mut rig, 1.0);
    assert!(rig.app().view.zoom == 20.0 && rig.app().view.center.y < before.y);
    rig.app().conf.mouse.ctrl_wheel = Wheel::Browse;
    rig.app().zoom_to(1.0, None);
    turn_with_ctrl(&mut rig, -1.0);
    assert_eq!((rig.app().position, rig.app().view.zoom), (1, 1.0));

    for (choice, fullscreen, fit) in [
        (DoubleClick::Nothing, false, None),
        (DoubleClick::FitWindow, false, Some(Fit::Window)),
        (DoubleClick::Fullscreen, true, Some(Fit::Window)),
    ] {
        rig.app().conf.mouse.double_click = choice;
        rig.app().zoom_to(1.0, None);
        rig.app().view.fit = if choice == DoubleClick::Fullscreen { fit } else { None };
        for _ in 0..2 {
            // in one frame, or the clicks are too far apart for a double click
            for pressed in [true, false] {
                let button = PointerButton::Primary;
                let event = egui::Event::PointerButton { pos: mid, button, pressed, modifiers: NONE };
                rig.h.input_mut().events.push(event);
            }
            rig.h.step();
        }
        assert_eq!((rig.app().fullscreen, rig.app().view.fit), (fullscreen, fit), "{choice:?}");
        rig.h.run_steps(60);
    }
}

/// The same list in the settings: it keeps the pressed key from the tabs, and leaving the tab ends the waiting.
#[test]
fn a_key_is_changed_in_the_settings() {
    let _language = LANGUAGE.lock();
    use egui_kittest::kittest::Queryable;
    let mut rig = Rig::new(2);
    let click = |rig: &mut Rig, name: &str| {
        rig.h.run_steps(3);
        rig.h.get_by_label(name).click();
        rig.h.run_steps(2);
    };
    rig.app().run(Command::Settings);
    click(&mut rig, "Key bindings");
    assert_eq!(rig.h.unnamed_widgets(), Vec::<String>::new());
    click(&mut rig, "Open …: O");
    rig.h.key_press(Key::Escape);
    rig.h.run_steps(2);
    assert!(rig.app().dialog.is_some() && !rig.app().conf.keys.is_changed(Command::Open));
    // Enter would press the tab that has the focus
    click(&mut rig, "Thumbnails: T");
    rig.h.get_by_label("Viewing").focus();
    rig.h.key_press(Key::Enter);
    rig.h.run_steps(2);
    assert_eq!(rig.app().conf.keys.text(Command::Thumbs).as_deref(), Some("Enter"));
    click(&mut rig, "Open …: O");
    click(&mut rig, "Browsing");
    rig.h.key_press(Key::K);
    click(&mut rig, "Key bindings");
    rig.h.key_press(Key::K);
    rig.h.run_steps(2);
    assert!(!rig.app().conf.keys.is_changed(Command::Open));
    for size in [vec2(787.0, 564.0), vec2(480.0, 360.0), vec2(360.0, 240.0)] {
        rig.h.set_size(size);
        rig.h.run_steps(5);
        let close = rig.h.get_by_role_and_label(egui::accesskit::Role::Button, "Close").rect();
        assert!(egui::Rect::from_min_size(egui::Pos2::ZERO, size).contains_rect(close), "{size}: {close}");
    }
    click(&mut rig, "Reset all keys");
    rig.h.run_steps(3);
    rig.h.get_by_role_and_label(egui::accesskit::Role::Button, "Reset all keys").click();
    rig.h.run_steps(3);
    assert!(!rig.app().conf.keys.is_changed(Command::Thumbs));
    rig.h.key_press(Key::Escape);
    rig.h.run_steps(2);
    assert!(rig.app().dialog.is_none());
}

#[test]
fn zoom_shows_the_old_picture_until_it_rests() {
    let mut rig = Rig::new(1);
    rig.h.run_steps(2);
    assert_eq!(rig.app().view.texture_zoom(), Some(1.0));
    rig.app().zoom_to(2.0, None);
    rig.h.step();
    // while the zoom goes on, the card scales the picture it has; the sharp one comes when it rests
    assert_eq!(rig.app().view.texture_zoom(), Some(1.0));
    rig.wait(|app| app.view.texture_zoom() == Some(2.0));
}

#[test]
fn a_narrow_window_shows_the_whole_toolbar() {
    let _language = LANGUAGE.lock();
    use egui_kittest::kittest::Queryable;
    let mut rig = Rig::new(1);
    for width in [330.0, 390.0, 430.0, 1000.0] {
        rig.h.set_size(vec2(width, 700.0));
        rig.h.run_steps(3);
        for name in ["Zoom", "Zoom in", "Image information", "About Pixel Panel"] {
            let right = rig.h.get_by_label(name).rect().right();
            assert!(right <= width, "{name} ends at {right} of {width}");
        }
        let middle = |name| rig.h.get_by_label(name).rect().center().y;
        // at 430 the line breaks between the two
        assert!(width == 430.0 || (middle("Zoom") - middle("Zoom in")).abs() < 2.0, "not in line at {width}");
    }
}

#[test]
fn sorting_keeps_the_picture_shown() {
    let mut rig = Rig::new(3);
    rig.app().run(Command::SortDown);
    rig.wait(|app| app.list_rx.is_none());
    assert_eq!((rig.app().position, rig.app().files.len(), rig.size()), (2, 3, (100, 80)));
}

#[test]
fn a_list_of_its_own_is_sorted_in_the_background() {
    let mut rig = Rig::new(3);
    let [first, second, third] = ["p1.png", "p2.png", "p3.png"].map(|name| rig.file(name));
    let list = |rig: &mut Rig| (rig.app().files.clone(), rig.app().position);
    let sizes = [(&first, 3), (&second, 1), (&third, 2)];
    sizes.iter().for_each(|(file, size)| std::fs::write(file, vec![0; *size]).unwrap());
    rig.app().set_list(vec![first.clone(), second.clone(), third.clone()], 0);
    rig.wait(|app| app.wanted.is_none());
    rig.app().run(Command::Sort(Sort::Size));
    assert_eq!(rig.app().files[0], first, "the window does not wait for it");
    rig.wait(|app| app.sorted_rx.is_none());
    assert_eq!(list(&mut rig), (vec![second.clone(), third.clone(), first.clone()], 2));
    // a file gets another name meanwhile
    rig.app().run(Command::SortDown);
    let new = rig.file("new.png");
    std::fs::rename(&second, &new).unwrap();
    rig.app().files_changed(&[], &[(second, new.clone())]);
    rig.wait(|app| app.sorted_rx.is_none());
    assert_eq!(list(&mut rig), (vec![first.clone(), third, new], 0));
    // files without a date stay in their order
    rig.app().run(Command::Sort(Sort::Taken));
    let before = rig.app().files.clone();
    rig.app().run(Command::SortDown);
    rig.wait(|app| app.sorted_rx.is_none());
    assert_eq!(rig.app().files, before);
    // what is cleared meanwhile does not come back
    rig.app().run(Command::SortDown);
    rig.app().files.clear();
    rig.wait(|app| app.sorted_rx.is_none());
    assert!(rig.app().files.is_empty());
}

/// Loading and drawing wait for the threads of rayon. Sorting opens every file and must not keep them.
#[test]
fn pictures_load_while_a_list_is_sorted_by_date_taken() {
    let mut files: Vec<_> = (0..500).map(|number| PathBuf::from(format!("{number}.jpg"))).collect();
    let threads = std::sync::Mutex::new(std::collections::HashSet::new());
    let taken = |_: &Path| {
        threads.lock().unwrap().insert(std::thread::current().name().map(String::from));
        None
    };
    sort_with(&mut files, Sort::Taken, true, |_| None, taken);
    assert_eq!(threads.into_inner().unwrap().into_iter().collect::<Vec<_>>(), [Some(BESIDE_THE_WINDOW.into())]);
}

/// With one thread it would take as long as without any of its own.
#[test]
fn a_usual_computer_sorts_by_date_taken_on_several_threads() {
    let all = rayon::current_num_threads();
    let own = beside_the_window(rayon::current_num_threads);
    assert!(own <= all && (own > 1 || all < 4), "{own} of {all}");
}

#[test]
fn a_folder_sorted_by_date_or_size_counts_what_a_link_leads_to() {
    let (dir, elsewhere) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let write = |path: &Path, bytes: usize, seconds: u64| {
        std::fs::write(path, vec![0; bytes]).unwrap();
        let date = std::time::UNIX_EPOCH + Duration::from_secs(1_000_000_000 + seconds);
        std::fs::File::options().write(true).open(path).unwrap().set_modified(date).unwrap();
    };
    let at = |name: &str| dir.path().join(name);
    write(&at("a.png"), 30, 2);
    write(&at("b.png"), 10, 3);
    write(&at("c10.png"), 20, 1);
    write(&at("c9.png"), 20, 1);
    let target = elsewhere.path().join("far.png");
    write(&target, 15, 9);
    let linked = link_file(&at("link.png"), &target);
    assert!(linked || cfg!(windows));
    let sorted = |key, down| {
        let list = list_viewable(dir.path(), key, down).unwrap();
        list.iter().map(|path| ui::file_name(path)).collect::<Vec<_>>()
    };
    let wanted = |names: &[&str]| {
        names.iter().filter(|name| linked || **name != "link.png").map(|name| name.to_string()).collect::<Vec<_>>()
    };
    assert_eq!(sorted(Sort::Size, false), wanted(&["b.png", "link.png", "c9.png", "c10.png", "a.png"]));
    assert_eq!(sorted(Sort::Size, true), wanted(&["a.png", "c10.png", "c9.png", "link.png", "b.png"]));
    assert_eq!(sorted(Sort::Date, false), wanted(&["c9.png", "c10.png", "a.png", "b.png", "link.png"]));
    assert_eq!(sorted(Sort::Name, true), wanted(&["link.png", "c10.png", "c9.png", "b.png", "a.png"]));
    // a list of its own is sorted the same way
    let mut list = list_viewable(dir.path(), Sort::Name, false).unwrap();
    sort(&mut list, Sort::Date, true);
    assert_eq!(list, list_viewable(dir.path(), Sort::Date, true).unwrap());
}

#[test]
fn a_running_job_keeps_the_picture_it_started_with() {
    let mut rig = Rig::new(2);
    // loaded ahead, so nothing but the job holds it back
    rig.wait(|app| app.loaded.iter().any(|loaded| loaded.0.ends_with("p2.png")));
    rig.app().run_in_background("Working …", || {
        std::thread::sleep(Duration::from_millis(300));
        Box::new(|_| {})
    });
    let second = rig.file("p2.png");
    rig.app().open(&second);
    rig.h.run_steps(5);
    assert!(rig.app().job.is_some() && rig.size() == (100, 80), "the second picture waits for the job");
    rig.wait(|app| app.job.is_none() && app.doc.as_ref().is_some_and(|doc| doc.path.ends_with("p2.png")));
}

#[derive(Debug)]
struct Dropped(PathBuf);
impl egui::DroppedFile for Dropped {
    fn path(&self) -> &Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        Err("only the name counts".into())
    }
}

#[test]
fn a_file_dropped_during_a_job_opens_after_its_report() {
    let mut rig = Rig::new(2);
    let (finish, finished) = channel::<()>();
    rig.app().run_in_background("Working …", move || {
        let _ = finished.recv();
        Box::new(|app| app.open_dialog(dialogs::Unsaved(None)))
    });
    let second = rig.file("p2.png");
    rig.h.input_mut().dropped_files.push(Arc::new(Dropped(second)));
    rig.h.run_steps(3);
    finish.send(()).unwrap();
    rig.wait(|app| app.job.is_none());
    rig.h.run_steps(3);
    assert!(rig.app().dialog.is_some() && rig.size() == (100, 80), "the report stays, the file waits");
    rig.app().close_dialog();
    rig.wait(|app| app.doc.as_ref().is_some_and(|doc| doc.path.ends_with("p2.png")));
}

#[test]
fn a_file_dropped_on_the_report_opens_after_it() {
    let _language = LANGUAGE.lock();
    use egui_kittest::kittest::Queryable;
    let mut rig = Rig::new(2);
    let (first, second) = (rig.file("p1.png"), rig.file("p2.png"));
    rig.app().open_dialog(dialogs::BatchDialog::new(vec![first], batch::Batch::default()));
    rig.h.run_steps(2);
    rig.h.get_by_label("Start").click();
    rig.h.run_steps(2);
    rig.wait(|app| app.job.is_none() && app.dialog.is_some());
    rig.h.input_mut().dropped_files.push(Arc::new(Dropped(second)));
    rig.h.run_steps(3);
    assert!(rig.app().dialog.is_some() && rig.size() == (100, 80), "the report stays, the file waits");
    rig.h.get_by_label("Close").click();
    rig.wait(|app| app.doc.as_ref().is_some_and(|doc| doc.path.ends_with("p2.png")));
}

#[test]
fn moving_asks_before_unsaved_changes_are_lost() {
    let _language = LANGUAGE.lock();
    use egui_kittest::kittest::Queryable;
    let mut rig = Rig::new(1);
    let (picture, to) = (rig.file("p1.png"), rig.file("moved"));
    std::fs::create_dir(&to).unwrap();
    rig.app().dirty = true;
    rig.app().open_dialog(dialogs::Transfer { files: vec![picture.clone()], copy: false, to: Some(to) });
    rig.h.run_steps(2);
    rig.h.get_by_label("Move").click();
    rig.h.run_steps(3);
    assert!(picture.exists(), "the file stays where it is");
    assert_eq!(rig.app().dialog.as_ref().map(|dialog| dialog.title()), Some(tr("The picture was changed").into()));
}

#[test]
fn renaming_replaces_no_other_file() {
    let _language = LANGUAGE.lock();
    use egui_kittest::kittest::Queryable;
    let mut rig = Rig::new(1);
    let mut picture = rig.file("p1.png");
    // the sign for Kelvin is a k in lower case, but a letter of its own in the name of a file
    for (new, taken) in [("k", false), ("K", cfg!(not(windows))), ("\u{212a}", true)] {
        let to = rig.file(&format!("{new}.png"));
        if taken {
            // a list on its way would have the other file in it
            rig.wait(|app| app.list_rx.is_none());
            std::fs::write(&to, "other").unwrap();
        }
        rig.app().open_dialog(dialogs::Rename::new(picture.clone()));
        rig.h.run_steps(2);
        rig.h.event(egui::Event::Text(new.into()));
        rig.h.run_steps(2);
        rig.h.get_by_role_and_label(egui::accesskit::Role::Button, "Rename").click();
        rig.h.run_steps(2);
        assert_eq!((rig.app().message.is_some(), rig.app().dialog.is_some()), (taken, taken), "{new}");
        if taken {
            assert_eq!(std::fs::read(&to).unwrap(), b"other");
        } else {
            picture = to;
        }
        assert_eq!(rig.app().files, [picture.clone()]);
        rig.app().message = None;
        rig.app().close_dialog();
        rig.h.step();
    }
}

#[test]
fn an_empty_or_slashed_name_gets_a_message_and_keeps_the_window() {
    let _language = LANGUAGE.lock();
    use egui_kittest::kittest::Queryable;
    let mut rig = Rig::new(1);
    let picture = rig.file("p1.png");
    rig.app().open_dialog(dialogs::Rename::new(picture.clone()));
    rig.h.run_steps(2);
    // the stem is selected when the window opens: a slash replaces it
    rig.h.event(egui::Event::Text("/".into()));
    rig.h.run_steps(2);
    rig.h.get_by_role_and_label(egui::accesskit::Role::Button, "Rename").click();
    rig.h.run_steps(2);
    assert!(rig.app().message.is_some() && rig.app().dialog.is_some(), "the window stays with a message");
    assert!(picture.exists());
}

#[test]
fn an_animation_that_becomes_too_large_while_it_opens_stays_as_it_is() {
    let _language = LANGUAGE.lock();
    let mut rig = Rig::new(1);
    let resize = |side| ops::Op::Resize(ops::Resize { width: side, height: side, ..Default::default() });
    let run = |rig: &mut Rig, side| after_open(vec![resize(side)], false, false, None)(rig.app());
    run(&mut rig, 50.0);
    assert!(rig.size() == (50, 40) && rig.app().dirty && rig.app().undo.is_empty() && rig.app().message.is_none());
    rig.app().dirty = false;
    // three terabytes, which no computer has
    rig.app().frames = vec![(Arc::new(RgbaImage::new(1, 1)), 70); 350_000];
    run(&mut rig, 1500.0);
    let told = rig.app().message.take().map(|(_, text)| text);
    assert_eq!(told.as_deref(), Some(img::TOO_LARGE));
    assert!(!rig.app().dirty && rig.app().frames.iter().all(|(frame, _)| frame.dimensions() == (1, 1)));
}

#[test]
fn an_animation_is_not_saved_over_as_one_picture() {
    let mut rig = Rig::new(1);
    let picture = rig.app().image().unwrap().clone();
    rig.app().frames = vec![(picture.clone(), 100), (picture, 100)];
    rig.key(CTRL, Key::S);
    assert!(rig.app().dialog.is_some(), "Save as opens instead of writing one frame");
}

#[test]
fn an_animation_without_its_end_does_not_replace_the_file() {
    let _language = LANGUAGE.lock();
    let mut rig = Rig::new(1);
    let picture = rig.app().image().unwrap().clone();
    let path = rig.file("film.gif");
    img::save(&[(picture.clone(), 100), (picture, 100)], &path, &Default::default(), None).unwrap();
    let before = std::fs::read(&path).unwrap();
    rig.app().open(&path);
    rig.wait(|app| app.path() == Some(&path));
    // as if the rest did not fit into the memory
    Arc::make_mut(rig.app().doc.as_mut().unwrap()).cut_off = true;
    rig.app().frames.truncate(1);
    rig.app().save_to(path.clone(), Default::default(), None);
    rig.wait(|app| app.job.is_none());
    let told = rig.app().message.take().map(|(_, text)| text);
    assert!(told.as_ref().is_some_and(|text| text.contains("too long to be saved as a whole")), "{told:?}");
    assert!(std::fs::read(&path).unwrap() == before);
}

#[test]
fn the_text_on_the_picture_has_the_decimal_sign_of_the_language() {
    let _language = LANGUAGE.lock();
    let mut rig = Rig::new(1);
    let app = rig.app();
    Arc::make_mut(app.doc.as_mut().unwrap()).bytes = 1536;
    app.conf.fullscreen_text = "size $S".into();
    app.fullscreen = true;
    lang::set_language("de");
    rig.h.step();
    lang::set_language("en");
    let texts = rig.h.output().shapes.iter().filter_map(|shape| match &shape.shape {
        egui::Shape::Text(text) => Some(text.galley.text()),
        _ => None,
    });
    let texts: Vec<_> = texts.filter(|text| text.starts_with("size")).collect();
    assert!(!texts.is_empty() && texts.iter().all(|text| *text == "size 1,5 KB"), "{texts:?}");
}

#[test]
fn pages_saved_as_single_files_replace_nothing() {
    let mut rig = Rig::new(0);
    let pages: Vec<_> = (1..4).map(|side| (Arc::new(RgbaImage::new(side * 10, 20)), 100)).collect();
    let folder = rig.dir.path().to_path_buf();
    for (name, stem) in [("scan.tif", "scan"), ("film.gif", "film")] {
        let path = rig.file(name);
        img::save(&pages, &path, &Default::default(), None).unwrap();
        std::fs::write(rig.file(&format!("{stem}_002.png")), "mine").unwrap();
        rig.h.step();
        rig.app().open(&path);
        rig.wait(|app| app.path() == Some(&path));
        rig.app().extract_pages_to(folder.clone());
        rig.wait(|app| app.job.is_none());
        assert!(rig.app().message.is_none());
        assert_eq!(std::fs::read(rig.file(&format!("{stem}_002.png"))).unwrap(), b"mine");
        let width = |end: &str| image::image_dimensions(rig.file(&format!("{stem}_{end}.png"))).unwrap().0;
        assert_eq!(["001", "002 (2)", "003"].map(width), if stem == "scan" { [10, 20, 30] } else { [30; 3] });
    }
}

#[test]
fn a_late_list_finds_the_picture_shown_by_now() {
    let mut rig = Rig::new(3);
    let (tx, rx) = channel();
    let folder = rig.dir.path().to_path_buf();
    let (first, list) = (rig.file("p1.png"), rig.app().files.iter().rev().cloned().collect::<Vec<_>>());
    rig.app().list_rx = Some((folder, Some(first), rx));
    rig.key(CTRL, Key::End);
    tx.send(Ok(list)).unwrap();
    rig.wait(|app| app.list_rx.is_none());
    assert_eq!((rig.app().position, rig.size()), (0, (120, 80)));
}

#[test]
fn moving_other_files_does_not_ask() {
    let _language = LANGUAGE.lock();
    use egui_kittest::kittest::Queryable;
    let mut rig = Rig::new(2);
    let (other, to) = (rig.file("p2.png"), rig.file("moved"));
    std::fs::create_dir(&to).unwrap();
    rig.app().dirty = true;
    rig.app().open_dialog(dialogs::Transfer { files: vec![other.clone()], copy: false, to: Some(to) });
    rig.h.run_steps(2);
    rig.h.get_by_label("Move").click();
    rig.wait(|app| app.dialog.is_none() && app.job.is_none());
    assert!(!other.exists() && rig.app().dirty, "the changes are still there");
}

#[test]
fn pictures_too_large_to_keep_together_are_not_loaded_again_and_again() {
    let mut rig = Rig::new(3);
    rig.app().go_to(1);
    rig.wait(|app| app.wanted.is_none());
    rig.app().loaded.clear();
    rig.wait(|app| app.loading.is_empty() && app.prefetched.len() == 2);
    // one picture 200 times counts like 200 pictures: 800 MB each, so only one of the two stays
    let frame = Arc::new(RgbaImage::new(1000, 1000));
    for name in ["p1.png", "p3.png"] {
        let mut doc = (**rig.app().doc.as_ref().unwrap()).clone();
        doc.frames = vec![(frame.clone(), 100); 200];
        let path = rig.file(name);
        rig.app().tx.send((path, 0, Ok(Arc::new(doc)))).unwrap();
    }
    rig.h.run_steps(3);
    assert_eq!(rig.app().loaded.len(), 1);
    assert!(rig.app().loading.is_empty(), "the one that went is not loaded again");
}

#[test]
fn a_file_that_is_gone_does_not_come_back_into_the_list() {
    let mut rig = Rig::new(4);
    rig.key(NONE, Key::Space);
    std::fs::remove_file(rig.file("p2.png")).unwrap();
    rig.key(NONE, Key::F5);
    rig.wait(|app| app.list_rx.is_none());
    let left = ["p1.png", "p3.png", "p4.png"].map(|name| rig.file(name));
    let app = rig.app();
    assert_eq!((&app.files[..], app.position), (&left[..], 1));
    // the next one is that behind it, though it has its place already
    rig.key(NONE, Key::Space);
    assert_eq!((rig.size(), rig.app().position), ((120, 80), 1));
    // a name that does not say that it is a picture still counts while the file is there
    let odd = rig.file("p1.odd");
    std::fs::rename(rig.file("p1.png"), &odd).unwrap();
    rig.app().open(&odd);
    rig.wait(|app| app.list_rx.is_none());
    let app = rig.app();
    assert_eq!((app.files.len(), &app.files[0]), (3, &odd));
}

#[test]
fn browsing_goes_on_from_the_same_place_after_saving_under_another_name() {
    let mut rig = Rig::new(3);
    let files = rig.app().files.clone();
    for to in [rig.file("p3.png"), rig.file("new.png")] {
        // in a list of the person the new file does not come in
        rig.app().set_list(files.clone(), 0);
        rig.wait(|app| !app.loading());
        rig.app().save_to(to, Default::default(), None);
        rig.wait(|app| app.job.is_none() && app.list_rx.is_none());
        rig.key(NONE, Key::Space);
        assert_eq!((rig.size(), rig.app().position), ((110, 80), 1));
    }
}

#[test]
fn a_damaged_file_that_is_renamed_or_deleted_does_not_come_back() {
    let mut rig = Rig::new(3);
    let (old, new) = (rig.file("p2.png"), rig.file("q.png"));
    // it is loaded before it is asked for, and must not come in as it was
    rig.wait(|app| app.loading.is_empty());
    std::fs::write(&old, "damaged").unwrap();
    rig.app().loaded.clear();
    rig.key(NONE, Key::Space);
    assert!(rig.app().failed().is_some());
    std::fs::rename(&old, &new).unwrap();
    rig.app().files_changed(&[], &[(old, new.clone())]);
    assert_eq!(rig.app().failed().map(|failed| &failed.0), Some(&new));
    rig.app().run(Command::SortDown);
    rig.wait(|app| app.list_rx.is_none());
    let all = ["q.png", "p3.png", "p1.png"].map(|name| rig.file(name));
    let app = rig.app();
    assert_eq!((&app.files[..], app.position), (&all[..], 0));
    std::fs::remove_file(&new).unwrap();
    rig.app().files_changed(&[new], &[]);
    rig.wait(|app| app.doc.is_some());
    assert_eq!((rig.size(), rig.app().files.len()), ((120, 80), 2));
    assert_eq!(rig.app().failed(), None);
}

#[test]
fn a_list_on_its_way_is_read_again_after_renaming() {
    let mut rig = Rig::new(2);
    let (first, old, new) = (rig.file("p1.png"), rig.file("p2.png"), rig.file("q.png"));
    let (tx, rx) = channel();
    tx.send(Ok(rig.app().files.clone())).unwrap();
    let folder = rig.dir.path().to_path_buf();
    rig.app().list_rx = Some((folder, Some(first.clone()), rx));
    std::fs::rename(&old, &new).unwrap();
    rig.app().files_changed(&[], &[(old, new.clone())]);
    rig.wait(|app| app.list_rx.is_none());
    assert_eq!(rig.app().files, [first, new]);
}

#[test]
fn browsing_goes_on_in_a_folder_that_was_opened() {
    let mut rig = Rig::new(0);
    for name in ["a.png", "b.png"] {
        RgbaImage::new(20, 20).save(rig.file(name)).unwrap();
    }
    rig.h.step();
    let folder = rig.dir.path().to_path_buf();
    rig.app().open_args(&cli::Args { files: vec![folder], ..Default::default() });
    rig.wait(|app| app.thumbs.files.len() == 2);
    rig.key(NONE, Key::T);
    assert!(!rig.app().in_thumbs && rig.app().allowed(Command::Next));
    rig.key(NONE, Key::Space);
    let second = rig.file("b.png");
    assert_eq!(rig.app().path(), Some(&*second));
}

#[test]
fn a_folder_left_before_it_is_read_becomes_the_list() {
    let mut rig = Rig::new(0);
    for name in ["a.png", "b.png", "c.png"] {
        RgbaImage::new(20, 20).save(rig.file(name)).unwrap();
    }
    rig.h.step();
    let folder = rig.dir.path().to_path_buf();
    rig.app().conf.recent_folders = vec![std::env::temp_dir()];
    rig.app().open_args(&cli::Args { files: vec![folder.clone()], ..Default::default() });
    // left at once and once more: the overview shows the same folder again, though nothing in it was opened
    rig.app().run(Command::Thumbs);
    rig.app().run(Command::Thumbs);
    assert_eq!(rig.app().thumbs.folder, folder);
    rig.app().run(Command::Thumbs);
    let (tx, slow) = channel();
    let listing = std::mem::replace(&mut rig.app().list_rx.as_mut().unwrap().2, slow);
    rig.h.run_steps(2);
    assert!(!rig.app().in_thumbs && rig.app().files.is_empty());
    tx.send(listing.recv().unwrap()).unwrap();
    // a file goes meanwhile, so the folder is read again
    let gone = rig.file("c.png");
    std::fs::remove_file(&gone).unwrap();
    rig.app().files_changed(&[gone], &[]);
    rig.wait(|app| app.list_rx.is_none());
    let left = ["a.png", "b.png"].map(|name| rig.file(name));
    assert_eq!(rig.app().files, left);
    // sorted another way before the list is there
    let (_slow, rx) = channel();
    (rig.app().files, rig.app().list_rx) = (Vec::new(), Some((folder, None, rx)));
    rig.app().run(Command::SortDown);
    rig.wait(|app| app.list_rx.is_none());
    assert_eq!(rig.app().files.first(), Some(&left[1]));
    rig.app().run(Command::SortDown);
    rig.wait(|app| app.list_rx.is_none());
    rig.app().position = 0;
    rig.key(NONE, Key::Space);
    let second = rig.file("b.png");
    assert_eq!(rig.app().path(), Some(&*second));
}

#[test]
fn browsing_goes_on_when_the_last_file_is_gone() {
    let mut rig = Rig::new(3);
    let lose = |rig: &mut Rig, name: &str| {
        std::fs::remove_file(rig.file(name)).unwrap();
        // twice, because the place has to last
        for _ in 0..2 {
            rig.key(NONE, Key::F5);
            rig.wait(|app| app.list_rx.is_none());
        }
    };
    rig.key(CTRL, Key::End);
    lose(&mut rig, "p3.png");
    assert_eq!(rig.app().place(), "2/2");
    rig.key(NONE, Key::Backspace);
    assert_eq!((rig.size(), rig.app().position), ((110, 80), 1));
    // the only one that is left can be reached
    lose(&mut rig, "p2.png");
    assert!(rig.app().allowed(Command::Previous) && !rig.app().allowed(Command::Random));
    rig.key(NONE, Key::Backspace);
    assert_eq!((rig.size(), rig.app().files.len()), ((100, 80), 1));
    assert!(!rig.app().allowed(Command::Next));
}

#[test]
fn a_file_that_is_gone_keeps_its_place_while_others_go() {
    let mut rig = Rig::new(4);
    let lose = |rig: &mut Rig, name: &str| {
        std::fs::remove_file(rig.file(name)).unwrap();
        rig.key(NONE, Key::F5);
        rig.wait(|app| app.list_rx.is_none());
    };
    rig.app().go_to(2);
    rig.wait(|app| !app.loading());
    lose(&mut rig, "p3.png");
    // deleted in the program, in front of it
    let first = rig.file("p1.png");
    std::fs::remove_file(&first).unwrap();
    rig.app().files_changed(&[first], &[]);
    rig.key(NONE, Key::Backspace);
    assert_eq!((rig.size(), rig.app().position), ((110, 80), 0));
    // the slideshow still shows the last one, though that has the place of the one that is gone
    lose(&mut rig, "p2.png");
    rig.app().conf.slideshow.seconds = 0.1;
    rig.app().run(Command::AutoView);
    rig.wait(|app| app.slideshow.is_none());
    assert_eq!(rig.size(), (130, 80));
}

#[test]
fn the_overview_shows_the_folder_of_the_last_picture() {
    let mut rig = Rig::new(1);
    let (before, last) = (rig.dir.path().to_path_buf(), rig.file("last"));
    std::fs::create_dir(&last).unwrap();
    let picture = last.join("a.png");
    std::fs::copy(rig.file("p1.png"), &picture).unwrap();
    for close in [true, false] {
        rig.app().open(&before);
        rig.wait(|app| app.thumbs.files.len() == 1);
        for path in [rig.file("p1.png"), picture.clone()] {
            rig.app().open(&path);
            rig.wait(|app| app.path() == Some(&path) && app.list_rx.is_none());
        }
        if close {
            rig.app().run(Command::Clear);
        } else {
            std::fs::remove_file(&picture).unwrap();
            rig.app().files_changed(std::slice::from_ref(&picture), &[]);
        }
        assert!(rig.app().doc.is_none());
        rig.app().run(Command::Thumbs);
        assert_eq!(rig.app().thumbs.folder, last, "closed: {close}");
    }
}

#[test]
fn windows_opened_while_the_folder_is_read_show_the_whole_folder() {
    let _language = LANGUAGE.lock();
    use egui_kittest::kittest::Queryable;
    let mut rig = Rig::new(3);
    let files = std::mem::take(&mut rig.app().files);
    // the place is in the status bar too
    for (command, text, times) in [(Command::Info, "1/3", 2), (Command::Slideshow, "p3.png", 1)] {
        let (tx, rx) = channel();
        rig.app().files = files[..1].to_vec();
        let folder = rig.dir.path().to_path_buf();
        rig.app().list_rx = Some((folder, Some(files[0].clone()), rx));
        rig.app().run(command);
        rig.h.run_steps(2);
        let count = |rig: &Rig| rig.h.query_all_by_label_contains(text).count();
        assert_eq!(count(&rig), 0, "{command:?}");
        tx.send(Ok(files.clone())).unwrap();
        rig.h.run_steps(3);
        assert_eq!(count(&rig), times, "{command:?}");
        rig.app().close_dialog();
        rig.h.step();
    }
}

#[test]
fn the_status_bar_names_a_damaged_file() {
    let _language = LANGUAGE.lock();
    use egui_kittest::kittest::Queryable;
    let mut rig = Rig::new(2);
    let bad = rig.file("p3.png");
    std::fs::write(&bad, "damaged").unwrap();
    rig.app().open(&bad);
    rig.wait(|app| app.failed().is_some() && app.list_rx.is_none());
    rig.h.run_steps(2);
    assert!(rig.h.query_by_label("p3.png").is_some() && rig.h.query_by_label("3/3").is_some());
}

#[test]
fn a_new_picture_that_is_too_large_is_told_in_the_language_of_the_person() {
    let _language = LANGUAGE.lock();
    use egui_kittest::kittest::Queryable;
    let mut rig = Rig::new(0);
    rig.h.step();
    let mut dialog = dialogs::NewPicture::default();
    dialog.size = [30_000, 30_000];
    rig.app().open_dialog(dialog);
    rig.h.run_steps(2);
    rig.h.get_by_label("Create").click();
    rig.h.run_steps(2);
    assert_eq!(rig.app().message.as_ref().map(|message| message.1.as_str()), Some("The picture would be too large."));
}

#[test]
fn no_menu_covers_the_menu_bar_of_a_small_window() {
    let _language = LANGUAGE.lock();
    use egui_kittest::kittest::Queryable;
    let mut rig = Rig::new(1);
    rig.h.set_size(egui::vec2(480.0, 300.0));
    rig.h.run_steps(3);
    let role = egui::accesskit::Role::MenuItem;
    for menu in ["File", "Edit", "Image", "Options", "View", "Help"] {
        let button = |rig: &Rig| rig.h.get_by_role_and_label(role, menu).rect().center();
        rig.h.get_by_role_and_label(role, menu).click();
        rig.h.run_steps(4);
        assert!(egui::Popup::is_any_open(&rig.h.ctx), "{menu}");
        let layer = rig.h.ctx.layer_id_at(button(&rig)).unwrap();
        assert_eq!(layer.order, egui::Order::Background, "{menu} covers the menu bar");
        rig.h.key_press(Key::Escape);
        rig.h.run_steps(2);
    }
}

/// Where the menus are, and the button for a new version if there is one.
fn menu_bar_places(rig: &Rig, new_version: bool) -> Vec<egui::Rect> {
    use egui_kittest::kittest::Queryable;
    let role = egui::accesskit::Role::MenuItem;
    let menus = ["File", "Edit", "Image", "Options", "View", "Help"]
        .map(|name| rig.h.get_by_role_and_label(role, &lang::tr_any(name)).rect());
    let button = new_version.then(|| rig.h.get_by_label(&tf("Version {} is here", &[&"0.2.0"])).rect());
    menus.into_iter().chain(button).collect()
}

/// In the smallest window and in every language, also beside the button for a new version.
#[test]
fn every_menu_is_in_reach_in_a_small_window() {
    let _language = LANGUAGE.lock();
    let mut rig = Rig::new(1);
    let mut bad = Vec::new();
    for new_version in [false, true] {
        if new_version {
            // a build of one's own has no newer one
            let program = rust_bausteine::update::Program { version: "0.1.0", ..update::PROGRAM };
            rig.app().update = rust_bausteine::update::Updater::new(program);
            rig.app().conf.update.found = "0.2.0".into();
        }
        for (code, ..) in lang::BUILT_IN {
            lang::set_language(code);
            for size in [vec2(360.0, 240.0), vec2(480.0, 360.0), vec2(620.0, 400.0)] {
                rig.h.set_size(size);
                rig.h.run_steps(4);
                let rects = menu_bar_places(&rig, new_version);
                let window = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
                let covered = |at: usize| rects[..at].iter().any(|rect| rect.shrink(1.0).intersects(rects[at]));
                if (0..rects.len()).any(|at| !window.contains_rect(rects[at]) || covered(at)) {
                    bad.push(format!("{code} in {size}, new version: {new_version}: {rects:?}"));
                }
            }
        }
    }
    lang::set_language("en");
    assert!(bad.is_empty(), "{} menu bars:\n{}", bad.len(), bad.join("\n"));
}

/// The name of what has the focus, for programs that read the screen aloud.
fn focused(rig: &Rig) -> Option<String> {
    use egui_kittest::kittest::NodeT;
    let label = |node: egui_kittest::Node| node.accesskit_node().label();
    rig.h.root().children_recursive().find(|node| node.accesskit_node().is_focused()).and_then(label)
}

fn press(rig: &mut Rig, modifiers: Modifiers, key: Key) {
    rig.h.key_press_modifiers(modifiers, key);
    rig.h.run_steps(3);
}

#[test]
fn enter_presses_the_button_with_the_focus_and_no_other() {
    let _language = LANGUAGE.lock();
    let mut rig = Rig::new(1);
    let ask = |rig: &mut Rig| {
        rig.app().title = None;
        rig.app().open_dialog(dialogs::Confirm::new("Delete", "?".into(), |app| app.title = Some("deleted".into())));
        rig.h.run_steps(3);
        assert_eq!(focused(rig).as_deref(), Some("Delete"));
    };
    ask(&mut rig);
    press(&mut rig, NONE, Key::Tab);
    assert_eq!(focused(&rig).as_deref(), Some("Cancel"));
    press(&mut rig, NONE, Key::Enter);
    assert!(rig.app().dialog.is_none() && rig.app().title.is_none(), "Cancel deletes nothing");
    ask(&mut rig);
    press(&mut rig, NONE, Key::Enter);
    assert!(rig.app().dialog.is_none() && rig.app().title.is_some());
    // what is not saved
    rig.app().title = None;
    rig.app().dirty = true;
    rig.app().save_changes_then(|app| app.title = Some("went on".into()));
    rig.h.run_steps(3);
    press(&mut rig, NONE, Key::Tab);
    assert_eq!(focused(&rig).as_deref(), Some("Do not save"));
    press(&mut rig, NONE, Key::Enter);
    assert!(rig.app().dialog.is_none() && rig.app().title.is_some() && !rig.app().dirty);
}

#[test]
fn the_enter_that_leads_to_a_message_does_not_close_it() {
    let _language = LANGUAGE.lock();
    let mut rig = Rig::new(1);
    let picture = rig.file("p1.png");
    rig.app().open_dialog(dialogs::Rename::new(picture));
    rig.h.run_steps(3);
    assert_eq!(focused(&rig).as_deref(), Some("New name"));
    rig.h.event(egui::Event::Text("a/b".into()));
    rig.h.step();
    press(&mut rig, NONE, Key::Enter);
    assert!(rig.app().message.is_some());
    assert_eq!(focused(&rig).as_deref(), Some("OK"));
    press(&mut rig, NONE, Key::Tab);
    assert_eq!(focused(&rig).as_deref(), Some("OK"), "there is nothing else");
    // the next one closes the message only, and the name can be typed again
    press(&mut rig, NONE, Key::Enter);
    assert!(rig.app().message.is_none() && rig.app().dialog.is_some());
    assert_eq!(focused(&rig).as_deref(), Some("New name"));
    let mut dialog = dialogs::NewPicture::default();
    dialog.size = [30_000, 30_000];
    rig.app().open_dialog(dialog);
    rig.h.run_steps(3);
    press(&mut rig, NONE, Key::Enter);
    assert!(rig.app().message.is_some());
}

/// In a small window the keys reach the end of the help for the command line, and its beginning again.
#[test]
fn the_help_can_be_read_with_the_keys() {
    use egui_kittest::kittest::Queryable;
    let _language = LANGUAGE.lock();
    let mut rig = Rig::new(1);
    rig.h.set_size(vec2(480.0, 360.0));
    rig.h.run_steps(2);
    rig.app().run(Command::CommandLine);
    rig.h.run_steps(5);
    let text = |rig: &Rig| rig.h.get_by_label_contains("/help or -h").rect();
    let start = text(&rig);
    assert!(start.top() > 0.0 && start.bottom() > 360.0, "{start}");
    for (forward, back, times) in [(Key::PageDown, Key::PageUp, 9), (Key::ArrowDown, Key::ArrowUp, 40)] {
        for (key, end) in [(forward, start.translate(vec2(0.0, 306.0 - start.bottom()))), (back, start)] {
            for _ in 0..times {
                rig.h.key_press(key);
                rig.h.run_steps(20);
            }
            assert!((text(&rig).top() - end.top()).abs() < 9.0, "{key:?}: {} and not {end}", text(&rig));
        }
    }
}

/// The keys also move the bytes of a file and the report of a run, which scroll in a window that does not.
#[test]
fn bytes_and_reports_can_be_read_with_the_keys() {
    let _language = LANGUAGE.lock();
    use egui_kittest::kittest::Queryable;
    let mut rig = Rig::new(1);
    let bytes = rig.file("bytes.png");
    std::fs::write(&bytes, [b'x'; 16 * 60]).unwrap();
    // lines that are wider than the window
    let long = "x".repeat(80);
    let files: Vec<_> = (0..60).map(|number| rig.file(&format!("{long} gone{number:02}.png"))).collect();
    rig.h.set_size(vec2(480.0, 360.0));
    rig.app().open_dialog(dialogs::Hex::new(&bytes));
    // the keys to the end, back to the start, and the same again with the arrows
    let read = |rig: &mut Rig, at_end: &dyn Fn(&Rig) -> bool, at_start: &dyn Fn(&Rig) -> bool| {
        rig.h.run_steps(5);
        for (key, times, there) in [
            (Key::PageDown, 40, at_end),
            (Key::PageUp, 40, at_start),
            (Key::ArrowDown, 150, at_end),
            (Key::ArrowUp, 150, at_start),
        ] {
            for _ in 0..times {
                rig.h.key_press(key);
                rig.h.run_steps(2);
            }
            rig.h.run_steps(20);
            assert!(there(rig), "{key:?}");
        }
    };
    let there = |rig: &Rig, line: &str| rig.h.query_by_label_contains(line).is_some();
    read(&mut rig, &|rig| there(rig, "000003B0"), &|rig| there(rig, "00000000"));
    // to the side as well
    let left = |rig: &Rig| rig.h.get_by_label_contains("00000000").rect().left();
    let start = left(&rig);
    rig.h.key_press(Key::ArrowRight);
    rig.h.run_steps(20);
    assert!(left(&rig) < start - 20.0, "{} and {start}", left(&rig));

    rig.app().open_dialog(dialogs::BatchDialog::new(files, batch::Batch::default()));
    rig.h.run_steps(2);
    rig.h.get_by_label("Start").click();
    rig.h.run_steps(2);
    rig.wait(|app| app.job.is_none() && app.dialog.is_some());
    let report = |rig: &Rig| rig.h.get_by_label_contains("Done: 0, not possible: 60").rect();
    let close = |rig: &Rig| rig.h.get_by_role_and_label(egui::accesskit::Role::Button, "Close").rect();
    rig.h.run_steps(5);
    assert!(report(&rig).width() < 480.0, "{}", report(&rig));
    read(&mut rig, &|rig| report(rig).bottom() < close(rig).top(), &|rig| report(rig).top() > 0.0);
}

/// Before and during a search the empty list says nothing, after it that there is nothing.
#[test]
fn a_search_without_result_says_so() {
    let _language = LANGUAGE.lock();
    use egui_kittest::kittest::Queryable;
    let mut rig = Rig::new(2);
    let folder = rig.dir.path().to_path_buf();
    rig.app().open_dialog(dialogs::Search::new(folder));
    rig.h.run_steps(3);
    let search = |rig: &mut Rig, text: &str| {
        rig.h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Name contains").focus();
        rig.h.run_steps(2);
        rig.h.key_press_modifiers(Modifiers::COMMAND, Key::A);
        rig.h.event(egui::Event::Text(text.into()));
        rig.h.run_steps(2);
        rig.h.get_by_role_and_label(egui::accesskit::Role::Button, "Search").click();
        rig.h.run_steps(2);
    };
    assert!(rig.h.query_by_label("Nothing found").is_none(), "nobody has searched yet");
    search(&mut rig, "zzz");
    rig.wait_for_label("Nothing found");
    search(&mut rig, "p2");
    rig.wait_for_label("p2.png");
    assert!(rig.h.query_by_label("Nothing found").is_none());
}

/// The fields of a new picture have a name that can be seen, and it belongs to them.
#[test]
fn the_fields_of_a_new_picture_have_names() {
    let _language = LANGUAGE.lock();
    use egui_kittest::kittest::{NodeT, Queryable};
    let mut rig = Rig::new(0);
    rig.h.step();
    rig.app().open_dialog(dialogs::NewPicture::default());
    rig.h.run_steps(3);
    for name in ["Width", "Height", "Colour"] {
        let shown = rig.h.get_by_role_and_label(egui::accesskit::Role::Label, name);
        let label = shown.accesskit_node().id();
        let field = rig.h.root().children_recursive().find(|node| {
            let node = node.accesskit_node();
            node.labelled_by().any(|by| by.id() == label)
        });
        let field = field.unwrap_or_else(|| panic!("{name} belongs to nothing"));
        assert!(field.rect().left() > shown.rect().right() && field.rect().y_range().contains(shown.rect().center().y));
    }
}

#[test]
fn the_window_for_plugins_names_their_folder() {
    let _language = LANGUAGE.lock();
    use egui_kittest::kittest::Queryable;
    let mut rig = Rig::new(0);
    rig.h.step();
    rig.app().run(Command::Plugins);
    rig.h.run_steps(3);
    let folder = conf::settings_dir().join("Plugins");
    assert!(rig.h.query_by_label(&folder.display().to_string()).is_some());
}

/// The keys the person has chosen are not lost by one click, and the window comes back after the answer.
#[test]
fn resetting_all_keys_asks_first() {
    let _language = LANGUAGE.lock();
    use egui_kittest::kittest::Queryable;
    let mut rig = Rig::new(0);
    rig.h.step();
    rig.app().conf.keys.set(Command::Open, &[(0, Key::K)]);
    let click = |rig: &mut Rig, name: &str| {
        rig.h.get_by_role_and_label(egui::accesskit::Role::Button, name).click();
        rig.h.run_steps(4);
    };
    let title = |rig: &mut Rig| rig.app().dialog.as_ref().map(|dialog| dialog.title());
    for (command, window) in [(Command::Help, "Keys and mouse"), (Command::Settings, "Settings")] {
        rig.app().run(command);
        rig.h.run_steps(3);
        if command == Command::Settings {
            click(&mut rig, "Key bindings");
        }
        // the changes are lost for good: Enter alone keeps them
        let by_keys = [(Key::Tab, Modifiers::SHIFT), (Key::Enter, NONE)];
        for (keys, still) in [(&[(Key::Escape, NONE)][..], true), (&[(Key::Enter, NONE)], true), (&by_keys, false)] {
            rig.app().conf.keys.set(Command::Open, &[(0, Key::K)]);
            click(&mut rig, "Reset all keys");
            assert_eq!(title(&mut rig).as_deref(), Some("Reset all keys"));
            assert_eq!(focused(&rig).as_deref(), Some("Cancel"));
            for &(key, modifiers) in keys {
                press(&mut rig, modifiers, key);
            }
            assert_eq!(rig.app().conf.keys.is_changed(Command::Open), still, "{keys:?}");
            assert_eq!(title(&mut rig).as_deref(), Some(window));
            assert!(rig.h.query_by_label("Click a key to change it.").is_some());
        }
    }
}

/// In every dialog and in small windows too: Tab goes round in the dialog.
#[test]
fn tab_goes_round_in_every_dialog() {
    let _language = LANGUAGE.lock();
    let mut rig = Rig::new(2);
    rig.app().conf.batch.changes =
        batch::Changes { on: true, resize: true, crop: true, canvas: true, text: true, ..Default::default() };
    for size in [vec2(787.0, 564.0), vec2(480.0, 360.0), vec2(360.0, 240.0)] {
        rig.h.set_size(size);
        rig.h.run_steps(2);
        for &command in ui::MENU_COMMANDS.iter().filter(|command| !matches!(command, Command::Thumbs | Command::About))
        {
            rig.app().run(command);
            rig.h.run_steps(5);
            let layer = rig.app().dialog.as_ref().map(|dialog| ui::dialog_id(&**dialog)).unwrap();
            let mut reached = Vec::new();
            // the list of the keys is long
            let count = if command == Command::Help { 400 } else { 90 };
            for step in 0..count {
                rig.h.key_press(Key::Tab);
                rig.h.step();
                let ctx = &rig.h.ctx;
                let Some(response) = ctx.memory(|memory| memory.focused()).and_then(|id| ctx.read_response(id)) else {
                    continue;
                };
                assert_eq!(response.layer_id.id, layer, "{command:?} in {size}, Tab {step}");
                reached.push(response.id);
            }
            assert!(reached.len() > count / 3 * 2, "{command:?} in {size}: {}", reached.len());
            assert!(reached.iter().filter(|id| **id == reached[0]).count() > 1, "{command:?} in {size}: not round");
            for _ in 0..3 {
                rig.h.key_press_modifiers(Modifiers::SHIFT, Key::Tab);
                rig.h.run_steps(2);
                let ctx = &rig.h.ctx;
                let response = ctx.memory(|memory| memory.focused()).and_then(|id| ctx.read_response(id));
                assert_eq!(response.map(|response| response.layer_id.id), Some(layer), "{command:?} in {size}, back");
            }
            rig.app().close_dialog();
            rig.h.run_steps(2);
        }
    }
}

/// The windows that no command of `MENU_COMMANDS` opens.
fn other_dialogs(rig: &Rig) -> Vec<Box<dyn dialogs::Dialog>> {
    let picture = rig.file("p1.png");
    let transfer = dialogs::Transfer { files: vec![picture.clone()], copy: false, to: None };
    let question = tf("Move {} to the recycle bin?", &[&"p1.png"]);
    vec![
        Box::new(dialogs::Confirm::new(tr("Delete"), question, |_| {})),
        Box::new(dialogs::Unsaved(None)),
        Box::new(dialogs::Rename::new(picture)),
        Box::new(transfer),
        Box::new(dialogs::Overlay::default()),
        Box::new(dialogs::FoundText("text".into())),
    ]
}

/// Whether the open dialog is in the window as a whole, with its last button in it; otherwise where they are.
fn dialog_fits(rig: &mut Rig, size: egui::Vec2) -> Result<(), String> {
    use egui_kittest::kittest::Queryable;
    rig.h.run_steps(4);
    let window = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
    let id = ui::dialog_id(&**rig.app().dialog.as_ref().unwrap());
    let area = rig.h.ctx.memory(|memory| memory.area_rect(id)).unwrap();
    let role = egui::accesskit::Role::Button;
    // the toolbar can have the same word, in French for example, but further up
    let end = [tr("Close"), tr("Cancel")]
        .iter()
        .flat_map(|name| rig.h.query_all_by_role_and_label(role, name))
        .map(|node| node.rect())
        .max_by(|one, other| one.bottom().total_cmp(&other.bottom()));
    // half a point is lost to rounding
    let fits = window.expand(0.5).contains_rect(area) && end.is_some_and(|end| area.contains_rect(end));
    if fits { Ok(()) } else { Err(format!("{area}, {end:?}")) }
}

/// In every language: no window is larger than the program, however small that is, and its buttons are all to be seen.
#[test]
fn every_dialog_fits_into_a_small_window() {
    let _language = LANGUAGE.lock();
    use egui_kittest::kittest::Queryable;
    let mut rig = Rig::new(2);
    rig.app().conf.batch.changes =
        batch::Changes { on: true, resize: true, crop: true, canvas: true, text: true, ..Default::default() };
    let mut bad = Vec::new();
    let mut check = |rig: &mut Rig, size: egui::Vec2, what: String| {
        // a list that has just come from a thread moves the window in the next frame
        if let Err(place) = dialog_fits(rig, size).or_else(|_| dialog_fits(rig, size)) {
            bad.push(format!("{what} in {size}: {place}"));
        }
    };
    for size in [vec2(787.0, 564.0), vec2(480.0, 360.0), vec2(360.0, 240.0)] {
        rig.h.set_size(size);
        for (code, ..) in lang::BUILT_IN {
            lang::set_language(code);
            let no_dialog = [Command::Thumbs, Command::About];
            for &command in ui::MENU_COMMANDS.iter().filter(|command| !no_dialog.contains(command)) {
                rig.app().run(command);
                check(&mut rig, size, format!("{code} {command:?}"));
            }
            for dialog in other_dialogs(&rig) {
                let title = dialog.title();
                rig.app().dialog = Some(dialog);
                check(&mut rig, size, format!("{code} {title}"));
            }
            rig.app().run(Command::Settings);
            rig.h.run_steps(2);
            for tab in ["Browsing", "Editing", "Key bindings", "Program"] {
                rig.h.get_by_role_and_label(egui::accesskit::Role::Button, lang::tr_any(tab).as_str()).click();
                check(&mut rig, size, format!("{code} Settings, {tab}"));
            }
        }
    }
    lang::set_language("en");
    assert!(bad.is_empty(), "{} windows:\n{}", bad.len(), bad.join("\n"));
}

/// The windows about the program and what is new in it come from rust-bausteine, all of them drawn in one place.
#[test]
fn the_window_about_the_program_keeps_the_keys_to_itself() {
    let _language = LANGUAGE.lock();
    use egui_kittest::kittest::Queryable;
    let mut rig = Rig::new(3);
    rig.h.get_by_label("Zoom in").focus();
    rig.h.run_steps(2);
    let before = (rig.app().view.zoom, rig.app().position);
    rig.app().run(Command::About);
    rig.h.run_steps(3);
    // neither the button behind it nor the arrow keys of the program
    for key in [Key::Space, Key::ArrowRight, Key::T] {
        press(&mut rig, NONE, key);
    }
    assert_eq!((rig.app().view.zoom, rig.app().position), before);
    assert!(rig.app().update.is_open() && !rig.app().in_thumbs);
    let outside = egui::LayerId::background();
    for step in 0..40 {
        press(&mut rig, NONE, Key::Tab);
        let ctx = &rig.h.ctx;
        let reached = ctx.memory(|memory| memory.focused()).and_then(|id| ctx.read_response(id));
        assert!(reached.is_none_or(|response| response.layer_id != outside), "Tab {step}");
    }
    // Esc closes this window and not the program
    press(&mut rig, NONE, Key::Escape);
    if rig.app().update.is_open() {
        press(&mut rig, NONE, Key::Escape);
    }
    assert!(!rig.app().update.is_open() && !rig.app().closing);
}

#[test]
fn keys_work_while_a_button_has_the_focus() {
    let _language = LANGUAGE.lock();
    use egui_kittest::kittest::Queryable;
    let mut rig = Rig::new(3);
    rig.h.get_by_label("Zoom in").focus();
    rig.h.run_steps(2);
    assert_eq!(focused(&rig).as_deref(), Some("Zoom in"));
    rig.key(NONE, Key::ArrowRight);
    assert_eq!((rig.app().position, focused(&rig).as_deref()), (1, Some("Zoom in")));
    // these two press the button
    let zoom = rig.app().view.zoom;
    rig.key(NONE, Key::Space);
    assert!(rig.app().position == 1 && rig.app().view.zoom > zoom);
    // Esc gives up the focus, the next one means the window
    rig.key(NONE, Key::Escape);
    assert!(focused(&rig).is_none() && !rig.app().closing);
    rig.h.get_by_label("Zoom in").focus();
    rig.h.run_steps(2);
    rig.key(NONE, Key::T);
    assert!(rig.app().in_thumbs);
    rig.key(NONE, Key::T);
    rig.key(NONE, Key::Escape);
    rig.key(NONE, Key::Escape);
    assert!(rig.app().closing);
}

#[test]
fn escape_closes_a_menu_and_not_the_program() {
    let _language = LANGUAGE.lock();
    use egui_kittest::kittest::Queryable;
    let mut rig = Rig::new(1);
    rig.h.get_by_role_and_label(egui::accesskit::Role::MenuItem, "File").click();
    rig.h.run_steps(3);
    press(&mut rig, NONE, Key::Escape);
    assert!(!egui::Popup::is_any_open(&rig.h.ctx) && !rig.app().closing);
}

#[test]
fn a_file_that_is_not_there_gets_a_message() {
    let _language = LANGUAGE.lock();
    use egui_kittest::kittest::Queryable;
    for name in ["gone.png", "gone.mp4"] {
        let mut rig = Rig::new(0);
        rig.h.step();
        let missing = rig.file(name);
        rig.app().open_args(&cli::Args { files: vec![missing], ..Default::default() });
        rig.wait(|app| app.failed().is_some());
        rig.h.run_steps(2);
        assert!(rig.h.query_by_label_contains("The file was not found.").is_some(), "{name}");
    }
}

#[test]
fn the_overview_is_read_aloud_and_its_keys_take_the_focus_along() {
    let _language = LANGUAGE.lock();
    use egui_kittest::kittest::Queryable;
    let mut rig = Rig::new(5);
    // its name begins with a dot, which hides it in Linux; the folder shown has to be in the tree all the same
    #[cfg(windows)]
    assert!(std::process::Command::new("attrib").arg("+h").arg(rig.dir.path()).status().unwrap().success());
    rig.key(NONE, Key::T);
    rig.wait(|app| app.thumbs.files.len() == 5);
    let folder = ui::file_name(rig.dir.path());
    let begin = Instant::now();
    // the tree is read in the background
    while rig.h.query_by_label(&folder).is_none() {
        rig.h.step();
        assert!(begin.elapsed() < Duration::from_secs(20));
    }
    assert!(rig.h.query_by_label("p4.png").is_some());
    rig.key(NONE, Key::ArrowRight);
    assert_eq!(focused(&rig).as_deref(), Some("p2.png"));
    rig.key(Modifiers::SHIFT, Key::ArrowRight);
    assert_eq!((rig.app().picked().len(), focused(&rig).as_deref()), (2, Some("p3.png")));
    // Enter opens both, not only the one with the focus
    press(&mut rig, NONE, Key::Enter);
    rig.wait(|app| !app.in_thumbs && !app.loading());
    assert_eq!(rig.app().files.len(), 2);
    rig.key(NONE, Key::T);
    rig.key(NONE, Key::ArrowRight);
    // no focus that Esc had to give up first
    rig.key(NONE, Key::Escape);
    assert!(!rig.app().in_thumbs && !rig.app().closing);
    assert!(rig.h.query_by_role_and_label(egui::accesskit::Role::Image, "p2.png").is_some());
}

#[test]
fn the_picture_before_is_shown_with_the_space_bar_too() {
    let _language = LANGUAGE.lock();
    use egui_kittest::kittest::Queryable;
    let mut rig = Rig::new(1);
    rig.app().run(Command::Effects);
    rig.h.run_steps(3);
    rig.h.get_by_label("Hold to compare").focus();
    rig.h.run_steps(2);
    assert!(rig.app().preview.is_some());
    rig.h.key_down(Key::Space);
    rig.h.run_steps(2);
    assert!(rig.app().preview.is_none());
    rig.h.key_up(Key::Space);
    rig.h.run_steps(2);
    assert!(rig.app().preview.is_some() && rig.app().dialog.is_some());
}

#[test]
fn a_photo_that_cannot_be_turned_is_named_once() {
    let mut rig = Rig::new(1);
    let photo = rig.file("bad.jpg");
    img::save(&rig.app().frames.clone(), &photo, &Default::default(), None).unwrap();
    rig.app().open(&photo);
    rig.wait(|app| app.path().is_some_and(|path| path.ends_with("bad.jpg")) && !app.loading());
    std::fs::write(&photo, "nothing").unwrap();
    rig.app().turn_without_loss(img::JpegTurn::Right);
    rig.wait(|app| app.message.is_some());
    let text = rig.app().message.take().unwrap().1;
    assert_eq!(text.matches("bad.jpg").count(), 1, "{text}");
}

#[test]
fn every_file_that_could_not_be_moved_is_named() {
    let _language = LANGUAGE.lock();
    use egui_kittest::kittest::Queryable;
    let mut rig = Rig::new(3);
    let to = rig.file("to");
    std::fs::create_dir(&to).unwrap();
    for name in ["p1.png", "p2.png"] {
        std::fs::write(to.join(name), "other").unwrap();
    }
    let files = rig.app().files.clone();
    rig.app().open_dialog(dialogs::Transfer { files, copy: false, to: Some(to) });
    rig.h.run_steps(3);
    rig.h.get_by_label("Move").click();
    rig.wait(|app| app.message.is_some());
    let text = rig.app().message.take().unwrap().1;
    assert!(text.contains("Done: 1, not possible: 2") && text.contains("p1.png") && text.contains("p2.png"), "{text}");
    assert_eq!(rig.app().files.len(), 2);
}

#[test]
fn a_mistake_of_the_program_is_told_with_its_details() {
    let _language = LANGUAGE.lock();
    assert_eq!(caught(|| 1), Ok(1));
    let text = caught(|| panic!("row {}", 7)).unwrap_err();
    assert!(text.contains("Pixel Panel") && text.ends_with("row 7"), "{text}");
}

#[test]
fn a_folder_that_is_added_is_read_in_the_background() {
    let _language = LANGUAGE.lock();
    use egui_kittest::kittest::Queryable;
    let mut rig = Rig::new(3);
    let folder = rig.dir.path().to_path_buf();
    rig.app().open_dialog(dialogs::Join::default());
    rig.h.run_steps(2);
    rig.h.input_mut().dropped_files.push(Arc::new(Dropped(folder)));
    let begin = Instant::now();
    while rig.h.query_by_label("Files: 3").is_none() {
        rig.h.step();
        assert!(begin.elapsed() < Duration::from_secs(20));
    }
}

#[test]
fn a_folder_that_is_added_and_cannot_be_read_is_named() {
    let _language = LANGUAGE.lock();
    use egui_kittest::kittest::Queryable;
    let mut rig = Rig::new(2);
    let (locked, folder) = (rig.file("locked"), rig.dir.path().to_path_buf());
    std::fs::create_dir(&locked).unwrap();
    if !lock_folder(&locked, true) {
        return;
    }
    let error = unreadable(&locked);
    rig.app().open_dialog(dialogs::Join::default());
    rig.h.run_steps(2);
    rig.h.input_mut().dropped_files.extend([&locked, &folder].map(|path| Arc::new(Dropped(path.clone())) as _));
    rig.wait_for_label("Files: 2");
    lock_folder(&locked, false);
    let told = |rig: &Rig| rig.h.query_all_by_label_contains(&error).count();
    assert_eq!(told(&rig), 1);
    // the next thing that is added can be read
    rig.h.input_mut().dropped_files.push(Arc::new(Dropped(folder)));
    rig.wait_for_label("Files: 4");
    assert_eq!(told(&rig), 0);
}

/// What is told about this folder, in the words of the system.
fn unreadable(folder: &Path) -> String {
    folder_error(folder, &std::fs::read_dir(folder).unwrap_err())
}

/// The reason begins at once, and the wheel or the keys lead to the end of the path.
#[test]
fn why_a_folder_cannot_be_read_is_seen_in_a_small_window() {
    let _language = LANGUAGE.lock();
    let mut rig = Rig::new(1);
    let gone = |rig: &Rig, code: &str| rig.file(&format!("{code}{}", " gone".repeat(20)));
    let error = std::fs::read_dir(gone(&rig, "en")).unwrap_err().to_string();
    let reason: String = error.split(' ').take(3).collect();
    // the rows of the text that are not cut off, without the spaces at which it is broken
    let seen = |rig: &Rig, start: &str| {
        let text = rig.h.output().shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text().starts_with(start) => Some((text, shape.clip_rect)),
            _ => None,
        });
        let (text, clip) = text.unwrap();
        let rows = text.galley.rows.iter().filter(|row| clip.contains_rect(row.rect().translate(text.pos.to_vec2())));
        rows.map(|row| row.text()).collect::<String>().replace(' ', "")
    };
    rig.key(NONE, Key::T);
    rig.h.set_size(vec2(360.0, 240.0));
    rig.h.run_steps(2);
    let point = egui::pos2(260.0, 180.0);
    for (code, ..) in lang::BUILT_IN {
        lang::set_language(code);
        // each folder begins at the top again
        let folder = gone(&rig, code);
        rig.app().thumbs.open(&folder);
        rig.wait(|app| !app.thumbs.loading());
        rig.h.run_steps(4);
        let start = tr("The folder cannot be read: {}").replace("{}", "");
        let first = seen(&rig, &start);
        assert!(first.contains(&(start.replace(' ', "") + &reason)), "{code}: {first}");
        mouse(&mut rig, point, None);
        rig.h.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: vec2(0.0, -20.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            modifiers: NONE,
        });
        rig.h.run_steps(30);
        let last = seen(&rig, &start);
        assert!(last.ends_with("gonegone"), "{code}: {last}");
        let mut press = |key| {
            (0..8).for_each(|_| rig.h.key_press(key));
            rig.h.run_steps(30);
            seen(&rig, &start)
        };
        assert_eq!([press(Key::PageUp), press(Key::PageDown)], [&*first, &last], "{code}");
        assert_eq!([press(Key::ArrowUp), press(Key::ArrowDown)], [&*first, &last], "{code}");
    }
    lang::set_language("en");
}

/// On several lines each one stands in the middle, with its letters as close together as ever.
#[test]
fn what_stands_in_an_empty_overview_is_centered() {
    let _language = LANGUAGE.lock();
    let mut rig = Rig::new(1);
    let (gone, empty) = (rig.file(&"gone ".repeat(20)), rig.file("empty"));
    std::fs::create_dir(&empty).unwrap();
    rig.key(NONE, Key::T);
    for (folder, size, start) in [
        (&gone, vec2(700.0, 450.0), "The folder cannot be read: "),
        (&empty, vec2(360.0, 300.0), "There are no pictures in this folder."),
    ] {
        rig.h.set_size(size);
        rig.app().thumbs.open(folder);
        rig.wait(|app| !app.thumbs.loading());
        rig.h.run_steps(4);
        let text = rig.h.output().shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text().starts_with(start) => Some((text, shape.clip_rect)),
            _ => None,
        });
        let (text, clip) = text.unwrap();
        let rows = &text.galley.rows;
        assert!(rows.len() > 1 && !text.galley.job.justify, "{start}: {} rows", rows.len());
        for row in rows {
            let place = row.rect().translate(text.pos.to_vec2());
            assert!((place.center().x - clip.center().x).abs() < 8.0, "{start}: {place} in {clip}");
        }
    }
}

/// One that is gone stands for all that cannot be read.
#[test]
fn a_folder_that_cannot_be_read_does_not_look_empty() {
    let _language = LANGUAGE.lock();
    use egui_kittest::kittest::Queryable;
    let mut rig = Rig::new(1);
    let gone = rig.file("gone");
    let error = unreadable(&gone);
    let told = |rig: &Rig| rig.h.query_all_by_label_contains(&error).count();
    rig.key(NONE, Key::T);
    rig.app().thumbs.open(&gone);
    rig.wait(|app| !app.thumbs.loading());
    rig.h.run_steps(2);
    assert_eq!(told(&rig), 1);
    // the next folder can be read
    let folder = rig.dir.path().to_path_buf();
    rig.app().thumbs.open(&folder);
    rig.wait(|app| app.thumbs.files.len() == 1);
    rig.h.run_steps(2);
    assert_eq!(told(&rig), 0);

    rig.app().open_dialog(dialogs::Search::new(gone));
    rig.h.run_steps(2);
    rig.h.get_by_role_and_label(egui::accesskit::Role::Button, "Search").click();
    let begin = Instant::now();
    while told(&rig) == 0 {
        rig.h.step();
        assert!(begin.elapsed() < Duration::from_secs(20));
    }
    // nobody has looked, so nobody can say that there is nothing
    for _ in 0..50 {
        rig.h.step();
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(told(&rig) == 1 && rig.h.query_by_label("Nothing found").is_none());
}

#[test]
fn the_key_that_opens_a_dialog_does_nothing_in_it() {
    let _language = LANGUAGE.lock();
    use egui_kittest::kittest::Queryable;
    let mut rig = Rig::new(1);
    rig.key(NONE, Key::I);
    assert!(rig.app().dialog.is_some());
    rig.key(NONE, Key::I);
    assert!(rig.app().dialog.is_none());
    rig.h.get_by_label("Properties/Settings").focus();
    rig.h.run_steps(2);
    press(&mut rig, NONE, Key::Enter);
    assert!(rig.app().dialog.is_some(), "Enter has opened the settings and not closed them again");
}

#[test]
fn marked_entries_fill_the_menu_like_the_others() {
    let _language = LANGUAGE.lock();
    use egui_kittest::kittest::Queryable;
    let mut rig = Rig::new(1);
    rig.h.set_size(egui::vec2(900.0, 1000.0));
    rig.h.run_steps(3);
    rig.h.get_by_role_and_label(egui::accesskit::Role::MenuItem, "View").click();
    rig.h.run_steps(4);
    let across = |name: &str| rig.h.get_by_label_contains(name).rect().x_range();
    for marked in ["Status bar", "Fit to window", "Show transparency"] {
        let (marked, other) = (across(marked), across("Random file"));
        assert!((marked.min - other.min).abs() < 1.0 && (marked.max - other.max).abs() < 1.0, "{marked:?} {other:?}");
    }
}

#[cfg(not(windows))]
fn scanimage_is_there() -> bool {
    std::process::Command::new("scanimage").arg("--version").output().is_ok()
}

/// With the scanner that SANE has for tests. Its glass is 200 x 200 mm.
#[cfg(not(windows))]
#[test]
fn a_part_of_the_glass_is_scanned() {
    use egui_kittest::kittest::Queryable;
    if !scanimage_is_there() {
        return;
    }
    let _language = LANGUAGE.lock();
    let mut rig = Rig::new(1);
    rig.app().conf.scan = serde_json::from_str(r#"{"scanner": "test"}"#).unwrap();
    let begin = |rig: &mut Rig| {
        rig.app().run(Command::Scan);
        rig.wait_for_label("Preview");
        rig.h.get_by_label("Preview").click();
        rig.wait(|app| app.doc.as_ref().is_some_and(|doc| doc.path == Path::new("Preview")));
        rig.h.run_steps(3);
        assert!(!rig.app().dirty);
    };
    begin(&mut rig);
    for (code, ..) in lang::BUILT_IN {
        lang::set_language(code);
        rig.h.run_steps(2);
        assert_eq!(rig.h.unnamed_widgets(), Vec::<String>::new(), "{code}");
    }
    lang::set_language("en");
    // given up: the picture from before is back
    rig.h.key_press(Key::Escape);
    let before = rig.file("p1.png");
    rig.wait(|app| app.path() == Some(&before));
    assert!(rig.app().dialog.is_none());
    begin(&mut rig);
    let (width, height) = rig.size();
    rig.app().selection = Some([width / 4, 0, width / 2, height / 4]);
    rig.h.run_steps(2);
    rig.h.get_by_role_and_label(egui::accesskit::Role::Button, "Scan").click();
    rig.wait(|app| app.dialog.is_none());
    assert!(rig.app().dirty && rig.app().doc.as_ref().unwrap().path == Path::new("scan"));
    // 100 x 50 mm with 300 dpi; this scanner only knows whole millimetres
    let (width, height) = rig.size();
    assert!(width.abs_diff(1181) < 15 && height.abs_diff(591) < 15, "{width} x {height}");
}

/// The scanner for tests has ten pages in its feeder.
#[cfg(not(windows))]
#[test]
fn all_pages_of_the_feeder_are_scanned() {
    use egui_kittest::kittest::Queryable;
    if !scanimage_is_there() {
        return;
    }
    let _language = LANGUAGE.lock();
    let mut rig = Rig::new(0);
    let choice = r#"{"scanner": "test", "source": "Automatic Document Feeder", "resolution": 75}"#;
    rig.app().conf.scan = serde_json::from_str(choice).unwrap();
    rig.app().run(Command::Scan);
    rig.wait_for_label("Preview");
    rig.h.get_by_role_and_label(egui::accesskit::Role::Button, "Scan").click();
    rig.wait(|app| app.dialog.is_none());
    assert_eq!(rig.app().page_and_count(), (0, 10));
    assert!(rig.app().message.is_none() && rig.app().dirty);
}
