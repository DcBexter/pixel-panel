//! Pages of PDF files. The library has no limits, so processes of their own draw them, see worker.rs.
use crate::worker::{Drawn, Pool, Requests, Work};
use hayro::hayro_syntax::Pdf;
use hayro::vello_cpu::Pixmap;
use hayro::vello_cpu::color::palette::css::WHITE;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

/// The longer side of a picture; a plan can be metres wide.
const MOST_PIXELS: u16 = 8192;

/// A file and the processes that have read it.
pub struct Reader(Pool);

impl Reader {
    pub fn new(file: &Path) -> Self {
        Self(Pool::new(Work::Pdf, file))
    }

    /// A page, or the last one when there are not that many. Threads can ask for several at once.
    pub fn page(&self, index: usize) -> Result<Drawn, String> {
        self.0.draw(&request(index))
    }
}

fn request(index: usize) -> [u8; 8] {
    (index as u64).to_le_bytes()
}

/// The work of the process: a page for each number that comes.
pub fn draw_pages(file: &Path, requests: &mut Requests) -> Result<(), String> {
    let text = |error: std::io::Error| format!("PDF: {error}");
    let file = std::fs::File::open(file).map_err(text)?;
    // SAFETY: when somebody changes the file now, this process may fail over it, which it is there for. All processes
    // share the file this way, and it does not count as memory of theirs.
    let data = unsafe { memmap2::Mmap::map(&file) }.map_err(text)?;
    let pdf = Pdf::new(Arc::new(data)).map_err(|error| error.to_string())?;
    // the program ends the process when it is done with the file, which may be gone by the next page
    while let Some(request) = requests.next(Duration::MAX) {
        let index = request.try_into().map_or(0, u64::from_le_bytes) as usize;
        let (picture, index) = draw(&pdf, index)?;
        let size = (picture.width().into(), picture.height().into());
        requests.send(size, picture.data_as_u8_slice(), index, pdf.pages().len())?;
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
    use crate::worker::tests::{ends_with_the_program, takes_too_long};
    use crate::worker::{MOST_TIME, cannot_open};
    use std::io::Read;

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
        // under another name it is one as well, and what is known about the file is about all of it
        let other_name = path.with_file_name("x.png");
        std::fs::copy(&path, &other_name).unwrap();
        let doc = crate::img::load(&other_name, 1, true).unwrap();
        assert_eq!((&*doc.format, doc.pages, doc.page, doc.bytes), ("PDF", 2, 1, pdf.len() as u64));
        assert!(doc.modified.is_some() && doc.frames == second.frames);
        let nothing = b"%PDF-1.4 nothing";
        assert!(decode(nothing, &on_disk(nothing).1, 0, true).is_err());
        // the next page can be on its way when somebody deletes the file
        let mut worker = Reader::new(&path).0.start(1 << 30, MOST_TIME).unwrap();
        assert!(worker.draw(&request(0)).unwrap().is_some());
        std::fs::remove_file(&path).unwrap();
        assert_eq!(worker.draw(&request(1)).unwrap().unwrap().page, 1);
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
        assert_eq!(decode(&trap, &path, 0, true).err(), Some(cannot_open()));
        assert_eq!(thumbnail(&path, 64, true).err(), Some(cannot_open()));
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
        let little = Reader::new(&path).0.start(256 << 20, MOST_TIME).unwrap().draw(&request(1));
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
        takes_too_long(&Reader::new(&path).0, &request(0));
    }

    #[test]
    fn the_process_ends_with_the_program() {
        let (_dir, path) = on_disk(&endless());
        ends_with_the_program(&Reader::new(&path).0, &request(0));
    }

    fn packed(data: &mut dyn Read) -> Vec<u8> {
        let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
        std::io::copy(data, &mut encoder).unwrap();
        encoder.finish().unwrap()
    }
}
