//! CommonMark's punctuation flanking rules assume a word separator outside
//! the delimiter. In CJK prose, closing a quotation does not end the sentence.
use super::{options, record_delimiters, InlineStyle, LiveLine};
use pulldown_cmark::{Event, Parser, Tag};
use std::collections::HashSet;

fn letter(c: char) -> bool {
    matches!(c as u32, 0x3041..=0x30ff | 0x3400..=0x9fff | 0xac00..=0xd7a3 |
        0xf900..=0xfaff | 0x20000..=0x323af)
}

fn punctuation(c: char) -> bool {
    c.is_ascii_punctuation()
        || matches!(c as u32, 0x2010..=0x2027 | 0x3001..=0x3003 |
        0x3008..=0x301f | 0xff01..=0xff0f | 0xff1a..=0xff20 | 0xff3b..=0xff40 | 0xff5b..=0xff65)
}

pub(super) fn project_emphasis(raw: &str, line: &mut LiveLine) {
    if !raw.contains(['*', '_']) || !raw.chars().any(letter) {
        return;
    }
    let chars: Vec<_> = raw.chars().collect();
    let mut adjusted = None;
    let literal = |col: usize, marker: char| {
        line.glyphs
            .binary_search_by_key(&col, |g| g.source.start)
            .ok()
            .is_some_and(|i| {
                let g = &line.glyphs[i];
                g.source.len() == 1
                    && g.text.starts_with(marker)
                    && !g.style.code
                    && !line.math.iter().any(|m| m.source.contains(&col))
            })
    };
    let mut i = 1;
    while i + 1 < chars.len() {
        let start = i;
        let marker = chars[i];
        i += 1;
        if !matches!(marker, '*' | '_') || chars[start - 1] == marker {
            continue;
        }
        while i < chars.len() && chars[i] == marker {
            i += 1;
        }
        if i == chars.len() || !literal(start, marker) {
            continue;
        }
        let (left, right) = (chars[start - 1], chars[i]);
        let neighbor = if letter(left) && punctuation(right) {
            start - 1
        } else if punctuation(left) && letter(right) {
            i
        } else {
            continue;
        };
        // Only the parser's flanking context changes. Source, glyph indices,
        // link destinations and other inline semantics come from the original.
        adjusted.get_or_insert_with(|| chars.clone())[neighbor] = '\u{3000}';
    }
    let Some(adjusted) = adjusted else {
        return;
    };
    let input: String = adjusted.into_iter().collect();
    let offsets: Vec<_> = input
        .char_indices()
        .map(|(i, _)| i)
        .chain([input.len()])
        .collect();
    let mut pairs = Vec::new();
    for (event, bytes) in Parser::new_ext(&input, options()).into_offset_iter() {
        let width = match event {
            Event::Start(Tag::Strong) => 2,
            Event::Start(Tag::Emphasis) => 1,
            _ => continue,
        };
        let start = offsets.partition_point(|&p| p < bytes.start);
        let end = offsets.partition_point(|&p| p < bytes.end);
        let marker = chars[start];
        if !(start..start + width)
            .chain(end - width..end)
            .all(|c| literal(c, marker))
        {
            continue;
        }
        // Independently editable table cells cannot share an inline span.
        if line.cells.partition_point(|c| c.end <= start)
            != line.cells.partition_point(|c| c.end < end)
        {
            continue;
        }
        pairs.push((start, end, width, marker));
    }
    let mut hidden = HashSet::new();
    for (start, end, width, marker) in pairs {
        let body = start + width..end - width;
        let apply = |s: &mut InlineStyle| {
            if width == 2 {
                s.bold = true
            } else {
                s.italic = true
            }
        };
        let first = line.glyphs.partition_point(|g| g.source.start < body.start);
        for g in line.glyphs[first..]
            .iter_mut()
            .take_while(|g| g.source.start < body.end)
        {
            apply(&mut g.style);
        }
        for span in &mut line.math {
            if body.start <= span.source.start && span.source.end <= body.end {
                apply(&mut span.style);
            }
        }
        hidden.extend((start..body.start).chain(body.end..end));
        record_delimiters(std::slice::from_mut(line), 0, start, 0, end, width, marker);
    }
    if !hidden.is_empty() {
        line.glyphs.retain(|g| !hidden.contains(&g.source.start));
    }
}
