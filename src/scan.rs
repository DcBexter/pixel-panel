//! The scanner and the recognition of text. Both are done by the system: Windows has them built in, Linux has SANE
//! and Tesseract.
use crate::lang::tf;
use crate::{App, dialogs, tr};
use image::RgbaImage;

impl App {
    pub fn scan(&mut self) {
        self.run_in_background(tr("Waiting for the scanner …"), || {
            let result = os::scan();
            Box::new(|app| match result {
                Ok(pages) => app.show_scanned(pages),
                Err(error) => app.error(error),
            })
        });
    }

    /// One picture, or the pages of a feeder; saved as TIFF they stay together. None when the person has cancelled.
    fn show_scanned(&mut self, pages: Vec<RgbaImage>) {
        let mut pages = pages.into_iter();
        let Some(first) = pages.next() else { return };
        self.show_unsaved_picture(first, "scan");
        self.frames.extend(pages.map(|page| (std::sync::Arc::new(page), 0)));
        self.playing = false;
    }

    /// Reads the text in the selection or in the whole picture.
    pub fn recognize_text(&mut self) {
        let Some(picture) = self.image().cloned() else { return };
        let (part, language) = (self.selection, self.conf.language());
        self.run_in_background(tr("Reading the text …"), move || {
            let result = match part {
                Some([x, y, width, height]) => {
                    os::read_text(&image::imageops::crop_imm(&*picture, x, y, width, height).to_image(), &language)
                }
                None => os::read_text(&picture, &language),
            };
            Box::new(|app| match result.map(|text| text.trim().to_string()) {
                Ok(text) if text.is_empty() => {
                    app.message = Some((tr("Recognize text").into(), tr("No text was found.").into()))
                }
                Ok(text) => app.open_dialog(dialogs::FoundText(text)),
                Err(error) => app.error(error),
            })
        });
    }
}

fn no_scanner() -> String {
    tr("No scanner was found. Is it switched on and connected?").into()
}

/// What to install when a program or a part of the system is missing.
fn missing(what: &str) -> String {
    tf("This needs something that is not installed: {}", &[&what])
}

#[cfg(windows)]
mod os {
    use super::{RgbaImage, missing, no_scanner};
    use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
    use windows::Media::Ocr::OcrEngine;
    use windows::Storage::Streams::DataWriter;
    use windows::Win32::Devices::ImageAcquisition::{IWiaDevMgr2, WIA_S_NO_DEVICE_AVAILABLE, WiaDevMgr2};
    use windows::Win32::System::Com::{
        CLSCTX_LOCAL_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize,
    };
    use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    use windows::core::{BSTR, Result as WinResult};

    /// The window of Windows for scanning, with everything the scanner can do.
    pub fn scan() -> Result<Vec<RgbaImage>, String> {
        // SAFETY: this thread belongs to the job alone, so it can have the kind of COM a window needs
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().map_err(|error| error.message())?;
            let result = scan_dialog();
            CoUninitialize();
            result
        }
    }

    unsafe fn scan_dialog() -> Result<Vec<RgbaImage>, String> {
        let folder = tempfile::tempdir().map_err(|error| error.to_string())?;
        let place = BSTR::from(folder.path().display().to_string());
        let (mut count, mut names, mut item) = (0, std::ptr::null_mut::<BSTR>(), None);
        // SAFETY: the texts live during the call; the list of names and the names in it are ours afterwards
        let files: Vec<BSTR> = unsafe {
            let mut show = || -> WinResult<()> {
                let manager: IWiaDevMgr2 = CoCreateInstance(&WiaDevMgr2, None, CLSCTX_LOCAL_SERVER)?;
                let (any, name) = (BSTR::new(), BSTR::from("scan"));
                manager.GetImageDlg(0, &any, GetForegroundWindow(), &place, &name, &mut count, &mut names, &mut item)
            };
            show().map_err(
                |error| {
                    if error.code() == WIA_S_NO_DEVICE_AVAILABLE { no_scanner() } else { error.message() }
                },
            )?;
            let files = (0..if names.is_null() { 0 } else { count as usize }).map(|index| names.add(index).read());
            let files = files.collect();
            CoTaskMemFree(Some(names.cast_const().cast()));
            files
        };
        files
            .iter()
            .map(|file| Ok((*crate::img::load(file.to_string().as_ref(), 0, true)?.frames[0].0).clone()))
            .collect()
    }

    /// In the languages of Windows.
    pub fn read_text(img: &RgbaImage, _: &str) -> Result<String, String> {
        let read = || -> WinResult<String> {
            let most = OcrEngine::MaxImageDimension()?;
            let small;
            let img = if img.width().max(img.height()) > most {
                small = crate::ops::shrink(img, most);
                &small
            } else {
                img
            };
            let gray: Vec<u8> = crate::img::rgb_on_white(img)
                .as_chunks::<3>()
                .0
                .iter()
                .map(|&[r, g, b]| crate::ops::luma([r, g, b, 255]))
                .collect();
            let writer = DataWriter::new()?;
            writer.WriteBytes(&gray)?;
            let (width, height) = (img.width() as i32, img.height() as i32);
            let bitmap =
                SoftwareBitmap::CreateCopyFromBuffer(&writer.DetachBuffer()?, BitmapPixelFormat::Gray8, width, height)?;
            let engine = OcrEngine::TryCreateFromUserProfileLanguages()?;
            let lines = engine.RecognizeAsync(&bitmap)?.join()?.Lines()?;
            Ok(lines.into_iter().filter_map(|line| line.Text().ok()).map(|line| format!("{line}\n")).collect())
        };
        // without a language Windows gives nothing, and that is an error without a code
        read().map_err(|error| if error.code().is_ok() { missing("Windows OCR") } else { error.message() })
    }
}

#[cfg(not(windows))]
mod os {
    use super::{RgbaImage, missing, no_scanner};
    use std::process::Command;

    fn output(program: &str, package: &str, args: &[&str]) -> Result<Vec<u8>, String> {
        let output = Command::new(program).args(args).output().map_err(|error| match error.kind() {
            std::io::ErrorKind::NotFound => missing(package),
            _ => format!("{program}: {error}"),
        })?;
        if output.status.success() {
            return Ok(output.stdout);
        }
        Err(format!("{program}: {}", String::from_utf8_lossy(&output.stderr).trim()))
    }

    /// A page from the first scanner.
    // ponytail: no choice of scanner, paper or feeder; `SANE_DEFAULT_DEVICE` picks another scanner
    pub fn scan() -> Result<Vec<RgbaImage>, String> {
        let mut result = Err(no_scanner());
        // not every scanner knows these options, and none refuses to scan without them
        for more in [&["--mode", "Color", "--resolution", "300"][..], &["--resolution", "300"], &[]] {
            result = output("scanimage", "sane-utils / sane-backends", &[&["--format=png"], more].concat());
            match &result {
                Err(error) if error.contains("no SANE devices") => return Err(no_scanner()),
                Err(error) if error.contains("option") || error.contains("argument") => {}
                _ => break,
            }
        }
        let page = crate::img::decode(&result?, "scan.png".as_ref(), 0, false)?;
        Ok(page.frames.into_iter().map(|frame| std::sync::Arc::unwrap_or_clone(frame.0)).collect())
    }

    /// In the language of the program and in English, as far as Tesseract has them.
    pub fn read_text(img: &RgbaImage, language: &str) -> Result<String, String> {
        const NAMES: [(&str, &str); 12] = [
            ("cs", "ces"),
            ("de", "deu"),
            ("en", "eng"),
            ("es", "spa"),
            ("fr", "fra"),
            ("it", "ita"),
            ("nl", "nld"),
            ("pl", "pol"),
            ("pt", "por"),
            ("ru", "rus"),
            ("tr", "tur"),
            ("uk", "ukr"),
        ];
        let package = "tesseract-ocr / tesseract";
        let there = output("tesseract", package, &["--list-langs"])?;
        let there = String::from_utf8_lossy(&there);
        let own = NAMES.iter().find(|name| name.0 == language).map_or("eng", |name| name.1);
        let mut names: Vec<&str> =
            [own, "eng"].into_iter().filter(|name| there.lines().any(|line| line == *name)).collect();
        names.dedup();
        if names.is_empty() {
            return Err(missing(&format!("tesseract-ocr-{own} / tesseract-langpack-{own}")));
        }
        let file = tempfile::Builder::new().suffix(".png").tempfile().map_err(|error| error.to_string())?;
        let options = crate::img::SaveOptions { png_level: 0, ..Default::default() };
        let data = crate::img::encode(&[(std::sync::Arc::new(img.clone()), 0)], "png", &options, None)?;
        std::fs::write(file.path(), data).map_err(|error| error.to_string())?;
        let path = file.path().display().to_string();
        let text = output("tesseract", package, &[&path, "stdout", "-l", &names.join("+")])?;
        Ok(String::from_utf8_lossy(&text).into_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_in_a_picture_is_read() {
        let mut picture = RgbaImage::from_pixel(700, 200, image::Rgba([255; 4]));
        let text = crate::ops::Text { text: "Pixel Panel\n12345".into(), color: [0, 0, 0, 255], ..Default::default() };
        crate::ops::Op::Text(text).run(&mut picture, None).unwrap();
        match os::read_text(&picture, "en") {
            Ok(found) => assert_eq!(found.split_whitespace().collect::<Vec<_>>(), ["Pixel", "Panel", "12345"]),
            // a server has no recognition
            Err(error) => assert!(error.contains(": "), "{error}"),
        }
    }
}
