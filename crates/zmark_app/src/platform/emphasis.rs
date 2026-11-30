//! Missing font traits use the native shaper's actual fallback glyph and advance.
//! Transform its antialiased coverage about the baseline before painting once.
use gpui::*;
use std::{collections::HashMap, sync::Arc};

#[derive(Clone, Hash, Eq, PartialEq)]
struct Key {
    raster: RenderGlyphParams,
    color: u32,
    italic: bool,
    bold: bool,
}

#[derive(Clone)]
struct Tile {
    image: Arc<RenderImage>,
    offset: Point<Pixels>,
    size: Size<Pixels>,
}

pub struct EmphasisGlyphs {
    backend: Arc<dyn PlatformTextSystem>,
    tiles: HashMap<Key, (Tile, u64)>,
    used: usize,
    tick: u64,
}
impl Global for EmphasisGlyphs {}

impl EmphasisGlyphs {
    pub fn new(backend: Arc<dyn PlatformTextSystem>) -> Self {
        Self {
            backend,
            tiles: HashMap::new(),
            used: 0,
            tick: 0,
        }
    }

    fn rasterize(&self, key: &Key) -> Option<Tile> {
        let params = &key.raster;
        let bounds = self.backend.glyph_raster_bounds(params).ok()?;
        let (size, mask) = self.backend.rasterize_glyph(params, bounds).ok()?;
        let (w, h) = (
            usize::try_from(size.width.0).ok()?,
            usize::try_from(size.height.0).ok()?,
        );
        if w == 0 || h == 0 || mask.len() != w.checked_mul(h)? {
            return None;
        }
        let top = bounds.origin.y.0 as f32;
        let shear = if key.italic { 0.20 } else { 0. };
        let weight = if key.bold {
            f32::from(params.font_size) * params.scale_factor * 0.032
        } else {
            0.
        };
        let left = (-shear * (top + h as f32)).floor();
        let right = (-shear * top + weight).ceil();
        let width = w + (right - left) as usize;
        let [red, green, blue, alpha] = key.color.to_be_bytes();
        let mut pixels = image::RgbaImage::new(width as u32, h as u32);
        for (y, row) in mask.chunks_exact(w).enumerate() {
            let shift = -shear * (top + y as f32 + 0.5);
            let sample = |x: f32| {
                let i = x.floor() as isize;
                let a = row.get(i as usize).copied().unwrap_or(0) as f32;
                let b = row.get((i + 1) as usize).copied().unwrap_or(0) as f32;
                a + (b - a) * (x - i as f32)
            };
            for x in 0..width {
                let src = x as f32 + left - shift;
                let mut coverage = sample(src);
                if key.bold {
                    // Expand the continuous mask by a fraction of an em.
                    coverage = coverage.max(sample(src - weight));
                    for i in (src - weight).ceil() as isize..=src.floor() as isize {
                        coverage = coverage.max(row.get(i as usize).copied().unwrap_or(0) as f32);
                    }
                }
                pixels.put_pixel(
                    x as u32,
                    y as u32,
                    image::Rgba([
                        blue,
                        green,
                        red,
                        (coverage * alpha as f32 / 255.).round() as u8,
                    ]),
                );
            }
        }
        let scale = params.scale_factor;
        Some(Tile {
            image: Arc::new(RenderImage::new(vec![image::Frame::new(pixels)])),
            offset: point(
                px((bounds.origin.x.0 as f32 + left) / scale),
                px(top / scale),
            ),
            size: gpui::size(px(width as f32 / scale), px(h as f32 / scale)),
        })
    }

    fn tile(&mut self, key: Key, window: &Window) -> Option<Tile> {
        self.tick += 1;
        if let Some((tile, age)) = self.tiles.get_mut(&key) {
            *age = self.tick;
            return Some(tile.clone());
        }
        let tile = self.rasterize(&key)?;
        self.used += tile.image.as_bytes(0)?.len();
        self.tiles.insert(key, (tile.clone(), self.tick));
        if self.used > 8 * 1024 * 1024 || self.tiles.len() > 2048 {
            let mut ages: Vec<_> = self.tiles.values().map(|(_, age)| *age).collect();
            let mid = ages.len() / 2;
            let threshold = *ages.select_nth_unstable(mid).1;
            let mut removed = Vec::new();
            self.tiles.retain(|_, (tile, age)| {
                if *age > threshold {
                    return true;
                }
                self.used -= tile.image.as_bytes(0).map_or(0, |b| b.len());
                removed.push(tile.image.clone());
                false
            });
            window.on_next_frame(move |window, cx| {
                for image in removed {
                    cx.drop_image(image, Some(window));
                }
            });
        }
        Some(tile)
    }
}

pub(crate) fn paint(
    line: &ShapedLine,
    baseline: Point<Pixels>,
    style: &TextRun,
    italic: bool,
    bold: bool,
    window: &mut Window,
    cx: &mut App,
) {
    for run in &line.runs {
        for glyph in &run.glyphs {
            let origin = baseline + glyph.position;
            let tile = if cx.has_global::<EmphasisGlyphs>() && !glyph.is_emoji {
                let cache = cx.global_mut::<EmphasisGlyphs>();
                let raster = RenderGlyphParams {
                    font_id: run.font_id,
                    glyph_id: glyph.id,
                    font_size: line.font_size,
                    subpixel_variant: Point::default(),
                    scale_factor: window.scale_factor().max(1.) * 2.,
                    is_emoji: false,
                    subpixel_rendering: false,
                    dilation: cache.backend.glyph_dilation_for_color(style.color),
                };
                cache.tile(
                    Key {
                        raster,
                        color: style.color.to_rgb().into(),
                        italic,
                        bold,
                    },
                    window,
                )
            } else {
                None
            };
            if let Some(tile) = tile {
                let bounds = Bounds::new(origin + tile.offset, tile.size);
                let _ =
                    window.paint_image(bounds, bounds, Corners::default(), tile.image, 0, false);
            } else if glyph.is_emoji {
                let _ = window.paint_emoji(origin, run.font_id, glyph.id, line.font_size);
            } else {
                let _ =
                    window.paint_glyph(origin, run.font_id, glyph.id, line.font_size, style.color);
            }
        }
    }
    if let Some(underline) = &style.underline {
        window.paint_underline(
            baseline + point(px(0.), line.font_size * 0.1),
            line.width,
            underline,
        );
    }
    if let Some(strike) = &style.strikethrough {
        window.paint_strikethrough(
            baseline - point(px(0.), line.font_size * 0.27),
            line.width,
            strike,
        );
    }
}
