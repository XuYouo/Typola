//! A lossless editing projection. All ranges are character offsets in the original
//! Markdown, so presentation never rewrites a document or owns an undo history.
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use std::{ops::Range, sync::Arc};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InlineStyle {
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub code: bool,
    pub link: Option<String>,
    pub syntax: Option<crate::syntax::SyntaxRole>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Glyph {
    pub text: String,
    pub source: Range<usize>,
    pub style: InlineStyle,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LineKind {
    #[default]
    Text,
    Heading(u8),
    Code,
    Fence,
    Rule,
    Table {
        header: bool,
    },
    TableSeparator,
    Toc,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LiveLine {
    pub len: usize,
    pub glyphs: Vec<Glyph>,
    pub kind: LineKind,
    pub quote: bool,
    pub bullet: Option<String>,
    pub task: Option<(Range<usize>, bool)>,
    pub cells: Vec<Range<usize>>,
    pub images: Vec<String>,
    pub diagram: Option<Arc<str>>,
    pub indent: usize,
}

impl LiveLine {
    pub fn content_start(&self) -> usize {
        self.glyphs.first().map_or(self.len, |g| g.source.start)
    }

    pub fn stops(&self) -> Vec<usize> {
        let mut stops = Vec::with_capacity(self.glyphs.len() + 2);
        for glyph in &self.glyphs {
            stops.push(glyph.source.start);
            stops.push(glyph.source.end);
        }
        for cell in &self.cells {
            stops.push(cell.start);
            stops.push(cell.end);
        }
        stops.push(self.len);
        stops.sort_unstable();
        stops.dedup();
        stops
    }
}

fn char_at(text: &str, byte: usize) -> usize {
    text[..byte.min(text.len())].chars().count()
}

/// Parse a structural chunk (a paragraph, list, table or complete code fence).
/// Offset events also handle escaped punctuation, entities and nested emphasis.
pub fn project(text: &str) -> Vec<Arc<LiveLine>> {
    let raw: Vec<&str> = text.split('\n').collect();
    let mut starts = Vec::with_capacity(raw.len());
    let mut byte = 0;
    let mut lines: Vec<LiveLine> = raw
        .iter()
        .map(|s| {
            starts.push(byte);
            byte += s.len() + 1;
            LiveLine {
                len: s.chars().count(),
                indent: s.chars().take_while(|c| *c == ' ').count() / 2,
                ..Default::default()
            }
        })
        .collect();
    let at = |offset: usize| starts.partition_point(|s| *s <= offset).saturating_sub(1);
    let mut style = InlineStyle::default();
    let mut styles = Vec::new();
    let mut lists = Vec::new();
    let mut table = None;
    for (event, range) in Parser::new_ext(
        text,
        Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS | Options::ENABLE_TABLES,
    )
    .into_offset_iter()
    {
        let first = at(range.start);
        let last = at(range.end.saturating_sub(1));
        match event {
            Event::Start(Tag::Heading { level, .. }) => {
                lines[first].kind = LineKind::Heading(level as u8)
            }
            Event::Start(Tag::BlockQuote(_)) => {
                for line in &mut lines[first..=last] {
                    line.quote = true;
                }
            }
            Event::Start(Tag::List(n)) => lists.push(n),
            Event::End(TagEnd::List(_)) => {
                lists.pop();
            }
            Event::Start(Tag::Item) => {
                lines[first].bullet = Some(match lists.last_mut() {
                    Some(Some(n)) => {
                        let label = format!("{n}.");
                        *n += 1;
                        label
                    }
                    _ => "•".into(),
                });
            }
            Event::TaskListMarker(checked) => {
                lines[first].task = Some((
                    char_at(raw[first], range.start - starts[first])
                        ..char_at(raw[first], range.end - starts[first]),
                    checked,
                ));
                lines[first].bullet = None;
            }
            Event::Start(Tag::CodeBlock(kind)) => {
                for line in &mut lines[first..=last] {
                    line.kind = LineKind::Code;
                }
                if raw[first].trim_start().starts_with(['`', '~']) {
                    lines[first].kind = LineKind::Fence;
                    if last > first && raw[last].trim_start().starts_with(['`', '~']) {
                        lines[last].kind = LineKind::Fence;
                    }
                }
                if let pulldown_cmark::CodeBlockKind::Fenced(info) = kind {
                    if info.trim().eq_ignore_ascii_case("mermaid") {
                        let end = if lines[last].kind == LineKind::Fence {
                            last
                        } else {
                            last + 1
                        };
                        if first < end {
                            lines[last].diagram = Some(Arc::from(raw[first + 1..end].join("\n")));
                        }
                    }
                }
            }
            Event::Start(Tag::Table(_)) => {
                table = Some(first);
                for line in &mut lines[first..=last] {
                    line.kind = LineKind::Table { header: false };
                }
                if first < last {
                    lines[first + 1].kind = LineKind::TableSeparator;
                }
            }
            Event::End(TagEnd::Table) => table = None,
            Event::Start(Tag::TableHead) => lines[first].kind = LineKind::Table { header: true },
            Event::Start(Tag::TableCell) => {
                if table.is_some() {
                    lines[first].cells.push(
                        char_at(raw[first], range.start - starts[first])
                            ..char_at(
                                raw[first],
                                (range.end - starts[first]).min(raw[first].len()),
                            ),
                    );
                }
            }
            Event::Start(
                tag @ (Tag::Strong
                | Tag::Emphasis
                | Tag::Strikethrough
                | Tag::Link { .. }
                | Tag::Image { .. }),
            ) => {
                styles.push(style.clone());
                match tag {
                    Tag::Strong => style.bold = true,
                    Tag::Emphasis => style.italic = true,
                    Tag::Strikethrough => style.strike = true,
                    Tag::Link { dest_url, .. } => style.link = Some(dest_url.to_string()),
                    Tag::Image { dest_url, .. } => lines[first].images.push(dest_url.to_string()),
                    _ => {}
                }
            }
            Event::End(
                TagEnd::Strong
                | TagEnd::Emphasis
                | TagEnd::Strikethrough
                | TagEnd::Link
                | TagEnd::Image,
            ) => {
                style = styles.pop().unwrap_or_default();
            }
            Event::InlineHtml(value)
                if matches!(
                    value.trim().to_ascii_lowercase().as_str(),
                    "<br>" | "<br/>" | "<br />"
                ) =>
            {
                let a = char_at(raw[first], range.start - starts[first]);
                let b = char_at(raw[first], range.end - starts[first]);
                lines[first].glyphs.push(Glyph {
                    text: "\n".into(),
                    source: a..b,
                    style: style.clone(),
                });
            }
            Event::Text(value) | Event::Html(value) | Event::InlineHtml(value) => {
                append_text(&mut lines, &raw, &starts, text, range, &value, &style);
            }
            Event::Code(value) => {
                let mut code = style.clone();
                code.code = true;
                append_text(&mut lines, &raw, &starts, text, range, &value, &code);
            }
            Event::Rule => lines[first].kind = LineKind::Rule,
            _ => {}
        }
    }
    // Preserve code whitespace (including blank lines) and make fence metadata
    // editable. Markdown delimiters in prose remain presentation-only.
    for (index, line) in lines.iter_mut().enumerate() {
        if raw[index].trim().eq_ignore_ascii_case("[toc]") {
            line.kind = LineKind::Toc;
            line.glyphs = vec![Glyph {
                text: "Contents".into(),
                source: 0..line.len,
                style: InlineStyle {
                    bold: true,
                    ..Default::default()
                },
            }];
        }
        if matches!(line.kind, LineKind::Text | LineKind::Heading(_)) {
            preserve_edge_spaces(raw[index], line);
        }
        if matches!(line.kind, LineKind::Code | LineKind::Fence) {
            let prefix = if line.kind == LineKind::Fence {
                raw[index]
                    .chars()
                    .take_while(|c| c.is_whitespace() || matches!(*c, '`' | '~'))
                    .count()
            } else {
                0
            };
            line.glyphs = raw[index]
                .chars()
                .enumerate()
                .skip(prefix)
                .map(|(i, c)| Glyph {
                    text: c.to_string(),
                    source: i..i + 1,
                    style: InlineStyle {
                        code: true,
                        ..Default::default()
                    },
                })
                .collect();
        }
    }
    lines.into_iter().map(Arc::new).collect()
}

// CommonMark omits paragraph indentation, trailing spaces and the spaces of a
// hard break from text events. The editor still needs a caret stop for each.
fn preserve_edge_spaces(raw: &str, line: &mut LiveLine) {
    let space = |c: char| matches!(c, ' ' | '\t');
    let glyph = |(col, ch): (usize, char)| Glyph {
        text: ch.to_string(),
        source: col..col + 1,
        style: InlineStyle::default(),
    };
    let plain =
        line.kind == LineKind::Text && !line.quote && line.bullet.is_none() && line.task.is_none();
    let raw = raw.strip_suffix('\r').unwrap_or(raw);
    let leading = raw.chars().take_while(|&c| space(c)).count();
    if plain && leading > 0 {
        // These columns now have real font advances instead of a synthetic block inset.
        line.indent = 0;
        let missing = leading.min(line.content_start());
        line.glyphs
            .splice(0..0, raw.chars().take(missing).enumerate().map(glyph));
    }
    let trailing = raw.chars().rev().take_while(|&c| space(c)).count();
    if trailing == 0 {
        return;
    }
    let mut start = raw.chars().count() - trailing;
    if line.glyphs.is_empty() && !plain {
        // The first separator belongs to a heading/list/quote marker.
        start += 1;
    }
    start = start.max(line.glyphs.last().map_or(0, |g| g.source.end));
    line.glyphs
        .extend(raw.chars().enumerate().skip(start).map(glyph));
}

fn append_text(
    lines: &mut [LiveLine],
    raw: &[&str],
    starts: &[usize],
    source: &str,
    range: Range<usize>,
    rendered: &str,
    style: &InlineStyle,
) {
    let slice = &source[range.clone()];
    // Code spans include delimiters in the parser's range; text normally doesn't.
    if let Some(relative) = slice.find(rendered) {
        let byte = range.start + relative;
        let mut index = starts.partition_point(|s| *s <= byte).saturating_sub(1);
        let mut col = char_at(raw[index], byte - starts[index]);
        for ch in rendered.chars() {
            if ch != '\n' && ch != '\r' {
                lines[index].glyphs.push(Glyph {
                    text: ch.to_string(),
                    source: col..col + 1,
                    style: style.clone(),
                });
            }
            col += 1;
            if ch == '\n' {
                index = (index + 1).min(raw.len() - 1);
                col = 0;
            }
        }
    } else {
        // An entity (e.g. &amp;) is one editable visual unit backed by its entire
        // source range. Never cut a UTF-8 scalar or delete a fraction of an entity.
        let index = starts
            .partition_point(|s| *s <= range.start)
            .saturating_sub(1);
        let a = char_at(raw[index], range.start - starts[index]);
        let b = char_at(
            raw[index],
            (range.end - starts[index]).min(raw[index].len()),
        );
        if !rendered.is_empty() {
            lines[index].glyphs.push(Glyph {
                text: rendered.replace(['\n', '\r'], " "),
                source: a..b,
                style: style.clone(),
            });
        }
    }
}

/// Blank lines delimit independently reusable chunks, except inside a code fence.
/// Lists without blank lines, multiline emphasis and tables parse together.
pub fn chunk_ranges(lines: &[String]) -> Vec<Range<usize>> {
    let mut chunks = Vec::new();
    let mut start = 0;
    let mut fence: Option<(char, usize)> = None;
    for (i, line) in lines.iter().enumerate() {
        let trimmed = line.trim_start();
        let marker = trimmed.chars().next().filter(|c| matches!(c, '`' | '~'));
        let count = marker.map_or(0, |m| trimmed.chars().take_while(|c| *c == m).count());
        if let Some((m, n)) = fence {
            if marker == Some(m) && count >= n && trimmed[count..].trim().is_empty() {
                fence = None;
            }
        } else if count >= 3 {
            fence = marker.map(|m| (m, count));
        }
        if line.trim().is_empty() && fence.is_none() {
            if start < i {
                chunks.push(start..i);
            }
            chunks.push(i..i + 1);
            start = i + 1;
        }
    }
    if start < lines.len() {
        chunks.push(start..lines.len());
    }
    chunks
}
