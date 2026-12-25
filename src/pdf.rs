//! Pages of PDF files. A small file can be made to fill the memory or to take years to draw, and the library knows no
//! limits, so that a file is looked at first: all of it before it is opened, and a page before it is drawn.
//
// ponytail: what still goes unnoticed until hayro has limits of its own:
// - parts packed with LZW or RunLength, which need about a megabyte in the file for each two gigabytes, or thirty;
// - parts that are needed to open the file (lists of objects) when they are encrypted, written as letters (ASCIIHex,
//   ASCII85), or packed once and called a picture. On a page all of that is seen;
// - a picture of up to 715 megapixels is let in, and the library needs several bytes for each of them. One packed with
//   JBIG2 can be larger than it says in the file.
use crate::img::LIMIT;
use crate::lang::tr;
use flate2::{Decompress, FlushDecompress, Status};
use hayro::hayro_interpret::font::{Glyph, GlyphRun};
use hayro::hayro_interpret::pattern::Pattern;
use hayro::hayro_interpret::{
    BlendMode, CacheKey, ClipPath, Context, Device, DrawMode, DrawProps, Image, ImageDrawProps, Paint, SoftMask,
    interpret_page,
};
use hayro::hayro_syntax::object::{Array, Dict, MaybeRef, Name, Object, ObjectIdentifier, Stream};
use hayro::hayro_syntax::{Filter, Pdf, page::Page, xref::XRef};
use hayro::kurbo::{Affine, BezPath, Rect};
use image::RgbaImage;
use memchr::memmem;
use rayon::prelude::*;
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, Read, Result as IoResult};
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

pub fn open(data: &[u8]) -> Result<Pdf, String> {
    if hides_too_much(data, LIMIT, &Work::up_to(2 * LIMIT)) {
        return Err(too_large(&format!("{} MB", LIMIT >> 20)));
    }
    Pdf::new(data.to_vec()).map_err(|error| error.to_string())
}

fn too_large(limit: &dyn std::fmt::Display) -> String {
    format!("{} (PDF: > {limit})", tr("The picture would be too large."))
}

/// A page with 200 dots per inch, which is enough to read and to recognize small print. Returns the picture, the page
/// it shows and the number of pages.
pub fn page(pdf: &Pdf, page: usize) -> Result<(RgbaImage, usize, usize), String> {
    use hayro::vello_cpu::color::palette::css::WHITE;
    let pages = pdf.pages();
    let index = page.min(pages.len().saturating_sub(1));
    let sheet = pages.get(index).ok_or("PDF: 0")?;
    let (width, height) = sheet.render_dimensions();
    // a plan can be metres wide
    let scale = (200.0 / 72.0_f32).min(8192.0 / width.max(height));
    if !(width * scale >= 1.0 && height * scale >= 1.0) {
        return Err(format!("PDF: {width} x {height}"));
    }
    let paper = hayro::PixmapSettings { x_scale: scale, y_scale: scale, bg_color: WHITE };
    let draw = || -> Result<_, String> {
        if takes_too_much(sheet, LIMIT, &Work::up_to(2 * LIMIT)) {
            return Err(too_large(&format!("{} MB", LIMIT >> 20)));
        }
        count_steps(sheet, MOST_STEPS)?;
        Ok(hayro::render(sheet, &Default::default(), &Default::default(), &Default::default(), &paper))
    };
    // a mistake of the library costs this page and not the other files of a run
    let drawn = catch_unwind(AssertUnwindSafe(draw)).unwrap_or_else(|_| Err("PDF: panic".into()))?;
    let size = (drawn.width() as u32, drawn.height() as u32);
    let picture = RgbaImage::from_raw(size.0, size.1, drawn.data_as_u8_slice().to_vec()).ok_or("size")?;
    Ok((picture, index, pages.len()))
}

/// How much was unpacked to look at a file, so that looking does not take long itself.
struct Work {
    left: AtomicU64,
}

impl Work {
    fn up_to(bytes: u64) -> Self {
        Self { left: bytes.into() }
    }

    fn take(&self, bytes: u64) {
        let _ = self.left.try_update(Relaxed, Relaxed, |left| Some(left.saturating_sub(bytes)));
    }

    fn is_over(&self) -> bool {
        self.left.load(Relaxed) == 0
    }
}

/// More than any page has besides its pictures: the drawing itself, fonts, forms. A drawing is unpacked as a whole.
fn most_without_pictures(limit: u64) -> u64 {
    limit / 4
}

/// The most times a part may be packed. Data that is not packed ends long before that when it is unpacked.
const MOST_TIMES: usize = 32;

/// Whether the file has parts that become too large once they are unpacked. All of them are looked at, because opening
/// a file unpacks some, and which ones is only known then. Those that are packed several times count together: a drawing
/// needs no such thing, and a few bytes become a gigabyte there. Pictures that are packed once are left to
/// `takes_too_much`, as a book of scans has gigabytes of them.
fn hides_too_much(data: &[u8], limit: u64, work: &Work) -> bool {
    const WORD: &[u8] = b"stream";
    // the beginnings and the ends, which are named "endstream"
    let words: Vec<usize> = std::iter::once(0).chain(memmem::find_iter(data, WORD)).chain([data.len()]).collect();
    let sizes = words.par_windows(3).map(|places| {
        let &[before, at, next] = places else { return 0 };
        // up to where unpacking ends by itself: the next word can be one in the middle of the packed bytes
        let Some(part) = data.get(at + WORD.len()..).and_then(after_line_end) else { return 0 };
        if data[..at].ends_with(b"end") || work.is_over() {
            return 0;
        }
        let most = most_without_pictures(limit);
        // no byte of Flate becomes more than 1032
        if (next - at) as u64 > most / 1032
            && memmem::find(&data[before..at], b"/Width").is_none()
            && unpacked_size(part, 1, most, work) > most
        {
            return u64::MAX;
        }
        let sizes = (2..=MOST_TIMES).map(|times| unpacked_size(part, times, limit, work));
        let (count, size) =
            sizes.take_while(|&size| size > 0).fold((1, 0), |(count, sum), size| (count + 1, sum + size));
        if count == MOST_TIMES { u64::MAX } else { size }
    });
    sizes.reduce(|| 0, u64::saturating_add) > limit || work.is_over()
}

/// What stands behind the line with the word "stream", which the library reads generously.
fn after_line_end(data: &[u8]) -> Option<&[u8]> {
    let line = &data[data.iter().take_while(|byte| matches!(byte, b' ' | b'\t')).count()..];
    line.strip_prefix(b"\n").or(line.strip_prefix(b"\r\n")).or(line.strip_prefix(b"\r"))
}

/// Whether the page needs more memory than there should be for one: `limit` for a picture, less for all the rest.
fn takes_too_much(sheet: &Page, limit: u64, work: &Work) -> bool {
    let (page, xref) = (sheet.raw(), sheet.xref());
    let list =
        |key: &str| page.get::<Array>(key).into_iter().flat_map(|list| list.iter::<Object>().collect::<Vec<_>>());
    let mut contents: Vec<Stream> = page.get::<Stream>("Contents").into_iter().collect();
    contents.extend(list("Contents").filter_map(Object::into_stream));
    let mut roots: Vec<Object> = list("Annots").filter_map(|note| note.into_dict()?.get("AP")).collect();
    // what a page does not have itself comes from the lists it is in
    let above = std::iter::successors(Some(page.clone()), |list| list.get::<Dict>("Parent")).take(50);
    roots.extend(above.filter_map(|list| list.get::<Object>("Resources")));
    let (pictures, others): (Vec<_>, Vec<_>) = streams_in(roots, xref).into_iter().partition(is_picture);
    if pictures.iter().any(|picture| is_too_large(picture, limit, work)) {
        return true;
    }

    // usually this tells enough, without unpacking anything
    let most = most_without_pictures(limit);
    // the drawing can name one part a thousand times, and an encrypted one is no quick read
    let mut known = HashMap::new();
    let sizes = contents.iter().chain(&others).map(|part| *known.entry(part.obj_id()).or_insert_with(|| at_most(part)));
    if sizes.fold(0, u64::saturating_add) <= most / DEEPEST {
        return false;
    }
    let mut sizes = HashMap::new();
    let mut sum = 0_u64;
    // the parts of the drawing are put together, also when they are one and the same
    for stream in contents.iter().chain(&others) {
        let size = *sizes.entry(stream.obj_id()).or_insert_with(|| {
            let size = size_of(stream, most, work);
            // unpacked again each time it shows itself
            if size > most / DEEPEST && shows_itself(stream, xref) { size.saturating_mul(DEEPEST) } else { size }
        });
        sum = sum.saturating_add(size);
        if sum > most {
            return true;
        }
    }
    work.is_over()
}

/// Without unpacking anything: no byte of Flate becomes more than 1032.
fn at_most(stream: &Stream) -> u64 {
    let packed = stream.filters().iter().filter(|filter| **filter == Filter::FlateDecode).count();
    (stream.raw_data().len() as u64).saturating_mul(1032_u64.saturating_pow(packed as u32))
}

/// Whether a picture takes more than this, packed as it is or with three bytes for a pixel. Each kind of picture tells
/// its size in its own way.
fn is_too_large(picture: &Stream, limit: u64, work: &Work) -> bool {
    if at_most(picture) > limit && size_of(picture, limit, work) > limit {
        return true;
    }
    let dict = picture.dict();
    let number = |dict: &Dict, key: &str, short: &str| dict.get::<u32>(key).or(dict.get(short)).unwrap_or(0);
    let mut size = (number(dict, "Width", "W"), number(dict, "Height", "H"));
    for key in ["DecodeParms", "DP"] {
        let list = dict.get::<Array>(key).into_iter().flat_map(|list| list.iter::<Object>().collect::<Vec<_>>());
        for facts in list.filter_map(Object::into_dict).chain(dict.get::<Dict>(key)) {
            // of a fax
            size = (size.0.max(number(&facts, "Columns", "")), size.1.max(number(&facts, "Rows", "")));
        }
    }
    let mut sizes = vec![size];
    match picture.filters().last() {
        Some(Filter::DctDecode) => sizes.extend(crate::img::size_of_jpeg(&beginning_of(picture, work))),
        Some(Filter::JpxDecode) => {
            let start = beginning_of(picture, work);
            // the mark of the beginning, then after four bytes: right, bottom, left, top
            let number = |at: usize| Some(u32::from_be_bytes(*start.get(at..)?.first_chunk()?));
            sizes.extend(memmem::find_iter(&start, b"\xff\x4f\xff\x51").filter_map(|at| {
                let side = |end, start| Some(number(at + end)?.saturating_sub(number(at + start)?));
                Some((side(8, 16)?, side(12, 20)?))
            }));
        }
        _ => {}
    }
    sizes.into_iter().any(|(width, height)| (width as u64 * height as u64).saturating_mul(3) > limit)
}

/// How many forms the library draws inside each other.
const DEEPEST: u64 = 50;

fn is_picture(stream: &Stream) -> bool {
    stream.dict().get::<Name>("Subtype").is_some_and(|kind| *kind == *b"Image")
}

fn shows_itself<'a>(stream: &Stream<'a>, xref: &'a XRef) -> bool {
    streams_in(vec![Object::Dict(stream.dict().clone())], xref).iter().any(|inside| inside.obj_id() == stream.obj_id())
}

/// The streams that these objects lead to, each once.
fn streams_in<'a>(objects: Vec<Object<'a>>, xref: &'a XRef) -> Vec<Stream<'a>> {
    // these lead back to the whole file, or to parts that are never drawn
    const ELSEWHERE: [&[u8]; 7] = [b"Parent", b"PieceInfo", b"Metadata", b"OPI", b"Alternates", b"EF", b"FS"];
    let (mut seen, mut found) = (HashSet::<ObjectIdentifier>::new(), Vec::new());
    // with how many lists each of them is in; reading one goes through all inside it, so that this has an end
    let mut open: Vec<(Object, u32)> = objects.into_iter().map(|object| (object, 0)).collect();
    while let Some((object, depth)) = open.pop() {
        let mut add = |inside: MaybeRef<Object<'a>>| match inside {
            MaybeRef::Ref(reference) => {
                let id = reference.into();
                if seen.insert(id) {
                    open.extend(xref.get::<Object>(id).map(|object| (object, 0)));
                }
            }
            MaybeRef::NotRef(object) if depth < 50 => open.push((object, depth + 1)),
            MaybeRef::NotRef(_) => {}
        };
        let dict = match &object {
            Object::Array(list) => {
                list.raw_iter().for_each(&mut add);
                continue;
            }
            Object::Stream(stream) => stream.dict(),
            Object::Dict(dict) => dict,
            _ => continue,
        };
        let is_page = |kind: Name| [&b"Page"[..], b"Pages", b"Catalog"].contains(&&*kind);
        if !dict.get::<Name>("Type").is_some_and(is_page) {
            dict.entries().filter(|(key, _)| !ELSEWHERE.contains(&&**key)).for_each(|(_, inside)| add(inside));
        }
        if let Object::Stream(stream) = object {
            found.push(stream);
        }
    }
    found
}

/// How long the stream is unpacked, with all the steps to it.
fn size_of(stream: &Stream, limit: u64, work: &Work) -> u64 {
    let (data, times) = without_letters(stream);
    if times > MOST_TIMES {
        return u64::MAX;
    }
    (1..=times).fold(data.len() as u64, |sum, times| sum.saturating_add(unpacked_size(&data, times, limit, work)))
}

/// What a picture that is packed in its own way says about itself: enough of it for the longest notes of a camera.
fn beginning_of(picture: &Stream, work: &Work) -> Vec<u8> {
    let (data, times) = without_letters(picture);
    let mut start = Vec::new();
    let _ = unpack(&data, times.min(MOST_TIMES), work).take(8 << 20).read_to_end(&mut start);
    start
}

/// The data of a stream, and how many times it is packed with Flate from there on.
fn without_letters<'a>(stream: &Stream<'a>) -> (Cow<'a, [u8]>, usize) {
    let mut data = stream.raw_data();
    let filters = stream.filters();
    let mut filters = filters.iter().skip_while(|filter| **filter == Filter::Crypt).peekable();
    while let Some(letters) = filters.next_if(|filter| matches!(filter, Filter::AsciiHexDecode | Filter::Ascii85Decode))
    {
        data = Cow::Owned(from_letters(&data, *letters == Filter::AsciiHexDecode));
    }
    (data, filters.take_while(|filter| **filter == Filter::FlateDecode).count())
}

/// Bytes that were written as letters: two digits for each, or five for each four. Ends where the library does.
fn from_letters(text: &[u8], hex: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    let mut group = Vec::with_capacity(5);
    let (base, digits, last) = if hex { (16_u32, 2, 0) } else { (85, 5, 84) };
    let mut write = |group: &mut Vec<u32>| {
        // at the end as if the last digits were there
        let ready = if hex { group.len().min(1) } else { group.len().saturating_sub(1) };
        group.resize(digits, last);
        let value = group.iter().fold(0_u32, |value, digit| value.wrapping_mul(base).wrapping_add(*digit));
        out.extend(&(if hex { value << 24 } else { value }).to_be_bytes()[..ready]);
        group.clear();
    };
    for &letter in text {
        match letter {
            b'!'..=b'u' if !hex => group.push((letter - b'!') as u32),
            // four zeros
            b'z' if !hex => {
                write(&mut group);
                group.extend([0; 5]);
            }
            0 | b'\t' | b'\n' | 12 | b'\r' | b' ' => {}
            _ => match (letter as char).to_digit(16).filter(|_| hex) {
                Some(digit) => group.push(digit),
                None => break,
            },
        }
        if group.len() == digits {
            write(&mut group);
        }
    }
    write(&mut group);
    out
}

/// How long the data is after it was unpacked so many times. Stops soon after the limit.
fn unpacked_size(data: &[u8], times: usize, limit: u64, work: &Work) -> u64 {
    let mut reader = unpack(data, times, work);
    let mut size = 0;
    while size <= limit {
        let Some(length) = reader.fill_buf().ok().map(<[u8]>::len).filter(|&length| length > 0) else { break };
        reader.consume(length);
        size += length as u64;
    }
    size
}

fn unpack<'a>(data: &'a [u8], times: usize, work: &'a Work) -> Box<dyn BufRead + 'a> {
    (0..times).fold(Box::new(data), |packed, _| Box::new(Flate::new(packed, work)))
}

/// Unpacks like the library, which takes files that are not quite right too.
struct Flate<'a> {
    packed: Box<dyn BufRead + 'a>,
    inflate: Decompress,
    work: &'a Work,
    plain: Vec<u8>,
    /// the part of `plain` that was not read yet
    ready: std::ops::Range<usize>,
    done: bool,
}

impl<'a> Flate<'a> {
    fn new(mut packed: Box<dyn BufRead + 'a>, work: &'a Work) -> Self {
        if let Ok(&[first, second, ..]) = packed.fill_buf()
            && first & 15 == 8
            && second & 32 == 0
            && u16::from_be_bytes([first, second]).is_multiple_of(31)
        {
            packed.consume(2);
        }
        let mut inflate = Decompress::new(false);
        // some files refer to what would be before their beginning, and that counts as zeros
        let _ = inflate.set_dictionary(&[0; 0x8000]);
        // about what this has taken by now
        work.take(2048);
        Self { packed, inflate, work, plain: vec![0; 0x4000], ready: 0..0, done: false }
    }
}

impl BufRead for Flate<'_> {
    fn fill_buf(&mut self) -> IoResult<&[u8]> {
        while self.ready.is_empty() && !self.done {
            let before = (self.inflate.total_in(), self.inflate.total_out());
            let status = self.inflate.decompress(self.packed.fill_buf()?, &mut self.plain, FlushDecompress::None);
            let read = (self.inflate.total_in() - before.0) as usize;
            let made = (self.inflate.total_out() - before.1) as usize;
            self.packed.consume(read);
            self.work.take((read + made) as u64);
            self.ready = 0..made;
            self.done = !matches!(status, Ok(Status::Ok)) || read + made == 0 || self.work.is_over();
        }
        Ok(&self.plain[self.ready.clone()])
    }

    fn consume(&mut self, amount: usize) {
        self.ready.start = (self.ready.start + amount).min(self.ready.end);
    }
}

impl Read for Flate<'_> {
    fn read(&mut self, out: &mut [u8]) -> IoResult<usize> {
        let count = self.fill_buf()?.read(out)?;
        self.consume(count);
        Ok(count)
    }
}

/// A map of a city has some hundred thousand.
const MOST_STEPS: u32 = 5_000_000;

/// Goes through the page without drawing it. An error when it has more steps than anybody would wait for: a form that
/// shows another one twice, and so on, makes a billion of them out of thirty lines.
fn count_steps(sheet: &Page, most: u32) -> Result<(), String> {
    let (width, height) = sheet.render_dimensions();
    let area = Rect::new(0.0, 0.0, width as f64, height as f64);
    let transform = Affine::new(sheet.initial_transform(true).as_coeffs());
    let mut context = Context::new(transform, area, &Default::default(), sheet.xref(), Default::default());
    let mut steps = Steps { left: most, seen: HashSet::new(), work: Work::up_to(2 * LIMIT) };
    let count = || interpret_page(sheet, &mut context, &mut steps);
    catch_unwind(AssertUnwindSafe(count)).or_else(|reason| match reason.downcast::<TooMany>() {
        Ok(_) => Err(too_large(&most)),
        Err(reason) => resume_unwind(reason),
    })
}

struct TooMany;

struct Steps {
    left: u32,
    /// patterns, masks and letters, each of which is drawn once and then used again
    seen: HashSet<u128>,
    work: Work,
}

impl Steps {
    /// There is no other way to stop the library than to unwind.
    fn take(&mut self, steps: u32) {
        self.left = self.left.checked_sub(steps).unwrap_or_else(|| resume_unwind(Box::new(TooMany)));
    }

    fn paint<'a>(&mut self, paint: &Paint<'a>, mask: &Option<SoftMask<'a>>) {
        self.take(1);
        if let Paint::Pattern(pattern) = paint
            && let Pattern::Tiling(tiles) = &**pattern
            && self.seen.insert(tiles.cache_key())
        {
            tiles.interpret(self, Affine::IDENTITY);
        }
        self.mask(mask);
    }

    fn mask(&mut self, mask: &Option<SoftMask>) {
        if let Some(mask) = mask.as_ref().filter(|mask| self.seen.insert(mask.cache_key())) {
            mask.interpret(self);
        }
    }
}

impl<'a> Device<'a> for Steps {
    fn draw_path(&mut self, _: &BezPath, props: DrawProps<'a>, _: &DrawMode) {
        self.paint(&props.paint, &props.soft_mask);
    }

    fn push_clip_path(&mut self, _: &ClipPath) {
        // each form begins with one, and reading a form takes longer than a line
        self.take(4);
    }

    fn push_transparency_group(&mut self, _: f32, mask: Option<SoftMask<'a>>, _: BlendMode, _: bool, _: bool) {
        self.take(1);
        self.mask(&mask);
    }

    fn draw_glyph_run(&mut self, run: &GlyphRun<'_, 'a>, props: DrawProps<'a>, _: &DrawMode) {
        self.paint(&props.paint, &props.soft_mask);
        for letter in run.glyphs() {
            if let Glyph::Type3(drawing) = &**letter
                && self.seen.insert(drawing.cache_key())
            {
                drawing.interpret(self, Affine::IDENTITY, Affine::IDENTITY, &props.paint);
            }
        }
    }

    fn draw_image(&mut self, image: Image<'a, '_>, props: ImageDrawProps<'a>) {
        let picture = match &image {
            Image::Stencil(picture) => picture.stream(),
            Image::Raster(picture) => picture.stream(),
        };
        // one that stands in the drawing itself; the others have been seen by now
        let is_inside = picture.obj_id() == ObjectIdentifier::new(0, 0);
        self.take(if is_inside && is_too_large(picture, LIMIT, &self.work) { u32::MAX } else { 1 });
        self.mask(&props.soft_mask);
    }

    fn pop_clip(&mut self) {}

    fn pop_transparency_group(&mut self) {}
}

#[cfg(test)]
mod tests {
    use super::{Work, count_steps, from_letters, hides_too_much, open, takes_too_much};
    use crate::img::{self, all_pages, decode};
    use image::RgbaImage;
    use std::io::Write;
    use std::path::Path;
    use std::sync::Arc;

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

    /// One page with this content and these further objects, from number 5 on.
    fn one_page(resources: &str, content: Vec<u8>, more: Vec<Vec<u8>>) -> Vec<u8> {
        let start = vec![
            b"<</Type/Catalog/Pages 2 0 R>>".to_vec(),
            b"<</Type/Pages/Kids[3 0 R]/Count 1>>".into(),
            format!("<</Type/Page/Parent 2 0 R/MediaBox[0 0 72 72]/Contents 4 0 R/Resources<<{resources}>>>>").into(),
            content,
        ];
        pdf(&[start, more].concat())
    }

    fn pack(data: &[u8]) -> Vec<u8> {
        let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
        encoder.write_all(data).unwrap();
        encoder.finish().unwrap()
    }

    fn flate(times: usize) -> String {
        format!("/Filter[{}]", "/FlateDecode".repeat(times))
    }

    const MB: u64 = 1 << 20;

    fn is_refused(limit: u64, file: &[u8]) -> bool {
        let work = || Work::up_to(100 * limit);
        hides_too_much(file, limit, &work()) || takes_too_much(&open(file).unwrap().pages()[0], limit, &work())
    }

    #[test]
    fn a_small_pdf_cannot_take_all_the_memory() {
        // packed twice is unusual, but no reason to refuse it
        let red = b"1 0 0 rg 0 0 72 72 re f";
        let file = one_page("", stream(&flate(2), &pack(&pack(red))), Vec::new());
        assert_eq!(decode(&file, Path::new("x.pdf"), 0, true).unwrap().frames[0].0[(9, 9)].0, [255, 0, 0, 255]);
        assert!(!is_refused(MB, &file));
        // 9 MB in a few bytes
        let spaces = vec![b' '; 9 << 20];
        let twice = stream(&flate(2), &pack(&pack(&spaces)));
        assert!(is_refused(8 * MB, &one_page("", twice.clone(), Vec::new())));
        assert!(!is_refused(40 * MB, &one_page("", twice.clone(), Vec::new())));
        // the library takes the end of the line in many ways
        let word = twice.windows(7).position(|bytes| bytes == b"stream\n").unwrap() + 6;
        for end in [" \n", "\t \r\n", "\r"] {
            let part = [&twice[..word], end.as_bytes(), &twice[word + 1..]].concat();
            assert!(hides_too_much(&one_page("", part, Vec::new()), 8 * MB, &Work::up_to(99 * MB)), "{end:?}");
        }
        // the word in the middle of the packed bytes hides nothing
        let as_it_is = |last: u8, data: &[u8]| {
            let length = data.len() as u16;
            [&[last][..], &length.to_le_bytes(), &(!length).to_le_bytes(), data].concat()
        };
        let inner = [b"\x78\x01", &as_it_is(0, b"stream")[..], &pack(&spaces)[2..]].concat();
        let outer = [b"\x78\x01", &as_it_is(1, &inner)[..]].concat();
        assert!(hides_too_much(&pdf(&[stream(&flate(2), &outer)]), 8 * MB, &Work::up_to(99 * MB)));
        // packed again and again
        for times in [9, 40] {
            let packed = (0..times).fold(spaces.clone(), |data, _| pack(&data));
            assert!(is_refused(8 * MB, &one_page("", stream(&flate(times), &packed), Vec::new())), "{times}");
        }
    }

    #[test]
    fn a_page_is_measured_as_a_whole() {
        let spaces = pack(&vec![b' '; 3 << 20]);
        let part = || stream(&flate(1), &spaces);
        // the drawing may be a quarter of the limit
        assert!(!is_refused(13 * MB, &one_page("", part(), Vec::new())));
        assert!(is_refused(11 * MB, &one_page("", part(), Vec::new())));
        // the same part several times, and several parts
        for (contents, count) in [("4 0 R 4 0 R 4 0 R", 1), ("4 0 R 5 0 R 6 0 R", 3)] {
            let page = format!("<</Type/Page/Parent 2 0 R/MediaBox[0 0 72 72]/Contents[{contents}]>>");
            let mut parts = vec![b"<</Type/Catalog/Pages 2 0 R>>".to_vec()];
            parts.extend([b"<</Type/Pages/Kids[3 0 R]/Count 1>>".to_vec(), page.into()]);
            parts.extend((0..count).map(|_| part()));
            let file = pdf(&parts);
            assert!(is_refused(35 * MB, &file) && !is_refused(37 * MB, &file), "{contents}");
        }
        // written as letters, as old files have it
        let letters: String = spaces.iter().map(|byte| format!("{byte:02x} ")).collect();
        let hex = stream("/Filter[/ASCIIHexDecode/FlateDecode]", format!("{letters}>").as_bytes());
        assert!(is_refused(11 * MB, &one_page("", hex.clone(), Vec::new())));
        assert!(!is_refused(13 * MB, &one_page("", hex, Vec::new())));
        assert_eq!(from_letters(b"87cURD]i,\"Ebo80~>", false), b"Hello World!");
        assert_eq!(from_letters(b"87cURDZz!!~", false), b"Hello\0\0\0\0\0");
        assert_eq!(from_letters(b"4 1 42c>41", true), b"AB\xc0");
        // a form that shows itself is unpacked again each time, up to 50 times
        let form = |next: u32| {
            let facts = "/Type/XObject/Subtype/Form/BBox[0 0 72 72]/Resources<</XObject<</X";
            let content = [b"/X Do ".to_vec(), vec![b' '; 1 << 20]].concat();
            stream(&format!("{facts} {next} 0 R>>>>{}", flate(1)), &pack(&content))
        };
        let shown = |next| one_page("/XObject<</X 5 0 R>>", stream("", b"/X Do"), vec![form(next), form(5)]);
        assert!(is_refused(99 * MB, &shown(5)) && is_refused(99 * MB, &shown(6)));
        assert!(!is_refused(99 * MB, &shown(9)));
        // a picture may be as large as the limit
        let picture = "/Type/XObject/Subtype/Image/Width 9/Height 9/ColorSpace/DeviceGray/BitsPerComponent 8";
        let picture = vec![stream(&format!("{picture}{}", flate(1)), &spaces)];
        let file = one_page("/XObject<</X 5 0 R>>", stream("", b"/X Do"), picture);
        assert!(!is_refused(4 * MB, &file) && is_refused(2 * MB, &file));
    }

    #[test]
    fn a_picture_tells_its_size_in_many_ways() {
        let picture = |facts: &str, data: &[u8]| {
            let facts = format!("/Type/XObject/Subtype/Image/ColorSpace/DeviceRGB/BitsPerComponent 8{facts}");
            one_page("/XObject<</X 5 0 R>>", stream("", b"72 0 0 72 0 0 cm /X Do"), vec![stream(&facts, data)])
        };
        let image = Arc::new(RgbaImage::new(1000, 700));
        let mut jpeg = img::encode(&[(image, 0)], "jpg", &Default::default(), None).unwrap();
        // the size stands behind the mark of the frame: length, bits, height, width
        let frame = jpeg.windows(2).position(|mark| mark == [0xff, 0xc0]).unwrap();
        jpeg[frame + 5..][..4].copy_from_slice(&[0xff, 0, 0xff, 0]);
        let jpx = [&b"\xff\x4f\xff\x51\0\x2f\0\0"[..], &60_000_u32.to_be_bytes().repeat(2), &[0; 8]].concat();
        for (facts, data) in [
            ("/Width 60000/Height 60000", &b""[..]),
            ("/Width 9/Height 60000/DecodeParms[null<</Columns 60000>>]/Filter/CCITTFaxDecode", b""),
            ("/Width 9/Height 9/Filter/DCTDecode", &jpeg),
            ("/Width 9/Height 9/Filter[/FlateDecode/DCTDecode]", &pack(&jpeg)),
            ("/Width 9/Height 9/Filter/JPXDecode", &jpx),
        ] {
            assert!(is_refused(crate::img::LIMIT, &picture(facts, data)), "{facts}");
        }
        // A0 with 600 dots per inch
        assert!(!is_refused(crate::img::LIMIT, &picture("/Width 19866/Height 28087", b"")));
        // and one that stands in the drawing
        let inside = [b"BI /W 9 /H 9 /BPC 8 /CS /RGB /F /DCT ID ", &jpeg[..], b" EI"].concat();
        let file = open(&one_page("", stream("", &inside), Vec::new())).unwrap();
        assert!(count_steps(&file.pages()[0], 10_000).is_err());
    }

    #[test]
    fn looking_at_a_file_has_an_end() {
        // each word is the beginning of a part that goes on to the end of the file, and is right all the way
        let block = |length: u16| [&[0][..], &length.to_le_bytes(), &(!length).to_le_bytes()].concat();
        let words = [&block(12)[..], &block(7), b"stream\n"].concat().repeat(20_000);
        let work = Work::up_to(500 * MB);
        assert!(hides_too_much(&words, 1 << 50, &work) && work.is_over());
        // many usual parts need little of it
        let usual = |number| stream(&flate(1), &pack(format!("0 0 {number} 9 re f ").repeat(9).as_bytes()));
        let many = pdf(&(0..3000).map(usual).collect::<Vec<_>>());
        assert!(!hides_too_much(&many, 500 * MB, &Work::up_to(100 * MB)));
        // lists in lists, each of which is read again for the one around it
        let deep = [b"<</X".to_vec(), vec![b'['; 100_000], vec![b']'; 100_000], b">>".into()].concat();
        assert!(!is_refused(MB, &one_page("/Properties 5 0 R", stream("", b""), vec![deep])));
    }

    #[test]
    fn a_small_pdf_cannot_take_years() {
        // each shows the next one twice
        let forms = |count: usize| -> Vec<Vec<u8>> {
            let form = |index| {
                let facts = "/Type/XObject/Subtype/Form/BBox[0 0 72 72]";
                let next = format!("{facts}/Resources<</XObject<</X {} 0 R>>>>", index + 6);
                if index < count { stream(&next, b"/X Do /X Do") } else { stream(facts, b"0 0 9 9 re f") }
            };
            (0..=count).map(form).collect()
        };
        let show = |count| {
            let file = open(&one_page("/XObject<</X 5 0 R>>", stream("", b"/X Do"), forms(count))).unwrap();
            count_steps(&file.pages()[0], 10_000)
        };
        assert_eq!([show(6), show(40)], [Ok(()), Err("The picture would be too large. (PDF: > 10000)".into())]);
    }
}
