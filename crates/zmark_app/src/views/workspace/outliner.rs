//! The outline canvas uses the workspace palette, native text inputs and file lifecycle.
use super::*;
use gpui_component::input::{InputEvent, InputState, Textarea, TextareaState};
use gpui_component::{
    button::{Button, ButtonVariants},
    menu::{ContextMenuExt, DropdownMenu, PopupMenu, PopupMenuItem},
    Sizable,
};
use zmark_core::outliner::{Node, Outline};

#[derive(Default)]
pub(super) struct OutlinerView {
    document: Option<crate::state::DocKey>,
    selected: Option<String>,
    editing: bool,
    input_node: Option<String>,
    details_open: bool,
    zoom: Option<String>,
    input: Option<Entity<InputState>>,
    note: Option<Entity<TextareaState>>,
    picker_input: Option<Entity<InputState>>,
    picker_query: String,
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
        directory: Option<&std::path::Path>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let strings = self.state.strings;
        if let Some(directory) = directory {
            if let Err(error) = self.state.create_outline_in_dir(directory) {
                self.error_banner = Some(format!(
                    "{}: {}",
                    strings.ui_failed_to_create_new_outline_note, error
                ));
                cx.notify();
                return;
            }
        } else {
            self.state.new_outline("大纲笔记.md", Outline::new());
        }
        self.find.open = false;
        self.state.clear_search();
        if let Some(input) = &self.search_input {
            input.update(cx, |input, cx| input.set_value("", window, cx));
        }
        // Clearing a search restores the previous folder expansion state.
        if let Some(path) = self.state.doc().path.clone() {
            self.restore_sidebar_path(&path, cx);
            self.state.expand_to_file(&path);
        }
        self.state.set_drawer_tab(crate::state::DrawerTab::Files);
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
        self.outliner.input_node = self.outliner.selected.clone();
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
        if let Some(node) = self
            .state
            .doc()
            .outline
            .as_ref()
            .and_then(|outline| outline.index(&id))
        {
            self.find.select_outline_result(node);
        }
        self.outliner.multiple.clear();
        self.outliner.editing = true;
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
            .input_node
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
                if self.outliner.zoom.as_deref() == Some(outline.nodes[i].id.as_str()) {
                    self.outliner.zoom = (0..i)
                        .rev()
                        .find(|&j| outline.nodes[j].depth < outline.nodes[i].depth)
                        .map(|j| outline.nodes[j].id.clone());
                }
                self.close_find(window, cx);
                self.close_outline_picker(window, cx);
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
            "check" => {
                let source = outline.source(i);
                outline.nodes[source].done = Some(outline.nodes[source].done != Some(true));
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
                let id = outline.nodes[i].id.clone();
                self.outline_zoom(Some(id), window, cx);
                return;
            }
            "home" => {
                self.outline_zoom(None, window, cx);
                return;
            }
            "link" | "mirror" => {
                self.close_find(window, cx);
                self.outliner.picker = Some(action == "mirror");
                self.outliner.picker_query.clear();
                if let Some(input) = &self.outliner.picker_input {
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
    pub(super) fn jump_outline_find(
        &mut self,
        node: usize,
        row: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(outline) = self.state.doc().outline.as_ref() else {
            return;
        };
        let Some(found) = outline.nodes.get(node) else {
            return;
        };
        self.outliner.selected = Some(found.id.clone());
        self.outliner.editing = false;
        self.outliner.multiple.clear();
        self.outliner.details_open = !outline.nodes[outline.source(node)].note.is_empty();
        self.outline_sync_inputs(window, cx);
        if !self
            .find
            .input
            .as_ref()
            .is_some_and(|input| input.read(cx).focus_handle(cx).is_focused(window))
        {
            window.focus(&self.focus_handle, cx);
        }
        self.outliner
            .scroll
            .scroll_to_item(row, ScrollStrategy::Center);
        cx.notify();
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
        if self.outliner.zoom.as_deref() == Some(outline.nodes[i].id.as_str()) {
            self.outliner.zoom = (0..i)
                .rev()
                .find(|&j| outline.nodes[j].depth < outline.nodes[i].depth)
                .map(|j| outline.nodes[j].id.clone());
        }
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
        self.outliner.picker_query.clear();
        if let Some(input) = &self.outliner.picker_input {
            input.update(cx, |s, cx| s.set_value("", window, cx));
        }
        self.outline_commit(outline, false, cx);
        self.outline_sync_inputs(window, cx);
        cx.notify();
    }
    fn outline_import(&mut self, cx: &mut Context<Self>) {
        let strings = self.state.strings;
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(strings.ui_import_markdown_opml_text.into()),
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
        let strings = self.state.strings;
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
                        Err(e) => {
                            this.error_banner =
                                Some(format!("{}: {}", strings.ui_save_as_failed, e))
                        }
                    };
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn outline_export(&mut self, opml: bool, cx: &mut Context<Self>) {
        let strings = self.state.strings;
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
                    Err(std::io::Error::other(
                        strings.ui_please_select_the_export_copy_path,
                    ))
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
                        Err(e) => {
                            this.error_banner = Some(format!("{}: {}", strings.ui_export_failed, e))
                        }
                    };
                    cx.notify();
                });
            }
        })
        .detach();
    }
    fn outline_toggle_fold(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mut outline) = self.state.doc().outline.clone() else {
            return;
        };
        let Some(i) = outline.index(id) else {
            return;
        };
        let end = outline.end(i);
        if end == i + 1 {
            return;
        }
        outline.nodes[i].collapsed = !outline.nodes[i].collapsed;
        let hides_editor = outline.nodes[i].collapsed
            && self
                .outliner
                .selected
                .as_deref()
                .and_then(|id| outline.index(id))
                .is_some_and(|selected| selected > i && selected < end);
        self.outline_commit(outline, false, cx);
        if hides_editor {
            self.outliner.selected = Some(id.to_owned());
            self.outliner.editing = false;
            self.outliner.multiple.clear();
            self.outline_sync_inputs(window, cx);
            window.focus(&self.focus_handle, cx);
        }
        cx.notify();
    }

    fn outline_zoom(&mut self, id: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.outliner.zoom = id.clone();
        self.outliner.editing = false;
        self.outliner.details_open = false;
        self.outliner.multiple.clear();
        if let Some(id) = id {
            self.outliner.selected = Some(id.clone());
            if let Some(mut outline) = self.state.doc().outline.clone() {
                if let Some(i) = outline.index(&id) {
                    if outline.nodes[i].collapsed {
                        outline.nodes[i].collapsed = false;
                        self.outline_commit(outline, false, cx);
                    }
                }
            }
        }
        self.outline_sync_inputs(window, cx);
        window.focus(&self.focus_handle, cx);
        self.outliner.scroll.scroll_to_item(0, ScrollStrategy::Top);
        cx.notify();
    }

    fn outline_menu_action(
        &mut self,
        action: &'static str,
        node: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if action == "fold" && self.outliner.multiple.len() < 2 {
            if let Some(id) = node {
                self.outline_toggle_fold(id, window, cx);
                return;
            }
        }
        let same_node = node.is_none_or(|id| self.outliner.selected.as_deref() == Some(id));
        if let Some(id) = node {
            if self
                .state
                .doc()
                .outline
                .as_ref()
                .is_none_or(|o| o.index(id).is_none())
            {
                return;
            }
            if !self.outliner.multiple.contains(id) {
                self.outliner.multiple.clear();
            }
            self.outliner.selected = Some(id.to_owned());
            self.outliner.editing = false;
            self.outline_sync_inputs(window, cx);
        }
        match action {
            "search" => self.open_find(window, cx),
            "note" => {
                self.outliner.details_open = !same_node || !self.outliner.details_open;
                if self.outliner.details_open {
                    if let Some(note) = &self.outliner.note {
                        note.update(cx, |s, cx| s.focus(window, cx));
                    }
                }
            }
            "import" => self.outline_import(cx),
            "export_md" => self.outline_export(false, cx),
            "export_opml" => self.outline_export(true, cx),
            "save_as" => self.outline_save_as(cx),
            "undo" => self.outline_history(false, window, cx),
            "redo" => self.outline_history(true, window, cx),
            _ => self.outline_action(action, window, cx),
        }
        cx.notify();
    }

    fn outline_menu(
        view: WeakEntity<Self>,
        mut menu: PopupMenu,
        strings: &'static zmark_core::i18n::I18nStrings,
        node: Option<String>,
    ) -> PopupMenu {
        let items: &[(&str, &str)] = if node.is_some() {
            &[
                (strings.ui_create_a_new_peer_node, "add"),
                (strings.ui_add_child_node, "child"),
                (strings.ui_expand_collapse, "fold"),
                (strings.ui_focus_node, "zoom"),
                ("", ""),
                (strings.ui_edit_notes_and_links, "note"),
                (strings.ui_task_status, "task"),
                (strings.ui_favorites_unfavorites, "star"),
                (strings.ui_link_to_node, "link"),
                (strings.outline_create_mirror, "mirror"),
                ("", ""),
                (strings.ui_indent, "indent"),
                (strings.outline_outdent, "outdent"),
                (strings.ui_move_up, "up"),
                (strings.ui_move_down, "down"),
                (strings.ui_delete_node, "delete"),
            ]
        } else {
            &[
                (strings.ui_create_new_node, "add"),
                (strings.ui_today_s_diary, "journal"),
                (strings.ui_search_for_nodes, "search"),
                (strings.ui_notes_and_links, "note"),
                ("", ""),
                (strings.outline_undo, "undo"),
                (strings.ui_redo, "redo"),
                ("", ""),
                (strings.ui_import_markdown_opml, "import"),
                (strings.ui_export_markdown, "export_md"),
                (strings.ui_export_opml, "export_opml"),
                (strings.ui_save_as, "save_as"),
            ]
        };
        for &(label, action) in items {
            if label.is_empty() {
                menu = menu.separator();
                continue;
            }
            let view = view.clone();
            let node = node.clone();
            menu = menu.item(PopupMenuItem::new(label).on_click(move |_, window, cx| {
                let _ = view.update(cx, |this, cx| {
                    this.outline_menu_action(action, node.as_deref(), window, cx)
                });
            }));
        }
        menu
    }

    pub(super) fn render_outliner(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let strings = self.state.strings;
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
            let input = cx.new(|cx| InputState::new(window, cx));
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
                            this.outliner.details_open = true;
                            cx.notify();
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
            let note = cx.new(|cx| {
                TextareaState::new(window, cx).placeholder(strings.ui_add_a_note_to_this_node)
            });
            cx.subscribe_in(&note, window, |this, input, event, _, cx| {
                if matches!(event, InputEvent::Change) {
                    this.outline_edit(true, input.read(cx).value().to_string(), cx);
                }
            })
            .detach();
            let search = cx.new(|cx| {
                InputState::new(window, cx).placeholder(strings.ui_search_node_tag_is_todo)
            });
            cx.subscribe_in(&search, window, |this, input, event, _, cx| {
                if matches!(event, InputEvent::Change) {
                    this.outliner.picker_query = input.read(cx).value().to_string();
                    cx.notify();
                }
            })
            .detach();
            self.outliner.input = Some(input);
            self.outliner.note = Some(note);
            search.update(cx, |s, cx| {
                s.set_value(self.outliner.picker_query.clone(), window, cx)
            });
            self.outliner.picker_input = Some(search);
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
        let searching = !self.find.query().trim().is_empty();
        let visible = if picker {
            (0..outline.nodes.len())
                .filter(|&i| outline.matches(i, &self.outliner.picker_query))
                .collect::<Vec<_>>()
        } else if searching {
            self.find.outline_results().to_vec()
        } else {
            outline.visible_indices(self.outliner.zoom.as_deref())
        };
        if !picker && !searching {
            if let Some(selected) = self
                .outliner
                .selected
                .as_deref()
                .and_then(|id| outline.index(id))
            {
                if !visible.contains(&selected) {
                    let parent = visible
                        .iter()
                        .rev()
                        .copied()
                        .find(|&i| i < selected && selected < outline.end(i))
                        .or_else(|| visible.first().copied());
                    if let Some(parent) = parent {
                        self.outliner.selected = Some(outline.nodes[parent].id.clone());
                        self.outliner.editing = false;
                        self.outliner.multiple.clear();
                        self.outline_sync_inputs(window, cx);
                        window.focus(&self.focus_handle, cx);
                    }
                }
            }
        }
        self.outliner.visible = visible.clone();
        let model = Arc::new(outline);
        let base_depth = zoom.map_or(0, |i| model.nodes[i].depth);
        let font_size = self.state.preferences.font_size;
        let line_height = zmark_core::config::Preferences::sanitize_line_height(
            self.state.preferences.line_height,
        );
        let row_height = (font_size * line_height + 10.).max(36.);
        let rows = Arc::new(visible);
        let row_model = model.clone();
        let row_indices = rows.clone();
        let list = uniform_list(
            "outline_rows",
            rows.len(),
            cx.processor(move |this, range: std::ops::Range<usize>, window, cx| {
                range
                    .map(|row| {
                        this.render_outline_row(
                            &row_model,
                            row_indices[row],
                            base_depth,
                            picker,
                            searching,
                            font_size,
                            row_height,
                            window,
                            cx,
                        )
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::FitList)
        .track_scroll(&self.outliner.scroll)
        .size_full();

        let match_count = rows.len();
        let mut breadcrumbs = div()
            .min_w_0()
            .flex_1()
            .flex()
            .items_center()
            .gap_2()
            .text_size(px(12.))
            .text_color(theme.text_muted);
        if let Some(i) = zoom {
            breadcrumbs = breadcrumbs.child(
                div()
                    .id("outline_home")
                    .cursor_pointer()
                    .hover(|s| s.text_color(theme.text_primary))
                    .child(strings.ui_all_nodes)
                    .on_click(
                        cx.listener(|this, _, window, cx| this.outline_zoom(None, window, cx)),
                    ),
            );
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
                let value = &model.nodes[model.source(j)];
                breadcrumbs = breadcrumbs.child(div().child("/")).child(
                    div()
                        .id(SharedString::from(format!("crumb-{id}")))
                        .max_w(px(160.))
                        .truncate()
                        .cursor_pointer()
                        .child(if value.text.is_empty() {
                            strings.ui_unnamed_node.to_owned()
                        } else {
                            value.text.clone()
                        })
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.outline_zoom(Some(id.clone()), window, cx)
                        })),
                );
            }
        }
        let view = cx.entity().downgrade();
        let more = Button::new("outline_more")
            .icon(gpui_component::IconName::Ellipsis)
            .ghost()
            .small()
            .tooltip(strings.ui_outline_operations)
            .dropdown_menu(move |menu, _, _| Self::outline_menu(view.clone(), menu, strings, None));
        let header = div()
            .w_full()
            .flex()
            .items_center()
            .gap_2()
            .mb_2()
            .child(breadcrumbs)
            .child(more);
        let mut content = div()
            .w_full()
            .h_full()
            .min_w_0()
            .min_h_0()
            .max_w(px(self.state.preferences.max_column_width + 56.))
            .flex()
            .flex_col()
            .child(header);
        if picker {
            content = content.child(
                div()
                    .id("outline_picker_search_row")
                    .w_full()
                    .mb_3()
                    .px_2()
                    .flex()
                    .items_center()
                    .gap_2()
                    .rounded_md()
                    .bg(theme.hover_bg())
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(crate::views::drawer::render_input(
                                self.outliner.picker_input.as_ref().unwrap(),
                                false,
                            )),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(theme.text_muted)
                            .child(match_count.to_string()),
                    )
                    .child(
                        div()
                            .id("outline_close_picker")
                            .size(px(24.))
                            .cursor_pointer()
                            .text_color(theme.text_muted)
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_md()
                            .hover(|s| s.bg(theme.hover_bg()))
                            .child(
                                svg()
                                    .path("icons/x.svg")
                                    .size(px(14.))
                                    .text_color(theme.text_muted),
                            )
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.close_outline_picker(window, cx)
                            })),
                    ),
            );
        }
        if picker {
            content = content.child(
                div()
                    .mb_2()
                    .text_size(px(12.))
                    .text_color(theme.text_muted)
                    .child(if self.outliner.picker == Some(true) {
                        strings.outline_mirror_source
                    } else {
                        strings.ui_select_link_target
                    }),
            );
        }
        content = content.child(div().w_full().flex_1().min_h_0().child(if rows.is_empty() {
            div()
                .w_full()
                .py_6()
                .text_color(theme.text_muted)
                .text_size(px(font_size))
                .child(strings.ui_no_matching_node)
                .into_any_element()
        } else {
            list.into_any_element()
        }));
        if self.outliner.details_open {
            let mut details = div()
                .id("outline_details")
                .w_full()
                .max_h(px(210.))
                .overflow_y_scroll()
                .py_3()
                .border_t_1()
                .border_color(theme.border)
                .flex()
                .flex_col()
                .flex_shrink_0()
                .gap_2();
            details = details.child(
                div()
                    .flex()
                    .justify_between()
                    .items_center()
                    .text_size(px(12.))
                    .text_color(theme.text_muted)
                    .child(strings.ui_notes_and_links)
                    .child(
                        div()
                            .id("outline_close_details")
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_md()
                            .hover(|s| s.bg(theme.hover_bg()))
                            .child(
                                svg()
                                    .path("icons/x.svg")
                                    .size(px(14.))
                                    .text_color(theme.text_muted),
                            )
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.outliner.details_open = false;
                                window.focus(&this.focus_handle, cx);
                                cx.notify();
                            })),
                    ),
            );
            if let Some(i) = self
                .outliner
                .selected
                .as_deref()
                .and_then(|id| model.index(id))
            {
                let n = &model.nodes[model.source(i)];
                details = details.child(
                    self.with_markdown_caret(
                        self.outliner.note.as_ref().unwrap(),
                        Textarea::new(self.outliner.note.as_ref().unwrap())
                            .h(px(80.))
                            .appearance(false)
                            .text_size(px(font_size))
                            .line_height(px(font_size * line_height)),
                        model.nodes.len() + i,
                    ),
                );
                let mut links = div().flex().flex_wrap().gap_2();
                let mut targets = model
                    .nodes
                    .iter()
                    .enumerate()
                    .filter(|(_, node)| {
                        n.text.contains(&format!("[[{}", node.id))
                            || n.text.contains(&format!("(#{})", node.id))
                    })
                    .map(|(j, _)| (j, "↗"))
                    .collect::<Vec<_>>();
                targets.extend(
                    model
                        .backlinks(&model.nodes[i].id)
                        .into_iter()
                        .map(|j| (j, "↙")),
                );
                for (j, arrow) in targets {
                    let id = model.nodes[j].id.clone();
                    let label = model.nodes[model.source(j)].text.clone();
                    links = links.child(
                        div()
                            .id(SharedString::from(format!("link-{arrow}-{id}")))
                            .max_w(px(240.))
                            .truncate()
                            .cursor_pointer()
                            .text_size(px(12.))
                            .text_color(theme.accent)
                            .child(format!("{arrow} {label}"))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.outline_zoom(Some(id.clone()), window, cx)
                            })),
                    );
                }
                details = details.child(links);
            }
            content = content.child(details);
        }
        div()
            .id("outliner_canvas")
            .size_full()
            .min_w_0()
            .min_h_0()
            .flex()
            .justify_center()
            .px(px(40.))
            .pt(px(20.))
            .pb_4()
            .bg(self.canvas_background())
            .text_color(theme.text_primary)
            .text_size(px(font_size))
            .line_height(px(font_size * line_height))
            .font_family(crate::platform::ui_font())
            .capture_key_down(cx.listener(Self::outline_key_down))
            .child(content)
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn render_outline_row(
        &mut self,
        model: &Outline,
        i: usize,
        base_depth: usize,
        picker: bool,
        searching: bool,
        font_size: f32,
        row_height: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let strings = self.state.strings;
        let n = &model.nodes[i];
        let value = &model.nodes[model.source(i)];
        let id = n.id.clone();
        let selected = self.outliner.selected.as_deref() == Some(id.as_str());
        let multiple = self.outliner.multiple.contains(&id);
        let editing = selected
            && self.outliner.editing
            && !picker
            && self.outliner.multiple.len() < 2
            && self
                .outliner
                .input
                .as_ref()
                .is_some_and(|input| input.read(cx).focus_handle(cx).is_focused(window));
        let theme = self.state.theme.clone();
        let depth = if searching || picker {
            n.depth.min(4)
        } else {
            n.depth.saturating_sub(base_depth).min(20)
        };
        let fold_id = id.clone();
        let zoom_id = id.clone();
        let check_id = id.clone();
        let edit_id = id.clone();
        let drop_id = id.clone();
        let context_id = id.clone();
        let view = cx.entity().downgrade();
        let mut row = div()
            .id(SharedString::from(format!("outline-{id}")))
            .w_full()
            .min_w_0()
            .h(px(row_height))
            .pl(px(depth as f32 * 22.))
            .pr_2()
            .flex()
            .items_center()
            .gap_1()
            .rounded_md()
            .when(multiple && !picker, |s| s.bg(theme.control_selection_bg()))
            .when(
                !picker && searching && self.find.outline_current() == Some(i),
                |s| {
                    s.debug_selector(|| "outline_find_current".into())
                        .bg(theme.control_selection_bg())
                },
            )
            .on_drop(cx.listener(move |this, drag: &DraggedNode, window, cx| {
                if this.state.active.as_ref() != Some(&drag.document) {
                    return;
                }
                let Some(mut o) = this.state.doc().outline.clone() else {
                    return;
                };
                let (Some(from), Some(to)) = (o.index(&drag.id), o.index(&drop_id)) else {
                    return;
                };
                let end = o.end(from);
                if (from..end).contains(&to) {
                    return;
                }
                let depth = o.nodes[to].depth as isize - o.nodes[from].depth as isize;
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
                let dest = if dest >= end {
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
                    .w(px(16.))
                    .h(px(row_height))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(11.))
                    .text_color(theme.text_muted)
                    .when(model.end(i) > i + 1 && !picker, |el| {
                        el.cursor_pointer()
                            .hover(|s| s.text_color(theme.text_primary))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.outline_toggle_fold(&fold_id, window, cx);
                            }))
                    })
                    .when(model.end(i) > i + 1, |el| {
                        el.child(
                            svg()
                                .path(if n.collapsed {
                                    "icons/chevron-right.svg"
                                } else {
                                    "icons/chevron-down.svg"
                                })
                                .size(px(14.))
                                .text_color(theme.text_muted),
                        )
                    }),
            )
            .child(
                div()
                    .id(SharedString::from(format!("bullet-{id}")))
                    .w(px(16.))
                    .h(px(row_height))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .text_color(theme.text_muted)
                    .on_drag(
                        DraggedNode {
                            id: id.clone(),
                            document: self.state.active.clone().unwrap(),
                            label: value.text.chars().take(45).collect(),
                            bg: theme.surface,
                            text: theme.text_primary,
                        },
                        |d, _, _, cx| cx.new(|_| d.clone()),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        if picker {
                            this.outline_pick(zoom_id.clone(), window, cx);
                        } else {
                            this.outline_zoom(Some(zoom_id.clone()), window, cx);
                        }
                    }))
                    .child(if n.mirror.is_some() || n.starred {
                        svg()
                            .path(if n.mirror.is_some() {
                                "icons/diamond.svg"
                            } else {
                                "icons/star.svg"
                            })
                            .size(px(14.))
                            .text_color(theme.text_muted)
                            .into_any_element()
                    } else {
                        div().child("•").into_any_element()
                    }),
            );
        if let Some(done) = value.done {
            row = row.child(
                div()
                    .id(SharedString::from(format!("check-{id}")))
                    .w(px(20.))
                    .flex_shrink_0()
                    .cursor_pointer()
                    .text_color(theme.text_muted)
                    .child(
                        svg()
                            .path(if done {
                                "icons/check-square.svg"
                            } else {
                                "icons/square.svg"
                            })
                            .size(px(14.))
                            .text_color(theme.text_muted),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.outline_menu_action("check", Some(&check_id), window, cx);
                    })),
            )
        }
        row = row.child(if editing {
            div()
                .key_context("OutlineNode")
                .on_action(
                    cx.listener(|this, _: &crate::actions::OutlineIndent, window, cx| {
                        this.outline_indent_node(false, window, cx);
                    }),
                )
                .on_action(
                    cx.listener(|this, _: &crate::actions::OutlineOutdent, window, cx| {
                        this.outline_indent_node(true, window, cx);
                    }),
                )
                .w_full()
                .flex_1()
                .min_w_0()
                .child(
                    self.with_markdown_caret(
                        self.outliner.input.as_ref().unwrap(),
                        Styled::h(
                            gpui_component::input::Input::new(
                                self.outliner.input.as_ref().unwrap(),
                            )
                            .appearance(false)
                            .bordered(false)
                            .focus_bordered(false)
                            .w_full()
                            .min_w_0()
                            .px_0()
                            .py_0()
                            .text_size(px(font_size))
                            .line_height(px(font_size
                                * zmark_core::config::Preferences::sanitize_line_height(
                                    self.state.preferences.line_height,
                                )))
                            .font_family(crate::platform::ui_font()),
                            px(row_height - 4.),
                        ),
                        i,
                    ),
                )
                .into_any_element()
        } else {
            div()
                .id(SharedString::from(format!("text-{id}")))
                .flex_1()
                .min_w_0()
                .h(px(row_height))
                .flex()
                .items_center()
                .truncate()
                .cursor_text()
                .text_size(px(font_size))
                .text_color(if value.done == Some(true) || value.text.is_empty() {
                    theme.text_muted
                } else {
                    theme.text_primary
                })
                .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                    if picker {
                        this.outline_pick(edit_id.clone(), window, cx);
                    } else if event.modifiers().shift {
                        if let Some(o) = &this.state.doc().outline {
                            if let (Some(a), Some(b)) = (
                                this.outliner.selected.as_deref().and_then(|id| o.index(id)),
                                o.index(&edit_id),
                            ) {
                                this.outliner.multiple = o.nodes[a.min(b)..=a.max(b)]
                                    .iter()
                                    .map(|n| n.id.clone())
                                    .collect();
                            }
                        }
                        this.outliner.editing = false;
                        window.focus(&this.focus_handle, cx);
                        cx.notify();
                    } else {
                        this.outline_select(edit_id.clone(), window, cx);
                    }
                }))
                .child(outline_text(&value.text, None, &theme))
                .into_any_element()
        });
        if !value.note.is_empty() || !model.backlinks(&n.id).is_empty() || value.text.contains("[[")
        {
            let id = id.clone();
            row = row.child(
                div()
                    .id(SharedString::from(format!("note-{id}")))
                    .w(px(18.))
                    .flex_shrink_0()
                    .cursor_pointer()
                    .text_size(px(12.))
                    .text_color(theme.text_muted)
                    .child(
                        svg()
                            .path("icons/note.svg")
                            .size(px(14.))
                            .text_color(theme.text_muted),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.outline_menu_action("note", Some(&id), window, cx)
                    })),
            );
        }
        row.context_menu(move |menu, _, _| {
            Self::outline_menu(view.clone(), menu, strings, Some(context_id.clone()))
        })
        .into_any_element()
    }

    pub(super) fn close_outline_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.outliner.editing = false;
        self.outliner.picker = None;
        self.outliner.picker_query.clear();
        if let Some(input) = &self.outliner.picker_input {
            input.update(cx, |s, cx| s.set_value("", window, cx));
        }
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    fn outline_indent_node(&mut self, outdent: bool, window: &mut Window, cx: &mut Context<Self>) {
        // Consume even a boundary no-op; Tab must never fall through to focus traversal.
        cx.stop_propagation();
        window.prevent_default();
        let Some(input) = self.outliner.input.clone() else {
            return;
        };
        if !self.outliner.editing || !input.read(cx).focus_handle(cx).is_focused(window) {
            return;
        }
        if input.update(cx, |input, cx| {
            input.marked_text_range(window, cx).is_some()
        }) {
            return;
        }
        let Some(mut outline) = self.state.doc().outline.clone() else {
            return;
        };
        let Some(id) = self.outliner.input_node.clone() else {
            return;
        };
        let Some(i) = outline.index(&id) else {
            return;
        };
        outline.indent(i, outdent);
        let selected = outline.index(&id).unwrap();
        // Outdenting a child of the focused root can move it outside that subtree.
        // Reveal the full outline so the edited node and its input stay mounted.
        if self.find.query().trim().is_empty()
            && !outline
                .visible_indices(self.outliner.zoom.as_deref())
                .contains(&selected)
        {
            self.outliner.zoom = None;
        }
        let visible = if self.find.query().trim().is_empty() {
            outline.visible_indices(self.outliner.zoom.as_deref())
        } else {
            (0..outline.nodes.len())
                .filter(|&i| outline.matches(i, self.find.query()))
                .collect()
        };
        let row = visible.iter().position(|&i| i == selected);
        self.outliner.selected = Some(id);
        self.outline_commit(outline, false, cx);
        // Only hierarchy changed: do not set_value/reset the native input and its selection.
        input.update(cx, |input, cx| input.focus(window, cx));
        if let Some(row) = row {
            self.outliner
                .scroll
                .scroll_to_item(row, ScrollStrategy::Nearest);
        }
        cx.notify();
    }

    fn outline_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let m = event.keystroke.modifiers;
        let key = event.keystroke.key.as_str();
        let editing = self
            .outliner
            .input
            .as_ref()
            .is_some_and(|i| i.read(cx).focus_handle(cx).is_focused(window))
            && self.outliner.editing;
        let note_editing = self
            .outliner
            .note
            .as_ref()
            .is_some_and(|i| i.read(cx).focus_handle(cx).is_focused(window));
        let composing =
            if editing {
                self.outliner.input.clone().is_some_and(|i| {
                    i.update(cx, |s, cx| s.marked_text_range(window, cx).is_some())
                })
            } else if note_editing {
                self.outliner.note.clone().is_some_and(|i| {
                    i.update(cx, |s, cx| s.marked_text_range(window, cx).is_some())
                })
            } else {
                false
            };
        if composing {
            return;
        }
        let action = if editing && m.secondary(cx) && m.shift {
            match key {
                "up" => Some("up"),
                "down" => Some("down"),
                _ => None,
            }
        } else {
            None
        };
        if let Some(action) = action {
            self.outline_action(action, window, cx);
        } else if m.secondary(cx)
            && key == "z"
            && (editing || note_editing || self.focus_handle.is_focused(window))
        {
            self.outline_history(m.shift, window, cx);
        } else if editing
            && key == "backspace"
            && !m.secondary(cx)
            && self
                .outliner
                .input
                .as_ref()
                .is_some_and(|i| i.read(cx).cursor() == 0 && i.read(cx).selected_range().is_empty())
        {
            self.outline_merge_previous(window, cx);
        } else if editing && !m.secondary(cx) && matches!(key, "up" | "down") {
            if let Some(o) = &self.state.doc().outline {
                if let Some(i) = self.outliner.selected.as_deref().and_then(|id| o.index(id)) {
                    let row = self
                        .outliner
                        .visible
                        .iter()
                        .position(|v| *v == i)
                        .unwrap_or(0);
                    let row = if key == "up" {
                        row.saturating_sub(1)
                    } else {
                        (row + 1).min(self.outliner.visible.len().saturating_sub(1))
                    };
                    if let Some(next) = self.outliner.visible.get(row) {
                        let id = o.nodes[*next].id.clone();
                        self.outline_select(id, window, cx);
                        self.outliner
                            .scroll
                            .scroll_to_item(row, ScrollStrategy::Nearest);
                    }
                }
            }
        } else if key == "escape" {
            self.outliner.editing = false;
            self.outliner.details_open = false;
            self.outliner.multiple.clear();
            self.close_outline_picker(window, cx);
        } else {
            return;
        }
        cx.stop_propagation();
        window.prevent_default();
        cx.notify();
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
                    font_weight: if glyph.style.bold { Some(FontWeight::BOLD) }
                        else { matches!(line.kind, zmark_core::live::LineKind::Heading(_)).then_some(FontWeight::SEMIBOLD) },
                    font_style: glyph.style.italic.then_some(FontStyle::Italic),
                    color: glyph.style.link.as_ref().map(|_| theme.syntax_link),
                    background_color: if glyph.style.mark { Some(theme.bg.blend(theme.accent.opacity(0.25))) }
                        else { glyph.style.code.then_some(theme.code_bg) },
                    underline: (glyph.style.underline || glyph.style.link.is_some()).then_some(UnderlineStyle {
                        thickness: px(1.), ..Default::default()
                    }),
                    strikethrough: glyph.style.strike.then_some(StrikethroughStyle {
                        thickness: px(1.), ..Default::default()
                    }),
                    ..Default::default()
                },
            ));
        }
    }
    if display.is_empty() {
        display.push_str(text);
    }
    StyledText::new(display).with_highlights(highlights)
}
