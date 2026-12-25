//! What the desktop does for programs on Linux, asked for over D-Bus: its window for printing, screenshots, the wallpaper
//! and showing a file in its folder. Most of it goes through the portals, which GNOME, KDE and others have in common.
use crate::lang::tr;
use crate::sys::{self, NAME};
use image::RgbaImage;
use serde::Serialize;
use std::collections::HashMap;
use std::io::{Seek, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::Duration;
use zbus::blocking::{Connection, Proxy, fdo::DBusProxy};
use zbus::zvariant::{DynamicType, Fd, OwnedValue, Value};

const PORTAL: &str = "org.freedesktop.portal.Desktop";

type Values<'a> = HashMap<&'a str, Value<'a>>;
type Results = HashMap<String, OwnedValue>;
/// None when the person has cancelled it. An error without a text means that this desktop does not have it.
type Answer<T> = Result<Option<T>, Option<String>>;

fn problem(error: impl std::fmt::Display) -> Option<String> {
    Some(error.to_string())
}

/// Asks a portal and waits for its answer, which can take as long as the person needs.
fn ask<'a, B: Serialize + DynamicType>(
    interface: &'static str,
    method: &'static str,
    mut options: Values<'a>,
    body: impl FnOnce(Values<'a>) -> B,
) -> Answer<Results> {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let token = format!("pixel_panel_{}", COUNT.fetch_add(1, Relaxed));
    let missing = |_| None;
    let bus = Connection::session().map_err(missing)?;
    let sender = bus.unique_name().ok_or(None)?.trim_start_matches(':').replace('.', "_");
    let request = format!("/org/freedesktop/portal/desktop/request/{sender}/{token}");
    let request = Proxy::new(&bus, PORTAL, request, "org.freedesktop.portal.Request").map_err(missing)?;
    // before asking, or a quick answer is missed
    let mut answers = request.receive_signal("Response").map_err(missing)?;
    options.insert("handle_token", token.into());
    let portal = Proxy::new(&bus, PORTAL, "/org/freedesktop/portal/desktop", interface).map_err(missing)?;
    portal.call_method(method, &body(options)).map_err(missing)?;

    let (tx, rx) = channel();
    std::thread::spawn(move || tx.send(answers.next()));
    let answer = loop {
        match rx.recv_timeout(Duration::from_secs(5)) {
            Ok(answer) => break answer,
            // one that has crashed never answers
            Err(RecvTimeoutError::Timeout) if is_there(&bus) => {}
            Err(_) => break None,
        }
    };
    let answer = answer.ok_or_else(|| problem(format!("{method}: xdg-desktop-portal?")))?;
    match answer.body().deserialize::<(u32, Results)>().map_err(problem)? {
        (0, results) => Ok(Some(results)),
        (1, _) => Ok(None),
        _ => Err(problem(format!("{method}: xdg-desktop-portal"))),
    }
}

fn is_there(bus: &Connection) -> bool {
    let names = DBusProxy::new(bus).ok();
    names.zip(PORTAL.try_into().ok()).is_some_and(|(names, portal)| names.name_has_owner(portal).unwrap_or(false))
}

/// Shows the window of the desktop with the printers, the paper and the number of copies, and prints.
pub fn print(img: &RgbaImage) -> Answer<()> {
    let interface = "org.freedesktop.portal.Print";
    let options = Values::from([("supported_output_file_formats", Value::from(vec!["pdf"]))]);
    let window = |options| ("", NAME, Values::new(), Values::new(), options);
    let Some(mut chosen) = ask(interface, "PreparePrint", options, window)? else { return Ok(None) };
    let setup = chosen.remove("page-setup").and_then(|setup| Results::try_from(setup).ok()).unwrap_or_default();
    let token = chosen.remove("token").and_then(|token| u32::try_from(token).ok()).unwrap_or_default();
    let (page, margin) = paper(&setup);
    // without a name in the folder, so it goes by itself
    let mut file = tempfile::tempfile().map_err(problem)?;
    file.write_all(&pdf(img, page, margin).map_err(problem)?).map_err(problem)?;
    file.rewind().map_err(problem)?;
    let options = Values::from([("token", Value::from(token))]);
    let sent = ask(interface, "Print", options, |options| ("", NAME, Fd::from(&file), options));
    // it was there a moment ago, so printing in another way would be a surprise
    sent.map(|sent| sent.map(|_| ())).map_err(|error| error.or(problem("Print: xdg-desktop-portal")))
}

/// Width and height of the page as it is read, and the margin that all sides need, in millimetres.
fn paper(setup: &Results) -> ([f32; 2], f32) {
    let number = |name| setup.get(name).and_then(|value| f64::try_from(value).ok()).map(|value| value as f32);
    let margins = ["MarginTop", "MarginBottom", "MarginLeft", "MarginRight"].into_iter().filter_map(number);
    let margin = margins.fold(0.0, f32::max);
    // A4 when nothing is said
    let page = [number("Width").unwrap_or(210.0), number("Height").unwrap_or(297.0)];
    let across = setup.get("Orientation").and_then(|value| <&str>::try_from(value).ok());
    let across = across.is_some_and(|orientation| orientation.contains("landscape"));
    (if across { [page[1], page[0]] } else { page }, margin)
}

/// A PDF with the picture on one page: as large as fits, in the middle, and turned when that makes it larger.
fn pdf(img: &RgbaImage, page: [f32; 2], margin: f32) -> std::io::Result<Vec<u8>> {
    let turned = ((img.width() > img.height()) != (page[0] > page[1])).then(|| image::imageops::rotate90(img));
    let img = turned.as_ref().unwrap_or(img);
    let (columns, rows) = img.dimensions();
    let mut pixels = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
    pixels.write_all(&crate::img::rgb_on_white(img))?;
    let pixels = pixels.finish()?;
    // PDF counts in points, 72 for an inch
    let [page_width, page_height] = page.map(|length| length / 25.4 * 72.0);
    // more than a third on each side is no margin
    let margin = (margin / 25.4 * 72.0).min(page_width.min(page_height) / 3.0);
    let scale = ((page_width - 2.0 * margin) / columns as f32).min((page_height - 2.0 * margin) / rows as f32);
    let (width, height) = (columns as f32 * scale, rows as f32 * scale);
    let (left, bottom) = ((page_width - width) / 2.0, (page_height - height) / 2.0);
    let drawing = format!("{width:.2} 0 0 {height:.2} {left:.2} {bottom:.2} cm /I Do");
    let page = format!("/MediaBox [0 0 {page_width:.2} {page_height:.2}] /Resources << /XObject << /I 5 0 R >> >>");
    let picture = format!(
        "/Type /XObject /Subtype /Image /Width {columns} /Height {rows} /ColorSpace /DeviceRGB /BitsPerComponent 8 \
         /Filter /FlateDecode"
    );
    let objects: [(String, &[u8]); 5] = [
        ("/Type /Catalog /Pages 2 0 R".into(), b""),
        ("/Type /Pages /Kids [3 0 R] /Count 1".into(), b""),
        (format!("/Type /Page /Parent 2 0 R {page} /Contents 4 0 R"), b""),
        (String::new(), drawing.as_bytes()),
        (picture, &pixels),
    ];
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut places = Vec::new();
    for (index, (entries, content)) in objects.iter().enumerate() {
        places.push(out.len());
        write!(out, "{} 0 obj\n<< {entries}", index + 1)?;
        if content.is_empty() {
            out.extend(b" >>");
        } else {
            write!(out, " /Length {} >>\nstream\n", content.len())?;
            out.extend(*content);
            out.extend(b"\nendstream");
        }
        out.extend(b"\nendobj\n");
    }
    let table = out.len();
    write!(out, "xref\n0 {}\n0000000000 65535 f \n", places.len() + 1)?;
    for place in &places {
        writeln!(out, "{place:010} 00000 n ")?;
    }
    write!(out, "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{table}\n%%EOF\n", places.len() + 1)?;
    Ok(out)
}

/// All screens, or with `choose` what the person picks in the window of the desktop.
pub fn capture_screen(choose: bool) -> Result<RgbaImage, Option<String>> {
    let options = Values::from([("interactive", Value::from(choose))]);
    let answer = ask("org.freedesktop.portal.Screenshot", "Screenshot", options, |options| ("", options))?;
    let Some(mut answer) = answer else { return Err(problem(tr("The screenshot was cancelled."))) };
    let uri = answer.remove("uri").and_then(|uri| String::try_from(uri).ok()).unwrap_or_default();
    let file = sys::from_uri(&uri).ok_or_else(|| problem(&uri))?;
    let picture = crate::img::load(&file, 0, false).map(|loaded| (*loaded.frames[0].0).clone()).map_err(Some)?;
    if !choose {
        // the person asked for a picture here, not for a file; one made in the window of the desktop is theirs
        let _ = std::fs::remove_file(file);
    }
    Ok(picture)
}

pub fn set_wallpaper(file: &Path) -> Answer<()> {
    let file = std::fs::File::open(file).map_err(problem)?;
    let options = Values::from([("show-preview", Value::from(false)), ("set-on", Value::from("background"))]);
    let body = |options| ("", Fd::from(&file), options);
    Ok(ask("org.freedesktop.portal.Wallpaper", "SetWallpaperFile", options, body)?.map(|_| ()))
}

/// Opens the folder in the file manager with this file marked.
pub fn show_in_folder(file: &Path) -> zbus::Result<()> {
    let name = "org.freedesktop.FileManager1";
    let manager = Connection::session()?;
    let manager = Proxy::new(&manager, name, "/org/freedesktop/FileManager1", name)?;
    manager.call_method("ShowItems", &(vec![sys::to_uri(file)], "")).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_fills_the_page() {
        let picture = RgbaImage::from_fn(300, 200, |x, _| image::Rgba([if x < 150 { 255 } else { 0 }, 0, 0, 255]));
        let data = pdf(&picture, [210.0, 297.0], 10.0).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("page.pdf");
        std::fs::write(&file, &data).unwrap();
        // turned, 190 x 285 mm would be too high: 277 mm are left
        let text = String::from_utf8_lossy(&data);
        assert!(text.contains("/MediaBox [0 0 595.28 841.89]"), "{text}");
        assert!(text.contains("523.46 0 0 785.20 35.91 28.35 cm"), "{text}");
        // every place in the table leads to its object
        let table = &text[text.rfind("xref\n0 6").unwrap()..];
        for (index, line) in table.lines().skip(3).take(5).enumerate() {
            let place: usize = line[..10].parse().unwrap();
            assert!(data[place..].starts_with(format!("{} 0 obj", index + 1).as_bytes()));
        }
    }

    #[test]
    fn the_paper_lies_as_it_was_chosen() {
        let value = |value: Value<'static>| OwnedValue::try_from(value).unwrap();
        let mut setup = Results::from([
            ("Width".into(), value(100.0f64.into())),
            ("Height".into(), value(150.0f64.into())),
            ("MarginLeft".into(), value(4.0f64.into())),
            ("MarginTop".into(), value(6.0f64.into())),
        ]);
        assert_eq!(paper(&setup), ([100.0, 150.0], 6.0));
        setup.insert("Orientation".into(), value("reverse-landscape".into()));
        assert_eq!(paper(&setup), ([150.0, 100.0], 6.0));
        assert_eq!(paper(&Results::new()), ([210.0, 297.0], 0.0));
    }
}
