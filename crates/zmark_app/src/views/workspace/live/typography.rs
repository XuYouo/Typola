//! Inline layout for the editable canvas. Text and formulas use the same
//! advances for wrapping, painting, selection and IME geometry.
use super::math::{Formula, FormulaCache, FormulaUses};
use gpui::*;
use std::{ops::Range, sync::Arc};
use unicode_segmentation::UnicodeSegmentation;
use zmark_core::live::{Glyph, InlineStyle, LineKind, LiveLine, MathSpan, Script};

pub(super) enum Atom<'a> {
    Text(&'a Glyph),
    Formula(&'a MathSpan, Arc<Formula>, f32),
    MathLabel(&'a MathSpan),
}
impl Atom<'_> {
    pub(super) fn source(&self) -> &Range<usize> {
        match self {
            Self::Text(g) => &g.source,
            Self::Formula(s, ..) | Self::MathLabel(s) => &s.source,
        }
    }
    pub(super) fn math(&self) -> Option<&MathSpan> {
        match self {
            Self::Formula(span, ..) | Self::MathLabel(span) => Some(span),
            Self::Text(_) => None,
        }
    }
    pub(super) fn display_math(&self) -> bool {
        self.math().is_some_and(|m| m.display)
    }
    pub(super) fn is_newline(&self) -> bool {
        matches!(self, Self::Text(g) if g.text == "\n")
    }
}
/// Opportunities are computed over the *visible* text, independent of style
/// boundaries. U+FFFC represents one indivisible formula in the Unicode stream.
#[derive(Default)]
pub(super) struct WrapPoints {
    preferred: Vec<bool>,
    grapheme: Vec<bool>,
}
impl WrapPoints {
    pub(super) fn new(atoms: &[Atom<'_>]) -> Self {
        let mut text = String::new();
        let mut ends = vec![0];
        for atom in atoms {
            match atom {
                Atom::Text(glyph) => text.push_str(&glyph.text),
                _ => text.push('\u{fffc}'),
            }
            ends.push(text.len());
        }
        let mut breaks = unicode_linebreak::linebreaks(&text)
            .map(|(b, _)| b)
            .peekable();
        let mut clusters = text
            .grapheme_indices(true)
            .map(|(b, s)| b + s.len())
            .peekable();
        let mut preferred = Vec::with_capacity(ends.len());
        let mut grapheme = Vec::with_capacity(ends.len());
        for byte in ends {
            while breaks.next_if(|b| *b < byte).is_some() {}
            while clusters.next_if(|b| *b < byte).is_some() {}
            let boundary = byte == 0 || clusters.peek() == Some(&byte);
            grapheme.push(boundary);
            preferred.push(boundary && breaks.peek() == Some(&byte));
        }
        Self {
            preferred,
            grapheme,
        }
    }

    pub(super) fn row_end(&self, atoms: &[Atom<'_>], x: &[f32], start: usize, width: f32) -> usize {
        let mut last_break = None;
        let mut last_cluster = start;
        for end in start..atoms.len() {
            if atoms[end].display_math() {
                return if end == start { end + 1 } else { end };
            }
            if atoms[end].is_newline() {
                return end + 1;
            }
            if self.grapheme.is_empty() {
                continue;
            }
            if self.grapheme[end] {
                last_cluster = end;
                if self.preferred[end] && end > start {
                    last_break = Some(end);
                }
            }
            if x[end + 1] - x[start] > width && last_cluster > start {
                return last_break.unwrap_or(last_cluster);
            }
        }
        atoms.len()
    }
}
// Math fonts commonly omit CJK faces. A plain CJK label needs the same
// upright, language-aware fallback as the surrounding text. TeX uses the math engine.
fn native_math_label(tex: &str) -> bool {
    let mut has_letter = false;
    tex.trim().chars().all(|c| match c as u32 {
        0x3400..=0x4dbf
        | 0x4e00..=0x9fff
        | 0xf900..=0xfaff
        | 0x20000..=0x323af
        | 0x3041..=0x309f
        | 0x30a1..=0x30ff
        | 0xac00..=0xd7a3 => {
            has_letter = true;
            true
        }
        0x3000..=0x303f | 0xff01..=0xff0f | 0xff1a..=0xff20 => true,
        _ => c == ' ',
    }) && has_letter
}

pub(super) fn equation<'a>(
    span: &'a MathSpan,
    font: f32,
    available: f32,
    cache: &mut FormulaCache,
    pending: &mut FormulaUses,
) -> Option<Atom<'a>> {
    let (font, _) = script_metrics(span.style.script, font);
    if (span.display && span.tex.trim().is_empty())
        || (native_math_label(&span.tex)
            && span.tex.trim().chars().count() as f32 * font <= available)
    {
        return Some(Atom::MathLabel(span));
    }
    let picture = cache.lookup(span, pending)?;
    if picture.width * font > available * 2. || (picture.ascent + picture.descent) * font > 700. {
        return None;
    }
    let em = font.min(available / picture.width);
    Some(Atom::Formula(span, picture, em))
}

pub(super) fn atoms<'a>(
    line: &'a LiveLine,
    revealed: Option<usize>,
    font: f32,
    available: f32,
    cache: &mut FormulaCache,
    pending: &mut FormulaUses,
) -> Vec<Atom<'a>> {
    let mut result = Vec::with_capacity(line.glyphs.len());
    let mut rest = line.glyphs.as_slice();
    for (i, span) in line.math.iter().enumerate() {
        if Some(i) == revealed {
            continue;
        }
        let Some(atom) = equation(span, font, available, cache, pending) else {
            continue;
        };
        let before = rest.partition_point(|g| g.source.end <= span.source.start);
        result.extend(rest[..before].iter().map(Atom::Text));
        rest = &rest[before..];
        if span.lines_before == 0 {
            result.push(atom);
        }
        rest = &rest[rest.partition_point(|g| g.source.start < span.source.end)..];
    }
    result.extend(rest.iter().map(Atom::Text));
    result
}

enum Ink {
    Text {
        line: ShapedLine,
        style: TextRun,
        slant: bool,
        thicken: bool,
    },
    Math(Arc<Formula>, TextRun),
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

fn script_metrics(script: Script, font: f32) -> (f32, f32) {
    match script {
        Script::Super => (font * 0.72, font * 0.36),
        Script::Sub => (font * 0.72, -font * 0.2),
        Script::Normal => (font, 0.),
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
                Atom::MathLabel(span) => {
                    let (size, rise) = script_metrics(span.style.script, font);
                    let text = span.tex.trim();
                    let run = text_run(&span.style, kind, text.len(), theme);
                    let shaped = window.text_system().shape_line(
                        text.to_owned().into(),
                        px(size),
                        std::slice::from_ref(&run),
                        None,
                    );
                    row.positions.push(
                        x + if text.is_empty() {
                            font
                        } else {
                            f32::from(shaped.width)
                        },
                    );
                    row.add_text(shaped, run, rise, x, window);
                    i += 1;
                }
                Atom::Formula(span, p, em) => {
                    let width = p.width * em;
                    row.push(Piece {
                        x,
                        width,
                        ascent: p.ascent * em,
                        descent: p.descent * em,
                        rise: script_metrics(span.style.script, font).1,
                        ink: Ink::Math(p.clone(), text_run(&span.style, kind, 0, theme)),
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
                    let (size, rise) = script_metrics(style.script, font);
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
                    style: run.clone(),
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
            let origin = origin + point(px(p.x), px(self.baseline(height) - p.ascent - p.rise));
            let size_y = px(p.ascent + p.descent);
            match &p.ink {
                Ink::Text { line, .. } => {
                    let _ =
                        line.paint_background(origin, size_y, TextAlign::Left, None, window, cx);
                }
                Ink::Math(_, style) => {
                    if let Some(bg) = style.background_color {
                        window.paint_quad(fill(Bounds::new(origin, size(px(p.width), size_y)), bg));
                    }
                }
            }
        }
    }

    pub(super) fn paint(
        &self,
        origin: Point<Pixels>,
        height: f32,
        window: &mut Window,
        cx: &mut App,
    ) {
        for p in &self.pieces {
            let origin = origin + point(px(p.x), px(self.baseline(height) - p.ascent - p.rise));
            let height = p.ascent + p.descent;
            match &p.ink {
                Ink::Math(f, style) => {
                    let _ = window.paint_svg(
                        Bounds::new(origin, size(px(p.width), px(height))),
                        f.key.clone(),
                        Some(f.svg.as_bytes()),
                        TransformationMatrix::unit(),
                        style.color,
                        cx,
                    );
                    let baseline = origin + point(px(0.), px(p.ascent));
                    if let Some(underline) = &style.underline {
                        window.paint_underline(
                            baseline + point(px(0.), px(1.)),
                            px(p.width),
                            underline,
                        );
                    }
                    if let Some(strike) = &style.strikethrough {
                        window.paint_strikethrough(
                            baseline - point(px(0.), px(p.ascent * 0.4)),
                            px(p.width),
                            strike,
                        );
                    }
                }
                Ink::Text {
                    line,
                    style,
                    slant,
                    thicken,
                } => {
                    if *slant || *thicken {
                        crate::platform::emphasis::paint(
                            line,
                            origin + point(px(0.), px(p.ascent)),
                            style,
                            *slant,
                            *thicken,
                            window,
                            cx,
                        );
                    } else {
                        let _ = line.paint(origin, px(height), TextAlign::Left, None, window, cx);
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
    fn only_plain_cjk_math_labels_use_the_body_font() {
        for tex in ["你好", "  日本語！  ", "안녕하세요"] {
            assert!(native_math_label(tex));
        }
        for tex in ["", "x", "中+x", r"\frac{一}{二}", "一\n二"] {
            assert!(!native_math_label(tex));
        }
    }

    #[test]
    fn wrap_points_follow_punctuation_and_keep_grapheme_clusters_whole() {
        let lines = zmark_core::live::project("甲乙，丙e\u{301}👩🏽‍💻");
        let atoms: Vec<_> = lines[0].glyphs.iter().map(Atom::Text).collect();
        let breaks = WrapPoints::new(&atoms);
        assert!(!breaks.preferred[2]); // No break before the Chinese comma.
        assert!(breaks.preferred[3]);
        assert!(!breaks.grapheme[5]); // e + combining acute.
        assert!(breaks.grapheme[6]);
        assert!(breaks.grapheme[7..atoms.len()].iter().all(|b| !b));
        let widths: Vec<_> = (0..=atoms.len()).map(|i| i as f32).collect();
        assert_eq!(breaks.row_end(&atoms, &widths, 6, 1.), atoms.len());
    }

    #[test]
    fn unreadable_custom_ink_falls_back_on_light_and_dark_surfaces() {
        assert_eq!(readable(white(), white(), black()), black());
        assert_eq!(readable(black(), black(), white()), white());
    }
}
