//! The outline canvas uses the workspace palette, native text inputs and file lifecycle.
use super::*;
use gpui_component::input::{InputEvent, InputState, Textarea, TextareaState};
use zmark_core::outliner::{Node, Outline};

#[derive(Default)]
pub(super) struct OutlinerView {
    document: Option<crate::state::DocKey>,
    selected: Option<String>,
    zoom: Option<String>,
    input: Option<Entity<InputState>>,
    note: Option<Entity<TextareaState>>,
    search: Option<Entity<InputState>>,
    query: String,
    picker: Option<bool>, // true: mirror, false: link
    undo: Vec<Outline>,
    redo: Vec<Outline>,
    scroll: UniformListScrollHandle,
    last_typing: Option<(String, std::time::Instant)>,
    multiple: std::collections::HashSet<String>,
    visible: Vec<usize>,
    revision: usize,
}
#[derive(Clone)]
struct DraggedNode {
    id: String,
    document: crate::state::DocKey,
    label: String,
    bg: Hsla,
    text: Hsla,
}
impl Render for DraggedNode {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .p_2()
            .rounded_md()
            .bg(self.bg)
            .text_color(self.text)
            .child(self.label.clone())
    }
}

impl WorkspaceView {
    pub(super) fn create_outline(
        &mut self,
        import_current: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let outline = if import_current && self.state.active.is_some() {
            Outline::import_markdown(&self.state.editor.to_text())
        } else {
            Outline::new()
        };
        self.find.open = false;
        self.state.new_outline("大纲笔记.md", outline);
        self.on_document_swapped(Some(window), cx);
        cx.notify();
    }
    fn outline_commit(&mut self, outline: Outline, typing: bool, cx: &mut Context<Self>) {
        let Some(old) = self.state.doc().outline.clone() else {
            return;
        };
        if old == outline {
            return;
        }
        if let Err(error) = outline.validate() {
            self.error_banner = Some(error.to_string());
            cx.notify();
            return;
        }
        let id = self.outliner.selected.clone().unwrap_or_default();
        let coalesce = typing
            && self
                .outliner
                .last_typing
                .as_ref()
                .is_some_and(|(key, time)| key == &id && time.elapsed().as_millis() < 700);
        if !coalesce {
            self.outliner.undo.push(old);
            let mut bytes: usize = self
                .outliner
                .undo
                .iter()
                .map(|o| {
                    o.nodes
                        .iter()
                        .map(|n| n.text.len() + n.note.len() + 160)
                        .sum::<usize>()
                })
                .sum();
            while self.outliner.undo.len() > 100
                || (bytes > 8 * 1024 * 1024 && self.outliner.undo.len() > 1)
            {
                let removed = self.outliner.undo.remove(0);
                bytes = bytes.saturating_sub(
                    removed
                        .nodes
                        .iter()
                        .map(|n| n.text.len() + n.note.len() + 160)
                        .sum::<usize>(),
                );
            }
        }
        self.outliner.last_typing = typing.then(|| (id, std::time::Instant::now()));
        self.outliner.redo.clear();
        self.state.set_outline(outline);
        self.outliner.revision = self.state.editor.revision;
        self.trigger_auto_save(cx);
        cx.notify();
    }
    fn outline_history(&mut self, redo: bool, window: &mut Window, cx: &mut Context<Self>) {
        let next = if redo {
            self.outliner.redo.pop()
        } else {
            self.outliner.undo.pop()
        };
        if let Some(next) = next {
            let current = self.state.doc().outline.clone().unwrap();
            if redo {
                self.outliner.undo.push(current);
            } else {
                self.outliner.redo.push(current);
            }
            self.state.set_outline(next);
            self.outliner.revision = self.state.editor.revision;
            self.outliner.last_typing = None;
            self.outline_sync_inputs(window, cx);
            self.trigger_auto_save(cx);
            cx.notify();
        }
    }
    fn outline_sync_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(outline) = self.state.doc().outline.as_ref() else {
            return;
        };
        let Some(i) = self
            .outliner
            .selected
            .as_deref()
            .and_then(|id| outline.index(id))
            .or_else(|| (!outline.nodes.is_empty()).then_some(0))
        else {
            return;
        };
        self.outliner.selected = Some(outline.nodes[i].id.clone());
        let n = &outline.nodes[outline.source(i)];
        let text = n.text.clone();
        let note = n.note.clone();
        if let Some(input) = &self.outliner.input {
            input.update(cx, |s, cx| s.set_value(text, window, cx));
        }
        if let Some(input) = &self.outliner.note {
            input.update(cx, |s, cx| s.set_value(note, window, cx));
        }
    }
    fn outline_select(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        self.outliner.multiple.clear();
        self.outliner.selected = Some(id);
        self.outliner.last_typing = None;
        self.outline_sync_inputs(window, cx);
        if let Some(input) = &self.outliner.input {
            input.update(cx, |s, cx| s.focus(window, cx));
        }
        cx.notify();
    }
    fn outline_edit(&mut self, note: bool, text: String, cx: &mut Context<Self>) {
        let Some(mut outline) = self.state.doc().outline.clone() else {
            return;
        };
        let Some(i) = self
            .outliner
            .selected
            .as_deref()
            .and_then(|id| outline.index(id))
        else {
            return;
        };
        let i = outline.source(i);
        if note {
            outline.nodes[i].note = text;
        } else {
            outline.nodes[i].text = text;
        }
        self.outline_commit(outline, true, cx);
    }
    fn outline_action(
        &mut self,
        action: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(mut outline) = self.state.doc().outline.clone() else {
            return;
        };
        let Some(i) = self
            .outliner
            .selected
            .as_deref()
            .and_then(|id| outline.index(id))
        else {
            return;
        };
        if self.outliner.multiple.len() > 1 && matches!(action, "delete" | "task" | "fold" | "star")
        {
            let ids = self.outliner.multiple.clone();
            let indices: Vec<_> = outline
                .nodes
                .iter()
                .enumerate()
                .filter(|(_, n)| ids.contains(&n.id))
                .map(|(i, _)| i)
                .collect();
            for i in indices.into_iter().rev() {
                match action {
                    "delete" => {
                        if i < outline.nodes.len() && ids.contains(&outline.nodes[i].id) {
                            outline.delete(i);
                        }
                    }
                    "task" => {
                        let j = outline.source(i);
                        outline.nodes[j].done = Some(outline.nodes[j].done != Some(true));
                    }
                    "fold" => outline.nodes[i].collapsed = !outline.nodes[i].collapsed,
                    "check" => {
                        let source = outline.source(i);
                        outline.nodes[source].done = Some(outline.nodes[source].done != Some(true));
                    }
                    "star" => outline.nodes[i].starred = !outline.nodes[i].starred,
                    _ => {}
                }
            }
            self.outliner.multiple.clear();
            self.outline_commit(outline, false, cx);
            self.outline_sync_inputs(window, cx);
            cx.notify();
            return;
        }
        match action {
            "add" => {
                let id = outline.insert_after(i);
                self.outline_commit(outline, false, cx);
                self.outline_select(id, window, cx);
                return;
            }
            "child" => {
                if outline.nodes[i].mirror.is_some() || outline.nodes[i].depth >= 128 {
                    return;
                }
                let n = Node::new(outline.nodes[i].depth + 1, "");
                let id = n.id.clone();
                outline.nodes[i].collapsed = false;
                outline.nodes.insert(i + 1, n);
                self.outline_commit(outline, false, cx);
                self.outline_select(id, window, cx);
                return;
            }
            "indent" => outline.indent(i, false),
            "outdent" => outline.indent(i, true),
            "up" => outline.move_sibling(i, true),
            "down" => outline.move_sibling(i, false),
            "fold" => outline.nodes[i].collapsed = !outline.nodes[i].collapsed,
            "task" => {
                let source = outline.source(i);
                outline.nodes[source].done = match outline.nodes[source].done {
                    None => Some(false),
                    Some(false) => Some(true),
                    Some(true) => None,
                };
            }
            "star" => outline.nodes[i].starred = !outline.nodes[i].starred,
            "delete" => {
                outline.delete(i);
                self.outliner.selected = outline
                    .nodes
                    .get(i.min(outline.nodes.len() - 1))
                    .map(|n| n.id.clone());
            }
            "zoom" => {
                self.outliner.zoom = Some(outline.nodes[i].id.clone());
                self.outline_sync_inputs(window, cx);
                self.outliner.scroll.scroll_to_item(0, ScrollStrategy::Top);
                cx.notify();
                return;
            }
            "home" => {
                self.outliner.zoom = None;
                cx.notify();
                return;
            }
            "link" | "mirror" => {
                self.outliner.picker = Some(action == "mirror");
                self.outliner.query.clear();
                if let Some(input) = &self.outliner.search {
                    input.update(cx, |s, cx| {
                        s.set_value("", window, cx);
                        s.focus(window, cx);
                    });
                }
                cx.notify();
                return;
            }
            "journal" => {
                let date = chrono::Local::now().format("%Y-%m-%d").to_string();
                let id = if let Some(n) = outline
                    .nodes
                    .iter()
                    .find(|n| n.depth == 0 && n.text == date)
                {
                    n.id.clone()
                } else {
                    let n = Node::new(0, date);
                    let id = n.id.clone();
                    outline.nodes.push(n);
                    self.outline_commit(outline, false, cx);
                    id
                };
                self.outliner.zoom = Some(id.clone());
                self.outline_select(id, window, cx);
                return;
            }
            _ => return,
        }
        self.outline_commit(outline, false, cx);
        self.outline_sync_inputs(window, cx);
        cx.notify();
    }
    pub(super) fn focus_outline_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(input) = &self.outliner.search {
            input.update(cx, |s, cx| s.focus(window, cx));
        }
    }
    fn outline_merge_previous(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mut o) = self.state.doc().outline.clone() else {
            return;
        };
        let Some(i) = self.outliner.selected.as_deref().and_then(|id| o.index(id)) else {
            return;
        };
        if i == 0 || o.nodes[i].mirror.is_some() || o.nodes[i - 1].mirror.is_some() {
            return;
        }
        let previous = i - 1;
        let id = o.nodes[previous].id.clone();
        let text = o.nodes[i].text.clone();
        let note = o.nodes[i].note.clone();
        o.nodes[previous].text.push_str(&text);
        if !note.is_empty() {
            o.nodes[previous].note.push('\n');
            o.nodes[previous].note.push_str(&note);
        }
        let old = o.nodes[i].id.clone();
        for node in &mut o.nodes {
            if node.mirror.as_deref() == Some(&old) {
                node.mirror = Some(id.clone());
            }
            node.text = node.text.replace(&format!("[[{old}"), &format!("[[{id}"));
        }
        let end = o.end(i);
        let adjustment = o.nodes[i].depth.saturating_sub(o.nodes[previous].depth);
        for n in &mut o.nodes[i + 1..end] {
            n.depth = n.depth.saturating_sub(adjustment);
        }
        o.nodes.remove(i);
        self.outline_commit(o, false, cx);
        self.outline_select(id, window, cx);
    }
    fn outline_split(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mut outline) = self.state.doc().outline.clone() else {
            return;
        };
        let Some(i) = self
            .outliner
            .selected
            .as_deref()
            .and_then(|id| outline.index(id))
        else {
            return;
        };
        if outline.nodes[i].mirror.is_some() {
            self.outline_action("add", window, cx);
            return;
        }
        let cursor = self
            .outliner
            .input
            .as_ref()
            .map_or(outline.nodes[i].text.len(), |input| input.read(cx).cursor());
        let text = &mut outline.nodes[i].text;
        let cursor = cursor.min(text.len());
        if !text.is_char_boundary(cursor) {
            return;
        }
        let tail = text.split_off(cursor);
        let id = outline.insert_after(i);
        let next = outline.index(&id).unwrap();
        outline.nodes[next].text = tail;
        self.outline_commit(outline, false, cx);
        self.outline_select(id, window, cx);
        if let Some(input) = &self.outliner.input {
            input.update(cx, |s, cx| s.set_selected_range(0..0, cx));
        }
    }
    fn outline_pick(&mut self, target: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mut outline) = self.state.doc().outline.clone() else {
            return;
        };
        let Some(i) = self
            .outliner
            .selected
            .as_deref()
            .and_then(|id| outline.index(id))
        else {
            return;
        };
        if self.outliner.picker == Some(true) {
            if let Some(id) = outline.mirror_after(i, &target) {
                self.outliner.selected = Some(id);
            }
        } else if let Some(j) = outline.index(&target) {
            let label = outline.nodes[outline.source(j)]
                .text
                .replace(['|', ']', '\n'], " ");
            let source = outline.source(i);
            outline.nodes[source]
                .text
                .push_str(&format!(" [[{target}|{label}]]"));
        }
        self.outliner.picker = None;
        self.outliner.query.clear();
        if let Some(input) = &self.outliner.search {
            input.update(cx, |s, cx| s.set_value("", window, cx));
        }
        self.outline_commit(outline, false, cx);
        self.outline_sync_inputs(window, cx);
        cx.notify();
    }
    fn outline_import(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("导入 Markdown / OPML / 文本".into()),
        });
        cx.spawn(async move |this, app| {
            if let Ok(Ok(Some(paths))) = rx.await {
                if let Some(path) = paths.first() {
                    let result = std::fs::metadata(path)
                        .and_then(|m| {
                            if m.len() > 32 * 1024 * 1024 {
                                Err(std::io::Error::other("Import exceeds 32 MiB"))
                            } else {
                                std::fs::read_to_string(path)
                            }
                        })
                        .and_then(|text| {
                            if path
                                .extension()
                                .is_some_and(|s| s.eq_ignore_ascii_case("opml"))
                            {
                                Outline::import_opml(&text)
                            } else {
                                let o = Outline::import_markdown(&text);
                                o.validate()?;
                                Ok(o)
                            }
                        });
                    let _ = this.update(app, |this, cx| {
                        match result {
                            Ok(outline) => {
                                this.find.open = false;
                                this.state.new_outline("导入的大纲.md", outline);
                                this.on_document_swapped(None, cx);
                            }
                            Err(e) => this.error_banner = Some(e.to_string()),
                        };
                        cx.notify();
                    });
                }
            }
        })
        .detach();
    }
    pub(super) fn outline_save_as(&mut self, cx: &mut Context<Self>) {
        let Some(key) = self.state.active.clone() else {
            return;
        };
        let dir = self
            .state
            .doc()
            .path
            .as_deref()
            .and_then(|p| p.parent())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        let rx = cx.prompt_for_new_path(&dir, Some("大纲副本.md"));
        cx.spawn(async move |this, app| {
            if let Ok(Ok(Some(path))) = rx.await {
                let _ = this.update(app, |this, cx| {
                    match this.state.save_doc_as(&key, path) {
                        Ok(()) => this.on_document_swapped(None, cx),
                        Err(e) => this.error_banner = Some(format!("另存为失败：{e}")),
                    };
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn outline_export(&mut self, opml: bool, cx: &mut Context<Self>) {
        let Some(outline) = self.state.doc().outline.clone() else {
            return;
        };
        // Plain exports are portable copies; they never replace the live file pair.
        let text = if opml {
            outline.opml()
        } else {
            outline
                .markdown()
                .replacen(&format!("{}\n\n", zmark_core::outliner::MARKER), "", 1)
        };
        let dir = self
            .state
            .doc()
            .path
            .as_deref()
            .and_then(|p| p.parent())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        let rx = cx.prompt_for_new_path(
            &dir,
            Some(if opml {
                "大纲导出.opml"
            } else {
                "大纲导出.md"
            }),
        );
        let source = self.state.doc().path.clone();
        cx.spawn(async move |this, app| {
            if let Ok(Ok(Some(path))) = rx.await {
                let result = if source.as_ref().is_some_and(|s| {
                    s == &path
                        || s.canonicalize()
                            .ok()
                            .zip(path.canonicalize().ok())
                            .is_some_and(|(a, b)| a == b)
                }) {
                    Err(std::io::Error::other("请选择导出副本路径"))
                } else {
                    use std::io::Write;
                    std::fs::OpenOptions::new()
                        .write(true)
                        .create_new(true)
                        .open(&path)
                        .and_then(|mut f| {
                            f.write_all(text.as_bytes())?;
                            f.sync_all()
                        })
                };
                let _ = this.update(app, |this, cx| {
                    match result {
                        Ok(()) => {
                            this.export_notice = Some((
                                path.file_name()
                                    .unwrap_or_default()
                                    .to_string_lossy()
                                    .into_owned(),
                                path,
                            ))
                        }
                        Err(e) => this.error_banner = Some(format!("导出失败：{e}")),
                    };
                    cx.notify();
                });
            }
        })
        .detach();
    }
    fn outline_button(
        &self,
        id: &'static str,
        label: &'static str,
        action: &'static str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = &self.state.theme;
        div()
            .id(id)
            .px_2()
            .py_1()
            .rounded_md()
            .cursor_pointer()
            .text_size(px(12.))
            .text_color(theme.text_muted)
            .hover(|s| s.bg(theme.hover_bg()).text_color(theme.text_primary))
            .on_click(
                cx.listener(move |this, _, window, cx| this.outline_action(action, window, cx)),
            )
            .child(label)
            .into_any_element()
    }
    pub(super) fn render_outliner(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if self.outliner.document != self.state.active || self.outliner.input.is_none() {
            let old = std::mem::take(&mut self.outliner);
            if let Some(key) = old.document.clone() {
                // Save As / rename changes the path key, while this outline keeps its identity.
                if !self.state.open_docs.iter().any(|d| d.key == key)
                    && old.selected.as_deref().is_some_and(|id| {
                        self.state
                            .doc()
                            .outline
                            .as_ref()
                            .is_some_and(|o| o.index(id).is_some())
                    })
                {
                    self.outliner = old;
                    self.outliner.document = self.state.active.clone();
                } else {
                    self.outline_sessions.insert(key, old);
                }
            }
            if self.outliner.document.is_none() {
                self.outliner = self
                    .state
                    .active
                    .as_ref()
                    .and_then(|key| self.outline_sessions.remove(key))
                    .unwrap_or_else(|| OutlinerView {
                        document: self.state.active.clone(),
                        ..Default::default()
                    });
            }
            self.outline_sessions
                .retain(|key, _| self.state.open_docs.iter().any(|d| &d.key == key));
            let input = cx.new(|cx| InputState::new(window, cx).placeholder("写下一个想法…"));
            cx.subscribe_in(
                &input,
                window,
                |this, input, event, window, cx| match event {
                    InputEvent::Change => {
                        this.outline_edit(false, input.read(cx).value().to_string(), cx)
                    }
                    InputEvent::PressEnter { secondary, shift } => {
                        if *secondary {
                            this.outline_action("task", window, cx);
                        } else if *shift {
                            if let Some(note) = &this.outliner.note {
                                note.update(cx, |s, cx| s.focus(window, cx));
                            }
                        } else {
                            this.outline_split(window, cx);
                        }
                    }
                    _ => {}
                },
            )
            .detach();
            let note =
                cx.new(|cx| TextareaState::new(window, cx).placeholder("为这个节点添加备注…"));
            cx.subscribe_in(&note, window, |this, input, event, _, cx| {
                if matches!(event, InputEvent::Change) {
                    this.outline_edit(true, input.read(cx).value().to_string(), cx);
                }
            })
            .detach();
            let search = cx.new(|cx| {
                InputState::new(window, cx).placeholder("搜索节点 · #标签 · @人 · is:todo")
            });
            cx.subscribe_in(&search, window, |this, input, event, _, cx| {
                if matches!(event, InputEvent::Change) {
                    this.outliner.query = input.read(cx).value().to_string();
                    cx.notify();
                }
            })
            .detach();
            self.outliner.input = Some(input);
            self.outliner.note = Some(note);
            search.update(cx, |s, cx| {
                s.set_value(self.outliner.query.clone(), window, cx)
            });
            self.outliner.search = Some(search);
            self.outline_sync_inputs(window, cx);
            self.outliner.revision = self.state.editor.revision;
        }
        let outline = self.state.doc().outline.clone().unwrap();
        if self
            .outliner
            .zoom
            .as_deref()
            .is_some_and(|id| outline.index(id).is_none())
        {
            self.outliner.zoom = None;
        }
        if self
            .outliner
            .selected
            .as_deref()
            .is_some_and(|id| outline.index(id).is_none())
        {
            self.outline_sync_inputs(window, cx);
        }
        if self.outliner.revision != self.state.editor.revision {
            self.outliner.undo.clear();
            self.outliner.redo.clear();
            self.outliner.last_typing = None;
            self.outline_sync_inputs(window, cx);
            self.outliner.revision = self.state.editor.revision;
        }
        let theme = self.state.theme.clone();
        let zoom = self
            .outliner
            .zoom
            .as_deref()
            .and_then(|id| outline.index(id));
        let picker = self.outliner.picker.is_some();
        let searching = !self.outliner.query.is_empty();
        let range = if picker || searching {
            0..outline.nodes.len()
        } else {
            zoom.map_or(0, |i| i)..zoom.map_or(outline.nodes.len(), |i| outline.end(i))
        };
        let mut visible = Vec::new();
        let mut skip = 0;
        for i in range {
            if searching || picker {
                if outline.matches(i, &self.outliner.query) {
                    visible.push(i);
                }
            } else if i >= skip {
                visible.push(i);
                if outline.nodes[i].collapsed && Some(i) != zoom {
                    skip = outline.end(i);
                }
            }
        }
        self.outliner.visible = visible.clone();
        let visible = Arc::new(visible);
        let model = Arc::new(outline);
        let model_rows = model.clone();
        let row_indices = visible.clone();
        let base_depth = zoom.map_or(0, |i| model.nodes[i].depth);
        let list = uniform_list(
            "outline_rows",
            visible.len(),
            cx.processor(move |this, range: std::ops::Range<usize>, _window, cx| {
                range
                    .map(|row| {
                        let i = row_indices[row];
                        let n = &model_rows.nodes[i];
                        let value = &model_rows.nodes[model_rows.source(i)];
                        let id = n.id.clone();
                        let edit_id = id.clone();
                        let zoom_id = id.clone();
                        let fold_id = id.clone();
                        let drop_id = id.clone();
                        let check_id = id.clone();
                        let selected = this.outliner.selected.as_deref() == Some(id.as_str());
                        let marked = selected || this.outliner.multiple.contains(&id);
                        let theme = &this.state.theme;
                        let depth = if picker || searching {
                            n.depth.min(4)
                        } else {
                            n.depth.saturating_sub(base_depth).min(20)
                        };
                        div()
                            .id(SharedString::from(format!("outline-{id}")))
                            .h(px(38.))
                            .pl(px(12. + depth as f32 * 22.))
                            .pr_3()
                            .flex()
                            .items_center()
                            .gap_1()
                            .rounded_md()
                            .when(marked && !picker, |s| s.bg(theme.control_selection_bg()))
                            .hover(|s| s.bg(theme.hover_bg()))
                            .on_drag(
                                DraggedNode {
                                    id: id.clone(),
                                    document: this.state.active.clone().unwrap(),
                                    label: value.text.chars().take(45).collect(),
                                    bg: theme.surface,
                                    text: theme.text_primary,
                                },
                                |d, _, _, cx| cx.new(|_| d.clone()),
                            )
                            .on_drop(cx.listener(move |this, drag: &DraggedNode, window, cx| {
                                if this.state.active.as_ref() != Some(&drag.document) {
                                    return;
                                }
                                let Some(mut o) = this.state.doc().outline.clone() else {
                                    return;
                                };
                                let (Some(from), Some(to)) = (o.index(&drag.id), o.index(&drop_id))
                                else {
                                    return;
                                };
                                let end = o.end(from);
                                if (from..end).contains(&to) {
                                    return;
                                }
                                let depth =
                                    o.nodes[to].depth as isize - o.nodes[from].depth as isize;
                                if o.nodes[from..end]
                                    .iter()
                                    .any(|n| n.depth as isize + depth > 128)
                                {
                                    return;
                                }
                                let dest = o.end(to);
                                let mut branch: Vec<_> = o.nodes.drain(from..end).collect();
                                for n in &mut branch {
                                    n.depth = (n.depth as isize + depth) as usize;
                                }
                                let dest = if dest > end {
                                    dest - (end - from)
                                } else {
                                    dest
                                };
                                o.nodes.splice(dest..dest, branch);
                                this.outline_commit(o, false, cx);
                                this.outline_sync_inputs(window, cx);
                            }))
                            .child(
                                div()
                                    .id(SharedString::from(format!("fold-{id}")))
                                    .w(px(18.))
                                    .cursor_pointer()
                                    .text_color(theme.text_muted)
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        cx.stop_propagation();
                                        this.outliner.selected = Some(fold_id.clone());
                                        this.outline_action("fold", window, cx);
                                    }))
                                    .child(if model_rows.end(i) > i + 1 {
                                        if n.collapsed {
                                            "▸"
                                        } else {
                                            "▾"
                                        }
                                    } else {
                                        ""
                                    }),
                            )
                            .child(
                                div()
                                    .id(SharedString::from(format!("bullet-{id}")))
                                    .w(px(20.))
                                    .cursor_pointer()
                                    .text_color(theme.accent)
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        cx.stop_propagation();
                                        this.outliner.selected = Some(zoom_id.clone());
                                        this.outline_action("zoom", window, cx);
                                    }))
                                    .child(if n.mirror.is_some() {
                                        "◇"
                                    } else if n.starred {
                                        "★"
                                    } else {
                                        "•"
                                    }),
                            )
                            .when_some(value.done, |el, done| {
                                el.child(
                                    div()
                                        .id(SharedString::from(format!("check-{id}")))
                                        .w(px(20.))
                                        .cursor_pointer()
                                        .text_color(theme.accent)
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            cx.stop_propagation();
                                            this.outliner.selected = Some(check_id.clone());
                                            this.outline_action("check", window, cx);
                                        }))
                                        .child(if done { "☑" } else { "☐" }),
                                )
                            })
                            .child(if selected && !picker && this.outliner.multiple.len() < 2 {
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(crate::views::drawer::render_input(
                                        this.outliner.input.as_ref().unwrap(),
                                        false,
                                    ))
                                    .into_any_element()
                            } else {
                                div()
                                    .id(SharedString::from(format!("text-{id}")))
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .cursor_text()
                                    .text_size(px(14.))
                                    .text_color(if value.done == Some(true) {
                                        theme.text_muted
                                    } else {
                                        theme.text_primary
                                    })
                                    .on_click(cx.listener(
                                        move |this, event: &ClickEvent, window, cx| {
                                            if picker {
                                                this.outline_pick(edit_id.clone(), window, cx);
                                            } else if event.modifiers().shift {
                                                if let Some(o) = &this.state.doc().outline {
                                                    if let (Some(a), Some(b)) = (
                                                        this.outliner
                                                            .selected
                                                            .as_deref()
                                                            .and_then(|id| o.index(id)),
                                                        o.index(&edit_id),
                                                    ) {
                                                        this.outliner.multiple = o.nodes
                                                            [a.min(b)..=a.max(b)]
                                                            .iter()
                                                            .map(|n| n.id.clone())
                                                            .collect();
                                                    }
                                                }
                                                cx.notify();
                                            } else {
                                                this.outline_select(edit_id.clone(), window, cx);
                                            }
                                        },
                                    ))
                                    .child(outline_text(&value.text, None, theme))
                                    .into_any_element()
                            })
                            .into_any_element()
                    })
                    .collect()
            }),
        )
        .track_scroll(&self.outliner.scroll)
        .size_full();
        let mut breadcrumbs = div()
            .flex()
            .items_center()
            .gap_1()
            .child(self.outline_button("outline_home", "全部节点", "home", cx));
        if let Some(i) = zoom {
            let mut chain = vec![i];
            let mut depth = model.nodes[i].depth;
            for j in (0..i).rev() {
                if model.nodes[j].depth < depth {
                    chain.push(j);
                    depth = model.nodes[j].depth;
                }
            }
            for j in chain.into_iter().rev() {
                let id = model.nodes[j].id.clone();
                breadcrumbs = breadcrumbs
                    .child(div().text_color(theme.text_muted).child("/"))
                    .child(
                        div()
                            .id(SharedString::from(format!("crumb-{id}")))
                            .max_w(px(160.))
                            .truncate()
                            .cursor_pointer()
                            .text_size(px(12.))
                            .child(model.nodes[j].text.clone())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.outliner.zoom = Some(id.clone());
                                cx.notify();
                            })),
                    );
            }
        }
        let mut details = div()
            .flex()
            .flex_col()
            .gap_2()
            .px_5()
            .py_3()
            .border_t_1()
            .border_color(theme.border)
            .flex_shrink_0();
        if let Some(i) = self
            .outliner
            .selected
            .as_deref()
            .and_then(|id| model.index(id))
        {
            let n = &model.nodes[model.source(i)];
            details = details
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(theme.text_muted)
                        .child("节点备注 · 支持 Markdown"),
                )
                .child(
                    Textarea::new(self.outliner.note.as_ref().unwrap())
                        .h(px(64.))
                        .appearance(false),
                );
            let mut links = div().flex().flex_wrap().gap_2();
            for (j, node) in model.nodes.iter().enumerate().filter(|(_, node)| {
                n.text.contains(&format!("[[{}", node.id))
                    || n.text.contains(&format!("(#{})", node.id))
            }) {
                let id = node.id.clone();
                links = links.child(
                    div()
                        .id(SharedString::from(format!("out-{id}")))
                        .cursor_pointer()
                        .text_size(px(12.))
                        .text_color(theme.accent)
                        .child(format!("↗ {}", model.nodes[model.source(j)].text))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.outliner.zoom = Some(id.clone());
                            this.outline_select(id.clone(), window, cx);
                        })),
                );
            }
            for j in model.backlinks(&model.nodes[i].id) {
                let id = model.nodes[j].id.clone();
                links = links.child(
                    div()
                        .id(SharedString::from(format!("back-{id}")))
                        .cursor_pointer()
                        .text_size(px(12.))
                        .text_color(theme.text_muted)
                        .child(format!("↙ {}", model.nodes[j].text))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.outliner.zoom = Some(id.clone());
                            this.outline_select(id.clone(), window, cx);
                        })),
                );
            }
            details = details.child(links);
        }
        let mut toolbar = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_1()
            .px_3()
            .py_1()
            .border_b_1()
            .border_color(theme.border);
        for (id, label, action) in [
            ("oa", "＋ 节点", "add"),
            ("oc", "子节点", "child"),
            ("oi", "缩进", "indent"),
            ("oo", "反缩进", "outdent"),
            ("ou", "上移", "up"),
            ("od", "下移", "down"),
            ("ot", "任务", "task"),
            ("os", "收藏", "star"),
            ("ol", "链接", "link"),
            ("om", "镜像", "mirror"),
            ("oj", "今日日记", "journal"),
            ("ox", "删除", "delete"),
        ] {
            toolbar = toolbar.child(self.outline_button(id, label, action, cx));
        }
        toolbar = toolbar
            .child(
                div()
                    .id("outline_save_as")
                    .px_2()
                    .cursor_pointer()
                    .text_xs()
                    .child("另存为")
                    .on_click(cx.listener(|this, _, _, cx| this.outline_save_as(cx))),
            )
            .child(
                div()
                    .id("outline_undo")
                    .px_2()
                    .cursor_pointer()
                    .text_xs()
                    .child("撤销")
                    .on_click(cx.listener(|this, _, w, cx| this.outline_history(false, w, cx))),
            )
            .child(
                div()
                    .id("outline_redo")
                    .px_2()
                    .cursor_pointer()
                    .text_xs()
                    .child("重做")
                    .on_click(cx.listener(|this, _, w, cx| this.outline_history(true, w, cx))),
            )
            .child(
                div()
                    .id("outline_import")
                    .px_2()
                    .cursor_pointer()
                    .text_xs()
                    .child("导入")
                    .on_click(cx.listener(|this, _, _, cx| this.outline_import(cx))),
            )
            .child(
                div()
                    .id("outline_export_md")
                    .px_2()
                    .cursor_pointer()
                    .text_xs()
                    .child("导出 MD")
                    .on_click(cx.listener(|this, _, _, cx| this.outline_export(false, cx))),
            )
            .child(
                div()
                    .id("outline_export_opml")
                    .px_2()
                    .cursor_pointer()
                    .text_xs()
                    .child("导出 OPML")
                    .on_click(cx.listener(|this, _, _, cx| this.outline_export(true, cx))),
            );
        div().id("outliner_canvas").size_full().min_h_0().flex().flex_col().bg(theme.bg).text_color(theme.text_primary)
            .capture_key_down(cx.listener(|this,event:&KeyDownEvent,window,cx| {
                let m=event.keystroke.modifiers; let key=event.keystroke.key.as_str();
                let editing=this.outliner.input.as_ref().is_some_and(|i|i.read(cx).focus_handle(cx).is_focused(window));
                if editing && this.outliner.input.clone().is_some_and(|input|input.update(cx,|state,cx|state.marked_text_range(window,cx).is_some())) {return;}
                let action=if m.secondary(cx) && m.shift {match key {"up"=>Some("up"),"down"=>Some("down"),_=>None}}
                    else if editing && key=="tab" && !m.control && !m.platform && !m.alt {Some(if m.shift {"outdent"} else {"indent"})} else {None};
                if let Some(action)=action {this.outline_action(action,window,cx);cx.stop_propagation();window.prevent_default();}
                else if m.secondary(cx) && key=="z" {this.outline_history(m.shift,window,cx);cx.stop_propagation();window.prevent_default();}
                else if editing && key=="backspace" && !m.secondary(cx) && this.outliner.input.as_ref().is_some_and(|i|i.read(cx).cursor()==0 && i.read(cx).selected_range().is_empty()) {this.outline_merge_previous(window,cx);cx.stop_propagation();window.prevent_default();}
                else if editing && !m.secondary(cx) && matches!(key,"up"|"down") {
                    if let Some(o)=&this.state.doc().outline {if let Some(i)=this.outliner.selected.as_deref().and_then(|id|o.index(id)) {let row=this.outliner.visible.iter().position(|v|*v==i).unwrap_or(0);let row=if key=="up"{row.saturating_sub(1)}else{(row+1).min(this.outliner.visible.len().saturating_sub(1))};if let Some(next)=this.outliner.visible.get(row) {let id=o.nodes[*next].id.clone();this.outline_select(id,window,cx);this.outliner.scroll.scroll_to_item(row,ScrollStrategy::Top);}}}cx.stop_propagation();window.prevent_default();
                }
                else if key=="escape" {this.outliner.picker=None;this.outliner.query.clear();if let Some(input)=&this.outliner.search {input.update(cx,|s,cx|s.set_value("",window,cx));}cx.notify();}
            }))
            .child(toolbar)
            .child(div().flex().items_center().justify_between().px_4().py_2().gap_3().child(breadcrumbs).child(div().w(px(280.)).child(crate::views::drawer::render_input(self.outliner.search.as_ref().unwrap(),false))))
            .when(picker,|s|s.child(div().px_5().py_2().text_size(px(12.)).text_color(theme.accent).child(if self.outliner.picker==Some(true){"选择镜像来源 · 修改任一位置，内容同步更新 · Esc 取消"}else{"选择链接目标 · Esc 取消"})))
            .child(div().flex_1().min_h_0().child(list))
            .child(details)
            .child(div().px_5().py_1().text_size(px(10.)).text_color(theme.text_muted).child(format!("{} 个节点 · Enter 新建 · Tab 缩进 · 拖动排序 · 点击圆点聚焦 · ⌘S 保存 Markdown 与元数据",model.nodes.len())))
            .into_any_element()
    }
}

/// Keep a note and its metadata together in one recoverable Trash folder.
pub(super) fn trash_file_pair(path: &Path) -> std::io::Result<()> {
    let sidecar = zmark_core::outliner::sidecar_path(path);
    if !path.is_file() || !sidecar.exists() {
        return crate::platform::move_file_to_trash(path);
    }
    let parent = path.parent().unwrap_or(Path::new("."));
    let staging = tempfile::Builder::new()
        .prefix(".zmark-deleted-outline-")
        .tempdir_in(parent)?
        .keep();
    let body = staging.join(path.file_name().unwrap());
    let meta = staging.join(sidecar.file_name().unwrap());
    let result = (|| {
        zmark_core::file_ops::rename_noreplace(path, &body)?;
        zmark_core::file_ops::rename_noreplace(&sidecar, &meta)?;
        crate::platform::move_file_to_trash(&staging)
    })();
    if let Err(error) = result {
        let rollback = (|| {
            if body.exists() {
                zmark_core::file_ops::rename_noreplace(&body, path)?;
            }
            if meta.exists() {
                zmark_core::file_ops::rename_noreplace(&meta, &sidecar)?;
            }
            std::fs::remove_dir(&staging)
        })();
        return match rollback {
            Ok(()) => Err(error),
            Err(rollback) => Err(std::io::Error::other(format!(
                "{error}; restore failed: {rollback}; retained files: {}",
                staging.display()
            ))),
        };
    }
    Ok(())
}

fn outline_text(text: &str, done: Option<bool>, theme: &crate::theme::ThemeColors) -> StyledText {
    let mut source = text.to_owned();
    // Wiki-link labels remain readable in the canvas; editing exposes their identity.
    while let Some(start) = source.find("[[") {
        let Some(end) = source[start + 2..].find("]]").map(|n| n + start + 2) else {
            break;
        };
        let inside = &source[start + 2..end];
        let label = inside
            .split_once('|')
            .map_or(inside, |(_, label)| label)
            .to_owned();
        source.replace_range(start..end + 2, &label);
    }
    let lines = zmark_core::live::project(&source);
    let mut display = match done {
        Some(true) => "☑ ",
        Some(false) => "☐ ",
        None => "",
    }
    .to_owned();
    let mut highlights = Vec::new();
    if let Some(line) = lines.first() {
        for glyph in &line.glyphs {
            let start = display.len();
            display.push_str(&glyph.text);
            highlights.push((
                start..display.len(),
                HighlightStyle {
                    font_weight: (glyph.style.bold
                        || matches!(line.kind, zmark_core::live::LineKind::Heading(_)))
                    .then_some(FontWeight::SEMIBOLD),
                    font_style: glyph.style.italic.then_some(FontStyle::Italic),
                    color: glyph.style.link.as_ref().map(|_| theme.accent),
                    background_color: glyph.style.code.then_some(theme.code_bg),
                    ..Default::default()
                },
            ));
        }
    }
    if display.is_empty() {
        display.push_str("空节点");
    }
    StyledText::new(display).with_highlights(highlights)
}
