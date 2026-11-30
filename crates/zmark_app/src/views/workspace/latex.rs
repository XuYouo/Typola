use super::*;
use crate::latex::highlight::{self, Highlighted, Highlighter};
use crate::latex::{
    reader::Reader, sync::SourceLocation, Compiler, Inverse, Pdf, ReaderDocument, Snapshot,
};
use gpui_component::{
    button::{Button, ButtonVariants},
    menu::{DropdownMenu, PopupMenuItem},
    Disableable, Sizable,
};
use std::sync::{atomic::Ordering, Mutex};
use std::time::Duration;
use zmark_core::config::LatexEngine;
use zmark_core::file_ops::{is_latex_editor, is_latex_source};

#[derive(Default)]
pub(super) struct LatexPreview {
    inspected: Option<PathBuf>,
    highlight_key: Option<(&'static str, bool)>,
    highlighter: Option<Highlighter>,
    highlighted: Arc<Highlighted>,
    highlight_task: Option<Task<()>>,
    pub enabled: bool,
    pub mode: ViewMode,
    compiler: Arc<Mutex<Compiler>>,
    main: Option<PathBuf>,
    root_task: Option<Task<()>>,
    revision: Option<usize>,
    build: Option<BuildTask>,
    pdf: Option<Arc<Pdf>>,
    reader: Option<Reader>,
    events: Option<Task<()>>,
    navigation: Option<Task<()>>,
    menu_open: bool,
    error: Option<String>,
    export_pending: bool,
    locate_pending: bool,
}

struct BuildTask {
    cancel: Arc<AtomicBool>,
    _task: Task<()>,
}

impl Drop for BuildTask {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl WorkspaceView {
    pub(crate) fn tex_highlight(&self) -> Option<&Arc<Highlighted>> {
        self.latex.enabled.then_some(&self.latex.highlighted)
    }

    pub(super) fn sync_tex_color(&mut self, cx: &mut Context<Self>) {
        if !self.latex.enabled || self.state.view_mode == ViewMode::Preview {
            return;
        }
        let Some(path) = &self.state.doc().path else {
            return;
        };
        let key = (highlight::language(path), self.state.theme.is_dark);
        if self.latex.highlight_key != Some(key) {
            self.latex.highlight_task = None;
            self.latex.highlighter = None;
            self.latex.highlighted = Arc::default();
            self.latex.highlight_key = Some(key);
        }
        let source = self.state.editor.lines.clone();
        if self.latex.highlight_task.is_some() || self.latex.highlighted.is_current(&source) {
            return;
        }
        let previous = self.latex.highlighter.take();
        self.latex.highlight_task = Some(cx.spawn(async move |view, app| {
            let worker = app
                .background_executor()
                .spawn(async move {
                    let mut worker = previous.unwrap_or_else(|| Highlighter::new(key.0, key.1));
                    worker.update(source);
                    worker
                })
                .await;
            let _ = view.update(app, |this, cx| {
                if this.latex.highlight_key == Some(key) {
                    this.latex.highlighted = worker.snapshot.clone();
                    this.latex.highlighter = Some(worker);
                    this.latex.highlight_task = None;
                    cx.notify();
                }
            });
        }));
    }

    pub(super) fn new_latex(&mut self, dir: Option<&PathBuf>, cx: &mut Context<Self>) {
        if let Some(dir) = dir {
            match self.state.create_source_in_dir(dir, true) {
                Ok(_) => self.on_document_swapped(None, cx),
                Err(err) => self.error_banner = Some(err.to_string()),
            }
            cx.notify();
            return;
        }
        let dialog = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(self.state.strings.new_latex.into()),
        });
        cx.spawn(async move |view, app| {
            if let Ok(Ok(Some(paths))) = dialog.await {
                if let Some(dir) = paths.first() {
                    let _ = view.update(app, |this, cx| this.new_latex(Some(dir), cx));
                }
            }
        })
        .detach();
    }

    pub(super) fn reset_latex(&mut self) {
        let mode = self.latex.mode;
        self.latex = LatexPreview {
            mode,
            ..Default::default()
        };
    }

    pub(super) fn sync_latex(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.latex.inspected != self.state.doc().path {
            self.reset_latex();
            let path = self.state.doc().path.clone();
            self.latex.enabled = path.as_deref().is_some_and(|p| {
                let root = self
                    .state
                    .workspace_roots
                    .iter()
                    .find(|r| p.starts_with(&r.path));
                is_latex_editor(p, root.map(|r| r.path.as_path()))
            }) && self.state.doc().outline.is_none();
            self.latex.inspected = path.clone();
            if let Some(path) = path.filter(|_| self.latex.enabled) {
                let mut snapshot = self.latex_snapshot(&path);
                let lines = self.state.editor.lines.clone();
                self.latex.root_task = Some(cx.spawn(async move |view, app| {
                    let key = path.clone();
                    let root = app
                        .background_executor()
                        .spawn(async move {
                            snapshot.buffers.insert(
                                key.clone(),
                                lines
                                    .iter()
                                    .take(200)
                                    .map(String::as_str)
                                    .collect::<Vec<_>>()
                                    .join("\n"),
                            );
                            snapshot.main_file().unwrap_or(key)
                        })
                        .await;
                    let _ = view.update(app, |this, cx| {
                        if this.latex.inspected.as_ref() == Some(&path) {
                            this.latex.main = Some(root);
                            cx.notify();
                        }
                    });
                }));
            }
        }
        self.state.view_mode = if self.latex.enabled {
            self.latex.mode
        } else {
            ViewMode::Source
        };
        if self.state.view_mode == ViewMode::Source {
            self.show_pdf_reader(false, cx);
            if self.latex.build.take().is_some() {
                self.latex.revision = None;
            }
            self.latex.export_pending = false;
            self.latex.locate_pending = false;
            return;
        }
        if self.latex.reader.is_none() {
            if let Some(pdf) = self.latex.pdf.clone() {
                if self.latex.error.is_none() {
                    match Reader::new(ReaderDocument::Compiled(pdf), window, cx) {
                        Ok((reader, mut events)) => {
                            self.latex.reader = Some(reader);
                            self.latex.events = Some(cx.spawn_in(window, async move |view, cx| {
                                use futures::StreamExt;
                                while let Some(event) = events.next().await {
                                    let _ = view.update_in(cx, |this, window, cx| {
                                        this.inverse_search(event, window, cx)
                                    });
                                }
                            }));
                        }
                        Err(e) => self.latex.error = Some(e.to_string()),
                    }
                }
            }
        }
        self.show_pdf_reader(
            self.state.pending_close.is_none()
                && self.state.pending_remove_root.is_none()
                && !self.latex.menu_open
                && !self.lightbox.is_open,
            cx,
        );
        let revision = self.state.editor.revision;
        if self.latex.build.is_some() || self.latex.revision == Some(revision) {
            return;
        }
        let path = self.state.doc().path.clone().unwrap();
        let compiler = self.latex.compiler.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let task = cx.spawn(async move |view, app| {
            // Coalesce bursts, but start a build even while someone types continuously.
            let mut observed = revision;
            for _ in 0..3 {
                app.background_executor()
                    .timer(Duration::from_millis(350))
                    .await;
                let Ok(latest) = view.read_with(app, |this, _| this.state.editor.revision) else {
                    return;
                };
                if observed == latest {
                    break;
                }
                observed = latest;
            }
            let snapshot = view
                .read_with(app, |this, _| {
                    if this.state.doc().path.as_ref() != Some(&path) {
                        return None;
                    }
                    Some((
                        this.state.editor.revision,
                        this.state.editor.lines.clone(),
                        this.latex_snapshot(&path),
                        this.state.preferences.latex_engines.clone(),
                    ))
                })
                .ok()
                .flatten();
            let Some((revision, lines, mut snapshot, engines)) = snapshot else {
                return;
            };
            let compiled = app
                .background_executor()
                .spawn(async move {
                    let mut compiler = compiler.lock().unwrap();
                    if flag.load(Ordering::Relaxed) {
                        return Err(std::io::Error::other("Cancelled"));
                    }
                    snapshot
                        .buffers
                        .insert(snapshot.active.clone(), lines.join("\n"));
                    compiler.compile(snapshot, &engines, &flag)
                })
                .await;
            let _ = view.update(app, |this, cx| {
                if this.state.doc().path.as_ref() != Some(&path)
                    || this.state.view_mode == ViewMode::Source
                {
                    return;
                }
                this.latex.build = None;
                this.latex.revision = Some(revision);
                let current = this.state.editor.revision == revision;
                match compiled {
                    Ok(pdf) => {
                        this.latex.error = None;
                        this.latex.main = Some(pdf.main.clone());
                        let pdf = Arc::new(pdf);
                        this.latex.pdf = Some(pdf.clone());
                        if let Some(reader) = &this.latex.reader {
                            reader.publish(pdf.clone(), cx);
                        }
                        if current && std::mem::take(&mut this.latex.locate_pending) {
                            this.forward_search(cx);
                        }
                        if current && std::mem::take(&mut this.latex.export_pending) {
                            this.save_pdf(pdf, cx);
                        }
                    }
                    Err(err) if current => {
                        this.latex.error = Some(err.to_string());
                        this.latex.export_pending = false;
                        this.latex.locate_pending = false;
                    }
                    Err(_) => {}
                }
                cx.notify();
            });
        });
        self.latex.build = Some(BuildTask {
            cancel,
            _task: task,
        });
    }

    fn latex_snapshot(&self, path: &Path) -> Snapshot {
        let buffers = self
            .state
            .open_documents()
            .iter()
            .filter_map(|doc| {
                let p = doc.doc.path.as_ref()?;
                (p != path
                    && is_latex_source(p)
                    && doc.doc.status != zmark_core::document::DocumentStatus::Clean)
                    .then(|| (p.clone(), doc.doc.buffer.clone()))
            })
            .collect();
        let workspace = self
            .state
            .workspace_roots
            .iter()
            .find(|r| path.starts_with(&r.path))
            .map(|r| r.path.clone());
        Snapshot {
            active: path.to_owned(),
            preview_main: self.latex.pdf.as_ref().map(|pdf| pdf.main.clone()),
            workspace,
            buffers,
        }
    }

    fn jump_to_source(
        &mut self,
        source: SourceLocation,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.cancel_source_composition();
        if self.state.doc().path.as_ref() != Some(&source.path) {
            if let Err(err) = self.state.open_file(source.path.clone()) {
                self.error_banner = Some(err.to_string());
                cx.notify();
                return;
            }
            // This document switch came from the displayed PDF. Keep its page and
            // compiler while the newly active chapter catches up with any edits.
            let mut preview = std::mem::take(&mut self.latex);
            preview.build = None;
            preview.revision = None;
            preview.inspected = Some(source.path.clone());
            self.on_document_swapped(Some(window), cx);
            self.latex = preview;
        }
        if self.state.view_mode != ViewMode::Split {
            self.set_view_mode(ViewMode::Split, cx);
        }
        let (line, col) = source.cursor(&self.state.editor.lines);
        self.state.editor.set_cursor(line, col);
        let visual = self.compute_visual_lines(window);
        let (row, _) = crate::editor_engine::physical_to_visual(line, col, &visual);
        self.editor_scroll_handle
            .scroll_to_item_strict(row, ScrollStrategy::Center);
        self.search_focused = false;
        self.preview_focused = false;
        window.activate_window();
        window.focus(&self.focus_handle, cx);
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    pub(super) fn show_pdf_reader(&self, visible: bool, cx: &App) {
        if let Some(reader) = &self.latex.reader {
            reader.visible(visible, cx);
        }
    }

    pub(super) fn focused_pdf_reader(&self) -> Option<&Reader> {
        self.latex
            .reader
            .as_ref()
            .filter(|reader| reader.is_focused())
    }

    fn inverse_search(&mut self, event: Inverse, window: &mut Window, cx: &mut Context<Self>) {
        let Inverse {
            pdf,
            position: mut pos,
            crop_origin,
            word,
        } = event;
        if self.state.view_mode == ViewMode::Source
            || !self
                .latex
                .pdf
                .as_ref()
                .is_some_and(|p| p.main == pdf.main)
        {
            return;
        }
        self.latex.navigation = Some(cx.spawn_in(window, async move |view, cx| {
            let input = pdf.clone();
            let result = cx
                .background_executor()
                .spawn(async move {
                    let (left, top) = input.page_origin(pos.page).unwrap_or(crop_origin);
                    pos.x -= left;
                    pos.y = top - pos.y;
                    input.source_at(pos, word)
                })
                .await;
            let _ = view.update_in(cx, |this, window, cx| {
                if this.state.view_mode == ViewMode::Source
                    || !this
                        .latex
                        .pdf
                        .as_ref()
                        .is_some_and(|p| p.main == pdf.main)
                {
                    return;
                }
                match result {
                    Ok(source) => {
                        if let Some(reader) = &this.latex.reader {
                            reader.focus_editor(cx);
                        }
                        this.jump_to_source(source, window, cx);
                    }
                    Err(e) => {
                        this.error_banner = Some(e.to_string());
                        cx.notify();
                    }
                }
            });
        }));
    }

    pub(super) fn forward_search(&mut self, cx: &mut Context<Self>) {
        if self.state.view_mode == ViewMode::Source {
            self.set_view_mode(ViewMode::Split, cx);
        }
        if self.latex.build.is_some() || self.latex.revision != Some(self.state.editor.revision) {
            self.latex.locate_pending = true;
            cx.notify();
            return;
        }
        let (Some(pdf), Some(path)) = (self.latex.pdf.clone(), self.state.doc().path.clone())
        else {
            return;
        };
        if !pdf.has_sync {
            return;
        }
        let (line, col) = self.state.editor.cursor();
        self.latex.navigation = Some(cx.spawn(async move |view, app| {
            let input = pdf.clone();
            let result = app
                .background_executor()
                .spawn(async move {
                    input.locate(&path, line, col).map(|mut pos| {
                        let origin = input.page_origin(pos.page);
                        if let Some((left, top)) = origin {
                            pos.x += left;
                            pos.y = top - pos.y;
                        }
                        (pos, origin.is_some())
                    })
                })
                .await;
            let _ = view.update(app, |this, cx| {
                if this.state.view_mode == ViewMode::Source
                    || !this
                        .latex
                        .pdf
                        .as_ref()
                        .is_some_and(|p| Arc::ptr_eq(p, &pdf))
                {
                    return;
                }
                match result {
                    Ok((pos, absolute)) => {
                        if let Some(reader) = &this.latex.reader {
                            reader.jump(pos, absolute, cx);
                        }
                    }
                    Err(e) => this.error_banner = Some(e.to_string()),
                }
                cx.notify();
            });
        }));
    }

    pub(super) fn export_latex(&mut self, cx: &mut Context<Self>) {
        if self.latex.revision == Some(self.state.editor.revision)
            && self.latex.build.is_none()
            && self.latex.error.is_none()
        {
            if let Some(pdf) = self.latex.pdf.clone() {
                self.save_pdf(pdf, cx);
                return;
            }
        }
        if self.state.view_mode == ViewMode::Source {
            self.set_view_mode(ViewMode::Split, cx);
        }
        if self.latex.build.is_none() {
            self.latex.revision = None;
        }
        self.latex.export_pending = true;
        cx.notify();
    }

    fn save_pdf(&self, pdf: Arc<Pdf>, cx: &mut Context<Self>) {
        let target = pdf.main.with_extension("pdf");
        let dialog = cx.prompt_for_new_path(
            target.parent().unwrap(),
            target.file_name().and_then(|s| s.to_str()),
        );
        cx.spawn(async move |view, app| {
            let Ok(Ok(Some(path))) = dialog.await else {
                return;
            };
            let dest = path.clone();
            let result = app
                .background_executor()
                .spawn(async move { pdf.export(&dest) })
                .await;
            let _ = view.update(app, |this, cx| {
                match result {
                    Ok(()) => this.show_export_notice(path, cx),
                    Err(err) => this.error_banner = Some(err.to_string()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn latex_modes(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let s = self.state.strings;
        let theme = &self.state.theme;
        let main = self.latex.main.clone();
        let selected = main
            .as_ref()
            .and_then(|p| self.state.preferences.latex_engines.get(p))
            .copied();
        let view = cx.entity().downgrade();
        let menu_view = view.clone();
        let selector = Button::new("latex-engine")
            .small()
            .ghost()
            .compact()
            .label(selected.map_or_else(
                || format!("TeX · {}", s.latex_auto),
                |e| e.label().to_owned(),
            ))
            .disabled(main.is_none())
            .h(px(25.))
            .px_2()
            .border_1()
            .border_color(theme.border.opacity(0.7))
            .dropdown_caret(true)
            .rounded(px(6.))
            .text_color(theme.text_muted)
            .tooltip(s.latex_engine)
            .accessibility_label(s.latex_engine)
            .dropdown_menu_with_anchor(Anchor::TopRight, move |mut menu, _, _| {
                menu = menu.label(s.latex_engine);
                for choice in [
                    None,
                    Some(LatexEngine::Pdf),
                    Some(LatexEngine::Xe),
                    Some(LatexEngine::Lua),
                ] {
                    let view = view.clone();
                    let main = main.clone();
                    menu = menu.item(
                        PopupMenuItem::new(choice.map_or(s.latex_auto, LatexEngine::label))
                            .checked(choice == selected)
                            .on_click(move |_, _, app| {
                                let _ = view.update(app, |this, cx| {
                                    let Some(main) = main
                                        .as_ref()
                                        .filter(|p| this.latex.main.as_ref() == Some(*p))
                                    else {
                                        return;
                                    };
                                    if this.state.preferences.latex_engines.get(main).copied()
                                        == choice
                                    {
                                        return;
                                    }
                                    if let Some(engine) = choice {
                                        this.state
                                            .preferences
                                            .latex_engines
                                            .insert(main.clone(), engine);
                                    } else {
                                        this.state.preferences.latex_engines.remove(main);
                                    }
                                    this.state.save_preferences();
                                    this.latex.build = None;
                                    this.latex.revision = None;
                                    cx.notify();
                                });
                            }),
                    );
                }
                menu
            })
            .on_open_change(move |open, _, app| {
                let _ = menu_view.update(app, |this, cx| {
                    this.latex.menu_open = *open;
                    if *open {
                        this.show_pdf_reader(false, cx);
                    }
                    cx.notify();
                });
            });
        let mut buttons = div()
            .flex()
            .items_center()
            .gap_1()
            .child(selector)
            .child(div().mx_1().w(px(1.)).h(px(14.)).bg(theme.border));
        for (mode, id, label, icon) in [
            (
                ViewMode::Source,
                "btn_mode_source",
                s.source_mode,
                "icons/code.svg",
            ),
            (
                ViewMode::Split,
                "btn_mode_split",
                s.split_mode,
                "icons/columns-2.svg",
            ),
            (
                ViewMode::Preview,
                "btn_mode_preview",
                s.preview_mode,
                "icons/book-open.svg",
            ),
        ] {
            let active = self.state.view_mode == mode;
            buttons = buttons.child(
                render_icon_button(
                    id,
                    if mode == ViewMode::Split {
                        format!("LaTeX · {label} · {}", s.swap_split_hint)
                    } else {
                        format!("LaTeX · {label}")
                    },
                    active,
                    theme,
                    svg()
                        .path(icon)
                        .size(px(16.))
                        .text_color(mode_tab_colors(active, theme).1),
                    cx.listener(move |this, _, window, cx| {
                        window.focus(&this.focus_handle, cx);
                        this.set_view_mode(mode, cx);
                    }),
                )
                .when(mode == ViewMode::Split, |button| {
                    button.on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|this, _, window, cx| {
                            cx.stop_propagation();
                            this.state.preferences.latex_pdf_on_left =
                                !this.state.preferences.latex_pdf_on_left;
                            this.state.save_preferences();
                            window.focus(&this.focus_handle, cx);
                            if this.state.view_mode != ViewMode::Split {
                                this.set_view_mode(ViewMode::Split, cx);
                            }
                            cx.notify();
                        }),
                    )
                }),
            );
        }
        buttons
    }

    pub(super) fn latex_pane(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.state.theme;
        let state = &self.latex;
        let mut bar = div()
            .flex()
            .items_center()
            .gap_2()
            .px_2()
            .h(px(32.))
            .flex_shrink_0()
            .text_color(theme.text_muted)
            .text_xs()
            .child("PDF");
        if let Some(pdf) = &state.pdf {
            bar = bar.child(pdf.engine.label());
        }
        if state.build.is_some() {
            bar = bar.child(self.state.strings.latex_compiling);
        }
        if state.pdf.as_ref().is_some_and(|pdf| pdf.has_sync) {
            bar = bar.child(render_icon_button(
                "pdf-locate",
                format!(
                    "{} ({})",
                    self.state.strings.latex_locate,
                    if cfg!(target_os = "macos") {
                        "⌘⌥J"
                    } else {
                        "Ctrl+Alt+J"
                    }
                ),
                false,
                theme,
                svg()
                    .path("icons/pin.svg")
                    .size(px(14.))
                    .text_color(theme.text_muted),
                cx.listener(|this, _, _, cx| this.forward_search(cx)),
            ));
        }
        if state.reader.is_some() {
            bar = bar.child(render_icon_button(
                "pdf-browser",
                self.state.strings.pdf_open_browser,
                false,
                theme,
                svg()
                    .path("icons/maximize.svg")
                    .size(px(14.))
                    .text_color(theme.text_muted),
                cx.listener(|this, _, _, cx| {
                    if let Some(reader) = &this.latex.reader {
                        reader.open_in_browser(cx);
                    }
                }),
            ));
        }
        bar = bar.child(render_icon_button(
            "pdf-refresh",
            self.state.strings.refresh_preview,
            false,
            theme,
            svg()
                .path("icons/refresh.svg")
                .size(px(14.))
                .text_color(theme.text_muted),
            cx.listener(|this, _, _, cx| {
                this.latex.revision = None;
                cx.notify();
            }),
        ));
        div()
            .size_full()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(theme.surface)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    this.preview_focused = true;
                    window.focus(&this.focus_handle, cx);
                    cx.notify();
                }),
            )
            .child(bar)
            .when_some(state.error.as_ref(), |el, err| {
                el.child(
                    div()
                        .px_2()
                        .py_1()
                        .text_xs()
                        .text_color(theme.destructive_text())
                        .child(err.clone()),
                )
            })
            .when_some(state.reader.as_ref(), |el, reader| {
                el.child(
                    div()
                        .relative()
                        .w_full()
                        .flex_1()
                        .min_h_0()
                        .child(reader.element(self.state.strings.pdf_open_browser)),
                )
            })
            .into_any_element()
    }
}
