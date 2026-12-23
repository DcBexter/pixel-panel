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
    fn new(n: u32) -> Self {
        let dir = tempfile::tempdir().unwrap();
        for i in 1..=n {
            let p = RgbaImage::from_fn(90 + i * 10, 80, |x, y| image::Rgba([x as u8, y as u8, 60, 255]));
            img::save(&[(Arc::new(p), 0)], &dir.path().join(format!("p{i}.png")), &Default::default(), None).unwrap();
        }
        let draw = |ui: &mut egui::Ui, app: &mut Option<App>| {
            let app = app.get_or_insert_with(|| {
                let (tx, rx) = channel();
                App::new(ui.ctx(), Conf::default(), cli::Args::default(), tx, rx)
            });
            app.step_and_draw(ui);
        };
        let h =
            Harness::builder().with_size([1000.0, 700.0]).with_accessibility_check(false).build_ui_state(draw, None);
        let mut rig = Self { h, dir };
        if n > 0 {
            let p = rig.file("p1.png");
            rig.app().open(&p);
            rig.wait(|a| a.list.len() == n as usize && a.doc.is_some());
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

    fn key(&mut self, m: Modifiers, k: Key) {
        self.h.key_press_modifiers(m, k);
        self.h.step();
        self.wait(|a| a.job.is_none() && !a.loading());
    }

    fn size(&mut self) -> (u32, u32) {
        self.app().image().map_or((0, 0), |i| i.dimensions())
    }
}

const NONE: Modifiers = Modifiers::NONE;
const CTRL: Modifiers = Modifiers::CTRL;

#[test]
fn natural_order() {
    let mut l = vec!["b10", "B2", "a", "b1", "b02x", "", "ä"];
    l.sort_by(|a, b| natural(a, b));
    assert_eq!(l, ["", "a", "b1", "B2", "b02x", "b10", "ä"]);
}

#[test]
fn browsing_with_keys() {
    let mut r = Rig::new(4);
    assert_eq!(r.size(), (100, 80));
    r.key(NONE, Key::Space);
    assert_eq!((r.size(), r.app().at), ((110, 80), 1));
    r.key(CTRL, Key::End);
    r.key(NONE, Key::ArrowRight);
    assert_eq!(r.app().at, 3, "it stops at the last one");
    r.app().conf.loop_folder = true;
    r.key(NONE, Key::ArrowRight);
    assert_eq!(r.app().at, 0);
    r.key(NONE, Key::Backspace);
    assert_eq!(r.size(), (130, 80));
}

#[test]
fn a_file_that_is_no_picture_does_not_stop_browsing() {
    let mut r = Rig::new(2);
    std::fs::write(r.file("p1a.png"), "nothing").unwrap();
    r.key(NONE, Key::F5);
    r.wait(|a| a.list.len() == 3);
    r.key(NONE, Key::Space);
    assert!(r.app().failed().is_some() && r.app().doc.is_none());
    r.key(NONE, Key::Space);
    assert_eq!((r.size(), r.app().failed()), ((110, 80), None));
}

#[test]
fn editing_undo_and_saving() {
    let mut r = Rig::new(1);
    r.key(NONE, Key::R);
    assert_eq!(r.size(), (80, 100));
    assert!(r.app().dirty);
    r.key(CTRL, Key::Z);
    assert_eq!(r.size(), (100, 80));
    r.key(CTRL, Key::J);
    assert_eq!(r.size(), (80, 100));
    r.app().sel = Some([10, 20, 30, 40]);
    r.key(CTRL, Key::Y);
    assert_eq!((r.size(), r.app().sel), ((30, 40), None));
    let to = r.file("new.png");
    r.app().save_to(to.clone(), Default::default(), None);
    r.wait(|a| a.job.is_none());
    assert_eq!(image::image_dimensions(to).unwrap(), (30, 40));
    assert!(!r.app().dirty && r.app().message.is_none());
    // only so many steps are kept
    for _ in 0..8 {
        r.key(NONE, Key::H);
    }
    assert_eq!(r.app().undo.len(), 5);
}

#[test]
fn changes_do_not_get_lost() {
    let mut r = Rig::new(2);
    r.key(NONE, Key::R);
    r.key(NONE, Key::Space);
    assert!(r.app().dialog.is_some() && r.app().at == 0);
    // Esc leaves everything as it is
    r.h.key_press(Key::Escape);
    r.h.step();
    r.h.step();
    assert!(r.app().dialog.is_none() && r.app().dirty);
    r.app().dirty = false;
    r.key(NONE, Key::Space);
    assert_eq!(r.app().at, 1);
}

#[test]
fn selecting_with_the_mouse() {
    let mut r = Rig::new(1);
    let mid = r.app().view.area.center();
    let mouse = |r: &mut Rig, pos: egui::Pos2, pressed: Option<bool>| {
        r.h.event(egui::Event::PointerMoved(pos));
        if let Some(pressed) = pressed {
            r.h.event(egui::Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: NONE });
        }
        r.h.step();
    };
    // at 100 % the picture is 100 x 80 around the middle
    mouse(&mut r, mid - vec2(30.0, 20.0), Some(true));
    mouse(&mut r, mid, None);
    mouse(&mut r, mid + vec2(20.0, 10.0), None);
    mouse(&mut r, mid + vec2(20.0, 10.0), Some(false));
    assert_eq!(r.app().sel, Some([20, 20, 50, 30]));
    // dragged from the inside it moves, but not out of the picture
    mouse(&mut r, mid, Some(true));
    mouse(&mut r, mid + vec2(50.0, 0.0), None);
    mouse(&mut r, mid + vec2(400.0, 0.0), None);
    mouse(&mut r, mid + vec2(400.0, 0.0), Some(false));
    assert_eq!(r.app().sel, Some([50, 20, 50, 30]));
}

#[test]
fn zoom_keeps_the_point_under_the_pointer() {
    let mut r = Rig::new(1);
    let mid = r.app().view.area.center();
    r.app().zoom_to(20.0, None);
    r.h.step();
    let p = mid + vec2(100.0, 50.0);
    let before = r.app().view.center + (p - mid) / 20.0;
    r.app().zoom_to(30.0, Some(p));
    r.h.step();
    let after = r.app().view.center + (p - mid) / 30.0;
    assert!((before - after).length() < 0.01);
    r.key(NONE, Key::F);
    assert!(r.app().view.zoom > 5.0);
    r.key(NONE, Key::Minus);
    assert!(r.app().view.fit.is_none());
}

#[test]
fn slideshow_runs_and_ends() {
    let mut r = Rig::new(3);
    r.app().conf.show.seconds = 0.1;
    r.key(CTRL, Key::W);
    assert!(r.app().showing.is_some() && r.app().fullscreen);
    r.wait(|a| a.at == 2);
    r.wait(|a| a.showing.is_none());
    assert!(!r.app().fullscreen);
}

#[test]
fn pages_and_animation() {
    let mut r = Rig::new(1);
    let frames: Frames = (0..3).map(|i| (Arc::new(RgbaImage::new(20 + i, 20)), 40)).collect();
    let p = r.file("pages.tif");
    img::save(&frames, &p, &Default::default(), None).unwrap();
    r.app().open(&p);
    r.wait(|a| !a.loading());
    r.key(CTRL, Key::PageDown);
    assert_eq!((r.size(), r.app().pages()), ((21, 20), (1, 3)));
    r.key(Modifiers::SHIFT, Key::End);
    assert_eq!(r.size(), (22, 20));
    // saving one changed page keeps the others
    r.key(NONE, Key::R);
    r.app().save_to(p.clone(), Default::default(), None);
    r.wait(|a| a.job.is_none());
    let sizes: Vec<_> = (0..3).map(|i| img::load(&p, i, true).unwrap().frames[0].0.dimensions()).collect();
    assert_eq!(sizes, [(20, 20), (21, 20), (20, 22)]);

    let same: Frames = (0..3).map(|_| (Arc::new(RgbaImage::new(20, 20)), 30)).collect();
    let p = r.file("moves.gif");
    img::save(&same, &p, &Default::default(), None).unwrap();
    r.app().dirty = false;
    r.app().open(&p);
    r.wait(|a| a.frames.len() == 3);
    r.wait(|a| a.frame == 2);
    r.key(NONE, Key::G);
    assert!(!r.app().playing);
}

#[test]
fn files_that_disappear_or_change_their_name() {
    let mut r = Rig::new(3);
    r.key(NONE, Key::Space);
    let (a, b, new) = (r.file("p1.png"), r.file("p2.png"), r.file("q.png"));
    std::fs::rename(&b, &new).unwrap();
    r.app().files_changed(&[], &[(b, new.clone())]);
    assert_eq!(r.app().path(), Some(&*new));
    r.app().files_changed(&[a], &[]);
    assert_eq!((r.app().at, r.app().list.len()), (0, 2));
    r.app().files_changed(&[new], &[]);
    r.wait(|a| !a.loading());
    assert_eq!(r.size(), (120, 80));
}

#[test]
fn overview() {
    let mut r = Rig::new(5);
    r.key(NONE, Key::T);
    assert!(r.app().in_thumbs);
    r.wait(|a| a.thumbs.files.len() == 5);
    r.key(NONE, Key::End);
    assert_eq!(r.app().picked(), [r.file("p5.png")]);
    r.h.key_press(Key::Enter);
    r.h.step();
    r.h.step();
    r.wait(|a| !a.in_thumbs && !a.loading());
    assert_eq!(r.size(), (140, 80));
}

/// Opens every window in every language. The test library stops at letters the font does not have.
#[test]
fn every_dialog_in_every_language() {
    let mut r = Rig::new(2);
    r.app().conf.batch.changes =
        batch::Changes { on: true, resize: true, crop: true, canvas: true, text: true, ..Default::default() };
    r.app().conf.plugins_off.clear();
    for (code, ..) in lang::BUILT_IN {
        lang::set(code);
        for &c in ui::MENU_COMMANDS {
            if c == Cmd::Thumbs {
                continue;
            }
            r.app().run(c);
            assert!(r.app().dialog.is_some(), "{c:?}");
            r.h.run_steps(2);
            // every field has a name for programs that read the screen aloud
            assert_eq!(r.h.unnamed_widgets(), Vec::<String>::new(), "{c:?}");
            r.app().close_dialog();
            r.h.step();
        }
    }
    lang::set("en");
}

#[test]
fn a_preview_ends_with_its_window() {
    let mut r = Rig::new(1);
    r.app().run(Cmd::Effects);
    r.h.run_steps(3);
    assert!(r.app().preview.is_some());
    r.h.key_press(Key::Escape);
    r.h.run_steps(2);
    assert!(r.app().preview.is_none() && r.app().dialog.is_none() && !r.app().dirty);
    r.app().run(Cmd::Effects);
    r.h.run_steps(3);
    r.h.key_press(Key::Enter);
    r.h.step();
    r.wait(|a| a.job.is_none());
    assert!(r.app().dirty && r.app().undo.len() == 1 && r.app().preview.is_none());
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
    ui::look(&ctx, conf::Look::Dark);
    rig.h.step();
    assert_eq!(ctx.theme(), egui::Theme::Dark);
}
