use super::{
    reader_server::{Document, Inverse, ReaderServer},
    sync::PdfLocation,
    Pdf,
};
use futures::channel::mpsc::{self, UnboundedReceiver};
use gpui::{prelude::*, *};
use gpui_webview::WebView;
use std::{
    cell::Cell,
    io,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
};

pub struct Reader {
    server: ReaderServer,
    web: Option<Entity<WebView>>,
    focused: Rc<Cell<bool>>,
}

enum ReaderAction {
    OpenDocument,
    OpenLink(String),
    CopyText(String),
}

impl Reader {
    pub fn new(
        doc: Document,
        window: &mut Window,
        cx: &mut App,
    ) -> io::Result<(Self, UnboundedReceiver<Inverse>)> {
        let (tx, rx) = mpsc::unbounded();
        let server = ReaderServer::start(doc, tx)?;
        let url = server.url.clone();
        let viewer_url = format!("{}/viewer.html?file=", url.rsplit_once('/').unwrap().0);
        let focused = Rc::new(Cell::new(false));
        let web_focus = focused.clone();
        let (actions, mut events) = mpsc::unbounded();
        let web_actions = actions.clone();
        use futures::StreamExt;
        cx.spawn(async move |cx| {
            while let Some(action) = events.next().await {
                cx.update(|cx| match action {
                    ReaderAction::OpenDocument => {
                        cx.dispatch_action(&crate::actions::OpenFileDialog)
                    }
                    ReaderAction::OpenLink(url) => cx.open_url(&url),
                    ReaderAction::CopyText(text) => {
                        cx.write_to_clipboard(ClipboardItem::new_string(text))
                    }
                });
            }
        })
        .detach();
        let builder = wry::WebViewBuilder::new()
            .with_focused(false)
            .with_url(&server.url)
            .with_ipc_handler(move |req| match req.body().as_str() {
                "focus" => web_focus.set(true),
                "blur" => web_focus.set(false),
                "open" => {
                    let _ = web_actions.unbounded_send(ReaderAction::OpenDocument);
                }
                msg => {
                    if let Some(text) = msg.strip_prefix("copy:").filter(|s| !s.is_empty()) {
                        let _ = web_actions.unbounded_send(ReaderAction::CopyText(text.to_owned()));
                    }
                }
            })
            .with_navigation_handler(move |target| {
                let page = target.split('#').next().unwrap_or_default();
                page == "about:blank" || page == url || page == viewer_url
            })
            .with_new_window_req_handler(move |url, _| {
                if url.starts_with("https://")
                    || url.starts_with("http://")
                    || url.starts_with("mailto:")
                {
                    let _ = actions.unbounded_send(ReaderAction::OpenLink(url));
                }
                wry::NewWindowResponse::Deny
            });
        let web = match WebView::build(builder, window, cx) {
            Ok(web) => Some(cx.new(|_| web)),
            Err(err) => {
                eprintln!("Could not embed the PDF reader: {err}");
                None
            }
        };
        Ok((
            Self {
                server,
                web,
                focused,
            },
            rx,
        ))
    }

    pub fn open_in_browser(&self, cx: &App) {
        cx.open_url(&self.server.url);
    }

    pub fn publish(&self, pdf: Arc<Pdf>, cx: &App) {
        self.server.publish(pdf);
        self.refresh(cx);
    }
    pub fn jump(&self, pos: PdfLocation, absolute: bool, cx: &App) {
        self.server.jump(pos, absolute);
        self.refresh(cx);
    }
    fn refresh(&self, cx: &App) {
        self.evaluate("window.zmarkRefreshPDF?.()", cx);
    }
    fn evaluate(&self, script: &str, cx: &App) {
        if let Some(web) = &self.web {
            let _ = web.read(cx).evaluate_script(script);
        }
    }
    pub fn is_focused(&self) -> bool {
        self.focused.get()
    }
    pub fn copy_selection(&self, cx: &App) {
        self.evaluate("window.zmarkCopySelection?.()", cx);
    }
    pub fn find(&self, cx: &App) {
        self.evaluate("window.zmarkFind?.()", cx);
    }
    pub fn focus_editor(&self, cx: &App) {
        self.focused.set(false);
        if let Some(web) = &self.web {
            let _ = web.read(cx).focus_parent();
        }
    }
    pub fn visible(&self, visible: bool, cx: &App) {
        if !visible {
            self.focused.set(false);
        }
        if let Some(web) = &self.web {
            let view = web.read(cx);
            if view.visible() != visible {
                let _ = view.set_visible(visible);
            }
        }
    }
    pub fn element(&self, open_label: &'static str) -> AnyElement {
        if let Some(web) = &self.web {
            return web.clone().into_any_element();
        }
        let url = self.server.url.clone();
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_2()
            .items_center()
            .justify_center()
            .child(
                div()
                    .id("open-browser-pdf")
                    .px_3()
                    .py_1()
                    .border_1()
                    .rounded_md()
                    .cursor_pointer()
                    .child(open_label)
                    .on_click(move |_, _, cx| cx.open_url(&url)),
            )
            .into_any_element()
    }
}

pub fn is_pdf(path: &Path) -> bool {
    path.extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("pdf"))
}

struct FileWindow {
    reader: io::Result<Reader>,
    browser_label: &'static str,
    focus: FocusHandle,
}
impl Render for FileWindow {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let content = match &self.reader {
            Ok(reader) => reader.element(self.browser_label),
            Err(err) => div().p_3().child(err.to_string()).into_any_element(),
        };
        div()
            .size_full()
            .track_focus(&self.focus)
            .on_action(|_: &crate::actions::CloseActiveDoc, window, _| window.remove_window())
            .child(content)
    }
}

pub fn open_file(path: PathBuf, label: &'static str, cx: &mut App) -> io::Result<()> {
    std::fs::File::open(&path)?;
    let title = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let bounds = Bounds::centered(None, size(px(900.), px(760.)), cx);
    cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            ..Default::default()
        },
        move |window, cx| {
            window.set_window_title(&title);
            let reader = Reader::new(Document::File(path), window, cx).map(|(r, _)| r);
            let focus = cx.focus_handle();
            window.focus(&focus, cx);
            cx.new(|_| FileWindow {
                reader,
                browser_label: label,
                focus,
            })
        },
    )
    .map(|_| ())
    .map_err(io::Error::other)
}
