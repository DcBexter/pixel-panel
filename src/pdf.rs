//! Pages of PDF files, drawn by a process of its own.
//!
//! A small file can still fill the memory or take hours: parts that unpack to gigabytes, pictures that claim a huge
//! size, forms and patterns shown millions of times, to name some. The library has no limits, and looking at the file
//! first refused harmless ones and was easy to get around. So the program starts itself once more, several times for
//! several pages at once. Such a process limits its own memory and time, and when it fails, only this file is not shown.
use crate::lang::tr;
use hayro::hayro_syntax::Pdf;
use hayro::vello_cpu::Pixmap;
use hayro::vello_cpu::color::palette::css::WHITE;
use image::RgbaImage;
use std::io::{BufRead, BufReader, Read, Write, stdin, stdout};
use std::ops::RangeInclusive;
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio, exit};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc::channel};
use std::time::{Duration, Instant};

/// The first argument of such a process, before the file.
pub const WORKER: &str = "--pdf-worker";

/// The pages that are drawn at once share half of the free memory, but each gets what almost every page needs.
const USUAL_MEMORY: RangeInclusive<u64> = 256 << 20..=1 << 30;
/// The few that need more get nearly all of it, one after the other.
const MOST_MEMORY: RangeInclusive<u64> = 1 << 30..=4 << 30;
/// For a page.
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

/// A file and the processes that have read it and wait for the next page.
pub struct Reader<'a> {
    file: &'a Path,
    idle: Mutex<Vec<Worker>>,
}

impl<'a> Reader<'a> {
    pub fn new(file: &'a Path) -> Self {
        Self { file, idle: Mutex::default() }
    }

    /// A page, or the last one when there are not that many. Threads can ask for several at once.
    pub fn page(&self, index: usize) -> Result<Page, String> {
        static LARGE: Mutex<()> = Mutex::new(());
        let threads = rayon::current_num_threads();
        let idle = lock(&self.idle).pop();
        let mut worker = match idle {
            Some(worker) => worker,
            None => Worker::start(self.file, within(USUAL_MEMORY, free() / 2 / threads as u64), MOST_TIME)?,
        };
        if let Some(page) = worker.draw(index)? {
            // many files are read at once, and each of them has some
            if WORKERS.load(Relaxed) <= 2 * threads {
                lock(&self.idle).push(worker);
            }
            return Ok(page);
        }
        drop(worker);
        // nothing in here waits for another page, so everyone gets a turn
        let _one_at_a_time = lock(&LARGE);
        Worker::start(self.file, within(MOST_MEMORY, free().saturating_sub(1 << 30)), MOST_TIME)?
            .draw(index)?
            .ok_or_else(cannot_draw)
    }
}

fn free() -> u64 {
    crate::sys::free_memory().unwrap_or(0)
}

fn within(range: RangeInclusive<u64>, bytes: u64) -> u64 {
    bytes.clamp(*range.start(), *range.end())
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn cannot_draw() -> String {
    tr("This PDF cannot be drawn: it is damaged, or needs too much memory or time.").into()
}

fn text(error: std::io::Error) -> String {
    format!("PDF: {error}")
}

/// How many processes there are.
static WORKERS: AtomicUsize = AtomicUsize::new(0);

/// A process that has read the file. It ends with this, and also when the program is gone.
struct Worker {
    process: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
}

impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
        WORKERS.fetch_sub(1, Relaxed);
    }
}

impl Worker {
    fn start(file: &Path, memory: u64, time: Duration) -> Result<Self, String> {
        let mut command = command(file).map_err(text)?;
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        let mut process = command.spawn().map_err(text)?;
        let (Some(input), Some(output)) = (process.stdin.take(), process.stdout.take()) else {
            return Err("PDF".into());
        };
        WORKERS.fetch_add(1, Relaxed);
        let mut worker = Self { process, input, output: BufReader::new(output) };
        // when the process ends too early, the missing answer tells it
        let _ = worker.input.write_all(&[memory, time.as_millis() as u64].map(u64::to_le_bytes).concat());
        // the tests print something before the answers
        let _ = worker.output.read_until(0, &mut Vec::new());
        Ok(worker)
    }

    /// None when the process broke down, which is what too little memory leads to.
    fn draw(&mut self, index: usize) -> Result<Option<Page>, String> {
        let _ = self.input.write_all(&(index as u64).to_le_bytes());
        let Ok([width, height, index, pages]) = read_numbers(&mut self.output) else { return self.broken() };
        if width == 0 {
            let mut error = String::new();
            let _ = (&mut self.output).take(height).read_to_string(&mut error);
            return Err(error);
        }
        if width.max(height) > MOST_PIXELS.into() {
            return Err(cannot_draw());
        }
        let length = width * height * 4;
        let mut pixels = Vec::new();
        // this program must not end when others have taken the memory
        pixels.try_reserve_exact(length as usize).map_err(|_| cannot_draw())?;
        let _ = (&mut self.output).take(length).read_to_end(&mut pixels);
        if pixels.len() as u64 != length {
            return self.broken();
        }
        let picture = RgbaImage::from_raw(width as u32, height as u32, pixels).ok_or("size")?;
        Ok(Some(Page { picture, index: index as usize, pages: pages as usize }))
    }

    fn broken(&mut self) -> Result<Option<Page>, String> {
        // it has ended, or else only the connection is gone and waiting would never end
        for _ in 0..100 {
            if let Some(status) = self.process.try_wait().map_err(text)? {
                let known = matches!(status.code(), Some(TOO_LONG | PANIC));
                return if known { Err(cannot_draw()) } else { Ok(None) };
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        Ok(None)
    }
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
fn command(file: &Path) -> std::io::Result<Command> {
    // on Linux this is still the running program when an update has replaced the file
    let program = if cfg!(windows) { std::env::current_exe()? } else { "/proc/self/exe".into() };
    let mut command = Command::new(program);
    command.arg(WORKER).arg(file);
    Ok(command)
}

/// The program is the one with the tests here, and one of them does the work.
#[cfg(test)]
fn command(file: &Path) -> std::io::Result<Command> {
    let mut command = Command::new(std::env::current_exe()?);
    command.args(["--exact", "pdf::tests::worker", "--nocapture"]).env(WORKER, file);
    Ok(command)
}

/// The other side of `Worker`: draws a page for each number that comes.
pub fn worker(file: &Path) -> ! {
    // the answers begin behind this
    let sent = stdout().write_all(&[0]).and_then(|()| stdout().flush()).map_err(text);
    if let Err(error) = sent.and_then(|()| answer(file)) {
        let _ = send([0, error.len() as u64, 0, 0], error.as_bytes());
    }
    exit(0)
}

fn send(numbers: [u64; 4], data: &[u8]) -> Result<(), String> {
    let mut output = stdout();
    let sent = output.write_all(&numbers.map(u64::to_le_bytes).concat()).and_then(|()| output.write_all(data));
    sent.and_then(|()| output.flush()).map_err(text)
}

fn answer(file: &Path) -> Result<(), String> {
    /// None while there is nothing to draw
    static END: Mutex<Option<Instant>> = Mutex::new(None);

    let mut input = stdin();
    let [memory, time] = read_numbers(&mut input).map_err(text)?;
    crate::sys::limit_memory(memory).map_err(text)?;
    std::thread::spawn(|| {
        loop {
            std::thread::sleep(Duration::from_millis(200));
            if lock(&END).is_some_and(|end| end < Instant::now()) {
                exit(TOO_LONG);
            }
        }
    });
    let (tx, wanted) = channel();
    std::thread::spawn(move || {
        while let Ok([index]) = read_numbers(&mut input) {
            let _ = tx.send(index as usize);
        }
        // the program is gone, also in the middle of a page
        exit(0)
    });
    let limit_time = || *lock(&END) = Some(Instant::now() + Duration::from_millis(time));
    limit_time();
    let file = std::fs::File::open(file).map_err(text)?;
    // SAFETY: when somebody changes the file now, this process may fail over it, which it is there for. All processes
    // share the file this way, and it does not count as memory of theirs.
    let data = unsafe { memmap2::Mmap::map(&file) }.map_err(text)?;
    let pdf = Pdf::new(Arc::new(data)).map_err(|error| error.to_string())?;
    for index in wanted {
        limit_time();
        let (picture, index) = draw(&pdf, index)?;
        *lock(&END) = None;
        let numbers = [picture.width().into(), picture.height().into(), index as u64, pdf.pages().len() as u64];
        send(numbers, picture.data_as_u8_slice())?;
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
    use super::*;
    use crate::img::{all_pages, decode, thumbnail};

    /// Not a test: `command` starts the tests with only this one, and it does the work of the other process.
    #[test]
    fn worker() {
        if let Some(file) = std::env::var_os(WORKER) {
            super::worker(file.as_ref());
        }
    }

    /// The folder has to stay as long as the file is needed.
    fn on_disk(file: &[u8]) -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("x.pdf");
        std::fs::write(&path, file).unwrap();
        (dir, path)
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
        let (_dir, path) = on_disk(&pdf);
        let page = |index| decode(&pdf, &path, index, true).unwrap();
        let (first, second) = (page(0), page(1));
        assert_eq!((first.pages, first.page, first.frames[0].0.dimensions()), (2, 0, (200, 400)));
        assert_eq!(first.frames[0].0[(100, 200)].0, [255, 0, 0, 255]);
        assert_eq!((second.page, second.frames[0].0.dimensions()), (1, (400, 200)));
        assert_eq!([50, 350].map(|x| second.frames[0].0[(x, 100)].0), [[0, 0, 255, 255], [255; 4]]);
        assert_eq!(all_pages(&first, true).unwrap(), [&first, &second].map(|doc| doc.frames[0].clone()));
        let nothing = b"%PDF-1.4 nothing";
        assert!(decode(nothing, &on_disk(nothing).1, 0, true).is_err());
        // the next page can be on its way when somebody deletes the file
        let mut worker = Worker::start(&path, 1 << 30, MOST_TIME).unwrap();
        assert!(worker.draw(0).unwrap().is_some());
        std::fs::remove_file(&path).unwrap();
        assert_eq!(worker.draw(1).unwrap().unwrap().index, 1);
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
        let doc = decode(&file, &on_disk(&file).1, 0, true).unwrap();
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
        let (_dir, path) = on_disk(&trap);
        assert_eq!(decode(&trap, &path, 0, true).err(), Some(cannot_draw()));
        assert_eq!(thumbnail(&path, 64, true).err(), Some(cannot_draw()));
        assert_eq!(decode(&trap, &path, 1, true).unwrap().pages, 2);
    }

    fn one_page(facts: &str, content: &[u8], more: Vec<u8>) -> Vec<Vec<u8>> {
        vec![
            b"<</Type/Catalog/Pages 2 0 R>>".into(),
            b"<</Type/Pages/Kids[3 0 R]/Count 1>>".into(),
            format!("<</Type/Page/Parent 2 0 R/MediaBox[0 0 72 72]/Contents 4 0 R{facts}>>").into(),
            stream("", content),
            more,
        ]
    }

    #[test]
    fn a_large_page_gets_more_memory_than_the_others() {
        // three pages; the one in the middle shows 576 megapixels
        let (side, kind) = (24_000, "/Type/XObject/Subtype/Image/ColorSpace/DeviceGray/BitsPerComponent 8");
        let facts = format!("{kind}/Width {side}/Height {side}/Filter/FlateDecode");
        let picture = stream(&facts, &packed(&mut std::io::repeat(0x40).take(side * side)));
        let mut parts = one_page("/Resources<</XObject<</A 5 0 R>>>>", b"72 0 0 72 0 0 cm /A Do", picture);
        parts[1] = b"<</Type/Pages/Kids[6 0 R 3 0 R 7 0 R]/Count 3>>".into();
        parts.extend(
            ["72 36", "36 72"].map(|size| format!("<</Type/Page/Parent 2 0 R/MediaBox[0 0 {size}]>>").into_bytes()),
        );
        let file = pdf(&parts);
        let (_dir, path) = on_disk(&file);
        let little = Worker::start(&path, 256 << 20, MOST_TIME).unwrap().draw(1);
        assert!(little.unwrap().is_none(), "the limit holds");
        let all = all_pages(&decode(&file, &path, 0, true).unwrap(), true).unwrap();
        assert_eq!([0, 1, 2].map(|index| all[index].0.dimensions()), [(200, 100), (200, 200), (100, 200)]);
        assert_eq!(all[1].0[(100, 100)].0, [0x40, 0x40, 0x40, 255]);
    }

    /// A page with a form in a form and so on, each shown ten times: ten to the power of twelve in the end.
    fn endless() -> Vec<u8> {
        let form = |inner: usize| {
            let facts = format!("/Type/XObject/Subtype/Form/BBox[0 0 72 72]/Resources<</XObject<</A {inner} 0 R>>>>");
            stream(&facts, "/A Do ".repeat(10).as_bytes())
        };
        let mut parts = one_page("/Resources<</XObject<</A 5 0 R>>>>", b"/A Do", form(6));
        parts.extend((7..17).map(form));
        parts.push(stream("/Type/XObject/Subtype/Form/BBox[0 0 72 72]", b"0 0 9 9 re f"));
        pdf(&parts)
    }

    #[test]
    fn a_page_that_takes_too_long_is_given_up() {
        let _language = crate::tests::LANGUAGE.lock();
        let (_dir, path) = on_disk(&endless());
        let mut worker = Worker::start(&path, 1 << 30, Duration::from_secs(1)).unwrap();
        assert_eq!(worker.draw(0).err(), Some(cannot_draw()));
        assert_eq!(worker.process.wait().unwrap().code(), Some(TOO_LONG));
    }

    #[test]
    fn the_process_ends_with_the_program() {
        let (_dir, path) = on_disk(&endless());
        let mut process = command(&path).unwrap().stdin(Stdio::piped()).stdout(Stdio::null()).spawn().unwrap();
        let mut input = process.stdin.take().unwrap();
        input.write_all(&[1 << 30, 60_000].map(u64::to_le_bytes).concat()).unwrap();
        input.write_all(&0u64.to_le_bytes()).unwrap();
        std::thread::sleep(Duration::from_millis(500));
        assert!(process.try_wait().unwrap().is_none(), "it draws");
        drop(input);
        assert_eq!(process.wait().unwrap().code(), Some(0));
    }

    fn packed(data: &mut dyn Read) -> Vec<u8> {
        let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
        std::io::copy(data, &mut encoder).unwrap();
        encoder.finish().unwrap()
    }
}
