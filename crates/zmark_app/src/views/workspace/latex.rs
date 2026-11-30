use super::*;
use crate::latex::{render_page, Compiler, Pdf, Snapshot};
use std::sync::{atomic::Ordering, Mutex};
use std::time::Duration;
use zmark_core::file_ops::{is_latex_editor, is_latex_source};

#[derive(Default)]
pub(super) struct LatexPreview {
    inspected: Option<PathBuf>,
    pub enabled: bool,
    pub mode: ViewMode,
    compiler: Arc<Mutex<Compiler>>,
    revision: Option<usize>,
    build: Option<BuildTask>,
    pdf: Option<Arc<Pdf>>,
    page_task: Option<Task<()>>,
    page: Option<crate::latex::pages::Page>,
    wanted_page: usize,
    error: Option<String>,
    export_pending: bool,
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
            self.latex.inspected = path;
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
                    let buffers: HashMap<_, _> = this
                        .state
                        .open_documents()
                        .iter()
                        .filter_map(|doc| {
                            let p = doc.doc.path.as_ref()?;
                            (p != &path
                                && is_latex_source(p)
                                && doc.doc.status != zmark_core::document::DocumentStatus::Clean)
                                .then(|| (p.clone(), doc.doc.buffer.clone()))
                        })
                        .collect();
                    let workspace = this
                        .state
                        .workspace_roots
                        .iter()
                        .find(|r| path.starts_with(&r.path))
                        .map(|r| r.path.clone());
                    Some((
                        this.state.editor.revision,
                        this.state.editor.lines.clone(),
                        Snapshot {
                            active: path.clone(),
                            workspace,
                            buffers,
                        },
                    ))
                })
                .ok()
                .flatten();
            let Some((revision, lines, mut snapshot)) = snapshot else {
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
                    compiler.compile(snapshot, &flag)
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
                        let pdf = Arc::new(pdf);
                        this.latex.pdf = Some(pdf.clone());
                        this.load_latex_page(this.latex.wanted_page.max(1), cx);
                        if current && std::mem::take(&mut this.latex.export_pending) {
                            this.save_pdf(pdf, cx);
                        }
                    }
                    Err(err) if current => {
                        this.latex.error = Some(err.to_string());
                        this.latex.export_pending = false;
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

    fn load_latex_page(&mut self, number: usize, cx: &mut Context<Self>) {
        let Some(pdf) = self.latex.pdf.clone() else {
            return;
        };
        self.latex.wanted_page = number;
        self.latex.page_task = Some(cx.spawn(async move |view, app| {
            let input = pdf.clone();
            let result = app
                .background_executor()
                .spawn(async move { render_page(input.file.path(), number) })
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
        let mut buttons = div().flex().items_center().gap_1();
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
                el.child(
                    div().flex_1().min_h_0().w_full().p_2().child(
                        img(page.image.clone())
                            .size_full()
                            .object_fit(ObjectFit::Contain),
                    ),
                )
            })
            .into_any_element()
    }
}
