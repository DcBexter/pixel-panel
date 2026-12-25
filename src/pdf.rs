//! Pages of PDF files, drawn by a process of its own.
//!
//! A small file can still fill the memory or take hours: parts that unpack to gigabytes, pictures that claim a huge
//! size, forms and patterns shown millions of times, to name some. The library has no limits, and looking at the file
//! first refused harmless ones and was easy to get around. So the program starts itself once more. That process limits
//! its own memory and time, and when it fails, only this file is not shown.
use crate::lang::tr;
use hayro::hayro_syntax::Pdf;
use hayro::vello_cpu::Pixmap;
use hayro::vello_cpu::color::palette::css::WHITE;
use image::RgbaImage;
use rayon::prelude::*;
use std::io::{BufRead, BufReader, Read, Write, stdin, stdout};
use std::ops::Range;
use std::process::{Child, Command, Stdio, exit};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// The only argument of such a process.
pub const WORKER: &str = "--pdf-worker";

/// Next to the file itself, this is enough for almost every page. Many files are drawn at once, and together they must
/// not take the memory of the program.
const USUAL_MEMORY: u64 = 1 << 30;
/// For the few files that need more, one after the other.
const MOST_MEMORY: u64 = 4 << 30;
/// For the pages that are drawn at once.
const MOST_TIME: Duration = Duration::from_secs(60);
/// The longer side of a picture; a plan can be metres wide.
const MOST_PIXELS: u16 = 8192;

/// How the process ends when the time is over.
const TOO_LONG: i32 = 2;
/// Rust ends a program that made a mistake with this.
const PANIC: i32 = 101;

pub struct Page {
    pub picture: RgbaImage,
    pub index: usize,
    /// how many the file has
    pub pages: usize,
}

/// A page, or the last one when there are not that many.
pub fn page(data: &[u8], index: usize) -> Result<Page, String> {
    let mut page = None;
    each_page(data, index..index + 1, 1, |drawn| {
        page = Some(drawn);
        Ok(())
    })?;
    page.ok_or_else(cannot_draw)
}

/// Hands over these pages in their order. So many of them are drawn at once.
pub fn each_page(
    data: &[u8],
    pages: Range<usize>,
    at_once: usize,
    mut take: impl FnMut(Page) -> Result<(), String>,
) -> Result<(), String> {
    static LARGE: Mutex<()> = Mutex::new(());
    let mut next = pages.start;
    next += ask(data, next..pages.end, at_once, USUAL_MEMORY, &mut take)?;
    if next < pages.end {
        let _one_file_at_a_time = LARGE.lock().unwrap_or_else(PoisonError::into_inner);
        next += ask(data, next..pages.end, at_once, MOST_MEMORY, &mut take)?;
        if at_once > 1 {
            next += ask(data, next..pages.end, 1, MOST_MEMORY, &mut take)?;
        }
    }
    if next < pages.end { Err(cannot_draw()) } else { Ok(()) }
}

fn cannot_draw() -> String {
    tr("This PDF cannot be drawn: it is damaged, or needs too much memory or time.").into()
}

fn text(error: std::io::Error) -> String {
    format!("PDF: {error}")
}

/// Has pages drawn with this much memory. Returns how many came before the process broke down, which is what too little
/// memory leads to.
fn ask(
    data: &[u8],
    pages: Range<usize>,
    at_once: usize,
    memory: u64,
    take: &mut impl FnMut(Page) -> Result<(), String>,
) -> Result<usize, String> {
    if pages.is_empty() {
        return Ok(0);
    }
    let mut command = command().map_err(text)?;
    command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    let mut worker = command.spawn().map_err(text)?;
    let drawn = receive(&mut worker, data, &pages, at_once, memory, take);
    if drawn.as_ref().is_ok_and(|drawn| *drawn < pages.len()) {
        let code = worker.wait().map_err(text)?.code();
        return if matches!(code, Some(TOO_LONG | PANIC)) { Err(cannot_draw()) } else { drawn };
    }
    let _ = worker.kill();
    let _ = worker.wait();
    drawn
}

/// Returns how many pages came until the process ended.
fn receive(
    worker: &mut Child,
    data: &[u8],
    pages: &Range<usize>,
    at_once: usize,
    memory: u64,
    take: &mut impl FnMut(Page) -> Result<(), String>,
) -> Result<usize, String> {
    // stays open until the end: the process stops when this one is gone
    let mut input = worker.stdin.take().ok_or("PDF: stdin")?;
    let mut output = BufReader::new(worker.stdout.take().ok_or("PDF: stdout")?);
    let length = data.len() as u64;
    let head = [memory + length, pages.start as u64, pages.end as u64, at_once as u64, length];
    // when the process ends over the file, the missing answer tells it
    let _ = input.write_all(&head.map(u64::to_le_bytes).concat()).and_then(|()| input.write_all(data));
    let _ = output.read_until(0, &mut Vec::new());
    for count in 0..pages.len() {
        let Ok([width, height, index, pages]) = read_numbers(&mut output) else { return Ok(count) };
        if width == 0 {
            let mut error = String::new();
            let _ = output.take(height).read_to_string(&mut error);
            return Err(error);
        }
        if width.max(height) > MOST_PIXELS.into() {
            return Err(cannot_draw());
        }
        let mut pixels = vec![0; (width * height * 4) as usize];
        if output.read_exact(&mut pixels).is_err() {
            return Ok(count);
        }
        let picture = RgbaImage::from_raw(width as u32, height as u32, pixels).ok_or("size")?;
        take(Page { picture, index: index as usize, pages: pages as usize })?;
    }
    Ok(pages.len())
}

fn read_numbers<const N: usize>(from: &mut impl Read) -> std::io::Result<[u64; N]> {
    let mut numbers = [0; N];
    for number in &mut numbers {
        let mut bytes = [0; 8];
        from.read_exact(&mut bytes)?;
        *number = u64::from_le_bytes(bytes);
    }
    Ok(numbers)
}

#[cfg(not(test))]
fn command() -> std::io::Result<Command> {
    // on Linux this is still the running program when an update has replaced the file
    let program = if cfg!(windows) { std::env::current_exe()? } else { "/proc/self/exe".into() };
    let mut command = Command::new(program);
    command.arg(WORKER);
    Ok(command)
}

/// The program is the one with the tests here, and one of them does the work.
#[cfg(test)]
fn command() -> std::io::Result<Command> {
    let mut command = Command::new(std::env::current_exe()?);
    command.args(["--exact", "pdf::tests::worker", "--nocapture"]).env(WORKER, "");
    Ok(command)
}

/// The other side of `receive`: draws the pages and ends.
pub fn worker() -> ! {
    // the answer begins behind this; the tests print something before
    let sent = stdout().write_all(&[0]).map_err(text);
    if let Err(error) = sent.and_then(|()| draw_pages()) {
        let _ = send([0, error.len() as u64, 0, 0], error.as_bytes());
    }
    exit(0)
}

fn send(numbers: [u64; 4], data: &[u8]) -> Result<(), String> {
    let mut output = stdout();
    let sent = output.write_all(&numbers.map(u64::to_le_bytes).concat()).and_then(|()| output.write_all(data));
    sent.and_then(|()| output.flush()).map_err(text)
}

fn draw_pages() -> Result<(), String> {
    /// None while the other side is busy with the pages
    static END: Mutex<Option<Instant>> = Mutex::new(None);
    let limit_time =
        |on: bool| *END.lock().unwrap_or_else(PoisonError::into_inner) = on.then(|| Instant::now() + MOST_TIME);

    let mut input = stdin();
    let [memory, first, end, at_once, length] = read_numbers(&mut input).map_err(text)?.map(|number| number as usize);
    crate::sys::limit_memory(memory as u64).map_err(text)?;
    std::thread::spawn(|| {
        loop {
            std::thread::sleep(Duration::from_millis(500));
            if END.lock().unwrap_or_else(PoisonError::into_inner).is_some_and(|end| end < Instant::now()) {
                exit(TOO_LONG);
            }
        }
    });
    let mut data = vec![0; length];
    input.read_exact(&mut data).map_err(text)?;
    std::thread::spawn(move || {
        // nothing more comes, so this returns when the program is gone
        let _ = input.read(&mut [0]);
        exit(0)
    });
    limit_time(true);
    let pdf = Pdf::new(data).map_err(|error| error.to_string())?;
    let pages = pdf.pages().len();
    for start in (first..end).step_by(at_once) {
        let some = start..(start + at_once).min(end);
        let drawn: Result<Vec<_>, String> = some.into_par_iter().map(|index| draw(&pdf, index)).collect();
        limit_time(false);
        for (picture, index) in drawn? {
            let numbers = [picture.width().into(), picture.height().into(), index as u64, pages as u64];
            send(numbers, picture.data_as_u8_slice())?;
        }
        limit_time(true);
    }
    Ok(())
}

/// With 200 dots per inch, which is enough to read and to recognize small print.
fn draw(pdf: &Pdf, index: usize) -> Result<(Pixmap, usize), String> {
    let pages = pdf.pages();
    let index = index.min(pages.len().saturating_sub(1));
    let sheet = pages.get(index).ok_or("PDF: 0")?;
    let (width, height) = sheet.render_dimensions();
    let scale = (200.0 / 72.0_f32).min(f32::from(MOST_PIXELS) / width.max(height));
    if !(width * scale >= 1.0 && height * scale >= 1.0) {
        return Err(format!("PDF: {width} x {height}"));
    }
    let paper = hayro::PixmapSettings { x_scale: scale, y_scale: scale, bg_color: WHITE };
    Ok((hayro::render(sheet, &Default::default(), &Default::default(), &Default::default(), &paper), index))
}

#[cfg(test)]
mod tests {
    use crate::img::{all_pages, decode, thumbnail};
    use std::io::Read;
    use std::path::Path;

    /// Not a test: `command` starts the tests with only this one, and it does the work of the other process.
    #[test]
    fn worker() {
        if std::env::var_os(super::WORKER).is_some() {
            super::worker();
        }
    }

    /// A file with these objects, the first of which is its catalogue.
    fn pdf(parts: &[Vec<u8>]) -> Vec<u8> {
        let (mut pdf, mut places) = (b"%PDF-1.4\n".to_vec(), String::new());
        for (index, part) in parts.iter().enumerate() {
            places += &format!("{:010} 00000 n \n", pdf.len());
            pdf.extend([format!("{} 0 obj", index + 1).as_bytes(), part, b"endobj\n"].concat());
        }
        let (start, count) = (pdf.len(), parts.len() + 1);
        pdf.extend(format!("xref\n0 {count}\n0000000000 65535 f \n{places}").as_bytes());
        pdf.extend(format!("trailer<</Size {count}/Root 1 0 R>>\nstartxref\n{start}\n%%EOF").as_bytes());
        pdf
    }

    fn stream(facts: &str, data: &[u8]) -> Vec<u8> {
        [format!("<<{facts}/Length {}>>stream\n", data.len()).as_bytes(), data, b"\nendstream"].concat()
    }

    #[test]
    fn pages_of_a_pdf() {
        // two pages: a red one, and a wide one that is half blue
        let pdf = pdf(&[
            b"<</Type/Catalog/Pages 2 0 R>>".into(),
            b"<</Type/Pages/Kids[3 0 R 5 0 R]/Count 2>>".into(),
            b"<</Type/Page/Parent 2 0 R/MediaBox[0 0 72 144]/Contents 4 0 R>>".into(),
            stream("", b"1 0 0 rg 0 0 72 144 re f"),
            b"<</Type/Page/Parent 2 0 R/MediaBox[0 0 144 72]/Contents 6 0 R>>".into(),
            stream("", b"0 0 1 rg 0 0 72 72 re f"),
        ]);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("x.pdf");
        std::fs::write(&path, &pdf).unwrap();
        let page = |index| decode(&pdf, &path, index, true).unwrap();
        let (first, second) = (page(0), page(1));
        assert_eq!((first.pages, first.page, first.frames[0].0.dimensions()), (2, 0, (200, 400)));
        assert_eq!(first.frames[0].0[(100, 200)].0, [255, 0, 0, 255]);
        assert_eq!((second.page, second.frames[0].0.dimensions()), (1, (400, 200)));
        assert_eq!([50, 350].map(|x| second.frames[0].0[(x, 100)].0), [[0, 0, 255, 255], [255; 4]]);
        assert_eq!(all_pages(&first, true).unwrap(), [&first, &second].map(|doc| doc.frames[0].clone()));
        assert!(decode(b"%PDF-1.4 nothing", Path::new("x.pdf"), 0, true).is_err());
    }

    #[test]
    fn harmless_pdf_files_open() {
        // each of these was taken for a trap once: even bytes that look like packed ones, a huge picture in the list
        // of all pages that none of them shows, and a large file that is attached
        let picture = |facts: &str, data: &[u8]| {
            let kind = "/Type/XObject/Subtype/Image/ColorSpace/DeviceGray/BitsPerComponent 8";
            stream(&format!("{kind}{facts}"), data)
        };
        let small = |gray| picture("/Width 8/Height 8/Filter/FlateDecode", &packed(&mut &[gray; 64][..]));
        let file = pdf(&[
            b"<</Type/Catalog/Pages 2 0 R/Names<</EmbeddedFiles<</Names[(m) 9 0 R]>>>>>>".into(),
            b"<</Type/Pages/Kids[3 0 R]/Count 1/Resources 5 0 R>>".into(),
            b"<</Type/Page/Parent 2 0 R/MediaBox[0 0 72 72]/Contents 4 0 R>>".into(),
            stream("", b"q 36 0 0 72 0 0 cm /A Do Q 36 0 0 72 36 0 cm /B Do"),
            b"<</XObject<</A 6 0 R/B 7 0 R/C 8 0 R>>>>".into(),
            small(0x12),
            small(0x32),
            picture("/Width 60000/Height 60000", b""),
            b"<</Type/Filespec/F(m)/EF<</F 10 0 R>>>>".into(),
            stream("/Type/EmbeddedFile/Filter/FlateDecode", &packed(&mut std::io::repeat(b' ').take(600 << 20))),
        ]);
        let doc = decode(&file, Path::new("x.pdf"), 0, true).unwrap();
        assert_eq!([50, 150].map(|x| doc.frames[0].0[(x, 100)].0[0]), [0x12, 0x32]);
    }

    #[test]
    fn a_trap_costs_only_its_own_page() {
        let _language = crate::tests::LANGUAGE.lock();
        // 700 bytes that claim a picture of four million megapixels
        let facts = "/Type/XObject/Subtype/Image/Width 2000000/Height 2000000/BitsPerComponent 1/ColorSpace/DeviceGray\
            /Filter/CCITTFaxDecode/DecodeParms<</K -1/Columns 2000000/Rows 2000000>>";
        let trap = pdf(&[
            b"<</Type/Catalog/Pages 2 0 R>>".into(),
            b"<</Type/Pages/Kids[3 0 R 6 0 R]/Count 2>>".into(),
            b"<</Type/Page/Parent 2 0 R/MediaBox[0 0 72 72]/Resources<</XObject<</A 5 0 R>>>>/Contents 4 0 R>>".into(),
            stream("", b"72 0 0 72 0 0 cm /A Do"),
            stream(facts, b"&\xa0\x9a\x00\x10\x01\x00\x10\x01"),
            b"<</Type/Page/Parent 2 0 R/MediaBox[0 0 72 72]>>".into(),
        ]);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("x.pdf");
        std::fs::write(&path, &trap).unwrap();
        assert_eq!(decode(&trap, &path, 0, true).err(), Some(super::cannot_draw()));
        assert_eq!(thumbnail(&path, 64, true).err(), Some(super::cannot_draw()));
        assert_eq!(decode(&trap, &path, 1, true).unwrap().pages, 2);
    }

    fn packed(data: &mut dyn Read) -> Vec<u8> {
        let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
        std::io::copy(data, &mut encoder).unwrap();
        encoder.finish().unwrap()
    }
}
