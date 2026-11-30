//! Native live Markdown: cached source projections, lazily shaped visible lines,
//! and one input handler/undo stack shared with the existing editor engine.
mod math;
mod typography;
use super::{SourceRow, WorkspaceView};
use crate::{
    editor_engine::VisualLine, local_images::ImageState, state::DocKey, theme::ThemeColors,
};
use gpui::{prelude::*, *};
use std::{
    collections::HashMap,
    hash::{Hash, Hasher},
    ops::Range,
    sync::{Arc, Mutex},
    time::Instant,
};
use typography::RichRow;
use zmark_core::live::{LineKind, LiveLine};

const PAGE_TOP: f32 = 28.0;
const PAGE_BOTTOM: f32 = 160.0;

#[derive(Clone)]
struct Row {
    shaped: Arc<RichRow>,
    source: Range<usize>,
    positions: Arc<Vec<f32>>,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    ink_center_y: f32,
}

#[derive(Clone)]
struct Layout {
    formulas: math::FormulaUses,
    preview: Option<EquationPreview>,
    revealed_math: Option<usize>,
    delimiters: Vec<(usize, char)>,
    editing_rule: bool,
    rows: Vec<Row>,
    height: f32,
}

#[derive(Clone)]
struct EquationPreview {
    shaped: Arc<RichRow>,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}

struct Chunk {
    range: Range<usize>,
    raw: Arc<[String]>,
    hash: u64,
    lines: Vec<Arc<LiveLine>>,
}

#[derive(Default)]
struct Caret {
    current: Option<Bounds<Pixels>>,
    target: Option<Bounds<Pixels>>,
    from: Option<Bounds<Pixels>>,
    started: Option<Instant>,
    activity: Option<Instant>,
    identity: Option<(usize, usize, usize)>,
}

#[derive(Clone, Default)]
struct CaretPresentation {
    target: Option<Bounds<Pixels>>,
    viewport: Option<Bounds<Pixels>>,
    identity: (usize, usize, usize),
    reduced: bool,
    composing: bool,
    color: Hsla,
    focus: Option<FocusHandle>,
}

struct LiveCaretView {
    presentation: Arc<Mutex<CaretPresentation>>,
    animation: Arc<Mutex<Caret>>,
}

impl Render for LiveCaretView {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let presentation = self.presentation.clone();
        let animation = self.animation.clone();
        canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                let state = presentation.lock().unwrap().clone();
                if let (Some(target), Some(viewport)) = (state.target, state.viewport) {
                    if window.is_window_active()
                        && state
                            .focus
                            .as_ref()
                            .is_none_or(|focus| focus.is_focused(window))
                    {
                        window.with_content_mask(
                            Some(ContentMask { bounds: viewport }),
                            |window| {
                                paint_caret(
                                    &mut animation.lock().unwrap(),
                                    target,
                                    &state,
                                    window,
                                );
                            },
                        );
                        return;
                    }
                }
                *animation.lock().unwrap() = Caret::default();
            },
        )
        .absolute()
        .inset_0()
        .size_full()
    }
}

struct LiveWorkspaceRoot {
    workspace: Entity<WorkspaceView>,
    caret: Entity<LiveCaretView>,
}

impl Render for LiveWorkspaceRoot {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .relative()
            .child(
                self.workspace
                    .clone()
                    .cached(StyleRefinement::default().size_full()),
            )
            .child(self.caret.clone())
    }
}

/// Rows where the displayed preedit can differ from the committed buffer.
#[derive(Clone, Copy, Default)]
enum Preedit {
    #[default]
    Inactive,
    SingleLine(usize),
    Multiline,
}

impl Preedit {
    /// A canceled or replaced preedit can change its old row as well as its new one.
    fn single_changed_line(self, previous: Self, mut edit: Option<usize>) -> Option<usize> {
        for overlay in [previous, self] {
            match overlay {
                Self::Inactive => {}
                Self::SingleLine(row) if edit.is_none_or(|line| line == row) => edit = Some(row),
                _ => return None,
            }
        }
        edit
    }
}

#[derive(Default)]
pub(super) struct LiveEditor {
    pub scroll: ScrollHandle,
    source: Option<std::sync::Weak<Vec<String>>>,
    document: Option<DocKey>,
    revision: usize,
    preedit: Preedit,
    chunks: Vec<Chunk>,
    lines: Vec<Arc<LiveLine>>,
    layouts: HashMap<usize, Arc<Layout>>,
    formulas: math::FormulaCache,
    formula_task: Option<Task<()>>,
    tops: Vec<f32>,
    offsets: Vec<usize>,
    heights: Vec<f32>,
    tops_dirty: bool,
    layout_key: String,
    caret: Arc<Mutex<Caret>>,
    presentation: Arc<Mutex<CaretPresentation>>,
    edit_cursor: Option<(usize, usize)>,
    last_cursor: Option<(usize, usize, usize)>,
    scroll_positions: HashMap<DocKey, Point<Pixels>>,
    pub reveal: bool,
}

fn hash_lines(lines: &[String]) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    lines.hash(&mut h);
    h.finish()
}

fn line_id(line: &Arc<LiveLine>) -> usize {
    Arc::as_ptr(line) as usize
}

impl LiveEditor {
    pub(super) fn reset_caret(&mut self) {
        *self.caret.lock().unwrap() = Caret::default();
    }

    fn update(
        &mut self,
        source: Arc<Vec<String>>,
        document: Option<DocKey>,
        revision: usize,
        edited_line: Option<usize>,
        width: f32,
        font: f32,
        lh: f32,
        theme: &ThemeColors,
    ) {
        if self.document != document {
            if let Some(key) = self.document.take() {
                self.scroll_positions.insert(key, self.scroll.offset());
            }
            self.scroll.set_offset(
                document
                    .as_ref()
                    .and_then(|d| self.scroll_positions.get(d))
                    .copied()
                    .unwrap_or_default(),
            );
            self.document = document;
            self.source = None;
            self.last_cursor = None;
            self.reset_caret();
        }
        let key = format!(
            "{}:{}:{}:{theme:?}",
            width.round(),
            crate::platform::font_layout_key(font),
            lh
        );
        let changed = self.revision != revision
            || self
                .source
                .as_ref()
                .is_none_or(|old| !std::sync::Weak::ptr_eq(old, &Arc::downgrade(&source)));
        if !changed && self.layout_key == key {
            return;
        }
        if changed && self.source.is_some() && self.layout_key == key {
            if let Some(line) = edited_line.filter(|_| self.lines.len() == source.len()) {
                let chunk_index = self.chunks.partition_point(|c| c.range.end <= line);
                if let Some(chunk) = self.chunks.get(chunk_index) {
                    let relative = line - chunk.range.start;
                    // Reparse plain typing locally. Changes to a block opener or
                    // document-wide label must also invalidate neighboring blocks.
                    let plain = |s: &str| {
                        s.starts_with(char::is_alphabetic)
                            && !s.contains(['[', ']', '<', '>', '$', '|', ':'])
                    };
                    let isolated = (chunk.range.start == 0
                        || source[chunk.range.start - 1].trim().is_empty())
                        && (chunk.range.end == source.len()
                            || source[chunk.range.end].trim().is_empty());
                    if isolated
                        && relative < chunk.raw.len()
                        && plain(&chunk.raw[relative])
                        && plain(&source[line])
                    {
                        let range = chunk.range.clone();
                        let projected = project_chunk(
                            &source[range.clone()],
                            range.start == 0,
                            Some(&chunk.lines),
                        );
                        for (index, projected) in range.clone().zip(projected.iter()) {
                            if !Arc::ptr_eq(&self.lines[index], projected) {
                                self.layouts.remove(&line_id(&self.lines[index]));
                                self.lines[index] = projected.clone();
                                self.heights[index] = estimated_height(projected, width, font, lh);
                            }
                        }
                        self.chunks[chunk_index] = Chunk {
                            hash: hash_lines(&source[range.clone()]),
                            raw: Arc::from(&source[range.clone()]),
                            range: range.clone(),
                            lines: projected,
                        };
                        self.source = Some(Arc::downgrade(&source));
                        self.revision = revision;
                        self.rebuild_offsets(range.start);
                        self.tops_dirty = true;
                        self.rebuild_tops();
                        return;
                    }
                }
            }
        }
        if changed {
            let old = std::mem::take(&mut self.chunks);
            let mut by_hash: HashMap<u64, Vec<usize>> = HashMap::new();
            for (index, chunk) in old.iter().enumerate() {
                by_hash.entry(chunk.hash).or_default().push(index);
            }
            self.lines.clear();
            for range in zmark_core::live::chunk_ranges(&source) {
                let hash = hash_lines(&source[range.clone()]);
                let cached = by_hash.get_mut(&hash).and_then(|indices| {
                    let position = indices.iter().rposition(|i| {
                        (old[*i].range.start == 0) == (range.start == 0)
                            && old[*i].raw.as_ref() == &source[range.clone()]
                    })?;
                    Some(&old[indices.swap_remove(position)])
                });
                let (projected, raw) = match cached {
                    Some(chunk) => (chunk.lines.clone(), chunk.raw.clone()),
                    None => (
                        project_chunk(&source[range.clone()], range.start == 0, None),
                        Arc::from(&source[range.clone()]),
                    ),
                };
                self.lines.extend(projected.iter().cloned());
                self.chunks.push(Chunk {
                    range,
                    raw,
                    hash,
                    lines: projected,
                });
            }
            // Weak identity detects composition changes without keeping the
            // editor's Vec shared and forcing a full text clone on each keystroke.
            self.source = Some(Arc::downgrade(&source));
            self.revision = revision;
        }
        if self.layout_key != key {
            self.layouts.clear();
        }
        self.layout_key = key;
        let ids: std::collections::HashSet<usize> = self.lines.iter().map(line_id).collect();
        self.layouts.retain(|id, _| ids.contains(id));
        self.heights = self
            .lines
            .iter()
            .map(|line| {
                self.layouts.get(&line_id(line)).map_or_else(
                    || estimated_height(line, width, font, lh),
                    |layout| layout.height,
                )
            })
            .collect();
        self.rebuild_offsets(0);
        self.tops_dirty = true;
        self.rebuild_tops();
    }

    fn rebuild_offsets(&mut self, start: usize) {
        self.offsets.resize(self.lines.len(), 0);
        let mut offset = if start == 0 {
            0
        } else {
            self.offsets[start - 1] + self.lines[start - 1].len + 1
        };
        for index in start..self.lines.len() {
            self.offsets[index] = offset;
            offset += self.lines[index].len + 1;
        }
    }

    fn rebuild_tops(&mut self) {
        if !self.tops_dirty {
            return;
        }
        self.tops.clear();
        let mut y = PAGE_TOP;
        for h in &self.heights {
            self.tops.push(y);
            y += h;
        }
        self.tops.push(y);
        self.tops_dirty = false;
    }

    fn ensure_layout(
        &mut self,
        index: usize,
        width: f32,
        font: f32,
        lh: f32,
        theme: &ThemeColors,
        window: &Window,
    ) -> Arc<Layout> {
        let line = &self.lines[index];
        let id = line_id(line);
        let revealed = line.math.iter().position(|span| {
            let start = (index - span.lines_before, span.first_col);
            let end = (index + span.lines_after, span.last_col);
            self.edit_cursor
                .is_some_and(|cursor| start < cursor && cursor < end)
        });
        let delimiters = line.revealed_delimiters(index, self.edit_cursor);
        let editing_rule = line.kind == LineKind::Rule
            && self
                .edit_cursor
                .is_some_and(|(row, col)| row == index && (1..line.len).contains(&col));
        if let Some(layout) = self.layouts.get(&id).filter(|l| {
            l.formulas.pending.iter().all(|r| r.result.get().is_none())
                && l.revealed_math == revealed
                && l.editing_rule == editing_rule
                && l.delimiters == delimiters
        }) {
            self.tops_dirty |= self.heights[index] != layout.height;
            self.heights[index] = layout.height;
            return layout.clone();
        }
        let mut active = line.with_delimiters(&delimiters);
        if let Some(span) = revealed.map(|i| &line.math[i]) {
            for g in &mut active.to_mut().glyphs {
                if span.source.contains(&g.source.start) {
                    g.style.code = true;
                    if g.text == "$" {
                        g.style.syntax = Some(zmark_core::syntax::SyntaxRole::Comment);
                    }
                }
            }
        }
        let layout = Arc::new(layout_line(
            &active,
            width,
            font,
            lh,
            theme,
            revealed,
            delimiters,
            editing_rule,
            &mut self.formulas,
            window,
        ));
        self.tops_dirty |= self.heights[index] != layout.height;
        self.heights[index] = layout.height;
        self.layouts.insert(id, layout.clone());
        layout
    }
}

fn estimated_height(line: &LiveLine, width: f32, font: f32, lh: f32) -> f32 {
    let wrap = ((line.glyphs.len() as f32 * font * 0.55) / width.max(80.))
        .ceil()
        .max(1.);
    font * heading_scale(line.kind) * lh * wrap
        + line_padding(line.kind)
        + (line.images.len()
            + usize::from(line.diagram.is_some())
            + usize::from(line.kind == LineKind::Toc)) as f32
            * 240.
}

fn project_chunk(
    source: &[String],
    document_start: bool,
    old: Option<&[Arc<LiveLine>]>,
) -> Vec<Arc<LiveLine>> {
    let mut projected = zmark_core::live::project_fragment(&source.join("\n"), document_start);
    let mut start = 0;
    while start < projected.len() {
        let count = projected[start].fence_lines;
        if count == 0 {
            start += 1;
            continue;
        }
        let range = start..start + count;
        start += count;

        // Color the visible code (quote/list prefixes have already been removed).
        // A synthetic closing fence also keeps a shorter literal fence inside
        // an unfinished block from being mistaken for its terminator.
        let mut code: Vec<String> = projected[range.clone()]
            .iter()
            .map(|l| l.glyphs.iter().map(|g| g.text.as_str()).collect())
            .collect();
        code[0].insert_str(0, "```");
        if count > 1 && projected[range.end - 1].kind == LineKind::Fence {
            code[count - 1] = "```".to_owned();
        } else {
            code.push("```".to_owned());
        }
        for (line, tokens) in projected[range]
            .iter_mut()
            .zip(super::block_edit::code_block_tokens(&code))
        {
            if line.kind != LineKind::Code {
                continue;
            }
            let mut col = 0;
            let mut glyph_col = 0;
            let mut glyphs = Arc::make_mut(line).glyphs.iter_mut();
            for token in tokens {
                use crate::views::editor::MarkdownTokenKind as K;
                use zmark_core::syntax::SyntaxRole as R;
                let role = match token.kind {
                    K::Keyword => R::Keyword,
                    K::Function => R::Function,
                    K::Attribute => R::Attribute,
                    K::StringLiteral => R::String,
                    K::Number => R::Number,
                    K::Comment => R::Comment,
                    _ => R::Plain,
                };
                let end = col + token.text.chars().count();
                while glyph_col < end {
                    let Some(glyph) = glyphs.next() else {
                        break;
                    };
                    glyph_col += glyph.text.chars().count();
                    glyph.style.syntax = Some(role);
                }
                col = end;
            }
        }
    }
    if let Some(old) = old {
        for (line, previous) in projected.iter_mut().zip(old) {
            if line.as_ref() == previous.as_ref() {
                *line = previous.clone();
            }
        }
    }
    projected
}

fn heading_scale(kind: LineKind) -> f32 {
    match kind {
        LineKind::Heading(1) => 1.875,
        LineKind::Heading(2) => 1.5,
        LineKind::Heading(3) => 1.25,
        LineKind::Heading(4) => 1.12,
        LineKind::Heading(5) => 1.04,
        LineKind::Heading(_) => 1.0,
        LineKind::Fence => 0.78,
        _ => 1.0,
    }
}
fn line_padding(kind: LineKind) -> f32 {
    match kind {
        LineKind::Heading(_) => 18.,
        LineKind::Table { .. } => 12.,
        LineKind::Code => 0.,
        LineKind::Fence => 8.,
        _ => 4.,
    }
}

fn ink_center_y(shaped: &ShapedLine, row_height: f32, window: &Window) -> f32 {
    // Match ShapedLine::paint's baseline, then convert font coordinates (y up)
    // into canvas coordinates (y down). The row box includes asymmetric font
    // leading, so its center is not necessarily the visible text's center.
    let baseline =
        (row_height - f32::from(shaped.ascent + shaped.descent)) * 0.5 + f32::from(shaped.ascent);
    let mut top = f32::INFINITY;
    let mut bottom = f32::NEG_INFINITY;
    let mut measured = HashMap::new();
    for run in &shaped.runs {
        for glyph in &run.glyphs {
            let Some(ch) = shaped
                .text
                .get(glyph.index..)
                .and_then(|s| s.chars().next())
            else {
                continue;
            };
            if ch.is_whitespace() {
                continue;
            }
            let bounds = measured.entry((run.font_id, ch)).or_insert_with(|| {
                window
                    .text_system()
                    .typographic_bounds(run.font_id, shaped.font_size, ch)
                    .ok()
            });
            if let Some(bounds) = bounds.as_ref().filter(|b| b.size.height > px(0.)) {
                let origin = baseline + f32::from(glyph.position.y);
                top = top.min(origin - f32::from(bounds.bottom()));
                bottom = bottom.max(origin - f32::from(bounds.top()));
            }
        }
    }
    if top.is_finite() && bottom.is_finite() && bottom > top {
        (top + bottom) * 0.5
    } else {
        row_height * 0.5
    }
}

fn layout_line(
    line: &LiveLine,
    width: f32,
    font: f32,
    lh: f32,
    theme: &ThemeColors,
    revealed_math: Option<usize>,
    delimiters: Vec<(usize, char)>,
    editing_rule: bool,
    formulas: &mut math::FormulaCache,
    window: &Window,
) -> Layout {
    let font_size = font * heading_scale(line.kind);
    let row_height = font_size
        * if matches!(line.kind, LineKind::Heading(_)) {
            1.35
        } else {
            lh
        };
    let inset = ((line.indent + line.quote_depth.saturating_sub(1)) as f32 * 16.).min(width * 0.4)
        + if line.bullet.is_some() || line.task.is_some() || line.quote {
            26.
        } else if line.kind == LineKind::Code {
            12.
        } else {
            0.
        };
    let top = if matches!(line.kind, LineKind::Heading(_)) {
        12.
    } else {
        line_padding(line.kind) * 0.5
    };
    let table = matches!(line.kind, LineKind::Table { .. }) && !line.cells.is_empty();
    let default_cell = [0..line.len];
    let cells = if table {
        line.cells.as_slice()
    } else {
        &default_cell
    };
    let cell_width = (width - inset) / cells.len() as f32;
    let available = (cell_width - if table { 20. } else { 8. }).max(20.);
    let mut uses = math::FormulaUses::default();
    let atoms = if line.kind == LineKind::Rule && !editing_rule {
        Vec::new()
    } else {
        typography::atoms(
            line,
            revealed_math,
            font_size,
            available,
            formulas,
            &mut uses,
        )
    };
    let mut rows = Vec::new();
    let mut max_height = row_height;
    for (cell, source) in cells.iter().enumerate() {
        let tail = &atoms[atoms.partition_point(|a| a.source().start < source.start)..];
        let glyphs = &tail[..tail.partition_point(|a| a.source().end <= source.end)];
        let measured = RichRow::shape(glyphs, line.kind, font_size, theme, window);
        // Short rows need only explicit breaks around block formulas and <br>.
        let breaks = if measured.width() > available {
            typography::WrapPoints::new(glyphs)
        } else {
            typography::WrapPoints::default()
        };
        let mut start = 0;
        let mut y = 0.;
        loop {
            let end = breaks.row_end(glyphs, &measured.positions, start, available);
            let slice = &glyphs[start..end];
            let shaped = if start == 0 && end == glyphs.len() {
                measured.clone()
            } else {
                RichRow::shape(slice, line.kind, font_size, theme, window)
            };
            let a = if start == 0 {
                source.start
            } else {
                glyphs[start].source().start
            };
            let b = if end == glyphs.len() {
                source.end
            } else {
                glyphs[end].source().start
            };
            let mut positions = vec![shaped.width(); b - a + 1];
            let mut filled = a;
            for (i, glyph) in slice.iter().enumerate() {
                let range = glyph.source();
                let x = shaped.positions[i];
                if filled < range.end {
                    positions[filled - a..range.end - a].fill(x);
                }
                if glyph.math().is_some() {
                    for col in range.clone() {
                        positions[col - a] = x
                            + (shaped.positions[i + 1] - x) * (col - range.start) as f32
                                / range.len() as f32;
                    }
                }
                filled = filled.max(range.end);
            }
            let height = row_height.max(shaped.ascent + shaped.descent);
            let slack = (available - shaped.width()).max(0.);
            use zmark_core::live::Alignment;
            let display = matches!(slice, [atom] if atom.display_math());
            let padding = if display { font_size * 0.35 } else { 0. };
            let align = match line.alignments.get(cell) {
                Some(Alignment::Right) => slack,
                Some(Alignment::Center) => slack * 0.5,
                _ if display => slack * 0.5,
                _ => 0.,
            };
            let x = inset + cell as f32 * cell_width + if table { 10. } else { 0. } + align;
            let ink_center_y = shaped.ink_center(height, window);
            rows.push(Row {
                shaped,
                source: a..b,
                positions: Arc::new(positions),
                x,
                y: top + y + padding,
                width: available - align,
                height,
                ink_center_y,
            });
            y += height + 2. * padding;
            if end >= glyphs.len() {
                break;
            }
            start = end;
        }
        max_height = max_height.max(y);
    }
    let mut height = max_height + line_padding(line.kind);
    if atoms.is_empty() && line.math.iter().any(|m| m.lines_before > 0) && revealed_math.is_none() {
        // The formula occupies its opening row. Keep continuation lines as
        // keyboard-accessible source locations without reserving empty paragraphs.
        for row in &mut rows {
            row.height = 2.;
            row.y = 0.;
            row.ink_center_y = 1.;
        }
        height = 2.;
    }
    if line.kind == LineKind::TableSeparator {
        rows.clear();
        height = 2.;
    }
    if line.kind == LineKind::Rule && !editing_rule {
        for row in &mut rows {
            row.positions = Arc::new(vec![width - 2.; line.len + 1]);
            row.height = 28.;
            row.ink_center_y = row.height * 0.5;
        }
        height = 28.;
    }
    // Attach a single preview to the closing source row. It has no source
    // positions, so navigation, selection and IME stay in the actual TeX.
    let preview = revealed_math
        .map(|i| &line.math[i])
        .filter(|s| s.lines_after == 0 && !s.tex.trim().is_empty())
        .and_then(|span| {
            let cell = cells
                .iter()
                .position(|c| c.contains(&span.source.start))
                .unwrap_or(0);
            let atom = typography::equation(span, font_size, available, formulas, &mut uses)?;
            let preview_theme = ThemeColors {
                bg: theme.code_bg,
                ..theme.clone()
            };
            let shaped = RichRow::shape(&[atom], line.kind, font_size, &preview_theme, window);
            let preview_height = row_height.max(shaped.ascent + shaped.descent) + font_size * 0.65;
            let preview = EquationPreview {
                shaped,
                x: inset + cell as f32 * cell_width,
                y: height,
                width: cell_width,
                height: preview_height,
            };
            height += preview_height;
            Some(preview)
        });
    // Reserve image height before the asynchronous decode. It stays stable as the
    // image arrives, so text below it doesn't jump while typing or scrolling.
    height += (line.images.len()
        + usize::from(line.diagram.is_some())
        + usize::from(line.kind == LineKind::Toc)) as f32
        * 240.;
    uses.finish();
    Layout {
        formulas: uses,
        preview,
        rows,
        height,
        revealed_math,
        delimiters,
        editing_rule,
    }
}

impl WorkspaceView {
    /// Keep component editing/IME behavior while drawing its caret in the same
    /// uncached animation layer as Markdown. The trailing canvas runs after the
    /// input's layout, so transparent ink is not resolved back to a theme color.
    pub(super) fn with_markdown_caret<M: gpui_base::input::InputModeKind>(
        &self,
        input: &Entity<gpui_base::input::InputBaseState<M>>,
        element: impl IntoElement,
        identity: usize,
    ) -> impl IntoElement {
        let mut input_identity = std::collections::hash_map::DefaultHasher::new();
        (input.entity_id(), identity).hash(&mut input_identity);
        let identity = input_identity.finish() as usize;
        let input = input.clone();
        let styled_input = input.clone();
        let presentation = self.live_editor.presentation.clone();
        let revision = self.state.editor.revision;
        let reduced = self.state.preferences.reduce_motion;
        let color = self.state.theme.text_primary;
        div().relative().w_full().min_w_0().child(element).child(
            canvas(
                move |_, window, cx| {
                    use gpui_component::ActiveTheme;
                    let theme = cx.theme();
                    let style = gpui_base::input::InputEditorStyle {
                        foreground: theme.foreground,
                        muted_foreground: theme.muted_foreground,
                        background: theme
                            .highlight_theme
                            .style
                            .editor_background
                            .unwrap_or_else(|| theme.input_background()),
                        border: theme.border,
                        selection: theme.selection,
                        caret: transparent_black(),
                        ..Default::default()
                    };
                    styled_input.update(cx, |input, _| input.set_editor_style(style));
                    window.text_style()
                },
                move |bounds, text_style, window, cx| {
                    let input = input.read(cx);
                    let focus = input.focus_handle(cx);
                    if !focus.is_focused(window) {
                        return;
                    }
                    let mut visual = presentation.lock().unwrap();
                    visual.target = None;
                    visual.focus = Some(focus);
                    visual.identity = (identity, input.cursor(), revision);
                    visual.reduced = reduced;
                    visual.composing = false;
                    visual.color = color;
                    if !input.selected_range().is_empty() {
                        return;
                    }
                    let Some(geometry) = input.prepaint_caret_geometry() else {
                        return;
                    };
                    let native = geometry.cursor_bounds();
                    let line_height = f32::from(geometry.line_height());
                    use gpui_base::input::{DisplayPoint, RopeExt};
                    // Use the rendered row, including soft wraps and affinity at
                    // a wrap boundary, to match Markdown's visible-ink centering.
                    let row_top =
                        native.top() - (geometry.line_height() - native.size.height) * 0.5;
                    let row_index = (f32::from(row_top - geometry.input_bounds().top())
                        / line_height)
                        .round()
                        .max(0.) as usize;
                    let map = input.display_map();
                    let text = input.text();
                    let start = map.display_pos_to_buffer_pos(DisplayPoint::new(row_index, 0));
                    let start = text.line_start_offset(start.line) + start.col;
                    let end = if row_index + 1 < map.display_row_count() {
                        let end =
                            map.display_pos_to_buffer_pos(DisplayPoint::new(row_index + 1, 0));
                        text.line_start_offset(end.line) + end.col
                    } else {
                        text.len()
                    };
                    let row = text.slice(start..end).to_string();
                    let row = row.trim_end_matches(['\r', '\n']);
                    let shaped = window.text_system().shape_line(
                        row.to_owned().into(),
                        text_style.font_size.to_pixels(window.rem_size()),
                        &[text_style.to_run(row.len())],
                        None,
                    );
                    let height = line_height * 0.9;
                    let center = ink_center_y(&shaped, line_height, window);
                    let target = Bounds::new(
                        point(
                            native.left(),
                            native.top() + geometry.scroll_offset().y
                                - (geometry.line_height() - native.size.height) * 0.5
                                + px(center - height * 0.5),
                        ),
                        size(px(2.), px(height)),
                    );
                    // A single-line input's text box is exactly one line high.
                    // Let the ink-centered caret use the surrounding row padding,
                    // while still hiding rows clipped by the textarea's scroll.
                    let viewport = bounds.intersect(&window.content_mask().bounds);
                    let visible_top = row_top + geometry.scroll_offset().y;
                    visual.viewport = Some(viewport);
                    if visible_top >= geometry.input_bounds().top()
                        && visible_top + geometry.line_height() <= geometry.input_bounds().bottom()
                        && target.top() >= viewport.top()
                        && target.bottom() <= viewport.bottom()
                    {
                        visual.target = Some(target);
                    }
                },
            )
            .absolute()
            .inset_0()
            .size_full(),
        )
    }

    /// Keep decorative caret frames outside the cached document/workspace subtree.
    pub fn cached_with_caret(workspace: Entity<Self>, cx: &mut App) -> AnyView {
        let presentation = workspace.read(cx).live_editor.presentation.clone();
        let animation = workspace.read(cx).live_editor.caret.clone();
        let caret = cx.new(|_| LiveCaretView {
            presentation,
            animation,
        });
        cx.new(|_| LiveWorkspaceRoot { workspace, caret }).into()
    }

    pub(super) fn hide_live_caret(&mut self) {
        self.live_editor.presentation.lock().unwrap().target = None;
    }

    pub(super) fn is_live_markdown(&self) -> bool {
        self.state
            .doc()
            .path
            .as_ref()
            .is_none_or(|p| zmark_core::file_ops::is_markdown(p))
    }

    pub(super) fn live_line(&self, line: usize) -> Option<&LiveLine> {
        self.live_editor.lines.get(line).map(AsRef::as_ref)
    }

    pub(super) fn live_delete_selection(&mut self) -> bool {
        if !self.is_live_markdown() {
            return false;
        }
        let Some((a, b)) = self.state.editor.selection() else {
            return false;
        };
        let (line, start) = self.state.editor.position_for_offset(a);
        let (end_line, end) = self.state.editor.position_for_offset(b);
        let Some(projected) = self.live_line(line) else {
            return false;
        };
        if line != end_line || matches!(projected.kind, LineKind::Code | LineKind::Fence) {
            return false;
        }
        let range = projected.deletion_range(start..end);
        let base = a - start;
        let _ = self
            .state
            .editor
            .replace_ranges(&[base + range.start..base + range.end], &[String::new()]);
        true
    }

    pub(super) fn live_link_at(&self, position: Point<Pixels>) -> Option<String> {
        let (_, line, col) = self.live_hit(position)?;
        self.live_line(line)?
            .glyphs
            .iter()
            .filter(|g| g.source.start <= col && g.source.end >= col)
            .find_map(|g| g.style.link.as_deref().map(str::to_owned))
    }

    pub(super) fn live_table_tab(&mut self, back: bool) -> bool {
        if !self.is_live_markdown() {
            return false;
        }
        let (line, col) = self.state.editor.cursor();
        let Some(current) = self
            .live_line(line)
            .filter(|l| matches!(l.kind, LineKind::Table { .. }))
        else {
            return false;
        };
        let cell = current
            .cells
            .iter()
            .position(|c| col <= c.end)
            .unwrap_or(current.cells.len().saturating_sub(1));
        let target = if back {
            if cell > 0 {
                Some((line, current.cells[cell - 1].start))
            } else {
                (0..line)
                    .rev()
                    .take_while(|l| {
                        self.live_line(*l).is_some_and(|p| {
                            matches!(p.kind, LineKind::Table { .. } | LineKind::TableSeparator)
                        })
                    })
                    .find_map(|l| {
                        self.live_line(l)
                            .filter(|p| matches!(p.kind, LineKind::Table { .. }))
                            .and_then(|p| p.cells.last())
                            .map(|c| (l, c.start))
                    })
            }
        } else if cell + 1 < current.cells.len() {
            Some((line, current.cells[cell + 1].start))
        } else {
            (line + 1..self.live_editor.lines.len())
                .take_while(|l| {
                    self.live_line(*l).is_some_and(|p| {
                        matches!(p.kind, LineKind::Table { .. } | LineKind::TableSeparator)
                    })
                })
                .find_map(|l| {
                    self.live_line(l)
                        .filter(|p| matches!(p.kind, LineKind::Table { .. }))
                        .and_then(|p| p.cells.first())
                        .map(|c| (l, c.start))
                })
        };
        if let Some((l, c)) = target {
            let c = self
                .live_line(l)
                .and_then(|p| {
                    let cell = p.cells.iter().find(|cell| cell.start == c)?;
                    p.glyphs
                        .iter()
                        .find(|g| g.source.start >= cell.start && g.source.end <= cell.end)
                })
                .map_or(c, |g| g.source.start);
            self.state.editor.set_cursor(l, c);
            self.live_editor.reveal = true;
        }
        true
    }

    pub(super) fn live_hit(&self, position: Point<Pixels>) -> Option<(usize, usize, usize)> {
        let rows = self.source_rows.lock().unwrap();
        let distance = |r: &SourceRow| {
            let dy = (position.y - r.bounds.top()).min(px(0.)).abs()
                + (position.y - r.bounds.bottom()).max(px(0.));
            let dx = (position.x - r.bounds.left()).min(px(0.)).abs()
                + (position.x - r.bounds.right()).max(px(0.));
            f32::from(dy) * 10000. + f32::from(dx)
        };
        let row = rows
            .iter()
            .min_by(|a, b| distance(a).total_cmp(&distance(b)))?;
        let physical = row.visual.physical_line_idx;
        let base = self.live_line(physical)?;
        let line =
            base.with_delimiters(&base.revealed_delimiters(physical, self.live_editor.edit_cursor));
        let x = f32::from(position.x - row.bounds.left());
        let stops: Vec<usize> = line
            .stops()
            .into_iter()
            .filter(|c| {
                *c >= row.visual.char_start && *c <= row.visual.char_start + row.visual.char_len
            })
            .collect();
        let col = stops
            .into_iter()
            .min_by(|a, b| {
                (row.positions[*a - row.visual.char_start] - x)
                    .abs()
                    .total_cmp(&(row.positions[*b - row.visual.char_start] - x).abs())
            })
            .unwrap_or(row.visual.char_start);
        Some((row.index, row.visual.physical_line_idx, col))
    }

    /// Navigation uses the rendered source map, so an arrow skips a whole Markdown
    /// delimiter and vertical movement follows actual proportional-font wrapping.
    pub(super) fn live_key(&mut self, key: &str, shift: bool, window: &Window) -> bool {
        if !self.is_live_markdown() {
            return false;
        }
        let (line, col) = self.state.editor.cursor();
        let Some(projected) = self.live_editor.lines.get(line).cloned() else {
            return false;
        };
        let delimiters = projected.revealed_delimiters(line, Some((line, col)));
        let projected = projected.with_delimiters(&delimiters);
        let stops = projected.stops();
        let count = self.state.editor.lines.len();
        let mut target = None;
        match key {
            "backspace" | "delete" if self.state.editor.selection().is_some() => {
                return self.live_delete_selection()
            }
            "left" => {
                if !shift {
                    if let Some((a, _)) = self.state.editor.selection() {
                        target = Some(self.state.editor.position_for_offset(a));
                    }
                }
                if target.is_none() {
                    target = stops
                        .iter()
                        .rev()
                        .find(|c| **c < col)
                        .map(|c| (line, *c))
                        .or_else(|| {
                            (line > 0).then(|| (line - 1, self.state.editor.line_len(line - 1)))
                        });
                }
            }
            "right" => {
                if !shift {
                    if let Some((_, b)) = self.state.editor.selection() {
                        target = Some(self.state.editor.position_for_offset(b));
                    }
                }
                if target.is_none() {
                    target = stops
                        .iter()
                        .find(|c| **c > col)
                        .map(|c| (line, *c))
                        .or_else(|| {
                            (line + 1 < count).then(|| {
                                (
                                    line + 1,
                                    self.live_line(line + 1).map_or(0, LiveLine::content_start),
                                )
                            })
                        });
                }
            }
            "home" => target = Some((line, projected.content_start())),
            "end" => target = Some((line, projected.len)),
            "up" | "down" => {
                let rows = self.source_rows.lock().unwrap();
                if let Some(row) = rows.iter().find(|r| {
                    r.visual.physical_line_idx == line
                        && col >= r.visual.char_start
                        && col <= r.visual.char_start + r.visual.char_len
                }) {
                    let x = row.bounds.left()
                        + px(row.positions
                            [(col - row.visual.char_start).min(row.positions.len() - 1)]);
                    let y = if key == "up" {
                        row.bounds.top() - px(2.)
                    } else {
                        row.bounds.bottom() + px(2.)
                    };
                    drop(rows);
                    target = self
                        .live_hit(point(x, y))
                        .map(|(_, l, c)| (l, c))
                        .filter(|p| *p != (line, col));
                }
                if target.is_none() {
                    let mut next = if key == "up" {
                        line.saturating_sub(1)
                    } else {
                        (line + 1).min(count - 1)
                    };
                    if self
                        .live_line(next)
                        .is_some_and(|l| l.kind == LineKind::TableSeparator)
                    {
                        next = if key == "up" {
                            next.saturating_sub(1)
                        } else {
                            (next + 1).min(count - 1)
                        };
                    }
                    target = Some((next, col.min(self.state.editor.line_len(next))));
                }
            }
            "backspace" | "delete" if self.state.editor.selection().is_none() => {
                let glyph = if key == "backspace" {
                    projected.glyphs.iter().rev().find(|g| g.source.end <= col)
                } else {
                    projected.glyphs.iter().find(|g| g.source.start >= col)
                };
                if let Some(glyph) = glyph {
                    let offset = self.state.editor.offset_for_position((line, 0));
                    let range = projected.deletion_range(glyph.source.clone());
                    let _ = self.state.editor.replace_ranges(
                        &[offset + range.start..offset + range.end],
                        &[String::new()],
                    );
                    return true;
                }
                if key == "backspace" && col > 0 && col <= projected.content_start() {
                    let offset = self.state.editor.offset_for_position((line, 0));
                    let _ = self
                        .state
                        .editor
                        .replace_ranges(&[offset..offset + col], &[String::new()]);
                    return true;
                }
                return false;
            }
            "enter"
                if self.state.editor.selection().is_none()
                    && !matches!(projected.kind, LineKind::Code | LineKind::Fence) =>
            {
                let raw = &self.state.editor.lines[line];
                let indent: String = raw
                    .chars()
                    .take_while(|c| *c == ' ' || *c == '\t')
                    .collect();
                let trimmed = raw.trim_start();
                if !shift
                    && projected.math_block_opener
                    && raw.trim_end() == "$$"
                    && col == self.state.editor.line_len(line)
                {
                    let eol = if self.state.editor.lines.iter().any(|s| s.ends_with('\r')) {
                        "\r\n"
                    } else {
                        "\n"
                    };
                    let next_is_closer = self
                        .state
                        .editor
                        .lines
                        .get(line + 1)
                        .is_some_and(|s| s.trim_end_matches('\r') == "$$");
                    let insertion = if next_is_closer {
                        eol.to_owned()
                    } else {
                        format!("{eol}{eol}$$")
                    };
                    self.state.editor.insert_text(&insertion);
                    self.state.editor.set_cursor(line + 1, 0);
                    return true;
                }
                let prefix = if projected.task.is_some() {
                    Some(format!("{indent}- [ ] "))
                } else if projected.bullet.as_deref() == Some("•") {
                    Some(format!(
                        "{indent}{} ",
                        trimmed.chars().next().unwrap_or('-')
                    ))
                } else if let Some(n) = projected
                    .bullet
                    .as_ref()
                    .and_then(|s| s.trim_end_matches('.').parse::<u64>().ok())
                {
                    Some(format!("{indent}{}. ", n.saturating_add(1)))
                } else if projected.quote {
                    Some(format!("{indent}> "))
                } else {
                    None
                };
                if let Some(prefix) = prefix {
                    if projected.glyphs.is_empty() {
                        let offset = self.state.editor.offset_for_position((line, 0));
                        let _ = self
                            .state
                            .editor
                            .replace_ranges(&[offset..offset + projected.len], &[String::new()]);
                    } else {
                        let eol = if raw.ends_with('\r') { "\r\n" } else { "\n" };
                        self.state.editor.insert_text(&format!("{eol}{prefix}"));
                    }
                    return true;
                }
                return false;
            }
            _ => return false,
        }
        if let Some((l, c)) = target {
            if shift {
                self.state.editor.select_to(l, c, true);
            } else {
                self.state.editor.set_cursor(l, c);
            }
            self.live_editor.reveal = true;
        }
        let _ = window;
        true
    }

    pub(super) fn render_live_editor(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = self.state.theme.clone();
        let font_size = self.state.preferences.font_size;
        let line_height = zmark_core::config::Preferences::sanitize_line_height(
            self.state.preferences.line_height,
        );
        // Use this frame's sidebar geometry. Bounds from the previous prepaint
        // lag behind a resize and make the text/caret catch up after it stops.
        let pane_width = f32::from(window.viewport_size().width) - self.visible_drawer_width();
        let width = (pane_width - 80.)
            .min(self.state.preferences.max_column_width)
            .max(80.);
        let left = ((pane_width - width) * 0.5).max(16.);
        let display = self.source_display_lines();
        let revision = self.state.editor.revision;
        let buffer_edit = self
            .state
            .editor
            .single_line_edit_since(self.live_editor.revision);
        let preedit = match &self.source_composition {
            None => Preedit::Inactive,
            Some(c) if display.len() == self.state.editor.lines.len() && !c.text.contains('\n') => {
                Preedit::SingleLine(c.cursor.0)
            }
            Some(_) => Preedit::Multiline,
        };
        let edited_line = if revision == self.live_editor.revision || buffer_edit.is_some() {
            preedit.single_changed_line(self.live_editor.preedit, buffer_edit)
        } else {
            None
        };
        self.live_editor.preedit = preedit;
        self.live_editor.update(
            display,
            self.state.active.clone(),
            revision,
            edited_line,
            width,
            font_size,
            line_height,
            &theme,
        );
        if self.source_composition.is_none() && self.state.editor.selection().is_none() {
            let (line, col) = self.state.editor.cursor();
            if let Some(projected) = self.live_line(line) {
                let markers = projected.revealed_delimiters(line, Some((line, col)));
                let stops = projected.with_delimiters(&markers).stops();
                if stops.binary_search(&col).is_err() {
                    if let Some(next) = stops.into_iter().find(|c| *c >= col) {
                        self.state.editor.set_cursor(line, next);
                    }
                }
            }
        }
        let cursor = self.source_display_cursor();
        self.live_editor.edit_cursor = (window.is_window_active()
            && self.focus_handle.is_focused(window)
            && self.state.editor.selection().is_none())
        .then_some(cursor);
        let identity = (self.state.editor.revision, cursor.0, cursor.1);
        let reveal = self.live_editor.reveal
            || self
                .live_editor
                .last_cursor
                .is_some_and(|old| old != identity);
        self.live_editor.last_cursor = Some(identity);
        self.live_editor.reveal = false;
        let scroll = self.live_editor.scroll.clone();
        let viewport = self
            .editor_content_bounds
            .map_or(700., |b| f32::from(b.size.height));
        let offset = (-f32::from(scroll.offset().y)).max(0.);

        let first = self
            .live_editor
            .tops
            .partition_point(|y| *y < (offset - 200.).max(0.))
            .saturating_sub(1);
        let last = self
            .live_editor
            .tops
            .partition_point(|y| *y < offset + viewport + 200.)
            .min(self.live_editor.lines.len());
        let anchor_before = self
            .live_editor
            .tops
            .get(first)
            .copied()
            .unwrap_or(PAGE_TOP);
        for index in first..last {
            self.live_editor
                .ensure_layout(index, width, font_size, line_height, &theme, window);
        }
        if reveal && cursor.0 < self.live_editor.lines.len() {
            self.live_editor
                .ensure_layout(cursor.0, width, font_size, line_height, &theme, window);
        }
        self.live_editor.rebuild_tops();
        let anchor_after = self
            .live_editor
            .tops
            .get(first)
            .copied()
            .unwrap_or(PAGE_TOP);
        if (anchor_before - anchor_after).abs() > 0.5 {
            scroll.set_offset(point(
                px(0.),
                scroll.offset().y - px(anchor_after - anchor_before),
            ));
        }
        if reveal {
            if let Some(top) = self.live_editor.tops.get(cursor.0) {
                let row_y = self
                    .live_editor
                    .lines
                    .get(cursor.0)
                    .and_then(|l| self.live_editor.layouts.get(&line_id(l)))
                    .and_then(|l| {
                        l.rows
                            .iter()
                            .find(|r| cursor.1 >= r.source.start && cursor.1 <= r.source.end)
                    })
                    .map_or(0., |r| r.y);
                let y = top + row_y;
                if y < offset + 12. {
                    scroll.set_offset(point(px(0.), px(-(y - 12.).max(0.))));
                } else if y + font_size * 2. > offset + viewport - 20. {
                    scroll.set_offset(point(
                        px(0.),
                        px(-(y + font_size * 2. + 20. - viewport).max(0.)),
                    ));
                }
            }
        }
        let offset = (-f32::from(scroll.offset().y)).max(0.);
        // A reveal can jump beyond the previously measured viewport. Settle its
        // visible heights before placing any rows, including empty table cells.
        for _ in 0..3 {
            let first = self
                .live_editor
                .tops
                .partition_point(|y| *y < (offset - 200.).max(0.))
                .saturating_sub(1);
            let last = self
                .live_editor
                .tops
                .partition_point(|y| *y < offset + viewport + 200.)
                .min(self.live_editor.lines.len());
            let mut changed = false;
            for index in first..last {
                let before = self.live_editor.heights[index];
                self.live_editor.ensure_layout(
                    index,
                    width,
                    font_size,
                    line_height,
                    &theme,
                    window,
                );
                changed |= (before - self.live_editor.heights[index]).abs() > 0.1;
            }
            if !changed {
                break;
            }
            self.live_editor.rebuild_tops();
        }
        let first = self
            .live_editor
            .tops
            .partition_point(|y| *y < (offset - 100.).max(0.))
            .saturating_sub(1);
        let last = self
            .live_editor
            .tops
            .partition_point(|y| *y < offset + viewport + 100.)
            .min(self.live_editor.lines.len());
        let selection = Arc::new(self.source_display_selection_ranges());
        let marked = self.source_marked_range();
        let view = cx.entity().clone();
        let mut elements = Vec::new();
        let mut requests: Vec<Arc<math::Request>> = Vec::new();
        for index in first..last {
            let layout = self.live_editor.ensure_layout(
                index,
                width,
                font_size,
                line_height,
                &theme,
                window,
            );
            if self.live_editor.formula_task.is_none() && requests.len() < 4 {
                for r in &layout.formulas.pending {
                    if !requests.iter().any(|existing| Arc::ptr_eq(existing, r)) {
                        requests.push(r.clone());
                        if requests.len() == 4 {
                            break;
                        }
                    }
                }
            }
            let line = self.live_editor.lines[index].clone();
            let top = self.live_editor.tops[index];
            let offset = self.live_editor.offsets[index];
            let mut block = div()
                .id(("live_line", index))
                .absolute()
                .left(px(left))
                .top(px(top))
                .w(px(width))
                .h(px(layout.height))
                .when(matches!(line.kind, LineKind::Code | LineKind::Fence), |d| {
                    d.bg(theme.code_bg)
                })
                .when(line.quote, |d| {
                    d.border_l_2().border_color(theme.text_muted)
                })
                .when(
                    matches!(line.kind, LineKind::Table { .. } | LineKind::TableSeparator),
                    |d| d.border_b_1().border_color(theme.border),
                )
                .when(matches!(line.kind, LineKind::Table { header: true }), |d| {
                    d.bg(theme.bg)
                })
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, event, window, cx| {
                        cx.stop_propagation();
                        this.source_mouse_down(event, window, cx);
                    }),
                )
                .on_mouse_down(
                    MouseButton::Middle,
                    cx.listener(|this, event, window, cx| {
                        cx.stop_propagation();
                        this.source_mouse_down(event, window, cx);
                    }),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(|this, event, window, cx| {
                        cx.stop_propagation();
                        this.source_mouse_down(event, window, cx);
                    }),
                );
            for level in 1..line.quote_depth.min((width * 0.4 / 16.) as usize + 1) {
                block = block.child(
                    div()
                        .absolute()
                        .left(px(level as f32 * 16.))
                        .h_full()
                        .w(px(2.))
                        .bg(theme.text_muted),
                );
            }
            if line.kind == LineKind::Rule && !layout.editing_rule {
                block = block.child(
                    div()
                        .absolute()
                        .top(px(13.))
                        .w_full()
                        .h(px(1.))
                        .bg(theme.border),
                );
            }
            if let Some(bullet) = &line.bullet {
                block = block.child(
                    div()
                        .absolute()
                        .left(px(line.indent as f32 * 16.))
                        .top(px(2.))
                        .text_size(px(font_size))
                        .line_height(relative(line_height))
                        .text_color(theme.text_primary)
                        .child(bullet.clone()),
                );
            }
            if let Some((range, checked)) = &line.task {
                let (range, checked) = (range.clone(), *checked);
                block = block.child(
                    div()
                        .id(("live_task", index))
                        .absolute()
                        .left(px(line.indent as f32 * 16.))
                        .top(px(6.))
                        .size(px(16.))
                        .rounded(px(3.))
                        .border_1()
                        .border_color(theme.text_muted)
                        .cursor_pointer()
                        .when(checked, |d| {
                            d.bg(theme.accent).child(
                                svg()
                                    .path("icons/check.svg")
                                    .size(px(14.))
                                    .text_color(white()),
                            )
                        })
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                let revision = this.state.editor.revision;
                                let cursor = this.state.editor.cursor();
                                let selection = this.state.editor.selection();
                                let reversed = this.state.editor.selection_reversed();
                                let value = if checked { "[ ]" } else { "[x]" };
                                let _ = this.state.editor.replace_ranges(
                                    &[offset + range.start..offset + range.end],
                                    &[value.to_string()],
                                );
                                if let Some((a, b)) = selection {
                                    this.state.editor.set_selection_offsets(a, b, reversed);
                                } else {
                                    this.state.editor.set_cursor(cursor.0, cursor.1);
                                }
                                this.source_changed(revision, window, cx);
                            }),
                        ),
                );
            }
            for (sub, row) in layout.rows.iter().enumerate() {
                let row = row.clone();
                let registry = self.source_rows.clone();
                let geometry = row.clone();
                let selected = selection.clone();
                let marked = marked.clone();
                let paint_theme = theme.clone();
                let source_len = row.source.len();
                let base = offset + row.source.start;
                let geometry_index = index.saturating_mul(65536) + sub;
                let paint = canvas(
                    move |bounds, _, _| {
                        let mut rows = registry.lock().unwrap();
                        rows.retain(|row| row.index != geometry_index);
                        rows.push(SourceRow {
                            bounds,
                            index: geometry_index,
                            positions: geometry.positions.clone(),
                            visual: VisualLine {
                                physical_line_idx: index,
                                subline_idx: sub,
                                char_start: geometry.source.start,
                                char_len: source_len,
                                is_first: sub == 0,
                            },
                            offset: base,
                            tokens: Vec::new(),
                        });
                    },
                    move |bounds, _, window, cx| {
                        row.shaped
                            .paint_background(bounds.origin, row.height, window, cx);
                        for selected in selected.iter() {
                            let a = selected.start.max(base);
                            let b = selected.end.min(base + source_len);
                            if a < b {
                                let x0 = row.positions[a - base];
                                let x1 = row.positions[b - base];
                                window.paint_quad(fill(
                                    Bounds::new(
                                        bounds.origin + point(px(x0), px(0.)),
                                        size(px((x1 - x0).max(2.)), px(row.height)),
                                    ),
                                    paint_theme.selection_bg(),
                                ));
                            }
                        }
                        row.shaped.paint(bounds.origin, row.height, window, cx);
                        if let Some(mark) = &marked {
                            let a = mark.start.max(base);
                            let b = mark.end.min(base + source_len);
                            if a < b {
                                window.paint_quad(fill(
                                    Bounds::new(
                                        bounds.origin
                                            + point(
                                                px(row.positions[a - base]),
                                                px(row.height - 2.),
                                            ),
                                        size(
                                            px((row.positions[b - base] - row.positions[a - base])
                                                .max(2.)),
                                            px(1.),
                                        ),
                                    ),
                                    paint_theme.text_primary,
                                ));
                            }
                        }
                    },
                )
                .absolute()
                .left(px(geometry_x(layout.as_ref(), sub)))
                .top(px(layout.rows[sub].y))
                .w(px(layout.rows[sub].width))
                .h(px(layout.rows[sub].height));
                block = block.child(paint);
            }
            if let Some(preview) = &layout.preview {
                let preview = preview.clone();
                block = block.child(
                    div()
                        .absolute()
                        .left(px(preview.x))
                        .top(px(preview.y))
                        .w(px(preview.width))
                        .h(px(preview.height))
                        .rounded(px(4.))
                        .bg(theme.code_bg)
                        .border_t_1()
                        .border_color(theme.border)
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(
                            canvas(
                                |_, _, _| {},
                                move |bounds, _, window, cx| {
                                    let left = ((f32::from(bounds.size.width)
                                        - preview.shaped.width())
                                        * 0.5)
                                        .max(0.);
                                    let origin = bounds.origin + point(px(left), px(0.));
                                    preview.shaped.paint_background(
                                        origin,
                                        preview.height,
                                        window,
                                        cx,
                                    );
                                    preview.shaped.paint(origin, preview.height, window, cx);
                                },
                            )
                            .size_full(),
                        ),
                );
            }
            for (image_index, url) in line.images.iter().enumerate() {
                let state = self.local_images.lock().unwrap().request(url);
                let top = layout.height - (line.images.len() - image_index) as f32 * 240.;
                let content = match state {
                    ImageState::Ready(image) => {
                        let image_copy = image.clone();
                        div()
                            .relative()
                            .w(px(width))
                            .h(px(232.))
                            .child(
                                img(image.image_source())
                                    .absolute()
                                    .inset_0()
                                    // Percentage heights can resolve to the intrinsic SVG size.
                                    .w(px(width))
                                    .h(px(232.))
                                    .object_fit(ObjectFit::Contain),
                            )
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                                    if event.click_count == 2 {
                                        cx.stop_propagation();
                                        this.open_image_lightbox(
                                            image_copy.path().to_path_buf(),
                                            window,
                                            cx,
                                        );
                                        cx.notify();
                                    }
                                }),
                            )
                            .into_any_element()
                    }
                    ImageState::Failed(message) => div()
                        .p_4()
                        .text_color(theme.text_muted)
                        .text_size(px(12.))
                        .child(message)
                        .into_any_element(),
                    ImageState::RecoveryCandidates(_) => div()
                        .p_4()
                        .text_color(theme.text_muted)
                        .child(format!("Image: {url}"))
                        .into_any_element(),
                    ImageState::Waiting => div()
                        .p_4()
                        .text_color(theme.text_muted)
                        .child("…")
                        .into_any_element(),
                };
                block = block.child(
                    div()
                        .absolute()
                        .top(px(top))
                        .left_0()
                        .w_full()
                        .h(px(232.))
                        .overflow_hidden()
                        .child(content),
                );
            }
            if let Some(code) = &line.diagram {
                let lightbox = view.clone();
                let open: crate::views::preview::OnOpenLightboxCallback =
                    Arc::new(move |path, hash, _natural_size, window, cx| {
                        lightbox.update(cx, |this, cx| {
                            this.open_lightbox(path, hash, window, cx);
                            cx.notify();
                        });
                    });
                block = block.child(
                    div()
                        .id(("live_diagram", index))
                        .absolute()
                        .top(px(layout.height - 240.))
                        .left_0()
                        .w_full()
                        .h(px(232.))
                        .overflow_y_scroll()
                        .child(crate::views::preview::render_mermaid_diagram(
                            code,
                            &theme,
                            self.state.strings,
                            font_size,
                            Some(&open),
                            width,
                        )),
                );
            }
            if line.kind == LineKind::Toc {
                let entries: Vec<_> = self
                    .live_editor
                    .lines
                    .iter()
                    .enumerate()
                    .filter_map(|(line, p)| {
                        if let LineKind::Heading(level) = p.kind {
                            Some((
                                line,
                                level,
                                p.glyphs.iter().map(|g| g.text.as_str()).collect::<String>(),
                                p.content_start(),
                            ))
                        } else {
                            None
                        }
                    })
                    .collect();
                block = block.child(
                    div()
                        .id(("live_toc", index))
                        .absolute()
                        .top(px(layout.height - 240.))
                        .left_0()
                        .w_full()
                        .h(px(232.))
                        .overflow_y_scroll()
                        .children(entries.into_iter().map(|(line, level, text, col)| {
                            div()
                                .id(("live_toc_heading", line))
                                .py_1()
                                .pl(px((level.saturating_sub(1)) as f32 * 14.))
                                .text_size(px(font_size * 0.9))
                                .text_color(theme.text_muted)
                                .cursor_pointer()
                                .hover(|s| s.text_color(theme.accent))
                                .child(text)
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.state.editor.set_cursor(line, col);
                                        this.live_editor.reveal = true;
                                        cx.notify();
                                    }),
                                )
                        })),
                );
            }
            elements.push(block.into_any_element());
        }
        if !requests.is_empty() {
            let finished = self.live_editor.formulas.submit(requests);
            self.live_editor.formula_task = Some(cx.spawn(async move |this, cx| {
                let _ = finished.await;
                let _ = this.update(cx, |view, cx| {
                    view.live_editor.formula_task = None;
                    cx.notify();
                });
            }));
        }
        self.live_editor.rebuild_tops();
        let total = self.live_editor.tops.last().copied().unwrap_or(PAGE_TOP) + PAGE_BOTTOM;
        let presentation = self.live_editor.presentation.clone();
        let input_view = view.clone();
        let reduce_motion = self.state.preferences.reduce_motion;
        let observed_scroll = scroll.offset();
        let scroll_watch = scroll.clone();
        div()
            .id("live_markdown_editor")
            .size_full()
            .min_w(px(0.))
            .min_h(px(0.))
            .flex()
            .flex_col()
            .relative()
            .overflow_hidden()
            .bg(self.canvas_background())
            .cursor_text()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event, window, cx| this.source_mouse_down(event, window, cx)),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event, window, cx| this.source_mouse_down(event, window, cx)),
            )
            .child(
                div()
                    .id("live_markdown_scroll")
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(&scroll)
                    .on_scroll(cx.listener(|_, _, _, cx| cx.notify()))
                    .child(div().relative().w_full().h(px(total)).children(elements)),
            )
            .child(Self::render_overlay_scrollbar(
                "live_scrollbar",
                "live_scrollbar",
                &scroll,
            ))
            .child(
                canvas(
                    move |bounds, _, cx| {
                        view.update(cx, |this, cx| {
                            let resized = this
                                .editor_content_bounds
                                .is_none_or(|old| old.size != bounds.size);
                            this.editor_content_bounds = Some(bounds);
                            this.preview_content_bounds = None;
                            if resized || scroll_watch.offset() != observed_scroll {
                                cx.notify();
                            }
                        });
                    },
                    move |bounds, _, window, cx| {
                        let source = input_view.read(cx);
                        let focus = source.focus_handle.clone();
                        let accepts = source.source_accepts_input(window, cx);
                        if accepts {
                            window.handle_input(
                                &focus,
                                ElementInputHandler::new(bounds, input_view.clone()),
                                cx,
                            );
                        }
                        let mut visual = presentation.lock().unwrap();
                        visual.target = None;
                        visual.viewport = Some(bounds);
                        visual.identity = identity;
                        visual.reduced = reduce_motion;
                        visual.composing = !matches!(preedit, Preedit::Inactive);
                        visual.color = theme.text_primary;
                        visual.focus = Some(focus.clone());
                        if accepts
                            && window.is_window_active()
                            && selection.iter().all(Range::is_empty)
                        {
                            let rows = source.source_rows.lock().unwrap();
                            let target = rows
                                .iter()
                                .rev()
                                .find(|r| {
                                    r.visual.physical_line_idx == cursor.0
                                        && cursor.1 >= r.visual.char_start
                                        && cursor.1 <= r.visual.char_start + r.visual.char_len
                                })
                                .map(|r| {
                                    let height = f32::from(r.bounds.size.height) * 0.9;
                                    let center = source
                                        .live_editor
                                        .lines
                                        .get(r.visual.physical_line_idx)
                                        .and_then(|line| {
                                            source.live_editor.layouts.get(&line_id(line))
                                        })
                                        .and_then(|layout| layout.rows.get(r.visual.subline_idx))
                                        .map_or(f32::from(r.bounds.size.height) * 0.5, |row| {
                                            row.ink_center_y
                                        });
                                    Bounds::new(
                                        point(
                                            r.bounds.left()
                                                + px(r.positions[(cursor.1 - r.visual.char_start)
                                                    .min(r.positions.len() - 1)]),
                                            r.bounds.top() + px(center - height * 0.5),
                                        ),
                                        size(px(2.), px(height)),
                                    )
                                });
                            if let Some(target) = target.filter(|t| {
                                t.top() >= bounds.top() && t.bottom() <= bounds.bottom()
                            }) {
                                visual.target = Some(target);
                            }
                        }
                        drop(visual);
                        input_view.update(cx, |this, cx| this.source_after_paint(window, cx));
                    },
                )
                .absolute()
                // Keep input bounds and the caret on the viewport. An absolute
                // child with auto insets otherwise follows the full-height scroll
                // child's static position in a block container.
                .inset_0()
                .size_full(),
            )
            .into_any_element()
    }
}

fn geometry_x(layout: &Layout, sub: usize) -> f32 {
    layout.rows[sub].x
}

fn paint_caret(
    caret: &mut Caret,
    target: Bounds<Pixels>,
    state: &CaretPresentation,
    window: &mut Window,
) {
    if state.composing {
        // Marked text and its insertion point share the same frame and position.
        window.paint_quad(fill(target, state.color));
        return;
    }
    let identity = state.identity;
    let reduced = state.reduced;
    let now = Instant::now();
    if caret.identity != Some(identity) {
        caret.activity = Some(now);
        caret.from = caret.current.or(Some(target));
        caret.started = Some(now);
        caret.identity = Some(identity);
    } else if caret.target.is_some_and(|old| old != target) {
        // Scroll and resize move text and caret together; never glide behind them.
        caret.from = Some(target);
        caret.started = Some(now);
    }
    caret.target = Some(target);
    let from = caret.from.unwrap_or(target);
    let elapsed = caret
        .started
        .map_or(1., |t| now.duration_since(t).as_secs_f32() / 0.18)
        .min(1.);
    let snap = reduced || f32::from(target.origin.y - from.origin.y).abs() > 500.;
    let t = if snap { 1. } else { ease_out_quint()(elapsed) };
    let actual = Bounds::new(
        from.origin + (target.origin - from.origin) * t,
        size(
            px(2.),
            from.size.height + (target.size.height - from.size.height) * t,
        ),
    );
    caret.current = Some(actual);
    let age = caret
        .activity
        .map_or(0., |t| now.duration_since(t).as_secs_f32());
    let opacity = if reduced || age < 0.4 {
        1.
    } else {
        0.55 + 0.45 * ((age - 0.4) * std::f32::consts::PI).cos()
    };
    window.paint_quad(fill(actual, state.color.opacity(opacity)));
    if !reduced {
        window.request_animation_frame();
    }
}
