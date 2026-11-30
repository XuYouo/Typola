//! Inline layout for the editable canvas. Text and formulas use the same
//! advances for wrapping, painting, selection and IME geometry.
use gpui::*;
use std::{
    cell::RefCell,
    collections::VecDeque,
    hash::{Hash, Hasher},
    ops::Range,
    sync::Arc,
};
use zmark_core::live::{Glyph, InlineStyle, LineKind, LiveLine, MathSpan, Script};

pub(super) struct Formula {
    svg: String,
    key: SharedString,
    width: f32,
    ascent: f32,
    descent: f32,
}

type FormulaEntry = (Arc<str>, bool, Option<Arc<Formula>>);
thread_local! {
    static FORMULAS: RefCell<VecDeque<FormulaEntry>> = const { RefCell::new(VecDeque::new()) };
}

impl Formula {
    fn load(span: &MathSpan) -> Option<Arc<Self>> {
        // Incomplete or excessively large input stays directly editable as TeX.
        if span.tex.len() > 4096 {
            return None;
        }
        FORMULAS.with_borrow_mut(|cache| {
            if let Some(i) = cache
                .iter()
                .position(|(tex, display, _)| *display == span.display && *tex == span.tex)
            {
                let entry = cache.remove(i).unwrap();
                let picture = entry.2.clone();
                cache.push_front(entry);
                return picture;
            }
            let picture = Self::typeset(span).map(Arc::new);
            cache.truncate(31);
            cache.push_front((span.tex.clone(), span.display, picture.clone()));
            picture
        })
    }

    fn typeset(span: &MathSpan) -> Option<Self> {
        let p = leaf_math::typeset(&span.tex, span.display, 16., [0, 0, 0, 255]).ok()?;
        if p.svg.len() > 512 * 1024
            || !p.width.is_finite()
            || !p.height.is_finite()
            || !p.depth.is_finite()
            || p.width <= 0.
            || p.height + p.depth <= 0.
        {
            return None;
        }
        let mut h = std::collections::hash_map::DefaultHasher::new();
        p.svg.hash(&mut h);
        Some(Self {
            key: format!("zmark-math-{:x}", h.finish()).into(),
            svg: p.svg,
            width: p.width as f32,
            ascent: p.height as f32,
            descent: p.depth as f32,
        })
    }
}

pub(super) enum Atom<'a> {
    Text(&'a Glyph),
    Formula(&'a MathSpan, Arc<Formula>, f32),
}
impl Atom<'_> {
    pub(super) fn source(&self) -> &Range<usize> {
        match self {
            Self::Text(g) => &g.source,
            Self::Formula(s, ..) => &s.source,
        }
    }
    pub(super) fn is_newline(&self) -> bool {
        matches!(self, Self::Text(g) if g.text == "\n")
    }
    pub(super) fn is_space(&self) -> bool {
        matches!(self, Self::Text(g) if g.text.chars().all(char::is_whitespace))
    }
}

pub(super) fn atoms(
    line: &LiveLine,
    revealed: Option<usize>,
    font: f32,
    available: f32,
) -> Vec<Atom<'_>> {
    let mut result = Vec::with_capacity(line.glyphs.len());
    let mut rest = line.glyphs.as_slice();
    for (i, span) in line.math.iter().enumerate() {
        if Some(i) == revealed {
            continue;
        }
        let Some(picture) = Formula::load(span) else {
            continue;
        };
        // An over-wide equation can shrink to the column. Keep extremely wide
        // or tall input as wrapping TeX, where it can still be read and edited.
        if picture.width * font > available * 2. || (picture.ascent + picture.descent) * font > 700.
        {
            continue;
        }
        let before = rest.partition_point(|g| g.source.end <= span.source.start);
        result.extend(rest[..before].iter().map(Atom::Text));
        rest = &rest[before..];
        if span.lines_before == 0 {
            let em = font.min(available / picture.width);
            result.push(Atom::Formula(span, picture, em));
        }
        rest = &rest[rest.partition_point(|g| g.source.start < span.source.end)..];
    }
    result.extend(rest.iter().map(Atom::Text));
    result
}

enum Ink {
    Text {
        line: ShapedLine,
        slant: bool,
        thicken: bool,
    },
    Math(Arc<Formula>),
}
struct Piece {
    x: f32,
    width: f32,
    ascent: f32,
    descent: f32,
    rise: f32,
    ink: Ink,
}
pub(super) struct RichRow {
    pieces: Vec<Piece>,
    pub positions: Vec<f32>,
    pub ascent: f32,
    pub descent: f32,
}

// Retain the palette's semantic inks where they are legible. Some custom
// palettes choose the same color for inline code or links as their surface.
fn readable(ink: Hsla, bg: Hsla, body: Hsla) -> Hsla {
    fn luminance(c: Hsla) -> f32 {
        let c = c.to_rgb();
        let linear = |v: f32| {
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(c.r) + 0.7152 * linear(c.g) + 0.0722 * linear(c.b)
    }
    let bg_lum = luminance(bg);
    let contrast = |c| {
        let l = luminance(bg.blend(c));
        (l.max(bg_lum) + 0.05) / (l.min(bg_lum) + 0.05)
    };
    if contrast(ink) >= 4.5 {
        ink
    } else if contrast(body) >= 4.5 {
        body
    } else if bg_lum > 0.179 {
        black()
    } else {
        white()
    }
}

fn text_run(
    style: &InlineStyle,
    kind: LineKind,
    len: usize,
    theme: &crate::theme::ThemeColors,
) -> TextRun {
    let block_code = matches!(kind, LineKind::Code | LineKind::Fence);
    let mut font = font(if block_code || style.code {
        crate::platform::mono_font()
    } else {
        crate::platform::ui_font()
    });
    font.weight = if style.bold {
        FontWeight::BOLD
    } else if matches!(
        kind,
        LineKind::Heading(_) | LineKind::Table { header: true }
    ) {
        FontWeight::SEMIBOLD
    } else {
        FontWeight::NORMAL
    };
    if style.italic {
        font.style = FontStyle::Italic;
    }
    let ink = if kind == LineKind::Fence {
        theme.text_muted
    } else if let Some(role) = style.syntax {
        theme.syntax_color_for_role(role)
    } else if style.link.is_some() {
        theme.syntax_link
    } else if style.code && !block_code {
        theme.syntax_inline_code
    } else {
        theme.text_primary
    };
    let background = if style.mark {
        Some(theme.bg.blend(theme.accent.opacity(0.25)))
    } else if style.code && !block_code {
        Some(theme.code_bg)
    } else {
        None
    };
    let bg = background.unwrap_or(if block_code { theme.code_bg } else { theme.bg });
    let color = readable(ink, bg, theme.text_primary);
    TextRun {
        len,
        font,
        color,
        background_color: background,
        underline: (style.link.is_some() || style.underline).then_some(UnderlineStyle {
            thickness: px(1.),
            color: Some(color),
            wavy: false,
        }),
        strikethrough: style.strike.then_some(StrikethroughStyle {
            thickness: px(1.),
            color: Some(color),
        }),
    }
}

impl RichRow {
    pub(super) fn shape(
        atoms: &[Atom<'_>],
        kind: LineKind,
        font: f32,
        theme: &crate::theme::ThemeColors,
        window: &Window,
    ) -> Arc<Self> {
        let mut row = Self {
            pieces: Vec::new(),
            positions: vec![0.],
            ascent: 0.,
            descent: 0.,
        };
        let mut i = 0;
        while i < atoms.len() {
            let x = row.width();
            match &atoms[i] {
                Atom::Formula(_, p, em) => {
                    let width = p.width * em;
                    row.push(Piece {
                        x,
                        width,
                        ascent: p.ascent * em,
                        descent: p.descent * em,
                        rise: 0.,
                        ink: Ink::Math(p.clone()),
                    });
                    row.positions.push(x + width);
                    i += 1;
                }
                Atom::Text(g) => {
                    let style = &g.style;
                    let mut text = String::new();
                    let mut bytes = Vec::new();
                    while let Some(Atom::Text(g)) = atoms.get(i) {
                        if &g.style != style {
                            break;
                        }
                        if g.text != "\n" {
                            text.push_str(&g.text);
                        }
                        bytes.push(text.len());
                        i += 1;
                    }
                    let run = text_run(style, kind, text.len(), theme);
                    let (size, rise) = match style.script {
                        Script::Super => (font * 0.72, font * 0.36),
                        Script::Sub => (font * 0.72, -font * 0.2),
                        Script::Normal => (font, 0.),
                    };
                    let shaped = window.text_system().shape_line(
                        text.into(),
                        px(size),
                        std::slice::from_ref(&run),
                        None,
                    );
                    // Resolve ordered boundaries in one pass even for a long unwrapped line.
                    let mut glyphs = shaped.runs.iter().flat_map(|r| &r.glyphs).peekable();
                    let ordered = shaped
                        .runs
                        .iter()
                        .flat_map(|r| &r.glyphs)
                        .map(|g| g.index)
                        .is_sorted();
                    for b in bytes {
                        let advance = if ordered {
                            while glyphs.peek().is_some_and(|g| g.index < b) {
                                glyphs.next();
                            }
                            glyphs.peek().map_or(shaped.width, |g| g.position.x)
                        } else {
                            shaped.x_for_index(b)
                        };
                        row.positions.push(x + f32::from(advance));
                    }
                    row.add_text(shaped, run, rise, x, window);
                }
            }
        }
        Arc::new(row)
    }

    fn push(&mut self, piece: Piece) {
        self.ascent = self.ascent.max(piece.ascent + piece.rise);
        self.descent = self.descent.max(piece.descent - piece.rise);
        self.pieces.push(piece);
    }

    fn add_text(&mut self, shaped: ShapedLine, run: TextRun, rise: f32, x: f32, window: &Window) {
        let compare = |font: Font| {
            let line = window.text_system().shape_line(
                shaped.text.clone(),
                shaped.font_size,
                &[TextRun {
                    font,
                    ..run.clone()
                }],
                None,
            );
            line.runs
                .iter()
                .flat_map(|r| r.glyphs.iter().map(|g| (g.index, r.font_id)))
                .collect::<std::collections::HashMap<_, _>>()
        };
        let upright = (run.font.style == FontStyle::Italic).then(|| {
            compare(Font {
                style: FontStyle::Normal,
                ..run.font.clone()
            })
        });
        let regular = (run.font.weight >= FontWeight::SEMIBOLD).then(|| {
            compare(Font {
                weight: FontWeight::NORMAL,
                ..run.font.clone()
            })
        });
        let add = |this: &mut Self, line: ShapedLine, x: f32, slant, thicken| {
            this.push(Piece {
                x,
                width: line.width.into(),
                ascent: line.ascent.into(),
                descent: line.descent.into(),
                rise,
                ink: Ink::Text {
                    line,
                    slant,
                    thicken,
                },
            });
        };
        if upright.is_none() && regular.is_none() {
            add(self, shaped, x, false, false);
            return;
        }
        // Compare the faces that actually supplied the glyph, including CJK
        // fallback inside a Latin run. Synthesize only the missing trait.
        let mut spans = Vec::new();
        for run in &shaped.runs {
            for glyph in &run.glyphs {
                if glyph.is_emoji {
                    spans.push((glyph.index, false, false));
                    continue;
                }
                let same = |faces: &Option<std::collections::HashMap<usize, FontId>>| {
                    faces.as_ref().and_then(|f| f.get(&glyph.index)) == Some(&run.font_id)
                };
                spans.push((glyph.index, same(&upright), same(&regular)));
            }
        }
        spans.sort_unstable_by_key(|s| s.0);
        spans.dedup_by_key(|s| s.0);
        spans.dedup_by(|b, a| a.1 == b.1 && a.2 == b.2);
        if spans.len() <= 1 {
            let (_, slant, bold) = spans.first().copied().unwrap_or_default();
            add(self, shaped, x, slant, bold);
        } else {
            let mut cursor = shaped.cursor();
            for (i, &(_, slant, bold)) in spans.iter().enumerate() {
                let pos = x + f32::from(cursor.x_offset());
                let line = cursor.take_until(spans.get(i + 1).map_or(shaped.len(), |s| s.0));
                add(self, line, pos, slant, bold);
            }
        }
    }

    pub(super) fn width(&self) -> f32 {
        *self.positions.last().unwrap()
    }
    fn baseline(&self, height: f32) -> f32 {
        (height + self.ascent - self.descent) * 0.5
    }
    pub(super) fn ink_center(&self, height: f32, window: &Window) -> f32 {
        if let [Piece {
            ink: Ink::Text { line, .. },
            rise,
            ..
        }] = self.pieces.as_slice()
        {
            return super::ink_center_y(line, height, window) - rise;
        }
        height * 0.5
    }

    pub(super) fn paint_background(
        &self,
        origin: Point<Pixels>,
        height: f32,
        window: &mut Window,
        cx: &mut App,
    ) {
        for p in &self.pieces {
            if let Ink::Text { line, .. } = &p.ink {
                let origin = origin + point(px(p.x), px(self.baseline(height) - p.ascent - p.rise));
                let _ = line.paint_background(
                    origin,
                    px(p.ascent + p.descent),
                    TextAlign::Left,
                    None,
                    window,
                    cx,
                );
            }
        }
    }

    pub(super) fn paint(
        &self,
        origin: Point<Pixels>,
        height: f32,
        theme: &crate::theme::ThemeColors,
        window: &mut Window,
        cx: &mut App,
    ) {
        for p in &self.pieces {
            let origin = origin + point(px(p.x), px(self.baseline(height) - p.ascent - p.rise));
            let height = p.ascent + p.descent;
            match &p.ink {
                Ink::Math(f) => {
                    let _ = window.paint_svg(
                        Bounds::new(origin, size(px(p.width), px(height))),
                        f.key.clone(),
                        Some(f.svg.as_bytes()),
                        TransformationMatrix::unit(),
                        readable(theme.text_primary, theme.bg, theme.text_primary),
                        cx,
                    );
                }
                Ink::Text {
                    line,
                    slant,
                    thicken,
                } => {
                    let mut draw = |shift: Point<Pixels>, w: &mut Window| {
                        let pos = origin + shift;
                        let _ = line.paint(pos, px(height), TextAlign::Left, None, w, cx);
                        if *thicken {
                            let _ = line.paint(
                                pos + point(line.font_size * 0.045, px(0.)),
                                px(height),
                                TextAlign::Left,
                                None,
                                w,
                                cx,
                            );
                        }
                    };
                    if !slant {
                        draw(Point::default(), window);
                        continue;
                    }
                    // GPUI has no glyph transform. Translate horizontal bands by
                    // device-pixel increments to shear the native hinted outlines.
                    // Keep advances and the baseline identical to the shaped text.
                    let scale = window.scale_factor();
                    let margin = f32::from(line.font_size) * 0.2;
                    let clip = window.content_mask().bounds;
                    let mut top = -margin;
                    while top < height + margin {
                        let bottom = (top + 1. / (0.20 * scale)).min(height + margin);
                        let shift =
                            ((p.ascent - (top + bottom) * 0.5) * 0.20 * scale).round() / scale;
                        let band = Bounds::new(
                            point(clip.left(), origin.y + px(top)),
                            size(clip.size.width, px(bottom - top)),
                        )
                        .intersect(&clip);
                        if !band.is_empty() {
                            window.with_content_mask(Some(ContentMask { bounds: band }), |w| {
                                draw(point(px(shift), px(0.)), w)
                            });
                        }
                        top = bottom;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{ThemeColors, ALL_PALETTES};

    #[test]
    fn nested_emphasis_keeps_both_traits_across_palettes() {
        let style = InlineStyle {
            bold: true,
            italic: true,
            link: Some(Arc::from("https://example.org")),
            ..Default::default()
        };
        for palette in ALL_PALETTES {
            for dark in [false, true] {
                let theme = ThemeColors::resolve(palette.id, dark);
                for kind in [
                    LineKind::Text,
                    LineKind::Heading(2),
                    LineKind::Table { header: true },
                ] {
                    let run = text_run(&style, kind, 3, &theme);
                    assert_eq!(run.font.weight, FontWeight::BOLD);
                    assert_eq!(run.font.style, FontStyle::Italic);
                    assert!(run.underline.is_some());
                }
            }
        }
    }

    #[test]
    fn unreadable_custom_ink_falls_back_on_light_and_dark_surfaces() {
        assert_eq!(readable(white(), white(), black()), black());
        assert_eq!(readable(black(), black(), white()), white());
    }
}
