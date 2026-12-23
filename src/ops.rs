//! Everything that changes a picture.
use crate::lang::mark;
use ab_glyph::{Font, FontArc, Glyph, PxScale, ScaleFont, point};
use fast_image_resize as fir;
use image::{Rgba, RgbaImage, imageops};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// left, top, width, height in pixels
pub type Rect = [u32; 4];

#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Colors {
    #[serde(alias = "bright")]
    pub brightness: i32,
    pub contrast: i32,
    pub gamma: f32,
    #[serde(alias = "sat")]
    pub saturation: i32,
    #[serde(alias = "rgb")]
    pub channels: [i32; 3],
}

impl Colors {
    pub const NONE: Self = Self { brightness: 0, contrast: 0, gamma: 1.0, saturation: 0, channels: [0; 3] };
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Filter {
    Nearest,
    Hermite,
    Triangle,
    Mitchell,
    Bell,
    BSpline,
    Lanczos,
}

pub const FILTERS: &[(Filter, &str)] = &[
    (Filter::Nearest, mark("Nearest pixel (no smoothing)")),
    (Filter::Hermite, mark("Hermite (fastest)")),
    (Filter::Triangle, "Triangle"),
    (Filter::Mitchell, "Mitchell"),
    (Filter::Bell, "Bell"),
    (Filter::BSpline, "B-Spline"),
    (Filter::Lanczos, mark("Lanczos (best)")),
];

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Side {
    Both,
    Long,
    Short,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Resize {
    /// pixels or percent; 0 follows from the other one
    #[serde(alias = "w")]
    pub width: f32,
    #[serde(alias = "h")]
    pub height: f32,
    pub percent: bool,
    /// Long and Short take `w` as the length of that side
    pub side: Side,
    #[serde(alias = "keep")]
    pub keep_ratio: bool,
    pub no_larger: bool,
    pub filter: Filter,
    pub sharpen: bool,
}

impl Default for Resize {
    fn default() -> Self {
        let filter = Filter::Lanczos;
        Self {
            width: 1920.0,
            height: 0.0,
            percent: false,
            side: Side::Both,
            keep_ratio: true,
            no_larger: false,
            filter,
            sharpen: false,
        }
    }
}

impl Resize {
    pub fn target(&self, w: u32, h: u32) -> (u32, u32) {
        let (fw, fh) = (w as f32, h as f32);
        let (kw, kh) = self.factors(fw, fh);
        if self.no_larger && (kw > 1.0 || kh > 1.0) {
            return (w, h);
        }
        let px = |s: f32, k: f32| ((s * k).round() as u32).clamp(1, 60_000);
        (px(fw, kw), px(fh, kh))
    }

    /// The factors for width and height, from the size of the picture.
    fn factors(&self, fw: f32, fh: f32) -> (f32, f32) {
        match self.side {
            Side::Long => {
                let k = self.width / fw.max(fh);
                (k, k)
            }
            Side::Short => {
                let k = self.width / fw.min(fh);
                (k, k)
            }
            Side::Both => {
                let (kw, kh) = if self.percent {
                    (self.width / 100.0, self.height / 100.0)
                } else {
                    (self.width / fw, self.height / fh)
                };
                self.fit(kw, kh)
            }
        }
    }

    /// Both sides are free: a zero one follows from the other, and the proportions may be kept.
    fn fit(&self, kw: f32, kh: f32) -> (f32, f32) {
        match (kw > 0.0, kh > 0.0) {
            (false, false) => (1.0, 1.0),
            (true, false) => (kw, if self.keep_ratio { kw } else { 1.0 }),
            (false, true) => (if self.keep_ratio { kh } else { 1.0 }, kh),
            // both given and the proportions kept: it fits into them
            _ if self.keep_ratio => (kw.min(kh), kw.min(kh)),
            _ => (kw, kh),
        }
    }
}

/// 0 top left, 1 top right, 2 bottom left, 3 bottom right, 4 middle
pub type Corner = u8;

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Text {
    pub text: String,
    pub size: f32,
    pub color: [u8; 4],
    #[serde(alias = "back")]
    pub background: Option<[u8; 4]>,
    pub corner: Corner,
    #[serde(alias = "at")]
    pub offset: [i32; 2],
    /// a font file; empty uses the one of the program
    pub font: PathBuf,
}

impl Default for Text {
    fn default() -> Self {
        Self {
            text: String::new(),
            size: 48.0,
            color: [255; 4],
            background: None,
            corner: 0,
            offset: [20, 20],
            font: PathBuf::new(),
        }
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum Op {
    Colors(Colors),
    Gray,
    /// all channels or one of them
    Negative(Option<u8>),
    /// which channel goes to red, green and blue
    Swap([u8; 3]),
    /// one channel as grey; 3 is the transparency
    Channel(u8),
    Depth {
        colors: u16,
        dither: bool,
        gray: bool,
    },
    Auto,
    Effect(Effect, i32),
    Plugin(String, i32),
    Right,
    Left,
    Half,
    FlipH,
    FlipV,
    Turn {
        degrees: f32,
        back: [u8; 4],
    },
    Resize(Resize),
    Crop(Rect),
    /// width, height, moved by x and y from a corner
    CropAt {
        size: [u32; 2],
        at: [i32; 2],
        corner: Corner,
    },
    Trim(u8),
    /// left, top, right, bottom; less than 0 cuts off
    Canvas {
        add: [i32; 4],
        back: [u8; 4],
    },
    /// from the outside to the inside: width and colour
    Frame(Vec<(u32, [u8; 4])>),
    Text(Text),
    Overlay {
        file: PathBuf,
        corner: Corner,
        at: [i32; 2],
        percent: u8,
    },
    Replace {
        from: [u8; 3],
        to: [u8; 3],
        near: u8,
    },
    Fill([u8; 4]),
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Effect {
    Sharpen,
    Blur,
    Emboss,
    OilPaint,
    Edges,
    Median,
    Explosion,
    Pixelize,
    Sepia,
    RainDrops,
    Button3d,
    RedEye,
}

/// name, smallest, largest and usual strength; without a range it has none to choose
pub const EFFECTS: &[(Effect, &str, i32, i32, i32)] = &[
    (Effect::Sharpen, mark("Sharpen"), 1, 99, 20),
    (Effect::Blur, mark("Blur"), 1, 99, 33),
    (Effect::Emboss, mark("Emboss"), -255, 255, 60),
    (Effect::OilPaint, mark("Oil paint"), 0, 255, 50),
    (Effect::Edges, mark("Edge detection"), 0, 5, 1),
    (Effect::Median, mark("Median filter (removes noise)"), 3, 9, 3),
    (Effect::Explosion, mark("Explosion"), 1, 99, 3),
    (Effect::Pixelize, mark("Pixelize"), 2, 50, 5),
    (Effect::Sepia, mark("Sepia"), 1, 1, 1),
    (Effect::RainDrops, mark("Rain drops"), 40, 40, 40),
    (Effect::Button3d, mark("3D button"), 1, 99, 15),
];

impl Op {
    /// Whether the size stays, so that it can work on the selection alone.
    pub fn in_place(&self) -> bool {
        use Op::*;
        !matches!(
            self,
            Right
                | Left
                | Half
                | Turn { .. }
                | Resize(_)
                | Crop(_)
                | CropAt { .. }
                | Trim(_)
                | Canvas { .. }
                | Frame(_)
        )
    }

    /// The same for a copy `k` times as large; used for previews.
    pub fn scaled(&self, k: f32) -> Op {
        let px = |n: i32| (n as f32 * k).round() as i32;
        let mut op = self.clone();
        match &mut op {
            Op::Effect(
                Effect::Median | Effect::Explosion | Effect::Pixelize | Effect::RainDrops | Effect::Button3d,
                n,
            ) => {
                *n = px(*n).max(1);
            }
            Op::Canvas { add, .. } => *add = add.map(px),
            Op::Frame(rings) => rings.iter_mut().for_each(|r| r.0 = (r.0 as f32 * k).ceil() as u32),
            Op::Text(t) => {
                t.size *= k;
                t.offset = t.offset.map(px);
            }
            Op::Overlay { at, .. } => *at = at.map(px),
            _ => {}
        }
        op
    }

    /// Changes the picture, or the part given where the size stays.
    pub fn run(&self, img: &mut RgbaImage, part: Option<Rect>) -> Result<(), String> {
        if let Some([x, y, w, h]) = part.filter(|_| self.in_place()) {
            let mut cut = imageops::crop_imm(img, x, y, w, h).to_image();
            self.run(&mut cut, None)?;
            imageops::replace(img, &cut, x as i64, y as i64);
            return Ok(());
        }
        match self {
            Op::Colors(c) => adjust_colors(img, c),
            Op::Gray => for_each_pixel(img, |p| {
                let l = (gray_value(p) + 0.5) as u8;
                [l, l, l, p[3]]
            }),
            Op::Negative(None) => for_each_pixel(img, |p| [255 - p[0], 255 - p[1], 255 - p[2], p[3]]),
            Op::Negative(Some(c)) => for_each_pixel(img, |mut p| {
                p[*c as usize % 3] ^= 255;
                p
            }),
            Op::Swap(s) => for_each_pixel(img, |p| [p[s[0] as usize], p[s[1] as usize], p[s[2] as usize], p[3]]),
            Op::Channel(c) => for_each_pixel(img, |p| {
                let v = p[*c as usize];
                [v, v, v, 255]
            }),
            Op::Depth { colors, dither, gray } => reduce_colors(img, *colors, *dither, *gray),
            Op::Auto => auto_colors(img),
            Op::Effect(e, n) => run_effect(img, *e, *n),
            Op::Plugin(name, n) => *img = crate::plugin::run_effect(name, *n, img)?,
            Op::Right => *img = imageops::rotate90(img),
            Op::Left => *img = imageops::rotate270(img),
            Op::Half => imageops::rotate180_in_place(img),
            Op::FlipH => imageops::flip_horizontal_in_place(img),
            Op::FlipV => imageops::flip_vertical_in_place(img),
            Op::Turn { degrees, back } => *img = rotate_by_degrees(img, *degrees, *back),
            Op::Resize(r) => {
                let (w, h) = r.target(img.width(), img.height());
                if (w, h) != img.dimensions() {
                    check_size(w, h)?;
                    *img = resize(img, w, h, r.filter);
                    if r.sharpen {
                        run_effect(img, Effect::Sharpen, 15);
                    }
                }
            }
            Op::Crop([x, y, w, h]) => {
                let (x, y) = (*x.min(&(img.width() - 1)), *y.min(&(img.height() - 1)));
                *img = imageops::crop_imm(img, x, y, (*w).max(1), (*h).max(1)).to_image();
            }
            Op::CropAt { size, at, corner } => {
                let [x, y] = place_in_corner(img.dimensions(), (size[0], size[1]), *corner, *at);
                let (x0, y0) = (x.clamp(0, img.width() as i32 - 1), y.clamp(0, img.height() as i32 - 1));
                let (x1, y1) = (x + size[0] as i32, y + size[1] as i32);
                *img = imageops::crop_imm(img, x0 as u32, y0 as u32, (x1 - x0).max(1) as u32, (y1 - y0).max(1) as u32)
                    .to_image();
            }
            Op::Trim(near) => {
                if let Some([x, y, w, h]) = find_border(img, *near) {
                    *img = imageops::crop_imm(img, x, y, w, h).to_image();
                }
            }
            Op::Canvas { add: [l, t, r, b], back } => {
                let size = |s: u32, a: i32, b: i32| (s as i64 + a as i64 + b as i64).clamp(1, 60_000) as u32;
                let (w, h) = (size(img.width(), *l, *r), size(img.height(), *t, *b));
                check_size(w, h)?;
                let mut new = RgbaImage::from_pixel(w, h, Rgba(*back));
                imageops::replace(&mut new, img, *l as i64, *t as i64);
                *img = new;
            }
            Op::Frame(rings) => {
                for (n, back) in rings.iter().rev().filter(|r| r.0 > 0) {
                    let n = *n as i32;
                    Op::Canvas { add: [n; 4], back: *back }.run(img, None)?;
                }
            }
            Op::Text(t) => write_text(img, t)?,
            Op::Overlay { file, corner, at, percent } => {
                let mut top = (*crate::img::load(file, 0, true)?.frames[0].0).clone();
                for_each_pixel(&mut top, |[r, g, b, a]| [r, g, b, (a as u32 * *percent as u32 / 100) as u8]);
                let [x, y] = place_in_corner(img.dimensions(), top.dimensions(), *corner, *at);
                imageops::overlay(img, &top, x as i64, y as i64);
            }
            Op::Replace { from, to, near } => for_each_pixel(img, |p| {
                if (0..3).all(|i| p[i].abs_diff(from[i]) <= *near) { [to[0], to[1], to[2], p[3]] } else { p }
            }),
            Op::Fill(c) => for_each_pixel(img, |_| *c),
        }
        Ok(())
    }
}

/// Where something of a size begins when it is put into a corner, moved by `at` to the inside.
fn place_in_corner(all: (u32, u32), small: (u32, u32), corner: Corner, at: [i32; 2]) -> [i32; 2] {
    let (fx, fy) = (all.0 as i32 - small.0 as i32, all.1 as i32 - small.1 as i32);
    match corner {
        1 => [fx - at[0], at[1]],
        2 => [at[0], fy - at[1]],
        3 => [fx - at[0], fy - at[1]],
        4 => [fx / 2 + at[0], fy / 2 + at[1]],
        _ => at,
    }
}

fn for_each_pixel(img: &mut RgbaImage, f: impl Fn([u8; 4]) -> [u8; 4] + Sync) {
    img.par_chunks_mut(1 << 16).for_each(|part| {
        for p in part.as_chunks_mut::<4>().0 {
            *p = f(*p);
        }
    });
}

/// The brightness for greyscale and the effects.
fn gray_value(p: [u8; 4]) -> f64 {
    0.59 * p[1] as f64 + 0.3 * p[0] as f64 + 0.11 * p[2] as f64
}

pub fn luma(p: [u8; 4]) -> u8 {
    ((77 * p[0] as u32 + 151 * p[1] as u32 + 28 * p[2] as u32) >> 8) as u8
}

/// Brightness, contrast and gamma of one value, in this order.
fn tone_value(x: i32, c: &Colors) -> u8 {
    let mut x = x;
    let v = c.brightness.clamp(-255, 255);
    x = if v >= 0 { x + (255 - x) * v / 255 } else { x * (v + 255) / 255 };
    let k = c.contrast.clamp(-127, 127) as f32;
    if k != 0.0 {
        // a curve for the dark half, mirrored for the bright one
        let low = if x > 127 { 255 - x } else { x } as f32;
        let y = if k < 0.0 {
            127.0 * (low.max(1.0) / 127.0).powf((k + 127.0) / 127.0)
        } else {
            127.0 * (low / 127.0).powf(127.0 / (127.0 - k).max(1.0))
        };
        let y = y.clamp(0.0, 255.0) as i32;
        x = if x > 127 { 255 - y } else { y };
    }
    let g = c.gamma.clamp(0.01, 6.99);
    if g != 1.0 {
        x = (255.0 * (x as f32 / 255.0).powf(1.0 / g) + 0.5) as i32;
    }
    x.clamp(0, 255) as u8
}

fn adjust_colors(img: &mut RgbaImage, c: &Colors) {
    let table: Vec<u8> = (0..256).map(|x| tone_value(x, c)).collect();
    let s = c.saturation.clamp(-255, 255);
    for_each_pixel(img, |p| {
        let mut q = [table[p[0] as usize], table[p[1] as usize], table[p[2] as usize], p[3]];
        let l = luma(q) as i32;
        for (q, add) in q.iter_mut().zip(c.channels) {
            let v = if s == 0 { *q as i32 } else { (((s + 256) * *q as i32 - l * s + 127) / 256).clamp(0, 255) };
            *q = (v + add).clamp(0, 255) as u8;
        }
        q
    });
}

/// Up to 256 colours, and quickly the nearest of them for any other colour.
pub struct Palette {
    pub colors: Vec<[u8; 3]>,
    /// All colours are split into 32 × 32 × 32 cells. For each cell the places of those that can be the nearest
    /// for a colour in it, usually a handful.
    candidates: Vec<Vec<u8>>,
}

impl Palette {
    pub fn new(colors: Vec<[u8; 3]>) -> Self {
        let candidates = (0..32 * 32 * 32).into_par_iter().map(|cell| Self::candidates_of(cell, &colors)).collect();
        Self { colors, candidates }
    }

    fn candidates_of(cell: i32, colors: &[[u8; 3]]) -> Vec<u8> {
        let low = [cell >> 10, cell >> 5 & 31, cell & 31].map(|part| part * 8);
        // the smallest and the largest squared distance from a colour to the cell
        let range = |color: &[u8; 3]| {
            let (mut least, mut most) = (0, 0);
            for (&value, low) in color.iter().zip(low) {
                let (below, above) = (low - value as i32, value as i32 - (low + 7));
                least += below.max(above).max(0).pow(2);
                most += below.abs().max(above.abs()).pow(2);
            }
            (least, most)
        };
        let limit = colors.iter().map(|color| range(color).1).min().unwrap_or(0);
        (0..colors.len()).filter(|&place| range(&colors[place]).0 <= limit).map(|place| place as u8).collect()
    }

    /// The colours that suit the picture best.
    pub fn of_picture(img: &RgbaImage, count: usize) -> Self {
        // half a million pixels spread over the picture tell as much as all of them
        const ENOUGH: usize = 500_000;
        let pixels = img.as_chunks::<4>().0;
        // an odd distance does not meet the same few columns in each row
        let step = (pixels.len() / ENOUGH) | 1;
        let sample: Vec<u8> = pixels.iter().step_by(step).flatten().copied().collect();
        let speed = (sample.len() / 4 / 100_000).clamp(1, 30) as i32;
        let net = color_quant::NeuQuant::new(speed, count, &sample);
        Self::new(net.color_map_rgb().as_chunks::<3>().0.to_vec())
    }

    /// The place of the nearest colour.
    pub fn nearest(&self, color: [u8; 3]) -> u8 {
        let [r, g, b] = color.map(|value| value as usize / 8);
        let distance = |&place: &u8| -> u32 {
            let other = self.colors[place as usize];
            (0..3).map(|i| (other[i].abs_diff(color[i]) as u32).pow(2)).sum()
        };
        self.candidates[r << 10 | g << 5 | b].iter().copied().min_by_key(distance).unwrap_or(0)
    }
}

fn reduce_colors(img: &mut RgbaImage, n: u16, dither: bool, gray: bool) {
    let n = n.clamp(2, 256) as usize;
    if gray {
        for_each_pixel(img, |p| {
            let l = luma(p);
            [l, l, l, p[3]]
        });
    }
    let palette = if gray || n == 2 {
        Palette::new((0..n).map(|i| [(i * 255 / (n - 1)) as u8; 3]).collect())
    } else {
        Palette::of_picture(img, n)
    };
    if !dither {
        for_each_pixel(img, |[r, g, b, a]| {
            let [r, g, b] = palette.colors[palette.nearest([r, g, b]) as usize];
            [r, g, b, a]
        });
        return;
    }
    // Floyd-Steinberg: the error of each pixel goes on to its neighbours
    let w = img.width() as usize;
    let (mut now, mut below) = (vec![[0i32; 3]; w + 2], vec![[0i32; 3]; w + 2]);
    for row in img.chunks_exact_mut(w * 4) {
        for (x, p) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let want: [u8; 3] = std::array::from_fn(|i| (p[i] as i32 + now[x + 1][i] / 16).clamp(0, 255) as u8);
            let got = palette.colors[palette.nearest(want) as usize];
            p[..3].copy_from_slice(&got);
            for i in 0..3 {
                let error = want[i] as i32 - got[i] as i32;
                now[x + 2][i] += error * 7;
                below[x][i] += error * 3;
                below[x + 1][i] += error * 5;
                below[x + 2][i] += error;
            }
        }
        std::mem::swap(&mut now, &mut below);
        below.fill([0; 3]);
    }
}

pub fn histogram(img: &RgbaImage) -> [[u32; 256]; 4] {
    let empty = || Box::new([[0u32; 256]; 4]);
    *img.par_chunks(1 << 20)
        .fold(empty, |mut h, part| {
            for p in part.as_chunks::<4>().0 {
                for (i, v) in [p[0], p[1], p[2], luma(*p)].into_iter().enumerate() {
                    h[i][v as usize] += 1;
                }
            }
            h
        })
        .reduce(empty, |mut a, b| {
            a.iter_mut().flatten().zip(b.iter().flatten()).for_each(|(a, b)| *a += b);
            a
        })
}

/// Hue, saturation and intensity (the mean of the channels), all from 0 to 1.
fn rgb_to_hsi(c: [f64; 3]) -> [f64; 3] {
    let c = c.map(|v| v.clamp(0.0, 1.0));
    let mean = c.iter().sum::<f64>() / 3.0;
    let (low, high) = (c.iter().copied().fold(1.0, f64::min), c.iter().copied().fold(0.0, f64::max));
    if low == high {
        return [0.0, 0.0, mean];
    }
    let sat = if high < 1.0 && low > 0.0 { ((mean - low) / mean).max((high - mean) / (1.0 - mean)) } else { 1.0 };
    let [r, g, b] = c.map(|v| (v - low) / (high - low));
    let hue = if r == 1.0 {
        g - b
    } else if g == 1.0 {
        2.0 + b - r
    } else {
        4.0 + r - g
    };
    [(hue / 6.0).rem_euclid(1.0), sat, mean]
}

fn hsi_to_rgb([hue, sat, mean]: [f64; 3]) -> [f64; 3] {
    let mean = mean.clamp(0.0, 1.0);
    let wave = |n: f64| ((hue * 6.0 + n).rem_euclid(6.0) - 3.0).abs();
    // the full colour of this hue, made darker or brighter until it has the intensity
    let full = [wave(0.0) - 1.0, 2.0 - wave(1.0), 2.0 - wave(-1.0)].map(|v| v.clamp(0.0, 1.0));
    let own = full.iter().sum::<f64>() / 3.0;
    full.map(|v| {
        let v = if mean <= own { v * mean / own } else { 1.0 - (1.0 - v) * (1.0 - mean) / (1.0 - own) };
        mean + (v - mean) * sat.clamp(0.0, 1.0)
    })
}

/// Moves values so that `dark` becomes `black` and `light` becomes `white`.
fn stretch(x: f64, dark: f64, light: f64, black: f64, white: f64) -> f64 {
    let (mut x, mut from) = (x, 0.0);
    if black < light {
        x = if x > black { (x - black) * (white - black) / (light - black) + black } else { x };
        from = (dark - black) * (white - black) / (light - black) + black;
    }
    if x < white && white != from {
        x = white - (white - x) * (white - black) / (white - from);
    }
    x.clamp(0.0, 1.0)
}

/// Brightness bins of the picture: per value how many pixels there are and the sum of their channels.
fn brightness_bins(img: &RgbaImage) -> Vec<[u64; 4]> {
    img.par_chunks(1 << 20)
        .fold(zero_bins, |mut h, part| {
            for p in part.as_chunks::<4>().0 {
                let bin = &mut h[(p[0] as usize + p[1] as usize + p[2] as usize) / 3];
                bin[3] += 1;
                (0..3).for_each(|i| bin[i] += p[i] as u64);
            }
            h
        })
        .reduce(zero_bins, |mut a, b| {
            a.iter_mut().flatten().zip(b.iter().flatten()).for_each(|(a, b)| *a += b);
            a
        })
}

fn zero_bins() -> Vec<[u64; 4]> {
    vec![[0u64; 4]; 256]
}

/// The outermost brightness values that at least `least` pixels have.
fn bin_ends(h: &[[u64; 4]], least: f64) -> (usize, usize) {
    let has = |i: &usize| h[*i][3] as f64 >= least;
    let (a, b) = ((0..256).find(has).unwrap_or(255), (0..256).rev().find(has).unwrap_or(0));
    let (a, b) = (a.min(b) as i32, a.max(b) as i32);
    let (a, b) = if a == b { (a - 1, b + 1) } else { (a, b) };
    (a.clamp(0, 254) as usize, b.clamp(1, 255) as usize)
}

/// Rare values at the ends do not count; the more rare ones there are, the lower the limit.
fn tone_range(h: &[[u64; 4]], pixels: u64) -> (usize, usize) {
    let mean = pixels as f64 / 256.0 * 0.066666;
    let (a, b) = bin_ends(h, 1.0);
    let rare: Vec<f64> = h[a..b].iter().map(|b| b[3] as f64).filter(|n| *n < mean).collect();
    let ratio = if rare.is_empty() { 0.0 } else { rare.iter().sum::<f64>() / rare.len() as f64 / mean };
    let part = ((rare.len() as f64 / (b - a) as f64).powi(5) * 3.0).min(1.0);
    bin_ends(h, (mean - (mean - ratio) * part).max(mean * 0.1))
}

/// The average colours of the values `..=a` and `b..`, each brought to the brightness of its end.
fn end_levels(h: &[[u64; 4]], a: usize, b: usize) -> ([f64; 3], [f64; 3]) {
    let color = |bins: &[[u64; 4]]| {
        let n = bins.iter().map(|b| b[3]).sum::<u64>().max(1) as f64;
        std::array::from_fn(|i| bins.iter().map(|b| b[i]).sum::<u64>() as f64 / n / 255.0)
    };
    let level = |c: [f64; 3], to: f64| {
        let [hue, sat, _] = rgb_to_hsi(c);
        hsi_to_rgb([hue, sat, to])
    };
    let (low, high) = (a as f64 / 255.0, b as f64 / 255.0);
    (level(color(&h[..=a]), low), level(color(&h[b..]), high))
}

/// Black and white points: the ends without the tint they share, and what remains of the tints.
fn tint_points(dark: [f64; 3], light: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    let least = dark[0].min(dark[1]).min(dark[2]);
    let most = light[0].max(light[1]).max(light[2]);
    // what remains of the tints: nothing where both ends have the same hue
    let (mut black, mut white) = (dark.map(|v| v - least), light.map(|v| if most > 0.0 { v / most } else { 0.0 }));
    let (hb, hw) = (rgb_to_hsi(black), rgb_to_hsi(white));
    let apart = (hb[0] - hw[0]).abs();
    let keep = (apart.min(1.0 - apart) * 6.0).min(1.0).powi(3);
    if keep < 1.0 {
        black = hsi_to_rgb([hb[0], hb[1], hb[2] * keep]);
        white = hsi_to_rgb([hw[0], hw[1], 1.0 - (1.0 - hw[2]) * keep]);
    }
    (black, white)
}

fn channel_mean(c: [f64; 3]) -> f64 {
    c.iter().sum::<f64>() / 3.0
}

/// Gamma for the dark half: it becomes brighter or darker until its middle is at a third.
fn dark_gamma(h: &[[u64; 4]], low: f64, high: f64, black: [f64; 3], white: [f64; 3]) -> f64 {
    let (bl, wh) = (channel_mean(black), channel_mean(white));
    let mut half = [0u64; 128];
    for (i, bin) in h.iter().enumerate() {
        let v = (stretch(i as f64 / 255.0, low, high, bl, wh) * 255.0) as usize;
        if v < 128 {
            half[v] += bin[3];
        }
    }
    let (all, mut n) = (half.iter().sum::<u64>(), 0);
    let middle = half.iter().position(|v| {
        n += v;
        n * 2 > all
    });
    let middle = middle.unwrap_or(0) as f64 / 255.0;
    if middle < 0.333 { (0.333f64.ln() / middle.ln()).clamp(2.0 / 3.0, 1.5) } else { 1.0 }
}

/// Stretches one pixel between the ends of the picture, then brightens or darkens it by `gamma`.
fn level_pixel(p: [u8; 4], dark: [f64; 3], light: [f64; 3], black: [f64; 3], white: [f64; 3], gamma: f64) -> [u8; 4] {
    let c: [f64; 3] = std::array::from_fn(|i| stretch(p[i] as f64 / 255.0, dark[i], light[i], black[i], white[i]));
    let old = channel_mean(c);
    let new = if old > 0.5 { old } else { (old * 2.0).powf(gamma) * 0.5 };
    let c = c.map(|v| {
        if old <= 0.0 || old >= 1.0 {
            v
        } else if new <= old {
            v * new / old
        } else {
            (1.0 - (1.0 - v) * (1.0 - new) / (1.0 - old) + v * new / old) * 0.5
        }
    });
    let [r, g, b] = c.map(|v| (v.clamp(0.0, 1.0) * 255.0) as u8);
    [r, g, b, p[3]]
}

/// Automatic colours: black and white point with their tints, then the dark half, then the saturation.
fn auto_colors(img: &mut RgbaImage) {
    let h = brightness_bins(img);
    let (a, b) = tone_range(&h, img.width() as u64 * img.height() as u64);
    let (dark, light) = end_levels(&h, a, b);
    let (black, white) = tint_points(dark, light);
    let (low, high) = (a as f64 / 255.0, b as f64 / 255.0);
    let gamma = dark_gamma(&h, low, high, black, white);
    for_each_pixel(img, |p| level_pixel(p, dark, light, black, white, gamma));
    // pale pictures get more colour
    if let Some(gamma) = pale_gamma(img) {
        for_each_pixel(img, |p| saturate_pixel(p, gamma));
    }
}

/// Gamma for the saturation of a pale picture; None when it has enough colour already.
fn pale_gamma(img: &RgbaImage) -> Option<f64> {
    let share = |p: &[u8; 4]| {
        let [_, sat, mean] = rgb_to_hsi([p[0], p[1], p[2]].map(|v| v as f64 / 255.0));
        (sat * mean.min(1.0 - mean) * 2.0 * 255.0) as usize
    };
    let strong = img
        .par_chunks(1 << 20)
        .fold(zero_bins, |mut h, part| {
            part.as_chunks::<4>().0.iter().for_each(|p| h[share(p)][0] += 1);
            h
        })
        .reduce(zero_bins, |mut a, b| {
            a.iter_mut().zip(b).for_each(|(a, b)| a[0] += b[0]);
            a
        });
    let least = strong[1..].iter().map(|b| b[0]).sum::<u64>() as f64 / 2550.0;
    let top = strong.iter().rposition(|b| b[0] as f64 >= least).unwrap_or(0) as f64 / 255.0;
    if top <= 0.0 || top >= 0.333 {
        return None;
    }
    Some(0.333f64.ln() / top.ln())
}

/// Raises the saturation of one pixel along the curve of `gamma`.
fn saturate_pixel(p: [u8; 4], gamma: f64) -> [u8; 4] {
    let [hue, sat, mean] = rgb_to_hsi([p[0], p[1], p[2]].map(|v| v as f64 / 255.0));
    let sat = sat + (1.0 - (0.5 - sat).abs() * 2.0) * (sat.powf(gamma) - sat);
    let [r, g, b] = hsi_to_rgb([hue, sat, mean]).map(|v| (v * 255.0) as u8);
    [r, g, b, p[3]]
}

pub fn count_colors(img: &RgbaImage) -> usize {
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
    // one bit for each of the 16.7 million colours
    let bits: Vec<AtomicU64> = (0..1 << 18).map(|_| AtomicU64::new(0)).collect();
    img.par_chunks(1 << 18).for_each(|part| {
        for p in part.as_chunks::<4>().0 {
            let c = (p[0] as usize) << 16 | (p[1] as usize) << 8 | p[2] as usize;
            let (cell, bit) = (&bits[c >> 6], 1 << (c & 63));
            if cell.load(Relaxed) & bit == 0 {
                cell.fetch_or(bit, Relaxed);
            }
        }
    });
    bits.iter().map(|b| b.load(Relaxed).count_ones() as usize).sum()
}

/// Every pixel with its place.
fn for_each_pixel_at(img: &mut RgbaImage, f: impl Fn(i32, i32, [u8; 4]) -> [u8; 4] + Sync) {
    let w = img.width() as usize * 4;
    img.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        for (x, p) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            *p = f(x as i32, y as i32, *p);
        }
    });
}

/// New pixels made from the old picture: `f(x, y)`.
fn map_pixels(img: &mut RgbaImage, f: impl Fn(i32, i32, &RgbaImage) -> [u8; 4] + Sync) {
    let (w, h) = img.dimensions();
    let mut new = RgbaImage::new(w, h);
    new.par_chunks_mut(w as usize * 4).enumerate().for_each(|(y, row)| {
        for (x, p) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            *p = f(x as i32, y as i32, img);
        }
    });
    *img = new;
}

/// A pixel, or the nearest one at the edge.
fn pixel_at(img: &RgbaImage, x: i32, y: i32) -> [u8; 4] {
    img.get_pixel(x.clamp(0, img.width() as i32 - 1) as u32, y.clamp(0, img.height() as i32 - 1) as u32).0
}

/// Always the same random number for the same place, so that a preview looks like the result.
fn noise(x: i32, y: i32) -> u32 {
    let mut n = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77);
    n = (n ^ n >> 15).wrapping_mul(0xC2B2_AE3D);
    n ^ n >> 13
}

fn run_effect(img: &mut RgbaImage, e: Effect, n: i32) {
    match e {
        Effect::Sharpen => sharpen(img, n),
        Effect::Blur => blur(img, n),
        Effect::Emboss => emboss(img, n),
        Effect::Edges => edges(img, n),
        Effect::Median => median(img, n),
        Effect::OilPaint => oil_paint(img, n),
        Effect::Explosion => explosion(img, n),
        Effect::Pixelize => pixelize(img, n),
        Effect::Sepia => sepia(img),
        Effect::RainDrops => rain_drops(img, n),
        Effect::Button3d => button_3d(img, n),
        Effect::RedEye => red_eye(img, n),
    }
}

fn to_byte(v: i32) -> u8 {
    v.clamp(0, 255) as u8
}

fn sharpen(img: &mut RgbaImage, n: i32) {
    let (w, h) = (img.width() as i32, img.height() as i32);
    let k = n.clamp(1, 99);
    map_pixels(img, |x, y, src| {
        let p = pixel_at(src, x, y);
        // the outermost pixels stay
        if x == 0 || y == 0 || x == w - 1 || y == h - 1 {
            return p;
        }
        let sum = around(src, x, y);
        let v = |i: usize| to_byte(p[i] as i32 + ((8 * p[i] as i32 - sum[i]) * k).div_euclid(200));
        [v(0), v(1), v(2), p[3]]
    });
}

fn blur(img: &mut RgbaImage, n: i32) {
    let (w, h) = (img.width() as i32, img.height() as i32);
    let k = n.clamp(1, 99) as f64 / 100.0;
    map_pixels(img, |x, y, src| {
        let p = pixel_at(src, x, y);
        if x == 0 || y == 0 || x == w - 1 || y == h - 1 {
            return p;
        }
        let sum = around(src, x, y);
        let v = |i: usize| (sum[i] as f64 / 8.0 * k + p[i] as f64 * (1.0 - k)) as u8;
        [v(0), v(1), v(2), p[3]]
    });
}

/// Both emboss and edges compare with the neighbours to the right and above.
fn emboss(img: &mut RgbaImage, n: i32) {
    map_pixels(img, |x, y, src| {
        let (p, q) = (pixel_at(src, x, y), pixel_at(src, x + 1, y - 1));
        let v = |i: usize| ((128.0 - (p[i] as f64 - q[i] as f64) * n as f64 * 0.01) as i32).abs();
        let v = to_byte((v(0) + v(1) + v(2)) / 3);
        [v, v, v, p[3]]
    });
}

fn edges(img: &mut RgbaImage, n: i32) {
    map_pixels(img, |x, y, src| {
        let (p, q, r) = (pixel_at(src, x, y), pixel_at(src, x + 1, y), pixel_at(src, x, y - 1));
        let v = |i: usize| {
            let (a, b) = (p[i] as i32 - q[i] as i32, p[i] as i32 - r[i] as i32);
            to_byte((((a * a + b * b) << n.clamp(0, 5)) as f64).sqrt() as i32)
        };
        [v(0), v(1), v(2), p[3]]
    });
}

fn median(img: &mut RgbaImage, n: i32) {
    let (w, h) = (img.width() as i32, img.height() as i32);
    let r = (n / 2).clamp(1, 4);
    map_pixels(img, |x, y, src| {
        let mut lists = [[0u8; 81]; 3];
        let mut len = 0;
        for y in (y - r).max(0)..=(y + r).min(h - 1) {
            for x in (x - r).max(0)..=(x + r).min(w - 1) {
                let q = pixel_at(src, x, y);
                (0..3).for_each(|i| lists[i][len] = q[i]);
                len += 1;
            }
        }
        let v = lists.map(|mut l| {
            let (low, m, _) = l[..len].select_nth_unstable(len / 2);
            // without a middle one, the mean of the two around it
            if len % 2 == 1 { *m } else { ((*m as u32 + *low.iter().max().unwrap() as u32) / 2) as u8 }
        });
        [v[0], v[1], v[2], pixel_at(src, x, y)[3]]
    });
}

fn oil_paint(img: &mut RgbaImage, n: i32) {
    let (w, h) = (img.width() as i32, img.height() as i32);
    let (r, levels) = ((n / 50).clamp(1, 5), n.clamp(10, 255));
    map_pixels(img, |x, y, src| {
        // the most common brightness around, and the mean colour of it
        let mut bins = [[0u32; 4]; 256];
        for y in (y - r).max(0)..=(y + r).min(h - 1) {
            for x in (x - r).max(0)..=(x + r).min(w - 1) {
                let q = pixel_at(src, x, y);
                let gray = gray_value(q) as u8;
                let b = &mut bins[(gray as i32 * levels / 255) as usize];
                (0..3).for_each(|i| b[i] += q[i] as u32);
                b[3] += 1;
            }
        }
        let b = bins[..=levels as usize].iter().rev().max_by_key(|b| b[3]).unwrap();
        [(b[0] / b[3]) as u8, (b[1] / b[3]) as u8, (b[2] / b[3]) as u8, pixel_at(src, x, y)[3]]
    });
}

fn explosion(img: &mut RgbaImage, n: i32) {
    let (w, h) = (img.width() as i32, img.height() as i32);
    let k = n.max(2).min(w.min(h) / 4);
    for y in 0..h {
        for x in 0..w {
            let r = noise(x, y);
            let go = |v: i32, r: u32, end: i32| (v + (r % (2 * k as u32 + 1)) as i32 - k).clamp(0, end - 1) as u32;
            let (a, b) = ((x as u32, y as u32), (go(x, r, w), go(y, r >> 16, h)));
            let (p, q) = (*img.get_pixel(a.0, a.1), *img.get_pixel(b.0, b.1));
            img.put_pixel(a.0, a.1, q);
            img.put_pixel(b.0, b.1, p);
        }
    }
}

fn pixelize(img: &mut RgbaImage, n: i32) {
    let (w, h) = (img.width() as i32, img.height() as i32);
    let n = n.max(2);
    // the squares begin at the bottom left and get the colour of their middle
    let middle = |v: i32, end: i32| v / n * n + n.min(end - 1 - v / n * n) / 2;
    map_pixels(img, |x, y, src| pixel_at(src, middle(x, w), h - 1 - middle(h - 1 - y, h)));
}

fn sepia(img: &mut RgbaImage) {
    for_each_pixel(img, |p| {
        let l = (gray_value(p) + 0.5) as i32;
        [to_byte(l + 53), to_byte((l + 20).max(30)), to_byte((l - 33).max(30)), p[3]]
    });
}

fn button_3d(img: &mut RgbaImage, n: i32) {
    let (w, h) = (img.width() as i32, img.height() as i32);
    let n = n.clamp(1, (w.min(h) / 2).max(1));
    for_each_pixel_at(img, |x, y, p| match button_light(x, y, w, h, n) {
        Some((light, a)) => {
            let v = |i: usize| ((light * a + (255 - a) * p[i] as i32) >> 8) as u8;
            [v(0), v(1), v(2), p[3]]
        }
        None => p,
    });
}

/// Brightness and strength of the light on the edge of a button at this place; None inside it.
fn button_light(x: i32, y: i32, w: i32, h: i32, n: i32) -> Option<(i32, i32)> {
    let up = h - 1 - y;
    if x < n && x <= up && up < h - x {
        Some((255, 65))
    } else if up < n && up <= x && x <= w - up {
        Some((0, 120))
    } else if x >= w - n && up >= w - x && up < h - w + x {
        Some((0, 65))
    } else if up >= h - n {
        Some((255, 120))
    } else {
        None
    }
}

fn red_eye(img: &mut RgbaImage, n: i32) {
    for_each_pixel(img, |p| {
        let [r, g, b] = [p[0], p[1], p[2]].map(i32::from);
        if r + n > g.max(b) + 48 {
            let v = to_byte((11 * r + 16 * g + 5 * b) >> 5);
            [v, v, v, p[3]]
        } else {
            p
        }
    });
}

/// The sum of the 8 neighbours.
fn around(img: &RgbaImage, x: i32, y: i32) -> [i32; 3] {
    let mut sum = [0; 3];
    for (dx, dy) in [(-1, -1), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)] {
        let q = pixel_at(img, x + dx, y + dy);
        (0..3).for_each(|i| sum[i] += q[i] as i32);
    }
    sum
}

type Ring = (f64, &'static [(f64, f64, i32)]);

/// Light on a drop: up to which distance from the middle, between which angles, and how much.
const SHINE: &[Ring] = &[
    (0.2, &[]),
    (0.3, &[(-1.75, -0.5, 20)]),
    (0.4, &[(-2.25, 0.0, 30)]),
    (0.5, &[(-1.75, -0.5, 40)]),
    (0.6, &[(-2.0, -1.75, 30), (-0.5, -0.25, 30)]),
    (0.7, &[(-2.25, -2.0, 20), (-1.75, -0.5, -20), (-0.25, 0.0, 20)]),
    (0.8, &[(-2.0, -0.1, -20), (1.9, 2.5, 60)]),
    (0.9, &[(-2.35, -1.5, -30), (-1.5, -0.75, -40), (-0.75, 0.1, -30)]),
    (9.0, &[(-2.5, -2.25, -40), (-2.25, 0.0, -80), (0.0, 0.25, -40)]),
];

/// 51 drops of changing size, up to `size` wide, that do not touch; inside them the picture bends.
fn rain_drops(img: &mut RgbaImage, size: i32) {
    let (w, h) = (img.width() as i32, img.height() as i32);
    let src = img.clone();
    let mut done: Vec<(i32, i32, i32)> = Vec::new();
    for i in 0..51 {
        let Some((cx, cy, wide)) = drop_spot(i, size, (w, h), &done) else { return };
        let r = wide / 2;
        done.push((cx, cy, r));
        bend_inside(img, &src, (cx, cy, r), (w, h));
        soften_edge(img, (cx, cy, r), wide / 25 + 1, (w, h));
    }
}

/// The place and the width of drop `i`, not touching the drops before; None when there is no room.
fn drop_spot(i: i32, size: i32, (w, h): (i32, i32), done: &[(i32, i32, i32)]) -> Option<(i32, i32, i32)> {
    let part = |k: i32, all: i32| ((noise(i, k) >> 8) as f64 / (1 << 24) as f64 * all as f64) as i32;
    let wide = part(0, (size - 5).max(1)) + 5;
    let r = wide / 2;
    let free = |&(x, y): &(i32, i32)| done.iter().all(|d| (d.0 - x).pow(2) + (d.1 - y).pow(2) > (d.2 + r + 1).pow(2));
    let (cx, cy) = (1..2000).map(|k| (part(2 * k, w), part(2 * k + 1, h))).find(free)?;
    Some((cx, cy, wide))
}

/// Moves the pixels inside a drop towards its middle and lights them.
fn bend_inside(img: &mut RgbaImage, src: &RgbaImage, (cx, cy, r): (i32, i32, i32), (w, h): (i32, i32)) {
    let scale = (r as f64 * 0.4 + 1.0).ln() / r as f64;
    for (dx, dy) in (-r..=r).flat_map(|y| (-r..=r).map(move |x| (x, y))) {
        let (x, y, d) = (cx + dx, cy + dy, ((dx * dx + dy * dy) as f64).sqrt());
        let far = ((d * scale).exp() - 1.0) / 0.4 / d.max(1.0);
        let (sx, sy) = (cx + (dx as f64 * far) as i32, cy + (dy as f64 * far) as i32);
        let inside = |x: i32, y: i32| x >= 0 && y >= 0 && x < w && y < h;
        if d > r as f64 || !inside(x, y) || !inside(sx, sy) {
            continue;
        }
        let angle = (-dy as f64).atan2(dx as f64);
        let ring = SHINE.iter().find(|s| d < r as f64 * s.0).map_or(&[][..], |s| s.1);
        let light = ring.iter().find(|s| s.0 < angle && angle <= s.1).map_or(0, |s| s.2);
        let p = pixel_at(src, sx, sy);
        let v = |i: usize| (p[i] as i32 + light).clamp(0, 255) as u8;
        img.put_pixel(x as u32, y as u32, Rgba([v(0), v(1), v(2), p[3]]));
    }
}

/// Smooths the edge of a drop, a little beyond it as well: each pixel becomes the mean of the box of radius `m` around it.
fn soften_edge(img: &mut RgbaImage, (cx, cy, r): (i32, i32, i32), m: i32, (w, h): (i32, i32)) {
    let out = r as f64 * 1.1;
    let part = imageops::crop_imm(
        img,
        0.max(cx - r - 2 * m) as u32,
        0.max(cy - r - 2 * m) as u32,
        (2 * r + 4 * m + 1) as u32,
        (2 * r + 4 * m + 1) as u32,
    )
    .to_image();
    let (x0, y0) = (0.max(cx - r - 2 * m), 0.max(cy - r - 2 * m));
    for (dx, dy) in (-r - m..=r + m).flat_map(|y| (-r - m..=r + m).map(move |x| (x, y))) {
        let (x, y) = (cx + dx, cy + dy);
        if ((dx * dx + dy * dy) as f64).sqrt() > out || x < 0 || y < 0 || x >= w || y >= h {
            continue;
        }
        let mean = box_mean(&part, (x, y), m, (x0, y0));
        let p = img.get_pixel_mut(x as u32, y as u32);
        (0..3).for_each(|i| p[i] = mean[i]);
    }
}

/// Mean colour of the box of radius `m` around a place; `(x0, y0)` is where the part begins.
fn box_mean(part: &RgbaImage, (x, y): (i32, i32), m: i32, (x0, y0): (i32, i32)) -> [u8; 3] {
    let (mut sum, mut n) = ([0u32; 3], 0);
    for y in y - m..=y + m {
        for x in x - m..=x + m {
            if let Some(p) = part.get_pixel_checked((x - x0).max(-1) as u32, (y - y0).max(-1) as u32) {
                (0..3).for_each(|i| sum[i] += p[i] as u32);
                n += 1;
            }
        }
    }
    sum.map(|s| (s / n) as u8)
}

/// Turns to the right by any angle. The picture gets larger so that nothing is cut off.
fn rotate_by_degrees(img: &RgbaImage, degrees: f32, back: [u8; 4]) -> RgbaImage {
    let (sin, cos) = degrees.to_radians().sin_cos();
    let (w, h) = (img.width() as f32, img.height() as f32);
    let size = |a: f32| (a - 0.01).ceil().clamp(1.0, 60_000.0) as u32;
    let (nw, nh) = (size(w * cos.abs() + h * sin.abs()), size(w * sin.abs() + h * cos.abs()));
    let mut new = RgbaImage::new(nw, nh);
    let get = |x: f32, y: f32| {
        if x < 0.0 || y < 0.0 || x >= w || y >= h { back } else { img.get_pixel(x as u32, y as u32).0 }.map(f32::from)
    };
    new.par_chunks_mut(nw as usize * 4).enumerate().for_each(|(y, row)| {
        let dy = y as f32 + 0.5 - nh as f32 / 2.0;
        for (x, p) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let dx = x as f32 + 0.5 - nw as f32 / 2.0;
            let (sx, sy) = (dx * cos + dy * sin + w / 2.0 - 0.5, dy * cos - dx * sin + h / 2.0 - 0.5);
            let (fx, fy) = (sx - sx.floor(), sy - sy.floor());
            let (x0, y0) = (sx.floor(), sy.floor());
            let (a, b, c, d) = (get(x0, y0), get(x0 + 1.0, y0), get(x0, y0 + 1.0), get(x0 + 1.0, y0 + 1.0));
            *p = std::array::from_fn(|i| {
                let (top, low) = (a[i] + (b[i] - a[i]) * fx, c[i] + (d[i] - c[i]) * fx);
                (top + (low - top) * fy + 0.5) as u8
            });
        }
    });
    new
}

/// What is inside a border that has the colour of the first pixel.
pub fn find_border(img: &RgbaImage, near: u8) -> Option<Rect> {
    let first = img.get_pixel_checked(0, 0)?.0;
    let same = |p: &Rgba<u8>| (0..4).all(|i| p.0[i].abs_diff(first[i]) <= near);
    let (w, h) = img.dimensions();
    let row = |y: u32| (0..w).all(|x| same(img.get_pixel(x, y)));
    let top = (0..h).find(|&y| !row(y))?;
    let bottom = (0..h).rev().find(|&y| !row(y))?;
    let column = |x: u32| (top..=bottom).all(|y| same(img.get_pixel(x, y)));
    let left = (0..w).find(|&x| !column(x))?;
    let right = (0..w).rev().find(|&x| !column(x))?;
    Some([left, top, right - left + 1, bottom - top + 1])
}

fn hermite(x: f64) -> f64 {
    let x = x.abs();
    if x < 1.0 { (2.0 * x - 3.0) * x * x + 1.0 } else { 0.0 }
}

fn bell(x: f64) -> f64 {
    match x.abs() {
        x if x < 0.5 => 0.75 - x * x,
        x if x < 1.5 => 0.5 * (x - 1.5).powi(2),
        _ => 0.0,
    }
}

fn b_spline(x: f64) -> f64 {
    match x.abs() {
        x if x < 1.0 => 0.5 * x.powi(3) - x * x + 2.0 / 3.0,
        x if x < 2.0 => (2.0 - x).powi(3) / 6.0,
        _ => 0.0,
    }
}

pub fn resize(img: &RgbaImage, w: u32, h: u32, filter: Filter) -> RgbaImage {
    let all = [0.0, 0.0, img.width() as f64, img.height() as f64];
    resize_part(img, all, w, h, filter, !crate::img::is_opaque(img))
}

/// Resizes a part, which may begin and end between pixels.
pub fn resize_part(
    img: &RgbaImage,
    [x, y, sw, sh]: [f64; 4],
    w: u32,
    h: u32,
    filter: Filter,
    alpha: bool,
) -> RgbaImage {
    use fir::{FilterType, ResizeAlg};
    let own = |name, f, n| {
        ResizeAlg::Convolution(fir::Filter::new(name, f, n).map_or(FilterType::Bilinear, FilterType::Custom))
    };
    let alg = match filter {
        Filter::Nearest => ResizeAlg::Nearest,
        Filter::Hermite => own("hermite", hermite, 1.0),
        Filter::Triangle => ResizeAlg::Convolution(FilterType::Bilinear),
        Filter::Mitchell => ResizeAlg::Convolution(FilterType::Mitchell),
        Filter::Bell => own("bell", bell, 1.5),
        Filter::BSpline => own("b-spline", b_spline, 2.0),
        Filter::Lanczos => ResizeAlg::Convolution(FilterType::Lanczos3),
    };
    let opt = fir::ResizeOptions::new().resize_alg(alg).crop(x, y, sw, sh).use_alpha(alpha);
    let mut new = RgbaImage::new(w, h);
    let from = fir::images::ImageRef::new(img.width(), img.height(), img, fir::PixelType::U8x4).expect("whole rows");
    let mut to = fir::images::Image::from_slice_u8(w, h, &mut new, fir::PixelType::U8x4).expect("whole rows");
    if let Err(e) = fir::Resizer::new().resize(&from, &mut to, &opt) {
        eprintln!("resize {x} {y} {sw} {sh}: {e}");
    }
    new
}

/// Fits it into a square, never larger than it was.
pub fn shrink(img: &RgbaImage, side: u32) -> RgbaImage {
    let r = Resize { width: side as f32, side: Side::Long, no_larger: true, ..Default::default() };
    let (w, h) = r.target(img.width(), img.height());
    if (w, h) == img.dimensions() { img.clone() } else { resize(img, w, h, Filter::Triangle) }
}

fn check_size(w: u32, h: u32) -> Result<(), String> {
    crate::img::check_size(w, h).map_err(|e| e.to_string())
}

/// Pictures beside each other or, `down`, one below the other; all get the height or width of the largest.
pub fn panorama(list: &[RgbaImage], down: bool) -> Option<RgbaImage> {
    let most = list.iter().map(|i| shared_side(i, down)).max()?;
    let along: f64 =
        list.iter().map(|i| stacked_side(i, down) as f64 * most as f64 / shared_side(i, down) as f64).sum();
    check_size(most, along as u32).ok()?;
    let list: Vec<RgbaImage> = list.par_iter().map(|i| scale_to_side(i, most, down)).collect();
    let along: u32 = list.iter().map(|i| stacked_side(i, down)).sum();
    let mut new = if down { RgbaImage::new(most, along) } else { RgbaImage::new(along, most) };
    let mut at = 0;
    for i in &list {
        let (x, y) = if down { (0, at) } else { (at, 0) };
        imageops::replace(&mut new, i, x, y);
        at += stacked_side(i, down) as i64;
    }
    Some(new)
}

/// The side that the pictures share: the width when they go one below the other, else the height.
fn shared_side(i: &RgbaImage, down: bool) -> u32 {
    if down { i.width() } else { i.height() }
}

/// The side that adds up: the height when they go one below the other, else the width.
fn stacked_side(i: &RgbaImage, down: bool) -> u32 {
    if down { i.height() } else { i.width() }
}

/// The picture resized so that its shared side is `most`; it is kept when it has that already.
fn scale_to_side(i: &RgbaImage, most: u32, down: bool) -> RgbaImage {
    let k = most as f64 / shared_side(i, down) as f64;
    if k == 1.0 {
        i.clone()
    } else {
        resize(i, (i.width() as f64 * k).round() as u32, (i.height() as f64 * k).round() as u32, Filter::Lanczos)
    }
}

/// Writes the text with its font: the font file, or the one of the program when none is given.
fn write_text(img: &mut RgbaImage, t: &Text) -> Result<(), String> {
    let font = load_font(&t.font)?;
    let (glyphs, size) = layout_glyphs(&font, t.size.clamp(2.0, 5000.0), &t.text);
    let [x0, y0] = place_in_corner(img.dimensions(), size, t.corner, t.offset);
    if let Some(back) = t.background {
        fill_back(img, [x0, y0], size, back, (t.size / 6.0) as i32);
    }
    draw_glyphs(img, &font, glyphs, [x0, y0], t.color);
    Ok(())
}

fn load_font(path: &Path) -> Result<FontArc, String> {
    let font = if path.as_os_str().is_empty() {
        let fonts = eframe::egui::FontDefinitions::default();
        FontArc::try_from_vec(fonts.font_data["Ubuntu-Light"].font.as_ref().as_ref().to_vec())
    } else {
        FontArc::try_from_vec(std::fs::read(path).map_err(|e| e.to_string())?)
    };
    font.map_err(|e| e.to_string())
}

/// The glyphs of the lines of the text, and the size of the box they make.
fn layout_glyphs(font: &FontArc, px: f32, content: &str) -> (Vec<Glyph>, (u32, u32)) {
    let f = font.as_scaled(PxScale::from(px));
    let (mut glyphs, mut width): (Vec<Glyph>, f32) = (Vec::new(), 0.0);
    let line = f.height() + f.line_gap();
    for (n, text) in content.lines().enumerate() {
        let (mut x, mut last) = (0.0, None);
        for c in text.chars() {
            let id = f.glyph_id(c);
            x += last.map_or(0.0, |l| f.kern(l, id));
            glyphs.push(id.with_scale_and_position(f.scale(), point(x, f.ascent() + n as f32 * line)));
            x += f.h_advance(id);
            last = Some(id);
        }
        width = width.max(x);
    }
    (glyphs, (width.ceil() as u32, (line * content.lines().count() as f32).ceil() as u32))
}

/// The background behind the text: its box with a margin of `pad` all around.
fn fill_back(img: &mut RgbaImage, [x0, y0]: [i32; 2], (w, h): (u32, u32), back: [u8; 4], pad: i32) {
    for y in -pad..h as i32 + pad {
        for x in -pad..w as i32 + pad {
            blend_at(img, x0 + x, y0 + y, back, 1.0);
        }
    }
}

/// Draws the outline of each glyph, moved to the origin of the text.
fn draw_glyphs(img: &mut RgbaImage, font: &FontArc, glyphs: Vec<Glyph>, [x0, y0]: [i32; 2], color: [u8; 4]) {
    for g in glyphs {
        if let Some(o) = font.outline_glyph(g) {
            let b = o.px_bounds();
            o.draw(|x, y, cover| {
                blend_at(img, x0 + b.min.x as i32 + x as i32, y0 + b.min.y as i32 + y as i32, color, cover)
            });
        }
    }
}

/// Blends a colour, covering `cover` of the pixel, into the picture when the place is inside it.
fn blend_at(img: &mut RgbaImage, x: i32, y: i32, c: [u8; 4], cover: f32) {
    if x >= 0
        && y >= 0
        && let Some(p) = img.get_pixel_mut_checked(x as u32, y as u32)
    {
        let a = (c[3] as f32 * cover.clamp(0.0, 1.0)).round() as u8;
        image::Pixel::blend(p, &Rgba([c[0], c[1], c[2], a]));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(w: u32, h: u32) -> RgbaImage {
        RgbaImage::from_fn(w, h, |x, y| Rgba([(x * 7) as u8, (y * 5) as u8, (x * y) as u8, 255]))
    }

    fn c(f: impl Fn(&mut Colors)) -> Colors {
        let mut c = Colors::NONE;
        f(&mut c);
        c
    }

    /// Values worked out by hand.
    #[test]
    fn the_palette_finds_the_nearest_color() {
        let byte = |n: u32| (n.wrapping_mul(2_654_435_761) >> 24) as u8;
        let palette = Palette::new((0..200).map(|i| [byte(i), byte(i + 1000), byte(i + 2000)]).collect());
        let distance = |a: [u8; 3], b: [u8; 3]| (0..3).map(|i| (a[i].abs_diff(b[i]) as u32).pow(2)).sum::<u32>();
        for i in 0..5000 {
            let color = [byte(i * 3), byte(i * 5 + 1), byte(i * 7 + 2)];
            let found = distance(palette.colors[palette.nearest(color) as usize], color);
            assert_eq!(Some(found), palette.colors.iter().map(|c| distance(*c, color)).min());
        }
    }

    #[test]
    fn colours_by_hand() {
        assert_eq!([0, 100, 255].map(|x| tone_value(x, &c(|c| c.brightness = 51))), [51, 131, 255]);
        assert_eq!([0, 100, 255].map(|x| tone_value(x, &c(|c| c.brightness = -51))), [0, 80, 204]);
        assert_eq!([0, 64, 127, 191, 255].map(|x| tone_value(x, &c(|c| c.contrast = 127))), [0, 0, 127, 255, 255]);
        assert_eq!(tone_value(64, &c(|c| c.contrast = 60)), 34);
        assert_eq!(tone_value(64, &c(|c| c.contrast = -60)), 88);
        assert_eq!(tone_value(191, &c(|c| c.contrast = 60)), 255 - 34);
        assert_eq!([0, 64, 255].map(|x| tone_value(x, &c(|c| c.gamma = 2.0))), [0, 128, 255]);
        assert!((0..256).all(|x| tone_value(x, &Colors::NONE) == x as u8));
        assert_eq!(luma([255, 0, 0, 0]), 76);
        let mut i = RgbaImage::from_pixel(1, 1, Rgba([200, 100, 50, 9]));
        adjust_colors(&mut i, &c(|c| c.saturation = -255));
        let l = luma([200, 100, 50, 9]);
        assert!((0..3).all(|k| i[(0, 0)][k].abs_diff(l) <= 1) && i[(0, 0)][3] == 9);
        adjust_colors(&mut i, &c(|c| c.channels = [10, -300, 0]));
        assert_eq!(i[(0, 0)][1], 0);
    }

    #[test]
    fn target_sizes() {
        let r = |w, h, f: &dyn Fn(&mut Resize)| {
            let mut r = Resize { width: w, height: h, ..Default::default() };
            f(&mut r);
            r.target(4000, 3000)
        };
        assert_eq!(r(800.0, 0.0, &|_| ()), (800, 600));
        assert_eq!(r(0.0, 600.0, &|_| ()), (800, 600));
        assert_eq!(r(800.0, 300.0, &|_| ()), (400, 300));
        assert_eq!(r(800.0, 300.0, &|r| r.keep_ratio = false), (800, 300));
        assert_eq!(r(50.0, 0.0, &|r| r.percent = true), (2000, 1500));
        assert_eq!(r(1000.0, 0.0, &|r| r.side = Side::Long), (1000, 750));
        assert_eq!(r(1500.0, 0.0, &|r| r.side = Side::Short), (2000, 1500));
        assert_eq!(r(8000.0, 0.0, &|r| r.no_larger = true), (4000, 3000));
        assert_eq!(r(0.0, 0.0, &|_| ()), (4000, 3000));
    }

    #[test]
    fn what_does_not_fit_into_memory_is_told() {
        let mut a = sample(20, 20);
        let huge = Resize { width: 60_000.0, height: 60_000.0, ..Default::default() };
        assert!(Op::Resize(huge).run(&mut a, None).is_err());
        assert!(Op::Canvas { add: [0, 0, 59_000, 59_000], back: [0; 4] }.run(&mut a, None).is_err());
        assert_eq!(a.dimensions(), (20, 20));
        assert!(panorama(&[RgbaImage::new(1, 9000), RgbaImage::new(60_000, 1)], true).is_none());
    }

    #[test]
    fn four_turns_and_two_flips_change_nothing() {
        let a = sample(13, 7);
        let run = |ops: &[Op]| {
            let mut i = a.clone();
            ops.iter().for_each(|o| o.run(&mut i, None).unwrap());
            i
        };
        assert_eq!(run(&[Op::Right, Op::Right, Op::Half]), a);
        assert_eq!(run(&[Op::Left, Op::Right]), a);
        assert_eq!(run(&[Op::FlipH, Op::FlipV, Op::Half]), a);
        assert_eq!(run(&[Op::Turn { degrees: 90.0, back: [0; 4] }]), run(&[Op::Right]));
        assert_eq!(run(&[Op::Swap([2, 1, 0]), Op::Swap([2, 1, 0]), Op::Negative(None), Op::Negative(None)]), a);
        assert_eq!(run(&[Op::Frame(vec![(3, [9; 4]), (2, [1, 2, 3, 255])]), Op::Trim(0)]).dimensions(), (17, 11));
    }

    #[test]
    fn every_effect_works_on_small_and_large() {
        for size in [(1, 1), (2, 3), (64, 40)] {
            for (e, name, low, high, usual) in EFFECTS {
                for n in [low, high, usual] {
                    let mut i = sample(size.0, size.1);
                    Op::Effect(*e, *n).run(&mut i, None).unwrap();
                    assert_eq!(i.dimensions(), size, "{name}");
                }
            }
        }
        let mut i = sample(40, 40);
        Op::Fill([1, 2, 3, 4]).run(&mut i, Some([10, 10, 5, 5])).unwrap();
        assert_eq!((i[(10, 10)].0, i[(9, 9)]), ([1, 2, 3, 4], sample(40, 40)[(9, 9)]));
    }

    /// Values worked out by hand.
    #[test]
    fn effects_by_hand() {
        let run = |e, n, rows: &[[u8; 3]]| {
            let mut i = RgbaImage::from_fn(3, 3, |x, y| {
                let v = rows[y as usize][x as usize];
                Rgba([v, v, v, 7])
            });
            Op::Effect(e, n).run(&mut i, None).unwrap();
            i
        };
        let dot = [[0, 0, 0], [0, 80, 0], [0, 0, 0]];
        assert_eq!(run(Effect::Blur, 50, &dot)[(1, 1)].0, [40, 40, 40, 7]);
        assert_eq!(run(Effect::Emboss, 100, &dot)[(1, 1)].0, [48, 48, 48, 7]);
        assert_eq!(run(Effect::Edges, 1, &dot)[(1, 1)].0, [160, 160, 160, 7]);
        assert_eq!(run(Effect::Median, 3, &dot)[(1, 1)].0, [0, 0, 0, 7]);
        assert_eq!(run(Effect::Sepia, 1, &dot)[(1, 1)].0, [133, 100, 47, 7]);
        assert_eq!(run(Effect::Pixelize, 2, &[[1, 2, 3], [4, 5, 6], [7, 8, 9]])[(0, 2)][0], 5);
        assert_eq!(run(Effect::Button3d, 1, &[[100; 3]; 3])[(0, 1)][0], ((255 * 65 + 190 * 100) >> 8) as u8);
        let mut i =
            RgbaImage::from_fn(2, 1, |x, _| if x == 0 { Rgba([200, 40, 40, 7]) } else { Rgba([80, 60, 40, 7]) });
        Op::Effect(Effect::RedEye, 20).run(&mut i, None).unwrap();
        assert_eq!((i[(0, 0)].0, i[(1, 0)].0), ([95, 95, 95, 7], [80, 60, 40, 7]));
        // a flat grey and a grey ramp from 50 to 200
        let mut i = RgbaImage::from_pixel(9, 9, Rgba([90, 90, 90, 7]));
        Op::Auto.run(&mut i, None).unwrap();
        assert_eq!(i[(0, 0)].0, [127, 127, 127, 7]);
        let mut i = RgbaImage::from_fn(151, 4, |x, _| {
            let v = 50 + x as u8;
            Rgba([v, v, v, 255])
        });
        Op::Auto.run(&mut i, None).unwrap();
        assert_eq!([0, 12, 60, 150].map(|x| i[(x, 0)][0]), [0, 29, 106, 255]);
        for c in [[0.2, 0.5, 0.9], [1.0, 0.0, 0.3], [0.4, 0.4, 0.1]] {
            assert!(hsi_to_rgb(rgb_to_hsi(c)).iter().zip(c).all(|(a, b)| (a - b).abs() < 1e-9));
        }
    }

    #[test]
    fn fewer_colours() {
        for (colors, dither, gray) in [(2, true, true), (16, false, false), (256, true, false), (256, false, true)] {
            let mut i = sample(60, 60);
            Op::Depth { colors, dither, gray }.run(&mut i, None).unwrap();
            let n = count_colors(&i);
            assert!(n > 1 && n <= colors as usize, "{n} of {colors}");
        }
    }

    #[test]
    fn corners_and_text() {
        assert_eq!(place_in_corner((100, 80), (10, 20), 3, [5, 5]), [85, 55]);
        assert_eq!(place_in_corner((100, 80), (10, 20), 4, [0, 0]), [45, 30]);
        let mut i = sample(100, 80);
        Op::CropAt { size: [30, 20], at: [0, 0], corner: 3 }.run(&mut i, None).unwrap();
        assert_eq!((i.dimensions(), i[(0, 0)]), ((30, 20), sample(100, 80)[(70, 60)]));
        let mut i = RgbaImage::from_pixel(200, 60, Rgba([0, 0, 0, 255]));
        Op::Text(Text { text: "Äж g".into(), size: 30.0, offset: [0, 0], ..Default::default() })
            .run(&mut i, None)
            .unwrap();
        assert!(i.pixels().filter(|p| p[0] > 200).count() > 50);
        let p = panorama(&[sample(10, 10), sample(10, 20)], false).unwrap();
        assert_eq!(p.dimensions(), (30, 20));
    }
}
