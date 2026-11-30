use super::*;
use crate::latex::{
    render_page,
    sync::{PdfLocation, SourceLocation},
    Compiler, Pdf, Snapshot,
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
    pub enabled: bool,
    pub mode: ViewMode,
    compiler: Arc<Mutex<Compiler>>,
    main: Option<PathBuf>,
    root_task: Option<Task<()>>,
    revision: Option<usize>,
    build: Option<BuildTask>,
    pdf: Option<Arc<Pdf>>,
    page_task: Option<Task<()>>,
    page: Option<crate::latex::pages::Page>,
    displayed_pdf: Option<Arc<Pdf>>,
    navigation: Option<Task<()>>,
    marker: Option<(Arc<Pdf>, PdfLocation)>,
    wanted_page: usize,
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

    pub(super) fn reset_latex(&mut self, window: Option<&mut Window>, cx: &mut App) {
        if let Some(page) = self.latex.page.take() {
            cx.drop_image(page.image, window);
        }
        let mode = self.latex.mode;
        self.latex = LatexPreview {
            mode,
            ..Default::default()
        };
    }

    pub(super) fn sync_latex(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.latex.inspected != self.state.doc().path {
            self.reset_latex(Some(window), cx);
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
            if self.latex.build.take().is_some() {
                self.latex.revision = None;
            }
            self.latex.export_pending = false;
            self.latex.locate_pending = false;
            return;
        }
        let revision = self.state.editor.revision;
        if self.latex.build.is_some() || self.latex.revision == Some(revision) {
            return;
        }
        self.latex.error = None;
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
                        this.latex.main = Some(pdf.main.clone());
                        let pdf = Arc::new(pdf);
                        this.latex.pdf = Some(pdf.clone());
                        this.load_latex_page(this.latex.wanted_page.max(1), cx);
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
        window.focus(&self.focus_handle, cx);
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn inverse_search(&mut self, u: f64, v: f64, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(pdf), Some(page)) = (self.latex.displayed_pdf.clone(), &self.latex.page) else {
            return;
        };
        if !pdf.has_sync {
            return;
        }
        let geometry = page.geometry;
        let (x, y) = geometry.sync_point(u, v);
        let pos = PdfLocation {
            page: page.number,
            x,
            y,
        };
        self.latex.navigation = Some(cx.spawn_in(window, async move |view, cx| {
            let input = pdf.clone();
            let result = cx
                .background_executor()
                .spawn(async move { input.source_at(pos, geometry) })
                .await;
            let _ = view.update_in(cx, |this, window, cx| {
                if this.state.view_mode == ViewMode::Source
                    || !this
                        .latex
                        .displayed_pdf
                        .as_ref()
                        .is_some_and(|p| Arc::ptr_eq(p, &pdf))
                    || !this
                        .latex
                        .page
                        .as_ref()
                        .is_some_and(|p| p.number == pos.page)
                {
                    return;
                }
                match result {
                    Ok(source) => this.jump_to_source(source, window, cx),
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
                .spawn(async move { input.locate(&path, line, col) })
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
                    Ok(pos) => {
                        this.latex.marker = Some((pdf, pos));
                        this.load_latex_page(pos.page, cx);
                    }
                    Err(e) => this.error_banner = Some(e.to_string()),
                }
                cx.notify();
            });
        }));
    }

    fn load_latex_page(&mut self, number: usize, cx: &mut Context<Self>) {
        let Some(pdf) = self.latex.pdf.clone() else {
            return;
        };
        self.latex.wanted_page = number;
        self.latex.page_task = Some(cx.spawn(async move |view, app| {
            let input = pdf.clone();
            let result = app
                .background_executor()
                .spawn(async move { render_page(&input.path(), number) })
                .await;
            let _ = view.update(app, |this, cx| {
                if this.latex.wanted_page != number
                    || !this
                        .latex
                        .pdf
                        .as_ref()
                        .is_some_and(|p| Arc::ptr_eq(p, &pdf))
                {
                    return;
                }
                match result {
                    Ok(page) => {
                        this.latex.wanted_page = page.number;
                        this.latex.displayed_pdf = Some(pdf.clone());
                        this.latex.marker = this
                            .latex
                            .marker
                            .take()
                            .filter(|(p, pos)| Arc::ptr_eq(p, &pdf) && pos.page == page.number);
                        if let Some(old) = this.latex.page.replace(page) {
                            cx.drop_image(old.image, None);
                        }
                    }
                    Err(err) => this.latex.error = Some(err.to_string()),
                }
                this.latex.page_task = None;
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
            buttons = buttons.child(render_icon_button(
                id,
                format!("LaTeX · {label}"),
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
            ));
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
        if let Some(pdf) = &state.displayed_pdf {
            bar = bar.child(pdf.engine.label());
        }
        if state.build.is_some() {
            bar = bar.child(self.state.strings.latex_compiling);
        }
        if let Some(page) = &state.page {
            let number = page.number;
            for (previous, id, glyph, label) in [
                (true, "pdf-prev", "‹", self.state.strings.previous_page),
                (false, "pdf-next", "›", self.state.strings.next_page),
            ] {
                if !previous {
                    bar = bar.child(format!("{number} / {}", page.count));
                }
                let enabled = if previous {
                    number > 1
                } else {
                    number < page.count
                };
                bar = bar.child(
                    div()
                        .id(id)
                        .px_2()
                        .text_size(px(18.))
                        .child(glyph)
                        .tooltip(move |_, cx| {
                            cx.new(|_| TooltipView {
                                text: label.to_string(),
                            })
                            .into()
                        })
                        .when(enabled, |el| {
                            el.cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.load_latex_page(
                                        if previous { number - 1 } else { number + 1 },
                                        cx,
                                    );
                                }))
                        })
                        .when(!enabled, |el| el.opacity(0.35)),
                );
            }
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
            .when_some(state.page.as_ref(), |el, page| {
                let rect = Rc::new(Cell::new(Bounds::<Pixels>::default()));
                let measured = rect.clone();
                let image_size = page.image.size(0);
                let marker = state
                    .marker
                    .as_ref()
                    .filter(|(pdf, pos)| {
                        pos.page == page.number
                            && state
                                .displayed_pdf
                                .as_ref()
                                .is_some_and(|p| Arc::ptr_eq(pdf, p))
                    })
                    .map(|(_, pos)| page.geometry.display_point(pos.x, pos.y));
                let accent = theme.accent;
                el.child(
                    div().flex_1().min_h_0().w_full().p_2().child(
                        div()
                            .relative()
                            .size_full()
                            .child(
                                img(page.image.clone())
                                    .size_full()
                                    .object_fit(ObjectFit::Contain),
                            )
                            .child(
                                canvas(
                                    move |bounds, _, _| {
                                        let page =
                                            ObjectFit::Contain.get_bounds(bounds, image_size);
                                        measured.set(page);
                                        page
                                    },
                                    move |_, page, window, _| {
                                        if let Some((u, v)) = marker.filter(|(u, v)| {
                                            (0.0..=1.0).contains(u) && (0.0..=1.0).contains(v)
                                        }) {
                                            let origin = point(
                                                page.origin.x + page.size.width * u as f32,
                                                page.origin.y + page.size.height * v as f32,
                                            );
                                            window.paint_quad(
                                                fill(
                                                    Bounds::new(
                                                        origin - point(px(2.), px(9.)),
                                                        size(px(4.), px(11.)),
                                                    ),
                                                    accent,
                                                )
                                                .corner_radii(px(2.)),
                                            );
                                        }
                                    },
                                )
                                .absolute()
                                .inset_0(),
                            )
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                                    if event.click_count != 2
                                        && !event.modifiers.platform
                                        && !event.modifiers.control
                                    {
                                        return;
                                    }
                                    let page = rect.get();
                                    if !page.contains(&event.position)
                                        || page.size.width <= px(0.)
                                        || page.size.height <= px(0.)
                                    {
                                        return;
                                    }
                                    cx.stop_propagation();
                                    let delta = event.position - page.origin;
                                    this.inverse_search(
                                        (delta.x / page.size.width).into(),
                                        (delta.y / page.size.height).into(),
                                        window,
                                        cx,
                                    );
                                }),
                            ),
                    ),
                )
            })
            .into_any_element()
    }
}
