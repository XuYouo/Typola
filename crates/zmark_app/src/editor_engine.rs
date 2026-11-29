use std::sync::Arc;

const MAX_UNDO_STEPS: usize = 100;
const MAX_UNDO_BYTES: usize = 8 * 1024 * 1024;

mod editing;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VisualLine {
    pub physical_line_idx: usize,
    pub subline_idx: usize,
    pub char_start: usize,
    pub char_len: usize,
    pub is_first: bool,
}

pub fn char_unit_width(ch: char) -> usize {
    if ch == '\t' {
        return 4;
    }
    let u = ch as u32;
    // ASCII printable
    if (0x20..=0x7E).contains(&u) {
        return 1;
    }
    // Zero-width or control characters
    if u < 0x20 || (0x7F..=0x9F).contains(&u) || u == 0x200B || u == 0xFEFF {
        return 0;
    }
    // CJK Unified Ideographs, Hangul, Hiragana, Katakana, Fullwidth Forms, CJK symbols & punctuation, Emojis
    if (0x1100..=0x115F).contains(&u)
        || (0x2E80..=0xA4CF).contains(&u)
        || (0xAC00..=0xD7A3).contains(&u)
        || (0xF900..=0xFAFF).contains(&u)
        || (0xFE10..=0xFE19).contains(&u)
        || (0xFE30..=0xFE6F).contains(&u)
        || (0xFF01..=0xFF60).contains(&u)
        || (0xFFE0..=0xFFE6).contains(&u)
        || (0x1F300..=0x1F9FF).contains(&u)
        || (0x20000..=0x2FA1F).contains(&u)
    {
        return 2;
    }
    1
}

pub fn wrap_line_to_visual_measured<F>(
    physical_line_idx: usize,
    line_str: &str,
    max_width: f32,
    mut char_measure: F,
) -> Vec<VisualLine>
where
    F: FnMut(usize, char) -> f32,
{
    let max_width = max_width.max(1.0);
    let chars: Vec<char> = line_str.chars().collect();
    if chars.is_empty() {
        return vec![VisualLine {
            physical_line_idx,
            subline_idx: 0,
            char_start: 0,
            char_len: 0,
            is_first: true,
        }];
    }

    let mut visual_lines = Vec::new();
    let mut subline_idx = 0;
    let mut char_start = 0;
    let mut current_idx = 0;
    let mut current_width = 0.0;
    let mut last_break_char = None;

    while current_idx < chars.len() {
        let ch = chars[current_idx];
        let w = char_measure(current_idx, ch);

        if current_width + w > max_width && current_width > 0.0 {
            let break_at = if let Some(b) = last_break_char {
                if b > char_start && b <= current_idx {
                    b
                } else {
                    current_idx
                }
            } else {
                current_idx
            };

            visual_lines.push(VisualLine {
                physical_line_idx,
                subline_idx,
                char_start,
                char_len: break_at - char_start,
                is_first: subline_idx == 0,
            });

            subline_idx += 1;
            char_start = break_at;
            current_idx = break_at;
            current_width = 0.0;
            last_break_char = None;
            continue;
        }

        current_width += w;
        current_idx += 1;

        if ch == ' '
            || ch == '\t'
            || char_unit_width(ch) == 2
            || ch == '-'
            || ch == '/'
            || ch == '_'
            || ch == ','
            || ch == '.'
            || ch == ';'
        {
            last_break_char = Some(current_idx);
        }
    }

    if char_start < chars.len() || visual_lines.is_empty() {
        visual_lines.push(VisualLine {
            physical_line_idx,
            subline_idx,
            char_start,
            char_len: chars.len() - char_start,
            is_first: subline_idx == 0,
        });
    }

    visual_lines
}

#[allow(dead_code)]
pub fn wrap_line_to_visual(
    physical_line_idx: usize,
    line_str: &str,
    max_cols: usize,
) -> Vec<VisualLine> {
    wrap_line_to_visual_measured(physical_line_idx, line_str, max_cols.max(1) as f32, |_, ch| {
        char_unit_width(ch) as f32
    })
}

pub fn wrap_line_to_visual_with_tab_width(
    physical_line_idx: usize,
    line_str: &str,
    max_cols: usize,
    tab_width: usize,
) -> Vec<VisualLine> {
    wrap_line_to_visual_measured(physical_line_idx, line_str, max_cols.max(1) as f32, |_, ch| {
        if ch == '\t' {
            tab_width as f32
        } else {
            char_unit_width(ch) as f32
        }
    })
}

pub fn physical_to_visual(
    phys_line: usize,
    phys_col: usize,
    visual_lines: &[VisualLine],
) -> (usize, usize) {
    let start = visual_lines.partition_point(|line| line.physical_line_idx < phys_line);
    let end = visual_lines.partition_point(|line| line.physical_line_idx <= phys_line);
    let sublines = &visual_lines[start..end];
    if sublines.is_empty() { return (0, 0); }
    for (index, line) in sublines.iter().enumerate() {
        if phys_col >= line.char_start && (phys_col < line.char_start + line.char_len || index + 1 == sublines.len()) {
            return (start + index, phys_col.saturating_sub(line.char_start));
        }
    }
    (end - 1, sublines.last().unwrap().char_len)
}

pub fn visual_to_physical(
    vis_line_idx: usize,
    vis_col: usize,
    visual_lines: &[VisualLine],
) -> (usize, usize) {
    if visual_lines.is_empty() {
        return (0, 0);
    }
    let vl = if vis_line_idx < visual_lines.len() {
        &visual_lines[vis_line_idx]
    } else {
        visual_lines.last().unwrap()
    };

    let phys_line = vl.physical_line_idx;
    let phys_col = vl.char_start + vis_col.min(vl.char_len);
    (phys_line, phys_col)
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum SnapshotText {
    Document(String),
    Line { index: usize, text: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct EditorSnapshot {
    text: SnapshotText,
    cursor: (usize, usize),
    anchor: Option<(usize, usize)>,
    columns: Vec<std::ops::Range<usize>>,
}

impl EditorSnapshot {
    fn bytes(&self) -> usize {
        let text = match &self.text { SnapshotText::Document(text) | SnapshotText::Line { text, .. } => text };
        text.len() + self.columns.len() * std::mem::size_of::<std::ops::Range<usize>>() + std::mem::size_of::<Self>()
    }
}

/// Per-document editor state kept while another document is active.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EditorSession {
    cursor: (usize, usize),
    anchor: Option<(usize, usize)>,
    undo_stack: Vec<EditorSnapshot>,
    redo_stack: Vec<EditorSnapshot>,
    undo_bytes: usize,
    redo_bytes: usize,
}

impl EditorSession {
    /// Bytes held by the undo and redo history.
    pub fn history_bytes(&self) -> usize { self.undo_bytes + self.redo_bytes }

    /// Drops the history but keeps the cursor and selection.
    pub fn clear_history(&mut self) {
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.undo_bytes = 0;
        self.redo_bytes = 0;
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditorEngine {
    pub lines: Arc<Vec<String>>,
    /// Character count including line breaks, cached so the status pill does not
    /// rescan every line on every frame.
    pub char_count: usize,
    pub cursor_line: usize,
    pub cursor_col: usize,
    selection_anchor: Option<(usize, usize)>,
    column_ranges: Vec<std::ops::Range<usize>>,
    pub revision: usize,
    last_line_edit: Option<(usize, usize)>,
    undo_stack: Vec<EditorSnapshot>,
    redo_stack: Vec<EditorSnapshot>,
    undo_bytes: usize,
    redo_bytes: usize,
}

impl EditorEngine {
    pub fn new(initial_text: &str) -> Self {
        let lines = split_lines(initial_text);
        let last_line_idx = lines.len() - 1;
        let last_col = lines[last_line_idx].chars().count();
        Self {
            char_count: count_chars(&lines),
            lines: Arc::new(lines),
            cursor_line: last_line_idx,
            cursor_col: last_col,
            selection_anchor: None,
            column_ranges: Vec::new(),
            revision: 0,
            last_line_edit: None,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            undo_bytes: 0,
            redo_bytes: 0,
        }
    }

    /// Moves out the parts of this editor that belong to one document: undo/redo
    /// history, cursor and selection. The text itself lives in the document buffer.
    pub fn take_session(&mut self) -> EditorSession {
        EditorSession {
            cursor: (self.cursor_line, self.cursor_col),
            anchor: self.selection_anchor,
            undo_stack: std::mem::take(&mut self.undo_stack),
            redo_stack: std::mem::take(&mut self.redo_stack),
            undo_bytes: std::mem::take(&mut self.undo_bytes),
            redo_bytes: std::mem::take(&mut self.redo_bytes),
        }
    }

    /// Loads `text` and, when given, the session saved for it by [`Self::take_session`].
    pub fn restore_session(&mut self, text: &str, session: Option<EditorSession>) {
        self.reset_text(text);
        let Some(session) = session else { return; };
        self.undo_stack = session.undo_stack;
        self.redo_stack = session.redo_stack;
        self.undo_bytes = session.undo_bytes;
        self.redo_bytes = session.redo_bytes;
        let (line, col) = session.cursor;
        self.set_cursor(line, col);
        if let Some((line, col)) = session.anchor {
            let anchor_line = line.min(self.lines.len() - 1);
            let anchor_col = col.min(self.line_len(anchor_line));
            if (anchor_line, anchor_col) != (self.cursor_line, self.cursor_col) {
                self.selection_anchor = Some((anchor_line, anchor_col));
            }
        }
    }

    pub fn reset_text(&mut self, text: &str) {
        self.lines = Arc::new(split_lines(text));
        self.last_line_edit = None;
        self.clear_selection();
        self.char_count = count_chars(&self.lines);
        self.cursor_line = self.cursor_line.min(self.lines.len() - 1);
        self.clamp_cursor();
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.undo_bytes = 0;
        self.redo_bytes = 0;
        self.revision += 1;
    }

    pub fn to_text(&self) -> String {
        self.lines.join("\n")
    }

    pub fn cursor(&self) -> (usize, usize) {
        (self.cursor_line, self.cursor_col)
    }

    pub fn set_cursor(&mut self, line: usize, col: usize) {
        self.cursor_line = line.min(self.lines.len() - 1);
        self.cursor_col = col;
        self.clear_selection();
        self.clamp_cursor();
    }

    pub fn selection(&self) -> Option<(usize, usize)> {
        let anchor = self.selection_anchor?;
        let anchor = self.offset_for_position(anchor);
        let active = self.offset_for_position(self.cursor());
        (anchor != active).then_some((anchor.min(active), anchor.max(active)))
    }

    pub fn select_to(&mut self, line: usize, col: usize, extend: bool) {
        self.column_ranges.clear();
        if !extend || self.selection_anchor.is_none() {
            self.selection_anchor = Some(self.cursor());
        }
        self.cursor_line = line.min(self.lines.len() - 1);
        self.cursor_col = col;
        self.clamp_cursor();
    }

    pub fn select_all(&mut self) {
        self.column_ranges.clear();
        self.selection_anchor = Some((0, 0));
        self.cursor_line = self.lines.len() - 1;
        self.cursor_col = self.lines[self.cursor_line].chars().count();
    }

    pub fn selected_text(&self) -> Option<String> {
        let ranges = self.selection_ranges();
        if ranges.is_empty() { return None; }
        let text = self.to_text();
        let mut chars = text.chars();
        let mut previous_end = 0;
        Some(ranges.iter().map(|range| {
            for _ in previous_end..range.start { chars.next(); }
            let selected = chars.by_ref().take(range.len()).collect::<String>();
            previous_end = range.end;
            selected
        }).collect::<Vec<_>>().join(if self.is_column_selection() { "\n" } else { "" }))
    }

    pub fn delete_selection(&mut self) -> bool {
        let ranges = self.selection_ranges();
        if !ranges.iter().any(|range| !range.is_empty()) { return false; }
        self.replace_ranges(&ranges, &vec![String::new(); ranges.len()]).is_ok()
    }

    pub fn offset_for_position(&self, (line, col): (usize, usize)) -> usize {
        self.lines.iter().take(line).map(|line| line.chars().count() + 1).sum::<usize>() + col
    }

    pub fn line_len(&self, line: usize) -> usize {
        let text = &self.lines[line];
        text.chars().count() - usize::from(line + 1 < self.lines.len() && text.ends_with('\r'))
    }

    pub fn selection_anchor_offset(&self) -> Option<usize> {
        self.selection_anchor.map(|position| self.offset_for_position(position))
    }

    fn clamp_cursor(&mut self) {
        let max_col = self.line_len(self.cursor_line);
        self.cursor_col = self.cursor_col.min(max_col);
    }

    fn snapshot(&self) -> EditorSnapshot {
        self.snapshot_with_text(SnapshotText::Document(self.to_text()))
    }

    fn snapshot_with_text(&self, text: SnapshotText) -> EditorSnapshot {
        EditorSnapshot { text, cursor: self.cursor(), anchor: self.selection_anchor, columns: self.column_ranges.clone() }
    }

    fn line_snapshot(&self, index: usize) -> EditorSnapshot {
        self.snapshot_with_text(SnapshotText::Line { index, text: self.lines[index].clone() })
    }

    fn inverse_snapshot(&self, snapshot: &EditorSnapshot) -> EditorSnapshot {
        match &snapshot.text {
            SnapshotText::Document(_) => self.snapshot(),
            SnapshotText::Line { index, .. } => self.line_snapshot(*index),
        }
    }

    /// A precise fast path for one normal edit since the last rendered revision.
    /// Coalesced or structural edits use the general projection rebuild.
    pub fn single_line_edit_since(&self, revision: usize) -> Option<usize> {
        self.last_line_edit.filter(|(before, _)| *before == revision && self.revision == revision + 1).map(|(_, line)| line)
    }

    fn push_line_snapshot(&mut self, index: usize) {
        self.store_snapshot(self.line_snapshot(index));
        self.last_line_edit = Some((self.revision, index));
    }

    fn restore_snapshot(&mut self, snapshot: EditorSnapshot) {
        match snapshot.text {
            SnapshotText::Document(text) => {
                self.lines = Arc::new(split_lines(&text));
                self.char_count = count_chars(&self.lines);
                self.last_line_edit = None;
            }
            SnapshotText::Line { index, text } => {
                self.char_count = self.char_count - self.lines[index].chars().count() + text.chars().count();
                Arc::make_mut(&mut self.lines)[index] = text;
                self.last_line_edit = Some((self.revision, index));
            }
        }
        (self.cursor_line, self.cursor_col) = snapshot.cursor;
        self.selection_anchor = snapshot.anchor;
        self.column_ranges = snapshot.columns;
        self.clamp_cursor();
        self.revision += 1;
    }

    pub fn can_undo(&self) -> bool { !self.undo_stack.is_empty() }
    pub fn can_redo(&self) -> bool { !self.redo_stack.is_empty() }

    pub fn push_snapshot(&mut self) {
        self.last_line_edit = None;
        self.store_snapshot(self.snapshot());
    }

    fn store_snapshot(&mut self, snapshot: EditorSnapshot) {
        self.undo_bytes += snapshot.bytes();
        self.undo_stack.push(snapshot);
        trim_stack(&mut self.undo_stack, &mut self.undo_bytes);
        self.redo_stack.clear();
        self.redo_bytes = 0;
    }

    /// Replace one verified, single-line source range as one undoable edit.
    pub fn replace_source_range(&mut self, range: std::ops::Range<usize>, expected: &str, replacement: &str) -> bool {
        let source = self.to_text();
        if range.start > range.end || source.get(range.clone()) != Some(expected)
            || expected.contains('\n') || replacement.contains('\n')
        {
            return false;
        }
        let Some(new_len) = source.len().checked_sub(range.len()).and_then(|n| n.checked_add(replacement.len())) else { return false; };
        if source.len() > MAX_UNDO_BYTES || new_len > MAX_UNDO_BYTES { return false; }
        let prefix = &source[..range.start];
        let line = prefix.bytes().filter(|&b| b == b'\n').count();
        let start_col = prefix.rsplit('\n').next().unwrap_or("").chars().count();
        let old_end = start_col + expected.chars().count();
        let new_end = start_col + replacement.chars().count();
        let cursor_col = if self.cursor_line == line {
            if self.cursor_col < start_col { self.cursor_col }
            else if self.cursor_col < old_end { new_end }
            else { self.cursor_col - old_end + new_end }
        } else { self.cursor_col };
        let mut updated = source;
        updated.replace_range(range, replacement);
        self.push_snapshot();
        self.lines = Arc::new(split_lines(&updated));
        self.char_count = count_chars(&self.lines);
        self.cursor_col = cursor_col;
        self.clear_selection();
        self.clamp_cursor();
        self.revision += 1;
        true
    }

    pub fn insert_text(&mut self, inserted: &str) {
        let mut ranges = self.selection_ranges();
        if ranges.is_empty() {
            let offset = self.offset_for_position(self.cursor());
            ranges.push(offset..offset);
        }
        if inserted.len().checked_mul(ranges.len()).is_none_or(|bytes| bytes > MAX_UNDO_BYTES) { return; }
        let _ = self.replace_ranges(&ranges, &vec![inserted.to_owned(); ranges.len()]);
    }

    pub fn insert_newline(&mut self) {
        let line = &self.lines[self.cursor_line];
        let prefix: String = line.chars().take_while(|ch| *ch == ' ' || *ch == '\t').collect();
        let trimmed = line.trim_start().trim_end_matches('\r');
        let eol = if self.lines.iter().any(|line| line.ends_with('\r')) { "\r\n" } else { "\n" };
        if let Some((number, length)) = editing::ordered_marker(trimmed).filter(|_| {
            self.cursor_col >= prefix.chars().count() && !zmark_core::ast::parse_markdown(&self.to_text()).code_blocks.iter().any(|block| {
                self.cursor_line >= block.fence_open_line && self.cursor_line <= block.fence_close_line.unwrap_or(self.lines.len() - 1)
            })
        }) {
            if !self.is_column_selection() && self.selection().is_none() && self.cursor_col == self.line_len(self.cursor_line) && trimmed.len() == length {
                let start = self.offset_for_position((self.cursor_line, prefix.chars().count()));
                let end = self.offset_for_position(self.cursor());
                let _ = self.replace_ranges(&[start..end], &[String::new()]);
                return;
            }
            if let Some(next) = number.checked_add(1) {
                self.insert_text(&format!("{eol}{prefix}{next}. "));
                return;
            }
        }
        self.insert_text(&format!("{eol}{prefix}"));
    }

    pub fn toggle_bold(&mut self) {
        if self.is_column_selection() { return; }
        let source = self.to_text();
        if let Some((start, end)) = self.selection() {
            let a = byte_offset_for_char(&source, start).unwrap();
            let b = byte_offset_for_char(&source, end).unwrap();
            let selected = &source[a..b];
            let reversed = self.selection_reversed();
            if selected.len() >= 4 && selected.starts_with("**") && selected.ends_with("**") {
                let text = selected[2..selected.len() - 2].to_owned();
                if self.replace_ranges(&[start..end], &[text]).is_err() { return; }
                self.set_selection_offsets(start, end - 4, reversed);
            } else if source[..a].ends_with("**") && source[b..].starts_with("**") {
                let text = selected.to_owned();
                if self.replace_ranges(&[start - 2..end + 2], &[text]).is_err() { return; }
                self.set_selection_offsets(start - 2, end - 2, reversed);
            } else {
                if self.replace_ranges(&[start..end], &[format!("**{selected}**")]).is_err() { return; }
                self.set_selection_offsets(start + 2, end + 2, reversed);
            }
        } else {
            self.insert_text("****");
            self.cursor_col = self.cursor_col.saturating_sub(2);
        }
    }

    pub fn delete_backward(&mut self) {
        if self.delete_selection() { return; }
        if self.is_column_selection() {
            let ranges: Vec<_> = self.column_ranges.iter().map(|range| {
                let (_, col) = self.position_for_offset(range.start);
                range.start.saturating_sub(usize::from(col > 0))..range.start
            }).collect();
            let _ = self.replace_ranges(&ranges, &vec![String::new(); ranges.len()]);
            return;
        }
        if self.cursor_col > 0 {
            self.push_snapshot();
            let line = &mut Arc::make_mut(&mut self.lines)[self.cursor_line];
            let mut chars: Vec<char> = line.chars().collect();
            chars.remove(self.cursor_col - 1);
            *line = chars.into_iter().collect();
            self.cursor_col -= 1;
            self.revision += 1;
        } else if self.cursor_line > 0 {
            self.push_snapshot();
            let lines = Arc::make_mut(&mut self.lines);
            let current = lines.remove(self.cursor_line);
            let prev_line = &mut lines[self.cursor_line - 1];
            if prev_line.ends_with('\r') { prev_line.pop(); }
            let prev_len = prev_line.chars().count();
            prev_line.push_str(&current);
            self.cursor_line -= 1;
            self.cursor_col = prev_len;
            self.revision += 1;
        }
        self.char_count = count_chars(&self.lines);
    }

    pub fn delete_forward(&mut self) {
        if self.delete_selection() { return; }
        if self.is_column_selection() {
            let ranges: Vec<_> = self.column_ranges.iter().map(|range| {
                let (line, col) = self.position_for_offset(range.end);
                range.end..range.end + usize::from(col < self.line_len(line))
            }).collect();
            let _ = self.replace_ranges(&ranges, &vec![String::new(); ranges.len()]);
            return;
        }
        let line_len = self.line_len(self.cursor_line);
        if self.cursor_col < line_len {
            self.push_snapshot();
            let line = &mut Arc::make_mut(&mut self.lines)[self.cursor_line];
            let mut chars: Vec<char> = line.chars().collect();
            chars.remove(self.cursor_col);
            *line = chars.into_iter().collect();
            self.revision += 1;
        } else if self.cursor_line + 1 < self.lines.len() {
            self.push_snapshot();
            let lines = Arc::make_mut(&mut self.lines);
            let next = lines.remove(self.cursor_line + 1);
            if lines[self.cursor_line].ends_with('\r') { lines[self.cursor_line].pop(); }
            lines[self.cursor_line].push_str(&next);
            self.revision += 1;
        }
        self.char_count = count_chars(&self.lines);
    }

    pub fn move_left(&mut self) {
        self.column_ranges.clear();
        if let Some((start, _)) = self.selection() {
            (self.cursor_line, self.cursor_col) = position_for_char_offset(&self.lines, start);
            self.selection_anchor = None;
            return;
        }
        self.selection_anchor = None;
        if self.cursor_col > 0 {
            self.cursor_col -= 1;
        } else if self.cursor_line > 0 {
            self.cursor_line -= 1;
            self.cursor_col = self.line_len(self.cursor_line);
        }
    }

    pub fn move_right(&mut self) {
        self.column_ranges.clear();
        if let Some((_, end)) = self.selection() {
            (self.cursor_line, self.cursor_col) = position_for_char_offset(&self.lines, end);
            self.selection_anchor = None;
            return;
        }
        self.selection_anchor = None;
        let line_len = self.line_len(self.cursor_line);
        if self.cursor_col < line_len {
            self.cursor_col += 1;
        } else if self.cursor_line + 1 < self.lines.len() {
            self.cursor_line += 1;
            self.cursor_col = 0;
        }
    }

    #[allow(dead_code)]
    pub fn move_up(&mut self) {
        if self.cursor_line > 0 {
            self.cursor_line -= 1;
            self.clamp_cursor();
        }
    }

    #[allow(dead_code)]
    pub fn move_down(&mut self) {
        if self.cursor_line + 1 < self.lines.len() {
            self.cursor_line += 1;
            self.clamp_cursor();
        }
    }

    pub fn move_to_line_start(&mut self) {
        self.clear_selection();
        self.cursor_col = 0;
    }

    pub fn move_to_line_end(&mut self) {
        self.clear_selection();
        self.cursor_col = self.line_len(self.cursor_line);
    }

    pub fn undo(&mut self) -> bool {
        if let Some(prev) = self.undo_stack.pop() {
            self.undo_bytes = self.undo_bytes.saturating_sub(prev.bytes());
            let current = self.inverse_snapshot(&prev);
            self.redo_bytes += current.bytes();
            self.redo_stack.push(current);
            trim_stack(&mut self.redo_stack, &mut self.redo_bytes);
            self.restore_snapshot(prev);
            true
        } else {
            false
        }
    }

    pub fn redo(&mut self) -> bool {
        if let Some(next) = self.redo_stack.pop() {
            self.redo_bytes = self.redo_bytes.saturating_sub(next.bytes());
            let current = self.inverse_snapshot(&next);
            self.undo_bytes += current.bytes();
            self.undo_stack.push(current);
            trim_stack(&mut self.undo_stack, &mut self.undo_bytes);
            self.restore_snapshot(next);
            true
        } else {
            false
        }
    }

    pub fn move_up_visual_lines(&mut self, vis_lines: &[VisualLine]) {
        let (vis_idx, vis_col) = physical_to_visual(self.cursor_line, self.cursor_col, vis_lines);
        if vis_idx > 0 {
            let (new_phys_line, new_phys_col) =
                visual_to_physical(vis_idx - 1, vis_col, vis_lines);
            self.set_cursor(new_phys_line, new_phys_col);
        }
    }

    pub fn move_down_visual_lines(&mut self, vis_lines: &[VisualLine]) {
        let (vis_idx, vis_col) = physical_to_visual(self.cursor_line, self.cursor_col, vis_lines);
        if vis_idx + 1 < vis_lines.len() {
            let (new_phys_line, new_phys_col) =
                visual_to_physical(vis_idx + 1, vis_col, vis_lines);
            self.set_cursor(new_phys_line, new_phys_col);
        }
    }

}

fn count_chars(lines: &[String]) -> usize {
    lines.iter().map(|line| line.chars().count()).sum::<usize>()
        + lines.len().saturating_sub(1)
}

fn byte_offset_for_char(text: &str, offset: usize) -> Option<usize> {
    if offset == text.chars().count() { Some(text.len()) }
    else { text.char_indices().nth(offset).map(|(byte, _)| byte) }
}

fn position_for_char_offset(lines: &[String], mut offset: usize) -> (usize, usize) {
    for (line_idx, line) in lines.iter().enumerate() {
        let len = line.chars().count();
        if offset <= len { return (line_idx, offset); }
        offset -= len + 1;
    }
    let line_idx = lines.len() - 1;
    (line_idx, lines[line_idx].chars().count())
}

fn split_lines(text: &str) -> Vec<String> {
    if text.is_empty() {
        vec![String::new()]
    } else {
        text.split('\n').map(|s| s.to_string()).collect()
    }
}

/// Keeps undo/redo bounded by both step count and total text bytes.
fn trim_stack(stack: &mut Vec<EditorSnapshot>, bytes: &mut usize) {
    while stack.len() > MAX_UNDO_STEPS || *bytes > MAX_UNDO_BYTES {
        let removed = stack.remove(0);
        *bytes = bytes.saturating_sub(removed.bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undo_stack_respects_byte_budget() {
        let mut editor = EditorEngine::new(&"x".repeat(1024 * 1024));
        for _ in 0..12 {
            editor.insert_text("a");
        }

        assert!(editor.undo_bytes <= MAX_UNDO_BYTES);
        assert!(editor.undo_stack.len() <= 8);
        assert!(editor.undo());
    }

    #[test]
    fn test_char_unit_width() {
        assert_eq!(char_unit_width('a'), 1);
        assert_eq!(char_unit_width('Z'), 1);
        assert_eq!(char_unit_width('1'), 1);
        assert_eq!(char_unit_width(' '), 1);
        assert_eq!(char_unit_width('\t'), 4);
        assert_eq!(char_unit_width('\0'), 0);
        assert_eq!(char_unit_width('\u{200B}'), 0);
        assert_eq!(char_unit_width('中'), 2);
        assert_eq!(char_unit_width('文'), 2);
        assert_eq!(char_unit_width('🎉'), 2);
        assert_eq!(char_unit_width('é'), 1);
    }

    #[test]
    fn test_wrap_line_to_visual() {
        let empty = wrap_line_to_visual(0, "", 10);
        assert_eq!(empty.len(), 1);
        assert_eq!(empty[0].char_len, 0);
        assert!(empty[0].is_first);

        let short = wrap_line_to_visual(1, "hello", 10);
        assert_eq!(short.len(), 1);
        assert_eq!(short[0].char_len, 5);
        assert_eq!(short[0].char_start, 0);

        let wrapped = wrap_line_to_visual(2, "hello world test wrap", 12);
        assert!(wrapped.len() > 1);
        assert!(wrapped[0].is_first);
        assert!(!wrapped[1].is_first);

        let cjk = wrap_line_to_visual(3, "你好世界测试换行", 8);
        assert!(cjk.len() > 1);
    }

    #[test]
    fn test_bidirectional_coordinate_mapping() {
        let text = "hello world quick brown fox jumps over";
        let vl = wrap_line_to_visual(0, text, 12);

        for col in 0..text.chars().count() {
            let (v_line, v_col) = physical_to_visual(0, col, &vl);
            let (p_line, p_col) = visual_to_physical(v_line, v_col, &vl);
            assert_eq!(p_line, 0);
            assert_eq!(p_col, col);
        }
    }

    #[test]
    fn selection_copies_and_deletes_unicode_across_lines_as_one_undo() {
        let mut editor = EditorEngine::new("a中\n🎉z");
        editor.set_cursor(0, 1);
        editor.select_to(1, 1, false);
        assert_eq!(editor.selected_text().as_deref(), Some("中\n🎉"));
        assert!(editor.delete_selection());
        assert_eq!(editor.to_text(), "az");
        assert_eq!(editor.cursor(), (0, 1));
        assert!(editor.undo());
        assert_eq!(editor.to_text(), "a中\n🎉z");
    }

    #[test]
    fn ordered_list_enter_continues_and_empty_item_exits_list() {
        let mut editor = EditorEngine::new("3. alpha");
        editor.set_cursor(0, 8);
        editor.insert_newline();
        assert_eq!(editor.to_text(), "3. alpha\n4. ");
        editor.insert_text("beta");
        editor.insert_newline();
        assert_eq!(editor.to_text(), "3. alpha\n4. beta\n5. ");
        editor.insert_newline();
        assert_eq!(editor.to_text(), "3. alpha\n4. beta\n");
        assert!(editor.undo());
        assert_eq!(editor.to_text(), "3. alpha\n4. beta\n5. ");
    }

    #[test]
    fn bold_wraps_selection_or_places_cursor_inside_markers() {
        let mut editor = EditorEngine::new("word");
        editor.set_cursor(0, 0);
        editor.select_to(0, 4, false);
        editor.toggle_bold();
        assert_eq!(editor.to_text(), "**word**");
        assert!(editor.undo());
        editor.set_cursor(0, 0);
        editor.toggle_bold();
        assert_eq!(editor.to_text(), "****word");
        assert_eq!(editor.cursor(), (0, 2));
    }

    #[test]
    fn typing_replaces_selection_in_one_undo_step() {
        let mut editor = EditorEngine::new("hello");
        editor.set_cursor(0, 1);
        editor.select_to(0, 4, false);
        editor.insert_text("i");
        assert_eq!(editor.to_text(), "hio");
        assert_eq!(editor.cursor(), (0, 2));
        assert!(editor.undo());
        assert_eq!(editor.to_text(), "hello");
    }

    #[test]
    fn reversed_selection_and_extension_preserve_anchor() {
        let mut editor = EditorEngine::new("abcd\nef");
        editor.set_cursor(1, 1);
        editor.select_to(0, 2, false);
        assert_eq!(editor.selected_text().as_deref(), Some("cd\ne"));
        editor.select_to(0, 0, true);
        assert_eq!(editor.selected_text().as_deref(), Some("abcd\ne"));
    }

    #[test]
    fn char_count_tracks_edits_and_undo() {
        let mut editor = EditorEngine::new("a\nbc");
        assert_eq!(editor.char_count, 4); // 'a' + '\n' + 'b' + 'c'
        editor.insert_text("x");
        assert_eq!(editor.char_count, 5);
        assert!(editor.undo());
        assert_eq!(editor.char_count, 4);
        assert!(editor.redo());
        assert_eq!(editor.char_count, 5);
    }

    #[test]
    fn test_engine_navigation_with_wrapped_lines() {
        let mut editor = EditorEngine::new("first line\nhello world long line here wrapping\nthird line");
        let visual: Vec<VisualLine> = editor
            .lines
            .iter()
            .enumerate()
            .flat_map(|(idx, line)| wrap_line_to_visual_with_tab_width(idx, line, 12, 4))
            .collect();

        editor.set_cursor(1, 20);
        editor.move_up_visual_lines(&visual);
        let (cur_line, _) = editor.cursor();
        assert!(cur_line <= 1);

        editor.move_down_visual_lines(&visual);
    }

    #[test]
    fn test_wrap_line_to_visual_measured_and_tab_width() {
        let text = "a\tb\tc";
        // With tab_width = 4: 'a'(1) + '\t'(4) + 'b'(1) + '\t'(4) + 'c'(1) = 11 cols
        let wrapped_tab4 = wrap_line_to_visual_with_tab_width(0, text, 6, 4);
        assert!(wrapped_tab4.len() > 1);

        // With tab_width = 1 (matching 1 monospace font advance): 1 + 1 + 1 + 1 + 1 = 5 cols
        let wrapped_tab1 = wrap_line_to_visual_with_tab_width(0, text, 6, 1);
        assert_eq!(wrapped_tab1.len(), 1);
        assert_eq!(wrapped_tab1[0].char_len, 5);

        // Measured with arbitrary float pixel widths: 11 chars * 10.0 = 110.0px, max_width 50.0px => 3 lines
        let pixel_wrapped = wrap_line_to_visual_measured(0, "hello world", 50.0, |_, _| 10.0);
        assert_eq!(pixel_wrapped.len(), 3);
        assert_eq!(pixel_wrapped[0].char_len, 5); // "hello" breaks before space
    }

    #[test]
    fn test_move_visual_lines_direct() {
        let mut editor = EditorEngine::new("line one is very long and will wrap across several sublines\nshort line two");
        let measured_lines = wrap_line_to_visual(0, &editor.lines[0], 15);
        assert!(measured_lines.len() > 1);

        let mut all_vis = measured_lines;
        let line2_vis = wrap_line_to_visual(1, &editor.lines[1], 15);
        all_vis.extend(line2_vis);

        editor.set_cursor(0, 0);
        editor.move_down_visual_lines(&all_vis);
        assert_eq!(editor.cursor_line, 0);
        assert_eq!(editor.cursor_col, all_vis[1].char_start);

        editor.move_up_visual_lines(&all_vis);
        assert_eq!(editor.cursor_line, 0);
        assert_eq!(editor.cursor_col, 0);
    }

    #[test]
    fn session_round_trip_keeps_undo_and_cursor() {
        let mut editor = EditorEngine::new("one");
        editor.set_cursor(0, 3);
        editor.insert_text("!");
        let session = editor.take_session();
        let text_a = editor.to_text();
        editor.restore_session("other doc", None);
        assert!(!editor.can_undo());
        editor.restore_session(&text_a, Some(session));
        assert_eq!(editor.cursor(), (0, 4));
        assert!(editor.can_undo());
        editor.undo();
        assert_eq!(editor.to_text(), "one");
    }

}
