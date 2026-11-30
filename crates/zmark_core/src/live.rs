//! A lossless editing projection. All ranges are character offsets in the original
//! Markdown, so presentation never rewrites a document or owns an undo history.
mod cjk;
pub use pulldown_cmark::Alignment;
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use std::{borrow::Cow, ops::Range, sync::Arc};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InlineStyle {
    pub script: Script,
    pub underline: bool,
    pub mark: bool,
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub code: bool,
    pub link: Option<Arc<str>>,
    pub syntax: Option<crate::syntax::SyntaxRole>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Script {
    #[default]
    Normal,
    Super,
    Sub,
}

/// The local slice of a formula, including delimiters. The other lines of
/// a multiline expression share its TeX and identify the same editing range.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MathSpan {
    pub source: Range<usize>,
    pub tex: Arc<str>,
    pub style: InlineStyle,
    pub display: bool,
    pub lines_before: usize,
    pub lines_after: usize,
    pub first_col: usize,
    pub last_col: usize,
}

/// The two delimiter runs of a parsed inline span can be on different rows.
/// Relative line numbers allow the editor to reuse a chunk after lines move.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InlineDelimiter {
    col: usize,
    width: usize,
    ch: char,
    opening: bool,
    line_distance: usize,
    other_col: usize,
}

pub type EmphasisDelimiter = InlineDelimiter;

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

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LiveLine {
    pub len: usize,
    pub glyphs: Vec<Glyph>,
    pub kind: LineKind,
    pub quote: bool,
    pub quote_depth: usize,
    pub bullet: Option<String>,
    pub task: Option<(Range<usize>, bool)>,
    pub cells: Vec<Range<usize>>,
    pub alignments: Arc<[Alignment]>,
    pub math: Vec<MathSpan>,
    pub math_block_opener: bool,
    pub emphasis: Vec<EmphasisDelimiter>,
    pub other_delimiters: Vec<InlineDelimiter>,
    pub fence_lines: usize,
    pub images: Vec<String>,
    pub diagram: Option<Arc<str>>,
    pub indent: usize,
}

impl LiveLine {
    pub fn content_start(&self) -> usize {
        self.glyphs.first().map_or(self.len, |g| g.source.start)
    }

    pub fn revealed_delimiters(
        &self,
        row: usize,
        cursor: Option<(usize, usize)>,
    ) -> Vec<(usize, char)> {
        let Some(cursor) = cursor else {
            return Vec::new();
        };
        let mut visible = Vec::new();
        for d in self.emphasis.iter().chain(&self.other_delimiters) {
            let (open, close) = if d.opening {
                ((row, d.col), (row + d.line_distance, d.other_col))
            } else {
                ((row - d.line_distance, d.other_col), (row, d.col + d.width))
            };
            if open < cursor && cursor < close {
                visible.extend((d.col..d.col + d.width).map(|col| (col, d.ch)));
            }
        }
        visible.sort_unstable();
        visible.dedup();
        visible
    }

    /// Remove the parsed wrappers emptied by this edit in the same undo step.
    pub fn deletion_range(&self, mut range: Range<usize>) -> Range<usize> {
        while let Some(open) = self
            .emphasis
            .iter()
            .chain(&self.other_delimiters)
            .find(|d| {
                d.opening
                    && d.line_distance == 0
                    && d.col + d.width == range.start
                    && d.other_col == range.end + d.width
            })
        {
            range = open.col..open.other_col;
        }
        range
    }

    pub fn with_delimiters(&self, visible: &[(usize, char)]) -> Cow<'_, Self> {
        if visible.is_empty() {
            return Cow::Borrowed(self);
        }
        let mut active = self.clone();
        active.glyphs.extend(visible.iter().map(|&(col, ch)| Glyph {
            source: col..col + 1,
            text: ch.to_string(),
            style: InlineStyle {
                syntax: Some(crate::syntax::SyntaxRole::Comment),
                ..Default::default()
            },
        }));
        active.glyphs.sort_by_key(|g| g.source.start);
        Cow::Owned(active)
    }

    pub fn stops(&self) -> Vec<usize> {
        let mut stops = Vec::with_capacity(self.glyphs.len() + 2);
        for glyph in &self.glyphs {
            stops.push(glyph.source.start);
            stops.push(glyph.source.end);
        }
        for delimiter in self.emphasis.iter().chain(&self.other_delimiters) {
            stops.push(if delimiter.opening {
                delimiter.col
            } else {
                delimiter.col + delimiter.width
            });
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

fn options() -> Options {
    Options::ENABLE_TABLES
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_MATH
        | Options::ENABLE_GFM
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_DEFINITION_LIST
        | Options::ENABLE_HEADING_ATTRIBUTES
        | Options::ENABLE_SUPERSCRIPT
        | Options::ENABLE_SUBSCRIPT
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HtmlStyle {
    Bold,
    Italic,
    Strike,
    Underline,
    Mark,
    Code,
    Sup,
    Sub,
}

impl HtmlStyle {
    fn parse(tag: &str) -> Option<Self> {
        Some(match tag {
            "b" | "strong" => Self::Bold,
            "i" | "em" => Self::Italic,
            "s" | "del" | "strike" => Self::Strike,
            "u" | "ins" => Self::Underline,
            "mark" => Self::Mark,
            "code" | "kbd" => Self::Code,
            "sup" => Self::Sup,
            "sub" => Self::Sub,
            _ => return None,
        })
    }

    fn apply(self, style: &mut InlineStyle) {
        match self {
            Self::Bold => style.bold = true,
            Self::Italic => style.italic = true,
            Self::Strike => style.strike = true,
            Self::Underline => style.underline = true,
            Self::Mark => style.mark = true,
            Self::Code => style.code = true,
            Self::Sup => style.script = Script::Super,
            Self::Sub => style.script = Script::Sub,
        }
    }
}

fn front_matter_end(lines: &[impl AsRef<str>]) -> Option<usize> {
    let marker = lines.first()?.as_ref().trim_end();
    if !matches!(marker, "---" | "+++") {
        return None;
    }
    let closing = lines[1..].iter().position(|line| {
        let line = line.as_ref().trim_end();
        line == marker || (marker == "---" && line == "...")
    })? + 1;
    // A document may also start with two thematic breaks around prose.
    // Treat it as metadata only when the enclosed lines introduce fields.
    let field = lines[1..closing]
        .iter()
        .map(|s| s.as_ref().trim())
        .find(|s| !s.is_empty() && !s.starts_with('#'))?;
    let metadata = if marker == "---" {
        field.split_once(':').is_some_and(|(key, value)| {
            !key.is_empty() && (value.is_empty() || value.starts_with(char::is_whitespace))
        })
    } else {
        field.contains('=') || field.starts_with('[')
    };
    metadata.then_some(closing + 1)
}

/// Parse a structural chunk (a paragraph, list, table or complete code fence).
/// Offset events also handle escaped punctuation, entities and nested emphasis.
pub fn project(text: &str) -> Vec<Arc<LiveLine>> {
    project_fragment(text, true)
}

// Reserve top-level $$ blocks before parsing prose. TeX may contain blank lines,
// ampersands, alignment rows and other characters that also start Markdown blocks.
// Keeping byte offsets intact lets references on either side resolve normally.
fn display_blocks(text: &str) -> (Cow<'_, str>, Vec<Range<usize>>) {
    let mut candidates = Vec::new();
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        if line.trim_end() == "$$" {
            candidates.push((offset, true));
        }
        offset += line.len();
    }
    if candidates.len() < 2 {
        return (Cow::Borrowed(text), Vec::new());
    }
    for (event, span) in Parser::new_ext(text, options() - Options::ENABLE_MATH).into_offset_iter()
    {
        if matches!(
            event,
            Event::Start(Tag::CodeBlock(_) | Tag::HtmlBlock | Tag::BlockQuote(_) | Tag::Item)
                | Event::Code(_)
                | Event::InlineHtml(_)
        ) {
            let a = candidates.partition_point(|(p, _)| *p < span.start);
            let b = candidates.partition_point(|(p, _)| *p < span.end);
            for (_, valid) in &mut candidates[a..b] {
                *valid = false;
            }
        }
    }
    let mut fences = candidates
        .into_iter()
        .filter_map(|(at, valid)| valid.then_some(at));
    let mut blocks = Vec::new();
    while let (Some(start), Some(end)) = (fences.next(), fences.next()) {
        blocks.push(start..end + 2);
    }
    if blocks.is_empty() {
        return (Cow::Borrowed(text), blocks);
    }
    let mut masked = text.as_bytes().to_vec();
    for block in &blocks {
        for byte in &mut masked[block.clone()] {
            if !matches!(*byte, b'\n' | b'\r') {
                *byte = b' ';
            }
        }
    }
    (
        Cow::Owned(String::from_utf8(masked).expect("only complete lines were replaced")),
        blocks,
    )
}

fn record_delimiters(
    lines: &mut [LiveLine],
    first: usize,
    start: usize,
    last: usize,
    end: usize,
    width: usize,
    ch: char,
) {
    fn markers(line: &mut LiveLine, ch: char) -> &mut Vec<InlineDelimiter> {
        if matches!(ch, '*' | '_') {
            &mut line.emphasis
        } else {
            &mut line.other_delimiters
        }
    }
    markers(&mut lines[first], ch).push(InlineDelimiter {
        col: start,
        width,
        ch,
        opening: true,
        line_distance: last - first,
        other_col: end,
    });
    markers(&mut lines[last], ch).push(InlineDelimiter {
        col: end - width,
        width,
        ch,
        opening: false,
        line_distance: last - first,
        other_col: start,
    });
}

fn record_math(
    lines: &mut [LiveLine],
    first: usize,
    last: usize,
    first_col: usize,
    last_col: usize,
    tex: Arc<str>,
    display: bool,
    style: &InlineStyle,
) {
    for (offset, line) in lines[first..=last].iter_mut().enumerate() {
        let remaining = last - first - offset;
        line.math.push(MathSpan {
            source: (if offset == 0 { first_col } else { 0 })..(if remaining == 0 {
                last_col
            } else {
                line.len
            }),
            tex: tex.clone(),
            style: style.clone(),
            display,
            lines_before: offset,
            lines_after: remaining,
            first_col,
            last_col,
        });
    }
}

pub fn project_fragment(text: &str, document_start: bool) -> Vec<Arc<LiveLine>> {
    let raw: Vec<&str> = text.split('\n').collect();
    if document_start {
        if let Some(end) = front_matter_end(&raw) {
            let mut lines: Vec<_> = raw[..end]
                .iter()
                .map(|line| {
                    Arc::new(LiveLine {
                        len: line.chars().count(),
                        kind: LineKind::Code,
                        glyphs: line
                            .trim_end_matches('\r')
                            .chars()
                            .enumerate()
                            .map(|(i, c)| Glyph {
                                text: c.to_string(),
                                source: i..i + 1,
                                style: InlineStyle {
                                    code: true,
                                    ..Default::default()
                                },
                            })
                            .collect(),
                        ..Default::default()
                    })
                })
                .collect();
            if end < raw.len() {
                let byte: usize = raw[..end].iter().map(|line| line.len() + 1).sum();
                lines.extend(project_fragment(&text[byte..], false));
            }
            return lines;
        }
    }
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
    let mut literal_html = vec![false; raw.len()];
    let mut lists = Vec::new();
    let mut table = None;
    let mut fenced = None;
    let mut links = linkify::LinkFinder::new();
    links.url_must_have_scheme(false);
    let mut html_styles: Vec<(String, HtmlStyle)> = Vec::new();
    let (prose, blocks) = display_blocks(text);
    for block in blocks {
        let first = at(block.start);
        let last = at(block.end - 1);
        let tex = text[starts[first + 1]..starts[last]].trim_end_matches(['\r', '\n']);
        record_math(
            &mut lines,
            first,
            last,
            0,
            2,
            Arc::from(tex),
            true,
            &InlineStyle::default(),
        );
        append_text(
            &mut lines,
            &raw,
            &starts,
            text,
            block.clone(),
            &text[block],
            &InlineStyle::default(),
        );
    }
    let parser = Parser::new_ext(&prose, options());
    // Reference definitions have a source span but produce no visible events.
    for (_, def) in parser.reference_definitions().iter() {
        append_text(
            &mut lines,
            &raw,
            &starts,
            text,
            def.span.clone(),
            &text[def.span.clone()],
            &InlineStyle {
                code: true,
                ..Default::default()
            },
        );
    }
    for (event, range) in parser.into_offset_iter() {
        let first = at(range.start);
        let last = at(range.end.saturating_sub(1)).max(first);
        let mut ink = style.clone();
        for (_, tag) in &html_styles {
            tag.apply(&mut ink);
        }
        match event {
            Event::Start(Tag::HtmlBlock) => literal_html[first..=last].fill(true),
            Event::Start(Tag::Heading { level, .. }) => {
                lines[first].kind = LineKind::Heading(level as u8);
            }
            Event::Start(Tag::BlockQuote(kind)) => {
                if let Some(kind) = kind {
                    let source = raw[first];
                    if let Some(start) = source.find("[!") {
                        if let Some(end) = source[start..].find(']') {
                            lines[first].glyphs.push(Glyph {
                                text: format!("{kind:?}"),
                                source: char_at(source, start)..char_at(source, start + end + 1),
                                style: InlineStyle {
                                    bold: true,
                                    ..Default::default()
                                },
                            });
                        }
                    }
                }
                for line in &mut lines[first..=last] {
                    line.quote = true;
                    line.quote_depth += 1;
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
                if let pulldown_cmark::CodeBlockKind::Fenced(info) = kind {
                    let marker = text.as_bytes()[range.start];
                    let count = text.as_bytes()[range.start..]
                        .iter()
                        .take_while(|c| **c == marker)
                        .count();
                    lines[first].fence_lines = last - first + 1;
                    lines[first].kind = LineKind::Fence;
                    let meta = range.start + count..starts[first] + raw[first].len();
                    let value = &text[meta.clone()];
                    append_text(&mut lines, &raw, &starts, text, meta, value, &ink);
                    fenced = Some((marker, count, info.trim().eq_ignore_ascii_case("mermaid")));
                }
            }
            Event::End(TagEnd::CodeBlock) => {
                if let Some((marker, count, mermaid)) = fenced.take() {
                    let tail = raw[last]
                        .trim_end()
                        .trim_start_matches(|c: char| c.is_whitespace() || c == '>');
                    let closed = last > first
                        && lines[last].glyphs.is_empty()
                        && tail.len() >= count
                        && tail.bytes().all(|c| c == marker);
                    let end = last + usize::from(!closed);
                    if closed {
                        lines[last].kind = LineKind::Fence;
                    }
                    if mermaid && first + 1 < end {
                        let body = lines[first + 1..end]
                            .iter()
                            .map(|l| l.glyphs.iter().map(|g| g.text.as_str()).collect::<String>())
                            .collect::<Vec<_>>()
                            .join("\n");
                        lines[last].diagram = Some(Arc::from(body));
                    }
                }
            }
            Event::Start(Tag::Table(alignments)) => {
                let alignments: Arc<[_]> = alignments.into();
                table = Some(first);
                for line in &mut lines[first..=last] {
                    line.kind = LineKind::Table { header: false };
                    line.alignments = alignments.clone();
                }
                if first < last {
                    lines[first + 1].kind = LineKind::TableSeparator;
                }
            }
            Event::End(TagEnd::Table) => table = None,
            Event::Start(Tag::TableHead) => {
                table = Some(first);
                lines[first].kind = LineKind::Table { header: true };
            }
            Event::Start(Tag::TableRow) => table = Some(first),
            Event::Start(Tag::TableCell) => {
                if let Some(row) = table {
                    lines[row].cells.push(
                        char_at(raw[row], (range.start - starts[row]).min(raw[row].len()))
                            ..char_at(raw[row], (range.end - starts[row]).min(raw[row].len())),
                    );
                }
            }
            Event::Start(
                tag @ (Tag::Strong
                | Tag::Emphasis
                | Tag::Strikethrough
                | Tag::Superscript
                | Tag::Subscript
                | Tag::DefinitionListTitle
                | Tag::Link { .. }
                | Tag::Image { .. }),
            ) => {
                let width = match tag {
                    Tag::Strong => 2,
                    Tag::Strikethrough if text[range.clone()].starts_with("~~") => 2,
                    Tag::Emphasis | Tag::Strikethrough | Tag::Subscript | Tag::Superscript => 1,
                    _ => 0,
                };
                if width > 0 {
                    let start = char_at(raw[first], range.start - starts[first]);
                    let end = char_at(raw[last], range.end - starts[last]);
                    record_delimiters(
                        &mut lines,
                        first,
                        start,
                        last,
                        end,
                        width,
                        text.as_bytes()[range.start] as char,
                    );
                }
                styles.push(style.clone());
                match tag {
                    Tag::Strong | Tag::DefinitionListTitle => style.bold = true,
                    Tag::Emphasis => style.italic = true,
                    Tag::Superscript => style.script = Script::Super,
                    Tag::Subscript => style.script = Script::Sub,
                    Tag::Strikethrough => style.strike = true,
                    Tag::Link { dest_url, .. } => style.link = Some(Arc::from(dest_url.as_ref())),
                    Tag::Image { dest_url, .. } => lines[first].images.push(dest_url.to_string()),
                    _ => {}
                }
            }
            Event::End(
                TagEnd::Strong
                | TagEnd::Emphasis
                | TagEnd::Strikethrough
                | TagEnd::Superscript
                | TagEnd::Subscript
                | TagEnd::DefinitionListTitle
                | TagEnd::Link
                | TagEnd::Image,
            ) => {
                style = styles.pop().unwrap_or_default();
            }
            Event::End(
                TagEnd::Paragraph | TagEnd::Heading(_) | TagEnd::Item | TagEnd::TableCell,
            ) => html_styles.clear(),
            Event::Start(Tag::DefinitionListDefinition) => {
                for line in &mut lines[first..=last] {
                    line.indent += 1;
                }
            }
            Event::Start(Tag::FootnoteDefinition(name)) => {
                if let Some(end) = text[range.clone()].find("]:") {
                    let a = char_at(raw[first], range.start - starts[first]);
                    let b = char_at(
                        raw[first],
                        (range.start - starts[first] + end + 2).min(raw[first].len()),
                    );
                    lines[first].glyphs.push(Glyph {
                        text: format!("[{name}] "),
                        source: a..b,
                        style: InlineStyle {
                            bold: true,
                            ..Default::default()
                        },
                    });
                }
            }
            Event::FootnoteReference(name) => {
                ink.script = Script::Super;
                let a = char_at(raw[first], range.start - starts[first]);
                let b = char_at(
                    raw[first],
                    (range.end - starts[first]).min(raw[first].len()),
                );
                lines[first].glyphs.push(Glyph {
                    text: format!("[{name}]"),
                    source: a..b,
                    style: ink,
                });
            }
            Event::InlineHtml(value) => {
                let tag = value.trim().to_ascii_lowercase();
                let inner = tag.trim_start_matches('<').trim_end_matches('>');
                if matches!(inner, "br" | "br/" | "br /") {
                    let a = char_at(raw[first], range.start - starts[first]);
                    let b = char_at(raw[first], range.end - starts[first]);
                    lines[first].glyphs.push(Glyph {
                        text: "\n".into(),
                        source: a..b,
                        style: ink,
                    });
                } else if let Some(style) = HtmlStyle::parse(inner) {
                    html_styles.push((inner.to_owned(), style));
                } else if let Some(i) = inner
                    .strip_prefix('/')
                    .and_then(|name| html_styles.iter().rposition(|(open, _)| open == name))
                {
                    html_styles.remove(i);
                } else {
                    append_text(&mut lines, &raw, &starts, text, range, &value, &ink);
                }
            }
            Event::Text(value)
                if !ink.code
                    && ink.link.is_none()
                    && lines[first].kind != LineKind::Code
                    && text[range.clone()] == *value
                    && (value.contains('.') || value.contains('@')) =>
            {
                let mut offset = range.start;
                for link in links.links(&value) {
                    let label = link.as_str();
                    let url: Arc<str> = if *link.kind() == linkify::LinkKind::Email {
                        format!("mailto:{label}").into()
                    } else if label
                        .get(..4)
                        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("www."))
                    {
                        format!("http://{label}").into()
                    } else if label.starts_with("http://") || label.starts_with("https://") {
                        label.into()
                    } else {
                        continue;
                    };
                    let link_start = range.start + link.start();
                    let link_end = range.start + link.end();
                    append_text(
                        &mut lines,
                        &raw,
                        &starts,
                        text,
                        offset..link_start,
                        &text[offset..link_start],
                        &ink,
                    );
                    let mut linked = ink.clone();
                    linked.link = Some(url);
                    append_text(
                        &mut lines,
                        &raw,
                        &starts,
                        text,
                        link_start..link_end,
                        label,
                        &linked,
                    );
                    offset = link_end;
                }
                append_text(
                    &mut lines,
                    &raw,
                    &starts,
                    text,
                    offset..range.end,
                    &text[offset..range.end],
                    &ink,
                );
            }
            Event::Text(value) | Event::Html(value) => {
                append_text(&mut lines, &raw, &starts, text, range, &value, &ink);
            }
            Event::Code(value) => {
                ink.code = true;
                let delimiter = text[range.clone()]
                    .bytes()
                    .take_while(|b| *b == b'`')
                    .count();
                if delimiter > 0 {
                    record_delimiters(
                        &mut lines,
                        first,
                        char_at(raw[first], range.start - starts[first]),
                        last,
                        char_at(raw[last], range.end - starts[last]),
                        delimiter,
                        '`',
                    );
                }
                let body = range.start + delimiter..range.end - delimiter;
                // The parser normalizes multiline code to spaces. Keep characters on
                // their source row, excluding the actual opening and closing runs.
                let content = if first == last {
                    value.as_ref()
                } else {
                    &text[body.clone()]
                };
                append_text(&mut lines, &raw, &starts, text, body, content, &ink);
            }
            Event::InlineMath(ref tex) | Event::DisplayMath(ref tex) => {
                let display = matches!(event, Event::DisplayMath(_));
                if display
                    || !text
                        .as_bytes()
                        .get(range.end)
                        .is_some_and(u8::is_ascii_digit)
                {
                    let first_col = char_at(raw[first], range.start - starts[first]);
                    let last_col =
                        char_at(raw[last], (range.end - starts[last]).min(raw[last].len()));
                    record_math(
                        &mut lines,
                        first,
                        last,
                        first_col,
                        last_col,
                        Arc::from(tex.as_ref()),
                        display,
                        &ink,
                    );
                }
                append_text(
                    &mut lines,
                    &raw,
                    &starts,
                    text,
                    range.clone(),
                    &text[range],
                    &ink,
                );
            }
            Event::Rule => lines[first].kind = LineKind::Rule,
            _ => {}
        }
    }
    // Preserve code whitespace (including blank lines) and make fence metadata
    // editable. Markdown delimiters in prose remain presentation-only.
    for (index, line) in lines.iter_mut().enumerate() {
        if !line.glyphs.is_sorted_by_key(|g| g.source.start) {
            line.glyphs.sort_by_key(|g| g.source.start);
        }
        if !literal_html[index]
            && matches!(
                line.kind,
                LineKind::Text | LineKind::Heading(_) | LineKind::Table { .. }
            )
        {
            cjk::project_emphasis(raw[index], line);
            if raw[index].contains("==") {
                project_highlights(raw[index], line);
            }
        }
        line.math_block_opener = raw[index].trim_end() == "$$"
            && !literal_html[index]
            && line.kind == LineKind::Text
            && !line.quote
            && line.math.is_empty()
            && line.glyphs.iter().all(|g| !g.style.code)
            && line.glyphs.iter().map(|g| g.text.as_str()).eq(["$", "$"]);
        if !literal_html[index]
            && line.kind == LineKind::Text
            && line.math.is_empty()
            && raw[index].trim().eq_ignore_ascii_case("[toc]")
        {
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
        if line.kind == LineKind::Code && !line.quote && raw[index].starts_with([' ', '\t']) {
            let leading = raw[index]
                .chars()
                .take_while(|c| matches!(c, ' ' | '\t'))
                .count();
            let missing = leading.min(line.content_start());
            line.glyphs.splice(
                0..0,
                raw[index]
                    .chars()
                    .take(missing)
                    .enumerate()
                    .map(|(i, c)| Glyph {
                        source: i..i + 1,
                        text: c.to_string(),
                        style: InlineStyle {
                            code: true,
                            ..Default::default()
                        },
                    }),
            );
            line.indent = 0;
        }
        if line.kind == LineKind::Rule {
            line.glyphs = raw[index]
                .chars()
                .enumerate()
                .map(|(i, c)| Glyph {
                    source: i..i + 1,
                    text: c.to_string(),
                    style: InlineStyle::default(),
                })
                .collect();
        }
    }
    lines.into_iter().map(Arc::new).collect()
}

// Parse the Typora highlight extension over visible literal equals signs. Backed
// by the source map, this also permits nested emphasis, links and code inside a mark.
fn project_highlights(raw: &str, line: &mut LiveLine) {
    let chars: Vec<_> = raw.chars().collect();
    let mut opening = None;
    let mut pairs = Vec::new();
    for glyph in &line.glyphs {
        let col = glyph.source.start;
        if glyph.text != "="
            || glyph.style.code
            || glyph.source.len() != 1
            || chars.get(col..col + 2) != Some(&['=', '='][..])
            || col.checked_sub(1).is_some_and(|i| chars[i] == '=')
            || chars.get(col + 2) == Some(&'=')
            || line.math.iter().any(|m| m.source.contains(&col))
            || chars[..col]
                .iter()
                .rev()
                .take_while(|&&c| c == '\\')
                .count()
                % 2
                == 1
        {
            continue;
        }
        let cell = line.cells.partition_point(|r| r.end <= col);
        let can_close = col
            .checked_sub(1)
            .is_some_and(|i| !chars[i].is_whitespace());
        if let Some((start, open_cell)) = opening {
            if cell == open_cell && can_close {
                pairs.push((start, col));
                opening = None;
                continue;
            }
        }
        if chars.get(col + 2).is_some_and(|c| !c.is_whitespace()) {
            opening = Some((col, cell));
        }
    }
    if pairs.is_empty() {
        return;
    }
    for &(start, close) in &pairs {
        record_delimiters(std::slice::from_mut(line), 0, start, 0, close + 2, 2, '=');
    }
    let mut pair = 0;
    line.glyphs.retain_mut(|g| {
        let col = g.source.start;
        while pair < pairs.len() && col >= pairs[pair].1 + 2 {
            pair += 1;
        }
        let Some(&(start, close)) = pairs.get(pair) else {
            return true;
        };
        if col < start {
            return true;
        }
        if col < start + 2 || col >= close {
            return false;
        }
        g.style.mark = true;
        true
    });
    for span in &mut line.math {
        span.style.mark |= pairs
            .iter()
            .any(|&(start, close)| start + 2 <= span.source.start && span.source.end <= close);
    }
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
    if rendered.is_empty() {
        return;
    }
    let entity = slice.starts_with('&') && slice.ends_with(';') && slice != rendered;
    if let Some(relative) = slice.find(rendered).filter(|_| !entity) {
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

/// Let the parser decide where a top-level block ends. Loose lists, fenced
/// blocks in quotes, multiline HTML and definitions can all cross blank lines.
pub fn chunk_ranges(lines: &[String]) -> Vec<Range<usize>> {
    let Some(end) = front_matter_end(lines) else {
        return body_chunks(lines);
    };
    let mut ranges = vec![0..end];
    ranges.extend(
        body_chunks(&lines[end..])
            .into_iter()
            .map(|r| end + r.start..end + r.end),
    );
    ranges
}

fn body_chunks(lines: &[String]) -> Vec<Range<usize>> {
    if lines.is_empty() {
        return Vec::new();
    }
    let text = lines.join("\n");
    let (prose, blocks) = display_blocks(&text);
    let parser = Parser::new_ext(&prose, options());
    if parser.reference_definitions().iter().next().is_some() || text.contains("[^") {
        // These labels may affect a use anywhere, including before the definition.
        return vec![0..lines.len()];
    }
    let starts: Vec<usize> = std::iter::once(0)
        .chain(text.match_indices('\n').map(|(i, _)| i + 1))
        .collect();
    let mut ranges = Vec::new();
    let mut end = 0;
    let mut depth = 0usize;
    for (event, span) in parser.into_offset_iter() {
        if depth == 0 {
            let first = starts
                .partition_point(|s| *s <= span.start)
                .saturating_sub(1);
            let last = starts.partition_point(|s| *s <= span.end.saturating_sub(1));
            if first >= end {
                ranges.extend((end..first).map(|n| n..n + 1));
                ranges.push(first..last.max(first + 1));
            } else if let Some(previous) = ranges.last_mut() {
                previous.end = previous.end.max(last);
            }
            end = ranges.last().unwrap().end;
        }
        match event {
            Event::Start(_) => depth += 1,
            Event::End(_) => depth -= 1,
            _ => {}
        }
    }
    ranges.extend((end..lines.len()).map(|n| n..n + 1));
    if blocks.is_empty() {
        return ranges;
    }
    // A cached chunk must contain both fences and all physical rows of its TeX.
    ranges.extend(blocks.into_iter().map(|span| {
        let first = starts.partition_point(|s| *s <= span.start) - 1;
        let end = starts.partition_point(|s| *s < span.end);
        first..end
    }));
    ranges.sort_unstable_by_key(|r| r.start);
    let mut merged: Vec<Range<usize>> = Vec::new();
    for range in ranges {
        if let Some(last) = merged.last_mut().filter(|r| r.end > range.start) {
            last.end = last.end.max(range.end);
        } else {
            merged.push(range);
        }
    }
    merged
}
