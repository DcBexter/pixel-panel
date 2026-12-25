//! Pages of PDF files. A small file can be made to fill the memory or to take years to draw, and the library knows no
//! limits, so that a file is looked at first.
use crate::img::LIMIT;
use crate::lang::tr;
use flate2::bufread::DeflateDecoder;
use hayro::hayro_interpret::font::{Glyph, GlyphRun};
use hayro::hayro_interpret::pattern::Pattern;
use hayro::hayro_interpret::{
    BlendMode, CacheKey, ClipPath, Context, Device, DrawMode, DrawProps, Image, ImageDrawProps, Paint, SoftMask,
    interpret_page,
};
use hayro::hayro_syntax::{Pdf, page::Page};
use hayro::kurbo::{Affine, BezPath, Rect};
use image::RgbaImage;
use rayon::prelude::*;
use std::collections::HashSet;
use std::io::{BufRead, BufReader, Read};
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};

pub fn open(data: &[u8]) -> Result<Pdf, String> {
    if unpacks_to_more_than(LIMIT, data) {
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
        count_steps(sheet, MOST_STEPS)?;
        Ok(hayro::render(sheet, &Default::default(), &Default::default(), &Default::default(), &paper))
    };
    // a mistake of the library costs this page and not the other files of a run
    let drawn = catch_unwind(AssertUnwindSafe(draw)).unwrap_or_else(|_| Err("PDF: panic".into()))?;
    let size = (drawn.width() as u32, drawn.height() as u32);
    let picture = RgbaImage::from_raw(size.0, size.1, drawn.data_as_u8_slice().to_vec()).ok_or("size")?;
    Ok((picture, index, pages.len()))
}

/// Whether a part of the file is larger than this once it is unpacked. Parts that are packed several
/// times count together: a drawing needs no such thing, and a few bytes become a gigabyte there.
// ponytail: knows Flate only. LZW, ASCII85 around it and encrypted files go unnoticed until hayro has a limit itself
fn unpacks_to_more_than(limit: u64, data: &[u8]) -> bool {
    const PIECE: usize = 1 << 20;
    const WORD: &[u8] = b"stream";
    // the beginnings and the ends, which are named "endstream"
    let words = (0..data.len()).into_par_iter().step_by(PIECE).flat_map_iter(|from| {
        let piece = &data[from..(from + PIECE + WORD.len() - 1).min(data.len())];
        piece.windows(WORD.len()).enumerate().filter(|(_, bytes)| *bytes == WORD).map(move |(at, _)| from + at)
    });
    let words: Vec<usize> = words.chain([data.len()]).collect();
    let sizes = words.par_windows(2).filter(|pair| !data[..pair[0]].ends_with(b"end")).map(|pair| {
        // up to where unpacking ends by itself: the next word can be one in the middle of the packed bytes
        let part = &data[pair[0] + WORD.len()..];
        let part = part.strip_prefix(b"\r\n").or(part.strip_prefix(b"\n")).unwrap_or(part);
        // no byte of Flate becomes more than 1032
        let may_be_large = (pair[1] - pair[0]) as u64 > limit / 1032;
        let once = if may_be_large { unpacked_size(part, 1, limit) } else { 0 };
        let more: u64 = (2..8).map(|times| unpacked_size(part, times, limit)).take_while(|&size| size > 0).sum();
        if once > limit { once } else { more }
    });
    sizes.sum::<u64>() > limit
}

/// How long the data is after it was unpacked so many times. Stops soon after the limit.
fn unpacked_size(data: &[u8], times: u32, limit: u64) -> u64 {
    let mut reader = (0..times).fold(Box::new(data) as Box<dyn BufRead>, |packed, _| unpack(packed));
    let mut size = 0;
    while size <= limit {
        let Some(length) = reader.fill_buf().ok().map(<[u8]>::len).filter(|&length| length > 0) else { break };
        reader.consume(length);
        size += length as u64;
    }
    size
}

/// Unpacks like the library, which takes files that are not quite right too.
fn unpack<'a>(mut packed: Box<dyn BufRead + 'a>) -> Box<dyn BufRead + 'a> {
    // A block of zeros that is not packed. Some files refer to what would be before their beginning.
    static ZEROS: [u8; 5 + 0x8000] = {
        let mut block = [0; 5 + 0x8000];
        [block[2], block[3], block[4]] = [0x80, 0xff, 0x7f];
        block
    };
    if let Ok(&[first, second, ..]) = packed.fill_buf()
        && first & 15 == 8
        && u16::from_be_bytes([first, second]).is_multiple_of(31)
    {
        packed.consume(2);
    }
    let mut plain = DeflateDecoder::new(ZEROS.chain(packed));
    let _ = std::io::copy(&mut (&mut plain).take(0x8000), &mut std::io::sink());
    Box::new(BufReader::new(plain))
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
    let mut steps = Steps { left: most, seen: HashSet::new() };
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
}

impl Steps {
    /// There is no other way to stop the library than to unwind.
    fn next(&mut self) {
        self.left = self.left.checked_sub(1).unwrap_or_else(|| resume_unwind(Box::new(TooMany)));
    }

    fn paint<'a>(&mut self, paint: &Paint<'a>, mask: &Option<SoftMask<'a>>) {
        self.next();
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
        self.next();
    }

    fn push_transparency_group(&mut self, _: f32, mask: Option<SoftMask<'a>>, _: BlendMode, _: bool, _: bool) {
        self.next();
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

    fn draw_image(&mut self, _: Image<'a, '_>, props: ImageDrawProps<'a>) {
        self.next();
        self.mask(&props.soft_mask);
    }

    fn pop_clip(&mut self) {}

    fn pop_transparency_group(&mut self) {}
}

#[cfg(test)]
mod tests {
    use super::{count_steps, open, unpacks_to_more_than};
    use crate::img::{all_pages, decode};
    use std::io::Write;
    use std::path::Path;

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

    #[test]
    fn a_small_pdf_cannot_take_all_the_memory() {
        let pack = |data: &[u8]| {
            let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
            encoder.write_all(data).unwrap();
            encoder.finish().unwrap()
        };
        // packed twice is unusual, but no reason to refuse it
        let red = b"1 0 0 rg 0 0 72 72 re f";
        let filters = "/Filter[/FlateDecode/FlateDecode]";
        let file = one_page("", stream(filters, &pack(&pack(red))), Vec::new());
        let drawn = decode(&file, Path::new("x.pdf"), 0, true).unwrap();
        assert_eq!(drawn.frames[0].0[(9, 9)].0, [255, 0, 0, 255]);
        // 9 MB in a few bytes, among them a part that only names itself packed, and a file that is packed once
        let spaces = vec![b' '; 9 << 20];
        let (once, twice) = (stream("", &pack(&spaces)), stream(filters, &pack(&pack(&spaces))));
        for (limit, part, too_much) in [
            (8 << 20, &once, true),
            (10 << 20, &once, false),
            (8 << 20, &twice, true),
            (10 << 20, &twice, false),
            (1 << 20, &stream("", red), false),
        ] {
            assert_eq!(unpacks_to_more_than(limit, &pdf(std::slice::from_ref(part))), too_much, "{limit}");
        }
        // the word in the middle of the packed bytes hides nothing
        let as_it_is = |last: u8, data: &[u8]| {
            let length = data.len() as u16;
            [&[last][..], &length.to_le_bytes(), &(!length).to_le_bytes(), data].concat()
        };
        let inner = [b"\x78\x01", &as_it_is(0, b"stream")[..], &pack(&spaces)[2..]].concat();
        let outer = [b"\x78\x01", &as_it_is(1, &inner)[..]].concat();
        assert!(unpacks_to_more_than(8 << 20, &pdf(&[stream(filters, &outer)])));
        // many of them together
        assert!(unpacks_to_more_than(20 << 20, &pdf(&[twice.clone(), twice.clone(), twice])));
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
