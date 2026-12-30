//! Everything that changes a picture.
use crate::lang::{mark, tf, tr};
use ab_glyph::{Font, FontArc, Glyph, PxScale, ScaleFont, point};
use fast_image_resize as fir;
use image::{Rgba, RgbaImage, imageops};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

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
    pub fn target(&self, width: u32, height: u32) -> (u32, u32) {
        let (float_width, float_height) = (width as f32, height as f32);
        let (width_factor, height_factor) = self.factors(float_width, float_height);
        if self.no_larger && (width_factor > 1.0 || height_factor > 1.0) {
            return (width, height);
        }
        let scaled_side = |side: f32, factor: f32| ((side * factor).round() as u32).clamp(1, 60_000);
        (scaled_side(float_width, width_factor), scaled_side(float_height, height_factor))
    }

    /// The factors for width and height, from the size of the picture.
    fn factors(&self, float_width: f32, float_height: f32) -> (f32, f32) {
        match self.side {
            Side::Long => {
                let factor = self.width / float_width.max(float_height);
                (factor, factor)
            }
            Side::Short => {
                let factor = self.width / float_width.min(float_height);
                (factor, factor)
            }
            Side::Both => {
                let (width_factor, height_factor) = if self.percent {
                    (self.width / 100.0, self.height / 100.0)
                } else {
                    (self.width / float_width, self.height / float_height)
                };
                self.fit(width_factor, height_factor)
            }
        }
    }

    /// Both sides are free: a zero one follows from the other, and the proportions may be kept.
    fn fit(&self, width_factor: f32, height_factor: f32) -> (f32, f32) {
        match (width_factor > 0.0, height_factor > 0.0) {
            (false, false) => (1.0, 1.0),
            (true, false) => (width_factor, if self.keep_ratio { width_factor } else { 1.0 }),
            (false, true) => (if self.keep_ratio { height_factor } else { 1.0 }, height_factor),
            // both given and the proportions kept: it fits into them
            _ if self.keep_ratio => (width_factor.min(height_factor), width_factor.min(height_factor)),
            _ => (width_factor, height_factor),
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
    pub fn scaled(&self, factor: f32) -> Op {
        let scale_value = |value: i32| (value as f32 * factor).round() as i32;
        let mut op = self.clone();
        match &mut op {
            Op::Effect(
                Effect::Median | Effect::Explosion | Effect::Pixelize | Effect::RainDrops | Effect::Button3d,
                amount,
            ) => {
                *amount = scale_value(*amount).max(1);
            }
            Op::Canvas { add, .. } => *add = add.map(scale_value),
            Op::Frame(rings) => rings.iter_mut().for_each(|ring| ring.0 = (ring.0 as f32 * factor).ceil() as u32),
            Op::Text(text) => {
                text.size *= factor;
                text.offset = text.offset.map(scale_value);
            }
            Op::Overlay { at, .. } => *at = at.map(scale_value),
            _ => {}
        }
        op
    }

    /// Changes the picture, or the part given where the size stays.
    pub fn run(&self, img: &mut RgbaImage, part: Option<Rect>) -> Result<(), String> {
        if let Some([x, y, width, height]) = part.filter(|_| self.in_place()) {
            let mut cut = imageops::crop_imm(img, x, y, width, height).to_image();
            self.run(&mut cut, None)?;
            imageops::replace(img, &cut, x as i64, y as i64);
            return Ok(());
        }
        match self {
            Op::Colors(colors) => adjust_colors(img, colors),
            Op::Gray => for_each_pixel(img, |pixel| {
                let gray_level = (gray_value(pixel) + 0.5) as u8;
                [gray_level, gray_level, gray_level, pixel[3]]
            }),
            Op::Negative(None) => {
                for_each_pixel(img, |pixel| [255 - pixel[0], 255 - pixel[1], 255 - pixel[2], pixel[3]])
            }
            Op::Negative(Some(channel)) => for_each_pixel(img, |mut pixel| {
                pixel[*channel as usize % 3] ^= 255;
                pixel
            }),
            Op::Swap(order) => for_each_pixel(img, |pixel| {
                [pixel[order[0] as usize], pixel[order[1] as usize], pixel[order[2] as usize], pixel[3]]
            }),
            Op::Channel(channel) => for_each_pixel(img, |pixel| {
                let value = pixel[*channel as usize];
                [value, value, value, 255]
            }),
            Op::Depth { colors, dither, gray } => reduce_colors(img, *colors, *dither, *gray),
            Op::Auto => auto_colors(img),
            Op::Effect(effect, strength) => run_effect(img, *effect, *strength),
            Op::Plugin(name, strength) => *img = crate::plugin::run_effect(name, *strength, img)?,
            Op::Right => *img = quarter_turn(img, true),
            Op::Left => *img = quarter_turn(img, false),
            Op::Half => imageops::rotate180_in_place(img),
            Op::FlipH => imageops::flip_horizontal_in_place(img),
            Op::FlipV => imageops::flip_vertical_in_place(img),
            Op::Turn { degrees, back } => *img = rotate_by_degrees(img, *degrees, *back)?,
            Op::Resize(settings) => resize_picture(img, settings)?,
            Op::Crop([x, y, width, height]) => {
                let (x, y) = (*x.min(&(img.width() - 1)), *y.min(&(img.height() - 1)));
                *img = imageops::crop_imm(img, x, y, (*width).max(1), (*height).max(1)).to_image();
            }
            Op::CropAt { size: [width, height], at, corner } => {
                let [x, y] = place_in_corner(img.dimensions(), (*width, *height), *corner, *at);
                // the part of it that is in the picture
                let inside = |start: i32, length: u32, side: u32| {
                    let (from, to) = (start.max(0) as i64, (start as i64 + length as i64).min(side as i64));
                    (from < to).then_some((from as u32, (to - from) as u32))
                };
                let (Some((x, w)), Some((y, h))) = (inside(x, *width, img.width()), inside(y, *height, img.height()))
                else {
                    let (w, h) = img.dimensions();
                    return Err(tf(
                        "The part to crop to lies outside of the picture: {} × {} at {}, {}, but the picture has {} × {}.",
                        &[width, height, &x, &y, &w, &h],
                    ));
                };
                *img = imageops::crop_imm(img, x, y, w, h).to_image();
            }
            Op::Trim(near) => {
                if let Some([x, y, width, height]) = find_border(img, *near) {
                    *img = imageops::crop_imm(img, x, y, width, height).to_image();
                }
            }
            Op::Canvas { add, back } => add_canvas(img, *add, *back)?,
            Op::Frame(rings) => {
                for (ring_width, back) in rings.iter().rev().filter(|ring| ring.0 > 0) {
                    let amount = *ring_width as i32;
                    Op::Canvas { add: [amount; 4], back: *back }.run(img, None)?;
                }
            }
            Op::Text(text) => write_text(img, text)?,
            Op::Overlay { file, corner, at, percent } => {
                let mut overlay_image = Arc::unwrap_or_clone(crate::img::load(file, 0, true)?.frames.swap_remove(0).0);
                for_each_pixel(&mut overlay_image, |[r, g, b, a]| [r, g, b, (a as u32 * *percent as u32 / 100) as u8]);
                let [x, y] = place_in_corner(img.dimensions(), overlay_image.dimensions(), *corner, *at);
                imageops::overlay(img, &overlay_image, x as i64, y as i64);
            }
            Op::Replace { from, to, near } => for_each_pixel(img, |pixel| {
                if (0..3).all(|i| pixel[i].abs_diff(from[i]) <= *near) {
                    [to[0], to[1], to[2], pixel[3]]
                } else {
                    pixel
                }
            }),
            Op::Fill(color) => for_each_pixel(img, |_| *color),
        }
        Ok(())
    }
}

/// Where something of a size begins when it is put into a corner, moved by `at` to the inside.
fn place_in_corner(outer: (u32, u32), small: (u32, u32), corner: Corner, at: [i32; 2]) -> [i32; 2] {
    let (free_x, free_y) = (outer.0 as i32 - small.0 as i32, outer.1 as i32 - small.1 as i32);
    match corner {
        1 => [free_x - at[0], at[1]],
        2 => [at[0], free_y - at[1]],
        3 => [free_x - at[0], free_y - at[1]],
        4 => [free_x / 2 + at[0], free_y / 2 + at[1]],
        _ => at,
    }
}

fn for_each_pixel(img: &mut RgbaImage, transform: impl Fn([u8; 4]) -> [u8; 4] + Sync) {
    img.par_chunks_mut(1 << 16).for_each(|part| {
        for pixel in part.as_chunks_mut::<4>().0 {
            *pixel = transform(*pixel);
        }
    });
}

/// The brightness for greyscale and the effects.
fn gray_value(pixel: [u8; 4]) -> f64 {
    0.59 * pixel[1] as f64 + 0.3 * pixel[0] as f64 + 0.11 * pixel[2] as f64
}

pub fn luma(pixel: [u8; 4]) -> u8 {
    ((77 * pixel[0] as u32 + 151 * pixel[1] as u32 + 28 * pixel[2] as u32) >> 8) as u8
}

/// Brightness, contrast and gamma of one value, in this order.
fn tone_value(x: i32, colors: &Colors) -> u8 {
    let mut x = x;
    let brightness = colors.brightness.clamp(-255, 255);
    x = if brightness >= 0 { x + (255 - x) * brightness / 255 } else { x * (brightness + 255) / 255 };
    let contrast = colors.contrast.clamp(-127, 127) as f32;
    if contrast != 0.0 {
        // a curve for the dark half, mirrored for the bright one
        let low = if x > 127 { 255 - x } else { x } as f32;
        let curved = if contrast < 0.0 {
            127.0 * (low.max(1.0) / 127.0).powf((contrast + 127.0) / 127.0)
        } else {
            127.0 * (low / 127.0).powf(127.0 / (127.0 - contrast).max(1.0))
        };
        let curved = curved.clamp(0.0, 255.0) as i32;
        x = if x > 127 { 255 - curved } else { curved };
    }
    let gamma = colors.gamma.clamp(0.01, 6.99);
    if gamma != 1.0 {
        x = (255.0 * (x as f32 / 255.0).powf(1.0 / gamma) + 0.5) as i32;
    }
    x.clamp(0, 255) as u8
}

fn adjust_colors(img: &mut RgbaImage, colors: &Colors) {
    let table: Vec<u8> = (0..256).map(|x| tone_value(x, colors)).collect();
    let saturation = colors.saturation.clamp(-255, 255);
    for_each_pixel(img, |pixel| {
        let mut result = [table[pixel[0] as usize], table[pixel[1] as usize], table[pixel[2] as usize], pixel[3]];
        let luma_value = luma(result) as i32;
        for (channel, add) in result.iter_mut().zip(colors.channels) {
            let value = if saturation == 0 {
                *channel as i32
            } else {
                (((saturation + 256) * *channel as i32 - luma_value * saturation + 127) / 256).clamp(0, 255)
            };
            *channel = (value + add).clamp(0, 255) as u8;
        }
        result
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
        let low = [cell >> 10, cell >> 5 & 31, cell & 31].map(|cell_index| cell_index * 8);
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
        let quantizer = color_quant::NeuQuant::new(speed, count, &sample);
        Self::new(quantizer.color_map_rgb().as_chunks::<3>().0.to_vec())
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

fn reduce_colors(img: &mut RgbaImage, count: u16, dither: bool, gray: bool) {
    let count = count.clamp(2, 256) as usize;
    if gray {
        for_each_pixel(img, |pixel| {
            let level = luma(pixel);
            [level, level, level, pixel[3]]
        });
    }
    let palette = if gray || count == 2 {
        Palette::new((0..count).map(|index| [(index * 255 / (count - 1)) as u8; 3]).collect())
    } else {
        Palette::of_picture(img, count)
    };
    if !dither {
        for_each_pixel(img, |[r, g, b, a]| {
            let [r, g, b] = palette.colors[palette.nearest([r, g, b]) as usize];
            [r, g, b, a]
        });
        return;
    }
    // Floyd-Steinberg: the error of each pixel goes on to its neighbours
    let width = img.width() as usize;
    let (mut this_row, mut next_row) = (vec![[0i32; 3]; width + 2], vec![[0i32; 3]; width + 2]);
    for row in img.chunks_exact_mut(width * 4) {
        for (x, pixel) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let want: [u8; 3] =
                std::array::from_fn(|i| (pixel[i] as i32 + this_row[x + 1][i] / 16).clamp(0, 255) as u8);
            let got = palette.colors[palette.nearest(want) as usize];
            pixel[..3].copy_from_slice(&got);
            for i in 0..3 {
                let error = want[i] as i32 - got[i] as i32;
                this_row[x + 2][i] += error * 7;
                next_row[x][i] += error * 3;
                next_row[x + 1][i] += error * 5;
                next_row[x + 2][i] += error;
            }
        }
        std::mem::swap(&mut this_row, &mut next_row);
        next_row.fill([0; 3]);
    }
}

pub fn histogram(img: &RgbaImage) -> [[u32; 256]; 4] {
    let empty = || Box::new([[0u32; 256]; 4]);
    *img.par_chunks(1 << 20)
        .fold(empty, |mut counts, part| {
            for pixel in part.as_chunks::<4>().0 {
                for (i, value) in [pixel[0], pixel[1], pixel[2], luma(*pixel)].into_iter().enumerate() {
                    counts[i][value as usize] += 1;
                }
            }
            counts
        })
        .reduce(empty, |mut total, other| {
            total
                .iter_mut()
                .flatten()
                .zip(other.iter().flatten())
                .for_each(|(total_count, other_count)| *total_count += other_count);
            total
        })
}

/// Hue, saturation and intensity (the mean of the channels), all from 0 to 1.
fn rgb_to_hsi(color: [f64; 3]) -> [f64; 3] {
    let color = color.map(|value| value.clamp(0.0, 1.0));
    let mean = color.iter().sum::<f64>() / 3.0;
    let (low, high) = (color.iter().copied().fold(1.0, f64::min), color.iter().copied().fold(0.0, f64::max));
    if low == high {
        return [0.0, 0.0, mean];
    }
    let saturation =
        if high < 1.0 && low > 0.0 { ((mean - low) / mean).max((high - mean) / (1.0 - mean)) } else { 1.0 };
    let [r, g, b] = color.map(|value| (value - low) / (high - low));
    let hue = if r == 1.0 {
        g - b
    } else if g == 1.0 {
        2.0 + b - r
    } else {
        4.0 + r - g
    };
    [(hue / 6.0).rem_euclid(1.0), saturation, mean]
}

fn hsi_to_rgb([hue, saturation, mean]: [f64; 3]) -> [f64; 3] {
    let mean = mean.clamp(0.0, 1.0);
    let wave = |shift: f64| ((hue * 6.0 + shift).rem_euclid(6.0) - 3.0).abs();
    // the full colour of this hue, made darker or brighter until it has the intensity
    let full = [wave(0.0) - 1.0, 2.0 - wave(1.0), 2.0 - wave(-1.0)].map(|value| value.clamp(0.0, 1.0));
    let full_mean = full.iter().sum::<f64>() / 3.0;
    full.map(|value| {
        let shaded = if mean <= full_mean {
            value * mean / full_mean
        } else {
            1.0 - (1.0 - value) * (1.0 - mean) / (1.0 - full_mean)
        };
        mean + (shaded - mean) * saturation.clamp(0.0, 1.0)
    })
}

/// Moves values so that `dark` becomes `black` and `light` becomes `white`.
fn stretch(x: f64, dark: f64, light: f64, black: f64, white: f64) -> f64 {
    let (mut x, mut dark_point) = (x, 0.0);
    if black < light {
        x = if x > black { (x - black) * (white - black) / (light - black) + black } else { x };
        dark_point = (dark - black) * (white - black) / (light - black) + black;
    }
    if x < white && white != dark_point {
        x = white - (white - x) * (white - black) / (white - dark_point);
    }
    x.clamp(0.0, 1.0)
}

/// Brightness bins of the picture: per value how many pixels there are and the sum of their channels.
fn brightness_bins(img: &RgbaImage) -> Vec<[u64; 4]> {
    img.par_chunks(1 << 20)
        .fold(zero_bins, |mut bins, part| {
            for pixel in part.as_chunks::<4>().0 {
                let bin = &mut bins[(pixel[0] as usize + pixel[1] as usize + pixel[2] as usize) / 3];
                bin[3] += 1;
                (0..3).for_each(|i| bin[i] += pixel[i] as u64);
            }
            bins
        })
        .reduce(zero_bins, |mut total, other| {
            total
                .iter_mut()
                .flatten()
                .zip(other.iter().flatten())
                .for_each(|(total_value, other_value)| *total_value += other_value);
            total
        })
}

fn zero_bins() -> Vec<[u64; 4]> {
    vec![[0u64; 4]; 256]
}

/// The outermost brightness values that at least `least` pixels have.
fn bin_ends(bins: &[[u64; 4]], least: f64) -> (usize, usize) {
    let has = |index: &usize| bins[*index][3] as f64 >= least;
    let (first, last) = ((0..256).find(has).unwrap_or(255), (0..256).rev().find(has).unwrap_or(0));
    let (first, last) = (first.min(last) as i32, first.max(last) as i32);
    let (first, last) = if first == last { (first - 1, last + 1) } else { (first, last) };
    (first.clamp(0, 254) as usize, last.clamp(1, 255) as usize)
}

/// Rare values at the ends do not count; the more rare ones there are, the lower the limit.
fn tone_range(bins: &[[u64; 4]], pixels: u64) -> (usize, usize) {
    let mean = pixels as f64 / 256.0 * 0.066666;
    let (first, last) = bin_ends(bins, 1.0);
    let rare: Vec<f64> = bins[first..last].iter().map(|bin| bin[3] as f64).filter(|count| *count < mean).collect();
    let ratio = if rare.is_empty() { 0.0 } else { rare.iter().sum::<f64>() / rare.len() as f64 / mean };
    let share = ((rare.len() as f64 / (last - first) as f64).powi(5) * 3.0).min(1.0);
    bin_ends(bins, (mean - (mean - ratio) * share).max(mean * 0.1))
}

/// The average colours of the values up to `low_end` and from `high_end` on, each brought to the brightness of its end.
fn end_levels(bins: &[[u64; 4]], low_end: usize, high_end: usize) -> ([f64; 3], [f64; 3]) {
    let color = |part: &[[u64; 4]]| {
        let count = part.iter().map(|bin| bin[3]).sum::<u64>().max(1) as f64;
        std::array::from_fn(|i| part.iter().map(|bin| bin[i]).sum::<u64>() as f64 / count / 255.0)
    };
    let level = |level_color: [f64; 3], to: f64| {
        let [hue, saturation, _] = rgb_to_hsi(level_color);
        hsi_to_rgb([hue, saturation, to])
    };
    let (low, high) = (low_end as f64 / 255.0, high_end as f64 / 255.0);
    (level(color(&bins[..=low_end]), low), level(color(&bins[high_end..]), high))
}

/// Black and white points: the ends without the tint they share, and what remains of the tints.
fn tint_points(dark: [f64; 3], light: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    let least = dark[0].min(dark[1]).min(dark[2]);
    let most = light[0].max(light[1]).max(light[2]);
    // what remains of the tints: nothing where both ends have the same hue
    let (mut black, mut white) =
        (dark.map(|value| value - least), light.map(|value| if most > 0.0 { value / most } else { 0.0 }));
    let (black_hsi, white_hsi) = (rgb_to_hsi(black), rgb_to_hsi(white));
    let apart = (black_hsi[0] - white_hsi[0]).abs();
    let keep = (apart.min(1.0 - apart) * 6.0).min(1.0).powi(3);
    if keep < 1.0 {
        black = hsi_to_rgb([black_hsi[0], black_hsi[1], black_hsi[2] * keep]);
        white = hsi_to_rgb([white_hsi[0], white_hsi[1], 1.0 - (1.0 - white_hsi[2]) * keep]);
    }
    (black, white)
}

fn channel_mean(color: [f64; 3]) -> f64 {
    color.iter().sum::<f64>() / 3.0
}

/// Gamma for the dark half: it becomes brighter or darker until its middle is at a third.
fn dark_gamma(bins: &[[u64; 4]], low: f64, high: f64, black: [f64; 3], white: [f64; 3]) -> f64 {
    let (black_mean, white_mean) = (channel_mean(black), channel_mean(white));
    let mut half = [0u64; 128];
    for (i, bin) in bins.iter().enumerate() {
        let value = (stretch(i as f64 / 255.0, low, high, black_mean, white_mean) * 255.0) as usize;
        if value < 128 {
            half[value] += bin[3];
        }
    }
    let (all, mut running) = (half.iter().sum::<u64>(), 0);
    let middle = half.iter().position(|value| {
        running += value;
        running * 2 > all
    });
    let middle = middle.unwrap_or(0) as f64 / 255.0;
    if middle < 0.333 { (0.333f64.ln() / middle.ln()).clamp(2.0 / 3.0, 1.5) } else { 1.0 }
}

/// Stretches one pixel between the ends of the picture, then brightens or darkens it by `gamma`.
fn level_pixel(
    pixel: [u8; 4],
    dark: [f64; 3],
    light: [f64; 3],
    black: [f64; 3],
    white: [f64; 3],
    gamma: f64,
) -> [u8; 4] {
    let stretched: [f64; 3] =
        std::array::from_fn(|i| stretch(pixel[i] as f64 / 255.0, dark[i], light[i], black[i], white[i]));
    let old_mean = channel_mean(stretched);
    let new_mean = if old_mean > 0.5 { old_mean } else { (old_mean * 2.0).powf(gamma) * 0.5 };
    let stretched = stretched.map(|value| {
        if old_mean <= 0.0 || old_mean >= 1.0 {
            value
        } else if new_mean <= old_mean {
            value * new_mean / old_mean
        } else {
            (1.0 - (1.0 - value) * (1.0 - new_mean) / (1.0 - old_mean) + value * new_mean / old_mean) * 0.5
        }
    });
    let [r, g, b] = stretched.map(|value| (value.clamp(0.0, 1.0) * 255.0) as u8);
    [r, g, b, pixel[3]]
}

/// Automatic colours: black and white point with their tints, then the dark half, then the saturation.
fn auto_colors(img: &mut RgbaImage) {
    let bins = brightness_bins(img);
    let (low_end, high_end) = tone_range(&bins, img.width() as u64 * img.height() as u64);
    let (dark, light) = end_levels(&bins, low_end, high_end);
    let (black, white) = tint_points(dark, light);
    let (low, high) = (low_end as f64 / 255.0, high_end as f64 / 255.0);
    let gamma = dark_gamma(&bins, low, high, black, white);
    for_each_pixel(img, |pixel| level_pixel(pixel, dark, light, black, white, gamma));
    // pale pictures get more colour
    if let Some(gamma) = pale_gamma(img) {
        for_each_pixel(img, |pixel| saturate_pixel(pixel, gamma));
    }
}

/// Gamma for the saturation of a pale picture; None when it has enough colour already.
fn pale_gamma(img: &RgbaImage) -> Option<f64> {
    let share = |pixel: &[u8; 4]| {
        let [_, saturation, mean] = rgb_to_hsi([pixel[0], pixel[1], pixel[2]].map(|value| value as f64 / 255.0));
        (saturation * mean.min(1.0 - mean) * 2.0 * 255.0) as usize
    };
    let strong = img
        .par_chunks(1 << 20)
        .fold(zero_bins, |mut counts, part| {
            part.as_chunks::<4>().0.iter().for_each(|pixel| counts[share(pixel)][0] += 1);
            counts
        })
        .reduce(zero_bins, |mut total, other| {
            total.iter_mut().zip(other).for_each(|(total_bin, other_bin)| total_bin[0] += other_bin[0]);
            total
        });
    let least = strong[1..].iter().map(|bin| bin[0]).sum::<u64>() as f64 / 2550.0;
    let top = strong.iter().rposition(|bin| bin[0] as f64 >= least).unwrap_or(0) as f64 / 255.0;
    if top <= 0.0 || top >= 0.333 {
        return None;
    }
    Some(0.333f64.ln() / top.ln())
}

/// Raises the saturation of one pixel along the curve of `gamma`.
fn saturate_pixel(pixel: [u8; 4], gamma: f64) -> [u8; 4] {
    let [hue, saturation, mean] = rgb_to_hsi([pixel[0], pixel[1], pixel[2]].map(|value| value as f64 / 255.0));
    let saturation = saturation + (1.0 - (0.5 - saturation).abs() * 2.0) * (saturation.powf(gamma) - saturation);
    let [r, g, b] = hsi_to_rgb([hue, saturation, mean]).map(|value| (value * 255.0) as u8);
    [r, g, b, pixel[3]]
}

pub fn count_colors(img: &RgbaImage) -> usize {
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
    // one bit for each of the 16.7 million colours
    let bits: Vec<AtomicU64> = (0..1 << 18).map(|_| AtomicU64::new(0)).collect();
    img.par_chunks(1 << 18).for_each(|part| {
        for pixel in part.as_chunks::<4>().0 {
            let color_index = (pixel[0] as usize) << 16 | (pixel[1] as usize) << 8 | pixel[2] as usize;
            let (cell, bit) = (&bits[color_index >> 6], 1 << (color_index & 63));
            if cell.load(Relaxed) & bit == 0 {
                cell.fetch_or(bit, Relaxed);
            }
        }
    });
    bits.iter().map(|word| word.load(Relaxed).count_ones() as usize).sum()
}

/// Every pixel with its place.
fn for_each_pixel_at(img: &mut RgbaImage, transform: impl Fn(i32, i32, [u8; 4]) -> [u8; 4] + Sync) {
    let row_bytes = img.width() as usize * 4;
    img.par_chunks_mut(row_bytes).enumerate().for_each(|(y, row)| {
        for (x, pixel) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            *pixel = transform(x as i32, y as i32, *pixel);
        }
    });
}

/// New pixels made from the old picture: `transform(x, y)`.
fn map_pixels(img: &mut RgbaImage, transform: impl Fn(i32, i32, &RgbaImage) -> [u8; 4] + Sync) {
    let (width, height) = img.dimensions();
    let mut new = RgbaImage::new(width, height);
    new.par_chunks_mut(width as usize * 4).enumerate().for_each(|(y, row)| {
        for (x, pixel) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            *pixel = transform(x as i32, y as i32, img);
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
    let mut hash = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77);
    hash = (hash ^ hash >> 15).wrapping_mul(0xC2B2_AE3D);
    hash ^ hash >> 13
}

fn run_effect(img: &mut RgbaImage, effect: Effect, strength: i32) {
    match effect {
        Effect::Sharpen => sharpen(img, strength),
        Effect::Blur => blur(img, strength),
        Effect::Emboss => emboss(img, strength),
        Effect::Edges => edges(img, strength),
        Effect::Median => median(img, strength),
        Effect::OilPaint => oil_paint(img, strength),
        Effect::Explosion => explosion(img, strength),
        Effect::Pixelize => pixelize(img, strength),
        Effect::Sepia => sepia(img),
        Effect::RainDrops => rain_drops(img, strength),
        Effect::Button3d => button_3d(img, strength),
        Effect::RedEye => red_eye(img, strength),
    }
}

fn to_byte(value: i32) -> u8 {
    value.clamp(0, 255) as u8
}

fn sharpen(img: &mut RgbaImage, strength: i32) {
    let (width, height) = (img.width() as i32, img.height() as i32);
    let clamped = strength.clamp(1, 99);
    map_pixels(img, |x, y, source| {
        let pixel = pixel_at(source, x, y);
        // the outermost pixels stay
        if x == 0 || y == 0 || x == width - 1 || y == height - 1 {
            return pixel;
        }
        let sum = around(source, x, y);
        let sharpened =
            |i: usize| to_byte(pixel[i] as i32 + ((8 * pixel[i] as i32 - sum[i]) * clamped).div_euclid(200));
        [sharpened(0), sharpened(1), sharpened(2), pixel[3]]
    });
}

fn blur(img: &mut RgbaImage, strength: i32) {
    let (width, height) = (img.width() as i32, img.height() as i32);
    let factor = strength.clamp(1, 99) as f64 / 100.0;
    map_pixels(img, |x, y, source| {
        let pixel = pixel_at(source, x, y);
        if x == 0 || y == 0 || x == width - 1 || y == height - 1 {
            return pixel;
        }
        let sum = around(source, x, y);
        let blended = |i: usize| (sum[i] as f64 / 8.0 * factor + pixel[i] as f64 * (1.0 - factor)) as u8;
        [blended(0), blended(1), blended(2), pixel[3]]
    });
}

/// Both emboss and edges compare with the neighbours to the right and above.
fn emboss(img: &mut RgbaImage, strength: i32) {
    map_pixels(img, |x, y, source| {
        let (pixel, neighbor) = (pixel_at(source, x, y), pixel_at(source, x + 1, y - 1));
        let shade = |i: usize| ((128.0 - (pixel[i] as f64 - neighbor[i] as f64) * strength as f64 * 0.01) as i32).abs();
        let value = to_byte((shade(0) + shade(1) + shade(2)) / 3);
        [value, value, value, pixel[3]]
    });
}

fn edges(img: &mut RgbaImage, strength: i32) {
    map_pixels(img, |x, y, source| {
        let (pixel, right_neighbor, above_neighbor) =
            (pixel_at(source, x, y), pixel_at(source, x + 1, y), pixel_at(source, x, y - 1));
        let edge = |i: usize| {
            let (right_diff, above_diff) =
                (pixel[i] as i32 - right_neighbor[i] as i32, pixel[i] as i32 - above_neighbor[i] as i32);
            to_byte((((right_diff * right_diff + above_diff * above_diff) << strength.clamp(0, 5)) as f64).sqrt() as i32)
        };
        [edge(0), edge(1), edge(2), pixel[3]]
    });
}

fn median(img: &mut RgbaImage, strength: i32) {
    let (width, height) = (img.width() as i32, img.height() as i32);
    let radius = (strength / 2).clamp(1, 4);
    map_pixels(img, |x, y, source| {
        let mut lists = [[0u8; 81]; 3];
        let mut len = 0;
        for y in (y - radius).max(0)..=(y + radius).min(height - 1) {
            for x in (x - radius).max(0)..=(x + radius).min(width - 1) {
                let neighbor = pixel_at(source, x, y);
                (0..3).for_each(|i| lists[i][len] = neighbor[i]);
                len += 1;
            }
        }
        let medians = lists.map(|mut list| {
            let (smaller, middle, _) = list[..len].select_nth_unstable(len / 2);
            // without a middle one, the mean of the two around it
            if len % 2 == 1 { *middle } else { ((*middle as u32 + *smaller.iter().max().unwrap() as u32) / 2) as u8 }
        });
        [medians[0], medians[1], medians[2], pixel_at(source, x, y)[3]]
    });
}

fn oil_paint(img: &mut RgbaImage, strength: i32) {
    let (width, height) = (img.width() as i32, img.height() as i32);
    let (radius, levels) = ((strength / 50).clamp(1, 5), strength.clamp(10, 255));
    map_pixels(img, |x, y, source| {
        // the most common brightness around, and the mean colour of it
        let mut bins = [[0u32; 4]; 256];
        for y in (y - radius).max(0)..=(y + radius).min(height - 1) {
            for x in (x - radius).max(0)..=(x + radius).min(width - 1) {
                let sample = pixel_at(source, x, y);
                let gray = gray_value(sample) as u8;
                let slot = &mut bins[(gray as i32 * levels / 255) as usize];
                (0..3).for_each(|i| slot[i] += sample[i] as u32);
                slot[3] += 1;
            }
        }
        let best = bins[..=levels as usize].iter().rev().max_by_key(|bin| bin[3]).unwrap();
        [(best[0] / best[3]) as u8, (best[1] / best[3]) as u8, (best[2] / best[3]) as u8, pixel_at(source, x, y)[3]]
    });
}

fn explosion(img: &mut RgbaImage, strength: i32) {
    let (width, height) = (img.width() as i32, img.height() as i32);
    let reach = strength.max(2).min(width.min(height) / 4);
    for y in 0..height {
        for x in 0..width {
            let random = noise(x, y);
            let moved = |value: i32, random: u32, end: i32| {
                (value + (random % (2 * reach as u32 + 1)) as i32 - reach).clamp(0, end - 1) as u32
            };
            let (from, target) = ((x as u32, y as u32), (moved(x, random, width), moved(y, random >> 16, height)));
            let (from_pixel, target_pixel) = (*img.get_pixel(from.0, from.1), *img.get_pixel(target.0, target.1));
            img.put_pixel(from.0, from.1, target_pixel);
            img.put_pixel(target.0, target.1, from_pixel);
        }
    }
}

fn pixelize(img: &mut RgbaImage, strength: i32) {
    let (width, height) = (img.width() as i32, img.height() as i32);
    let block = strength.max(2);
    // the squares begin at the bottom left and get the colour of their middle
    let middle = |position: i32, end: i32| position / block * block + block.min(end - 1 - position / block * block) / 2;
    map_pixels(img, |x, y, source| pixel_at(source, middle(x, width), height - 1 - middle(height - 1 - y, height)));
}

fn sepia(img: &mut RgbaImage) {
    for_each_pixel(img, |pixel| {
        let gray_level = (gray_value(pixel) + 0.5) as i32;
        [to_byte(gray_level + 53), to_byte((gray_level + 20).max(30)), to_byte((gray_level - 33).max(30)), pixel[3]]
    });
}

fn button_3d(img: &mut RgbaImage, strength: i32) {
    let (width, height) = (img.width() as i32, img.height() as i32);
    let strength = strength.clamp(1, (width.min(height) / 2).max(1));
    for_each_pixel_at(img, |x, y, pixel| match button_light(x, y, width, height, strength) {
        Some((light, light_strength)) => {
            let blended = |i: usize| ((light * light_strength + (255 - light_strength) * pixel[i] as i32) >> 8) as u8;
            [blended(0), blended(1), blended(2), pixel[3]]
        }
        None => pixel,
    });
}

/// Brightness and strength of the light on the edge of a button at this place; None inside it.
fn button_light(x: i32, y: i32, width: i32, height: i32, strength: i32) -> Option<(i32, i32)> {
    let up = height - 1 - y;
    if x < strength && x <= up && up < height - x {
        Some((255, 65))
    } else if up < strength && up <= x && x <= width - up {
        Some((0, 120))
    } else if x >= width - strength && up >= width - x && up < height - width + x {
        Some((0, 65))
    } else if up >= height - strength {
        Some((255, 120))
    } else {
        None
    }
}

fn red_eye(img: &mut RgbaImage, strength: i32) {
    for_each_pixel(img, |pixel| {
        let [r, g, b] = [pixel[0], pixel[1], pixel[2]].map(i32::from);
        if r + strength > g.max(b) + 48 {
            let value = to_byte((11 * r + 16 * g + 5 * b) >> 5);
            [value, value, value, pixel[3]]
        } else {
            pixel
        }
    });
}

/// The sum of the 8 neighbours.
fn around(img: &RgbaImage, x: i32, y: i32) -> [i32; 3] {
    let mut sum = [0; 3];
    for (dx, dy) in [(-1, -1), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)] {
        let neighbor = pixel_at(img, x + dx, y + dy);
        (0..3).for_each(|i| sum[i] += neighbor[i] as i32);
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
    let (width, height) = (img.width() as i32, img.height() as i32);
    let source = img.clone();
    let mut done: Vec<(i32, i32, i32)> = Vec::new();
    for index in 0..51 {
        let Some((cx, cy, wide)) = drop_spot(index, size, (width, height), &done) else { return };
        let radius = wide / 2;
        done.push((cx, cy, radius));
        bend_inside(img, &source, (cx, cy, radius), (width, height));
        soften_edge(img, (cx, cy, radius), wide / 25 + 1, (width, height));
    }
}

/// The place and the width of drop `index`, not touching the drops before; None when there is no room.
fn drop_spot(index: i32, size: i32, (width, height): (i32, i32), done: &[(i32, i32, i32)]) -> Option<(i32, i32, i32)> {
    let random_below =
        |slot: i32, limit: i32| ((noise(index, slot) >> 8) as f64 / (1 << 24) as f64 * limit as f64) as i32;
    let wide = random_below(0, (size - 5).max(1)) + 5;
    let radius = wide / 2;
    let free = |&(x, y): &(i32, i32)| {
        done.iter().all(|placed| (placed.0 - x).pow(2) + (placed.1 - y).pow(2) > (placed.2 + radius + 1).pow(2))
    };
    let (cx, cy) = (1..2000)
        .map(|attempt| (random_below(2 * attempt, width), random_below(2 * attempt + 1, height)))
        .find(free)?;
    Some((cx, cy, wide))
}

/// Moves the pixels inside a drop towards its middle and lights them.
fn bend_inside(
    img: &mut RgbaImage,
    source: &RgbaImage,
    (cx, cy, radius): (i32, i32, i32),
    (width, height): (i32, i32),
) {
    let scale = (radius as f64 * 0.4 + 1.0).ln() / radius as f64;
    // a drop can be much larger than the picture
    let (columns, rows) =
        ((-radius).max(-cx)..=radius.min(width - 1 - cx), (-radius).max(-cy)..=radius.min(height - 1 - cy));
    for (dx, dy) in rows.flat_map(|y| columns.clone().map(move |x| (x, y))) {
        let (x, y, distance) = (cx + dx, cy + dy, ((dx * dx + dy * dy) as f64).sqrt());
        let far = ((distance * scale).exp() - 1.0) / 0.4 / distance.max(1.0);
        let (sx, sy) = (cx + (dx as f64 * far) as i32, cy + (dy as f64 * far) as i32);
        if distance > radius as f64 || sx < 0 || sy < 0 || sx >= width || sy >= height {
            continue;
        }
        let angle = (-dy as f64).atan2(dx as f64);
        let ring = SHINE.iter().find(|shine| distance < radius as f64 * shine.0).map_or(&[][..], |shine| shine.1);
        let light = ring.iter().find(|part| part.0 < angle && angle <= part.1).map_or(0, |part| part.2);
        let pixel = pixel_at(source, sx, sy);
        let shifted = |i: usize| (pixel[i] as i32 + light).clamp(0, 255) as u8;
        img.put_pixel(x as u32, y as u32, Rgba([shifted(0), shifted(1), shifted(2), pixel[3]]));
    }
}

/// Smooths the edge of a drop, a little beyond it as well: each pixel becomes the mean of the box of radius `margin` around it.
fn soften_edge(img: &mut RgbaImage, (cx, cy, radius): (i32, i32, i32), margin: i32, (width, height): (i32, i32)) {
    let outer = radius as f64 * 1.1;
    let (x0, y0) = (0.max(cx - radius - 2 * margin), 0.max(cy - radius - 2 * margin));
    let side = (2 * radius + 4 * margin + 1) as u32;
    let patch = imageops::crop_imm(img, x0 as u32, y0 as u32, side, side).to_image();
    let (right, bottom) = (x0 + patch.width() as i32, y0 + patch.height() as i32);
    let pixel_in_patch = |x: i32, y: i32| patch.get_pixel((x - x0) as u32, (y - y0) as u32).0;
    // what is in the box: the sum of each column, and of those next to each other. From one pixel to the next only the
    // edges of the box change, so that a wide one takes no longer
    let mut columns = vec![[0; 3]; patch.width() as usize];
    let mut rows = y0..y0;
    for y in 0.max(cy - radius - margin)..=(height - 1).min(cy + radius + margin) {
        slide(&mut rows, (y - margin).max(y0)..(y + margin + 1).min(bottom), |row, sign| {
            for (x, column) in (x0..).zip(&mut columns) {
                add(column, pixel_in_patch(x, row), sign);
            }
        });
        let (mut sum, mut across) = ([0; 3], x0..x0);
        for x in 0.max(cx - radius - margin)..=(width - 1).min(cx + radius + margin) {
            slide(&mut across, (x - margin).max(x0)..(x + margin + 1).min(right), |x, sign| {
                add(&mut sum, columns[(x - x0) as usize], sign);
            });
            let (dx, dy) = (x - cx, y - cy);
            if ((dx * dx + dy * dy) as f64).sqrt() <= outer {
                let count = (rows.len() * across.len()) as i64;
                let pixel = img.get_pixel_mut(x as u32, y as u32);
                (0..3).for_each(|i| pixel[i] = (sum[i] / count) as u8);
            }
        }
    }
}

/// Moves a window on: `change` gets what comes in with 1 and what falls out with -1.
fn slide(window: &mut Range<i32>, to: Range<i32>, mut change: impl FnMut(i32, i64)) {
    (window.end..to.end).for_each(|place| change(place, 1));
    (window.start..to.start).for_each(|place| change(place, -1));
    *window = to;
}

fn add<const N: usize>(sum: &mut [i64; 3], value: [impl Into<i64>; N], sign: i64) {
    sum.iter_mut().zip(value).for_each(|(sum, value)| *sum += sign * value.into());
}

/// Turns to the right by any angle. The picture gets larger so that nothing is cut off.
fn rotate_by_degrees(img: &RgbaImage, degrees: f32, back: [u8; 4]) -> Result<RgbaImage, String> {
    let (sin, cos) = degrees.to_radians().sin_cos();
    let (width, height) = (img.width() as f32, img.height() as f32);
    let size = |value: f32| (value - 0.01).ceil().clamp(1.0, 60_000.0) as u32;
    let (new_width, new_height) =
        (size(width * cos.abs() + height * sin.abs()), size(width * sin.abs() + height * cos.abs()));
    check_size(new_width, new_height)?;
    let mut rotated = RgbaImage::new(new_width, new_height);
    let get = |x: f32, y: f32| {
        if x < 0.0 || y < 0.0 || x >= width || y >= height { back } else { img.get_pixel(x as u32, y as u32).0 }
            .map(f32::from)
    };
    rotated.par_chunks_mut(new_width as usize * 4).enumerate().for_each(|(y, row)| {
        let dy = y as f32 + 0.5 - new_height as f32 / 2.0;
        for (x, pixel) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let dx = x as f32 + 0.5 - new_width as f32 / 2.0;
            let (sx, sy) = (dx * cos + dy * sin + width / 2.0 - 0.5, dy * cos - dx * sin + height / 2.0 - 0.5);
            let (fraction_x, fraction_y) = (sx - sx.floor(), sy - sy.floor());
            let (x0, y0) = (sx.floor(), sy.floor());
            let (top_left, top_right, bottom_left, bottom_right) =
                (get(x0, y0), get(x0 + 1.0, y0), get(x0, y0 + 1.0), get(x0 + 1.0, y0 + 1.0));
            *pixel = std::array::from_fn(|i| {
                let (top, bottom) = (
                    top_left[i] + (top_right[i] - top_left[i]) * fraction_x,
                    bottom_left[i] + (bottom_right[i] - bottom_left[i]) * fraction_x,
                );
                (top + (bottom - top) * fraction_y + 0.5) as u8
            });
        }
    });
    Ok(rotated)
}

/// What is inside a border that has the colour of the first pixel.
pub fn find_border(img: &RgbaImage, near: u8) -> Option<Rect> {
    let first = img.get_pixel_checked(0, 0)?.0;
    let same = |pixel: &Rgba<u8>| (0..4).all(|i| pixel.0[i].abs_diff(first[i]) <= near);
    let (width, height) = img.dimensions();
    let row = |y: u32| (0..width).all(|x| same(img.get_pixel(x, y)));
    let top = (0..height).find(|&y| !row(y))?;
    let bottom = (0..height).rev().find(|&y| !row(y))?;
    let column = |x: u32| (top..=bottom).all(|y| same(img.get_pixel(x, y)));
    let left = (0..width).find(|&x| !column(x))?;
    let right = (0..width).rev().find(|&x| !column(x))?;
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

pub fn resize(img: &RgbaImage, width: u32, height: u32, filter: Filter) -> RgbaImage {
    let whole = [0.0, 0.0, img.width() as f64, img.height() as f64];
    resize_part(img, whole, width, height, filter, !crate::img::is_opaque(img))
}

/// Resizes a part, which may begin and end between pixels.
pub fn resize_part(
    img: &RgbaImage,
    [x, y, part_width, part_height]: [f64; 4],
    width: u32,
    height: u32,
    filter: Filter,
    alpha: bool,
) -> RgbaImage {
    use fir::{FilterType, ResizeAlg};
    let own = |name, kernel, support| {
        ResizeAlg::Convolution(fir::Filter::new(name, kernel, support).map_or(FilterType::Bilinear, FilterType::Custom))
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
    let opt = fir::ResizeOptions::new().resize_alg(alg).crop(x, y, part_width, part_height).use_alpha(alpha);
    let mut resized = RgbaImage::new(width, height);
    let source = fir::images::ImageRef::new(img.width(), img.height(), img, fir::PixelType::U8x4).expect("whole rows");
    let mut target =
        fir::images::Image::from_slice_u8(width, height, &mut resized, fir::PixelType::U8x4).expect("whole rows");
    if let Err(error) = fir::Resizer::new().resize(&source, &mut target, &opt) {
        eprintln!("resize {x} {y} {part_width} {part_height}: {error}");
    }
    resized
}

/// The side of the squares in which `quarter_turn` works.
const SQUARE: usize = 32;

/// Turns to the right or to the left: in small squares, as a whole column is spread over all of the memory.
pub fn quarter_turn(img: &RgbaImage, right: bool) -> RgbaImage {
    let (width, height) = (img.width() as usize, img.height() as usize);
    let mut turned = RgbaImage::new(img.height(), img.width());
    let source = img.as_chunks::<4>().0;
    let bands = turned.as_chunks_mut::<4>().0.par_chunks_mut((height * SQUARE).max(1));
    bands.enumerate().for_each(|(band, rows)| turn_band(rows, source, band, (width, height), right));
    turned
}

/// Fills the rows of one band of the turned picture from the source.
fn turn_band(rows: &mut [[u8; 4]], source: &[[u8; 4]], band: usize, (width, height): (usize, usize), right: bool) {
    for from in (0..height).step_by(SQUARE) {
        for (line, row) in rows.chunks_exact_mut(height).enumerate() {
            let line = band * SQUARE + line;
            let x = if right { line } else { width - 1 - line };
            for y in from..(from + SQUARE).min(height) {
                row[if right { height - 1 - y } else { y }] = source[y * width + x];
            }
        }
    }
}

/// Changes the size of the picture; the sharpening after it counts as part of the resize.
fn resize_picture(img: &mut RgbaImage, settings: &Resize) -> Result<(), String> {
    let (width, height) = settings.target(img.width(), img.height());
    if (width, height) != img.dimensions() {
        check_size(width, height)?;
        *img = resize(img, width, height, settings.filter);
        if settings.sharpen {
            run_effect(img, Effect::Sharpen, 15);
        }
    }
    Ok(())
}

/// Adds a border of these sizes around the picture; less than 0 cuts off.
fn add_canvas(img: &mut RgbaImage, [left, top, right, bottom]: [i32; 4], back: [u8; 4]) -> Result<(), String> {
    let width = img.width() as i64 + left as i64 + right as i64;
    let height = img.height() as i64 + top as i64 + bottom as i64;
    if width.min(height) < 1 {
        return Err(format!("{}: {width} x {height}", tr("Canvas size")));
    }
    if width.max(height) > 60_000 {
        return Err(tr("The picture would be too large.").into());
    }
    let (width, height) = (width as u32, height as u32);
    check_size(width, height)?;
    let mut new = RgbaImage::from_pixel(width, height, Rgba(back));
    imageops::replace(&mut new, img, left as i64, top as i64);
    *img = new;
    Ok(())
}

/// Fits it into a square, never larger than it was.
pub fn shrink(img: &RgbaImage, side: u32) -> RgbaImage {
    shrink_part_way(img, img.dimensions(), side)
}

/// The same for a picture that was of this size and is smaller already.
pub fn shrink_part_way(img: &RgbaImage, size: (u32, u32), side: u32) -> RgbaImage {
    let settings = Resize { width: side as f32, side: Side::Long, no_larger: true, ..Default::default() };
    let (width, height) = settings.target(size.0, size.1);
    if (width, height) == img.dimensions() { img.clone() } else { resize(img, width, height, Filter::Triangle) }
}

fn check_size(width: u32, height: u32) -> Result<(), String> {
    crate::img::check_size(width, height).map_err(|error| error.to_string())
}

/// Pictures beside each other or, `down`, one below the other; all get the height or width of the largest.
pub fn panorama(list: &[RgbaImage], down: bool) -> Option<RgbaImage> {
    let most = list.iter().map(|picture| shared_side(picture, down)).max()?;
    let along: f64 = list
        .iter()
        .map(|picture| stacked_side(picture, down) as f64 * most as f64 / shared_side(picture, down) as f64)
        .sum();
    check_size(most, along as u32).ok()?;
    let list: Vec<RgbaImage> = list.par_iter().map(|picture| scale_to_side(picture, most, down)).collect();
    let along: u32 = list.iter().map(|picture| stacked_side(picture, down)).sum();
    let mut joined = if down { RgbaImage::new(most, along) } else { RgbaImage::new(along, most) };
    let mut offset = 0;
    for picture in &list {
        let (x, y) = if down { (0, offset) } else { (offset, 0) };
        imageops::replace(&mut joined, picture, x, y);
        offset += stacked_side(picture, down) as i64;
    }
    Some(joined)
}

/// The side that the pictures share: the width when they go one below the other, else the height.
fn shared_side(picture: &RgbaImage, down: bool) -> u32 {
    if down { picture.width() } else { picture.height() }
}

/// The side that adds up: the height when they go one below the other, else the width.
fn stacked_side(picture: &RgbaImage, down: bool) -> u32 {
    if down { picture.height() } else { picture.width() }
}

/// The picture resized so that its shared side is `most`; it is kept when it has that already.
fn scale_to_side(picture: &RgbaImage, most: u32, down: bool) -> RgbaImage {
    let factor = most as f64 / shared_side(picture, down) as f64;
    if factor == 1.0 {
        picture.clone()
    } else {
        resize(
            picture,
            (picture.width() as f64 * factor).round() as u32,
            (picture.height() as f64 * factor).round() as u32,
            Filter::Lanczos,
        )
    }
}

/// Writes the text with its font: the font file, or the one of the program when none is given.
fn write_text(img: &mut RgbaImage, text: &Text) -> Result<(), String> {
    let font = load_font(&text.font)?;
    let (glyphs, size) = layout_glyphs(&font, text.size.clamp(2.0, 5000.0), &text.text);
    let [x0, y0] = place_in_corner(img.dimensions(), size, text.corner, text.offset);
    if let Some(back) = text.background {
        fill_back(img, [x0, y0], size, back, (text.size / 6.0) as i32);
    }
    draw_glyphs(img, &font, glyphs, [x0, y0], text.color);
    Ok(())
}

fn load_font(path: &Path) -> Result<FontArc, String> {
    let font = if path.as_os_str().is_empty() {
        let fonts = eframe::egui::FontDefinitions::default();
        FontArc::try_from_vec(fonts.font_data["Ubuntu-Light"].font.as_ref().as_ref().to_vec())
    } else {
        FontArc::try_from_vec(std::fs::read(path).map_err(|error| error.to_string())?)
    };
    font.map_err(|error| error.to_string())
}

/// The glyphs of the lines of the text, and the size of the box they make.
fn layout_glyphs(font: &FontArc, size_px: f32, content: &str) -> (Vec<Glyph>, (u32, u32)) {
    let scaled = font.as_scaled(PxScale::from(size_px));
    let (mut glyphs, mut width): (Vec<Glyph>, f32) = (Vec::new(), 0.0);
    let line = scaled.height() + scaled.line_gap();
    for (line_number, text) in content.lines().enumerate() {
        let (mut x, mut last) = (0.0, None);
        for character in text.chars() {
            let id = scaled.glyph_id(character);
            x += last.map_or(0.0, |previous| scaled.kern(previous, id));
            glyphs.push(
                id.with_scale_and_position(scaled.scale(), point(x, scaled.ascent() + line_number as f32 * line)),
            );
            x += scaled.h_advance(id);
            last = Some(id);
        }
        width = width.max(x);
    }
    (glyphs, (width.ceil() as u32, (line * content.lines().count() as f32).ceil() as u32))
}

/// The background behind the text: its box with a margin of `pad` all around.
fn fill_back(img: &mut RgbaImage, [x0, y0]: [i32; 2], (width, height): (u32, u32), back: [u8; 4], pad: i32) {
    // only what is inside the picture: large letters make a box many times its size
    for y in (y0 - pad).max(0)..(y0 + height as i32 + pad).min(img.height() as i32) {
        for x in (x0 - pad).max(0)..(x0 + width as i32 + pad).min(img.width() as i32) {
            blend_at(img, x, y, back, 1.0);
        }
    }
}

/// Draws the outline of each glyph, moved to the origin of the text.
fn draw_glyphs(img: &mut RgbaImage, font: &FontArc, glyphs: Vec<Glyph>, [x0, y0]: [i32; 2], color: [u8; 4]) {
    for glyph in glyphs {
        if let Some(outline) = font.outline_glyph(glyph) {
            let bounds = outline.px_bounds();
            outline.draw(|x, y, cover| {
                blend_at(img, x0 + bounds.min.x as i32 + x as i32, y0 + bounds.min.y as i32 + y as i32, color, cover)
            });
        }
    }
}

/// Blends a colour, covering `cover` of the pixel, into the picture when the place is inside it.
fn blend_at(img: &mut RgbaImage, x: i32, y: i32, color: [u8; 4], cover: f32) {
    if x >= 0
        && y >= 0
        && let Some(pixel) = img.get_pixel_mut_checked(x as u32, y as u32)
    {
        let alpha = (color[3] as f32 * cover.clamp(0.0, 1.0)).round() as u8;
        image::Pixel::blend(pixel, &Rgba([color[0], color[1], color[2], alpha]));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(width: u32, height: u32) -> RgbaImage {
        RgbaImage::from_fn(width, height, |x, y| Rgba([(x * 7) as u8, (y * 5) as u8, (x * y) as u8, 255]))
    }

    #[test]
    fn a_quarter_turn_is_the_one_everybody_knows() {
        for (width, height) in [(1, 1), (1, 100), (100, 1), (32, 64), (70, 33), (33, 131)] {
            let img = sample(width, height);
            assert_eq!(quarter_turn(&img, true), imageops::rotate90(&img), "{width} x {height}");
            assert_eq!(quarter_turn(&img, false), imageops::rotate270(&img), "{width} x {height}");
        }
    }

    fn c(change: impl Fn(&mut Colors)) -> Colors {
        let mut colors = Colors::NONE;
        change(&mut colors);
        colors
    }

    /// Values worked out by hand.
    #[test]
    fn the_palette_finds_the_nearest_color() {
        let byte = |seed: u32| (seed.wrapping_mul(2_654_435_761) >> 24) as u8;
        let palette =
            Palette::new((0..200).map(|index| [byte(index), byte(index + 1000), byte(index + 2000)]).collect());
        let distance =
            |left: [u8; 3], right: [u8; 3]| (0..3).map(|i| (left[i].abs_diff(right[i]) as u32).pow(2)).sum::<u32>();
        for number in 0..5000 {
            let color = [byte(number * 3), byte(number * 5 + 1), byte(number * 7 + 2)];
            let found = distance(palette.colors[palette.nearest(color) as usize], color);
            assert_eq!(Some(found), palette.colors.iter().map(|other| distance(*other, color)).min());
        }
    }

    #[test]
    fn colors_by_hand() {
        assert_eq!([0, 100, 255].map(|x| tone_value(x, &c(|colors| colors.brightness = 51))), [51, 131, 255]);
        assert_eq!([0, 100, 255].map(|x| tone_value(x, &c(|colors| colors.brightness = -51))), [0, 80, 204]);
        assert_eq!(
            [0, 64, 127, 191, 255].map(|x| tone_value(x, &c(|colors| colors.contrast = 127))),
            [0, 0, 127, 255, 255]
        );
        assert_eq!(tone_value(64, &c(|colors| colors.contrast = 60)), 34);
        assert_eq!(tone_value(64, &c(|colors| colors.contrast = -60)), 88);
        assert_eq!(tone_value(191, &c(|colors| colors.contrast = 60)), 255 - 34);
        assert_eq!([0, 64, 255].map(|x| tone_value(x, &c(|colors| colors.gamma = 2.0))), [0, 128, 255]);
        assert!((0..256).all(|x| tone_value(x, &Colors::NONE) == x as u8));
        assert_eq!(luma([255, 0, 0, 0]), 76);
        let mut img = RgbaImage::from_pixel(1, 1, Rgba([200, 100, 50, 9]));
        adjust_colors(&mut img, &c(|colors| colors.saturation = -255));
        let gray = luma([200, 100, 50, 9]);
        assert!((0..3).all(|channel| img[(0, 0)][channel].abs_diff(gray) <= 1) && img[(0, 0)][3] == 9);
        adjust_colors(&mut img, &c(|colors| colors.channels = [10, -300, 0]));
        assert_eq!(img[(0, 0)][1], 0);
    }

    #[test]
    fn target_sizes() {
        let target_size = |width, height, tweak: &dyn Fn(&mut Resize)| {
            let mut settings = Resize { width, height, ..Default::default() };
            tweak(&mut settings);
            settings.target(4000, 3000)
        };
        assert_eq!(target_size(800.0, 0.0, &|_| ()), (800, 600));
        assert_eq!(target_size(0.0, 600.0, &|_| ()), (800, 600));
        assert_eq!(target_size(800.0, 300.0, &|_| ()), (400, 300));
        assert_eq!(target_size(800.0, 300.0, &|settings| settings.keep_ratio = false), (800, 300));
        assert_eq!(target_size(50.0, 0.0, &|settings| settings.percent = true), (2000, 1500));
        assert_eq!(target_size(1000.0, 0.0, &|settings| settings.side = Side::Long), (1000, 750));
        assert_eq!(target_size(1500.0, 0.0, &|settings| settings.side = Side::Short), (2000, 1500));
        assert_eq!(target_size(8000.0, 0.0, &|settings| settings.no_larger = true), (4000, 3000));
        assert_eq!(target_size(0.0, 0.0, &|_| ()), (4000, 3000));
    }

    #[test]
    fn what_does_not_fit_into_memory_is_told() {
        let mut img = sample(20, 20);
        let huge = Resize { width: 60_000.0, height: 60_000.0, ..Default::default() };
        assert!(Op::Resize(huge).run(&mut img, None).is_err());
        assert!(Op::Canvas { add: [0, 0, 59_000, 59_000], back: [0; 4] }.run(&mut img, None).is_err());
        assert_eq!(img.dimensions(), (20, 20));
        assert!(panorama(&[RgbaImage::new(1, 9000), RgbaImage::new(60_000, 1)], true).is_none());
    }

    #[test]
    fn four_turns_and_two_flips_change_nothing() {
        let original = sample(13, 7);
        let run = |ops: &[Op]| {
            let mut img = original.clone();
            ops.iter().for_each(|op| op.run(&mut img, None).unwrap());
            img
        };
        assert_eq!(run(&[Op::Right, Op::Right, Op::Half]), original);
        assert_eq!(run(&[Op::Left, Op::Right]), original);
        assert_eq!(run(&[Op::FlipH, Op::FlipV, Op::Half]), original);
        assert_eq!(run(&[Op::Turn { degrees: 90.0, back: [0; 4] }]), run(&[Op::Right]));
        assert_eq!(run(&[Op::Swap([2, 1, 0]), Op::Swap([2, 1, 0]), Op::Negative(None), Op::Negative(None)]), original);
        assert_eq!(run(&[Op::Frame(vec![(3, [9; 4]), (2, [1, 2, 3, 255])]), Op::Trim(0)]).dimensions(), (17, 11));
    }

    #[test]
    fn every_effect_works_on_small_and_large() {
        for size in [(1, 1), (2, 3), (64, 40)] {
            for (effect, name, low, high, usual) in EFFECTS {
                for strength in [low, high, usual] {
                    let mut img = sample(size.0, size.1);
                    Op::Effect(*effect, *strength).run(&mut img, None).unwrap();
                    assert_eq!(img.dimensions(), size, "{name}");
                }
            }
        }
        let mut img = sample(40, 40);
        Op::Fill([1, 2, 3, 4]).run(&mut img, Some([10, 10, 5, 5])).unwrap();
        assert_eq!((img[(10, 10)].0, img[(9, 9)]), ([1, 2, 3, 4], sample(40, 40)[(9, 9)]));
    }

    #[test]
    fn the_edge_of_a_drop_is_the_mean_of_each_box() {
        let (width, height) = (57, 41);
        let noisy = RgbaImage::from_fn(57, 41, |x, y| Rgba(noise(x as i32, y as i32).to_le_bytes()));
        for (cx, cy, radius) in [(28, 20, 9), (0, 0, 12), (56, 40, 30), (3, 38, 2), (30, 20, 100)] {
            for margin in [1, 2, 7, 30] {
                let box_around = |x: i32, y: i32| {
                    let rows = 0.max(y - margin)..height.min(y + margin + 1);
                    rows.flat_map(move |y| (0.max(x - margin)..width.min(x + margin + 1)).map(move |x| (x, y)))
                };
                let mean = |x: i32, y: i32, i: usize| {
                    let sum: u32 = box_around(x, y).map(|(x, y)| noisy[(x as u32, y as u32)][i] as u32).sum();
                    (sum / box_around(x, y).count() as u32) as u8
                };
                let expected = RgbaImage::from_fn(57, 41, |column, row| {
                    let (x, y, old) = (column as i32, row as i32, noisy[(column, row)]);
                    let distance = (((x - cx).pow(2) + (y - cy).pow(2)) as f64).sqrt();
                    let reach = (x - cx).abs().max((y - cy).abs());
                    if distance > radius as f64 * 1.1 || reach > radius + margin {
                        return old;
                    }
                    Rgba([mean(x, y, 0), mean(x, y, 1), mean(x, y, 2), old[3]])
                });
                let mut img = noisy.clone();
                soften_edge(&mut img, (cx, cy, radius), margin, (width, height));
                assert!(img == expected && img != noisy, "{cx}, {cy}, {radius}, {margin}");
            }
        }
    }

    /// Values worked out by hand.
    #[test]
    fn effects_by_hand() {
        let run = |effect, strength, rows: &[[u8; 3]]| {
            let mut img = RgbaImage::from_fn(3, 3, |x, y| {
                let value = rows[y as usize][x as usize];
                Rgba([value, value, value, 7])
            });
            Op::Effect(effect, strength).run(&mut img, None).unwrap();
            img
        };
        let dot = [[0, 0, 0], [0, 80, 0], [0, 0, 0]];
        assert_eq!(run(Effect::Blur, 50, &dot)[(1, 1)].0, [40, 40, 40, 7]);
        assert_eq!(run(Effect::Emboss, 100, &dot)[(1, 1)].0, [48, 48, 48, 7]);
        assert_eq!(run(Effect::Edges, 1, &dot)[(1, 1)].0, [160, 160, 160, 7]);
        assert_eq!(run(Effect::Median, 3, &dot)[(1, 1)].0, [0, 0, 0, 7]);
        assert_eq!(run(Effect::Sepia, 1, &dot)[(1, 1)].0, [133, 100, 47, 7]);
        assert_eq!(run(Effect::Pixelize, 2, &[[1, 2, 3], [4, 5, 6], [7, 8, 9]])[(0, 2)][0], 5);
        assert_eq!(run(Effect::Button3d, 1, &[[100; 3]; 3])[(0, 1)][0], ((255 * 65 + 190 * 100) >> 8) as u8);
        let mut img =
            RgbaImage::from_fn(2, 1, |x, _| if x == 0 { Rgba([200, 40, 40, 7]) } else { Rgba([80, 60, 40, 7]) });
        Op::Effect(Effect::RedEye, 20).run(&mut img, None).unwrap();
        assert_eq!((img[(0, 0)].0, img[(1, 0)].0), ([95, 95, 95, 7], [80, 60, 40, 7]));
        // a flat grey and a grey ramp from 50 to 200
        let mut img = RgbaImage::from_pixel(9, 9, Rgba([90, 90, 90, 7]));
        Op::Auto.run(&mut img, None).unwrap();
        assert_eq!(img[(0, 0)].0, [127, 127, 127, 7]);
        let mut img = RgbaImage::from_fn(151, 4, |x, _| {
            let value = 50 + x as u8;
            Rgba([value, value, value, 255])
        });
        Op::Auto.run(&mut img, None).unwrap();
        assert_eq!([0, 12, 60, 150].map(|x| img[(x, 0)][0]), [0, 29, 106, 255]);
        for color in [[0.2, 0.5, 0.9], [1.0, 0.0, 0.3], [0.4, 0.4, 0.1]] {
            assert!(
                hsi_to_rgb(rgb_to_hsi(color)).iter().zip(color).all(|(got, expected)| (got - expected).abs() < 1e-9)
            );
        }
    }

    #[test]
    fn fewer_colors() {
        for (colors, dither, gray) in [(2, true, true), (16, false, false), (256, true, false), (256, false, true)] {
            let mut img = sample(60, 60);
            Op::Depth { colors, dither, gray }.run(&mut img, None).unwrap();
            let count = count_colors(&img);
            assert!(count > 1 && count <= colors as usize, "{count} of {colors}");
        }
    }

    #[test]
    fn corners_and_text() {
        assert_eq!(place_in_corner((100, 80), (10, 20), 3, [5, 5]), [85, 55]);
        assert_eq!(place_in_corner((100, 80), (10, 20), 4, [0, 0]), [45, 30]);
        let mut img = sample(100, 80);
        Op::CropAt { size: [30, 20], at: [0, 0], corner: 3 }.run(&mut img, None).unwrap();
        assert_eq!((img.dimensions(), img[(0, 0)]), ((30, 20), sample(100, 80)[(70, 60)]));
        let outside = Op::CropAt { size: [30, 20], at: [500, 90], corner: 0 }.run(&mut img, None);
        let _language = crate::tests::LANGUAGE.lock();
        let told = tf(
            "The part to crop to lies outside of the picture: {} × {} at {}, {}, but the picture has {} × {}.",
            &[&30, &20, &500, &90, &30, &20],
        );
        assert_eq!(outside, Err(told));
        let mut img = RgbaImage::from_pixel(200, 60, Rgba([0, 0, 0, 255]));
        Op::Text(Text { text: "Äж g".into(), size: 30.0, offset: [0, 0], ..Default::default() })
            .run(&mut img, None)
            .unwrap();
        assert!(img.pixels().filter(|pixel| pixel[0] > 200).count() > 50);
        let joined = panorama(&[sample(10, 10), sample(10, 20)], false).unwrap();
        assert_eq!(joined.dimensions(), (30, 20));
    }
}
