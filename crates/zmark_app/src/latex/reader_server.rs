//! A private, per-reader origin for PDF.js, its module worker and the open PDF.
//! Routes name packaged assets or a published revision, never a client-supplied filesystem path.
use super::{
    sync::{PdfLocation, Word},
    Pdf,
};
use futures::channel::mpsc::UnboundedSender;
use ring::rand::{SecureRandom, SystemRandom};
use serde::Deserialize;
use serde_json::json;
use std::{
    collections::HashMap,
    fs,
    io::{self, Cursor, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, Instant, SystemTime},
};
use tiny_http::{Header, Method, Request, Response, Server, StatusCode};

#[derive(Clone)]
pub enum Document {
    Compiled(Arc<Pdf>),
    File(PathBuf),
}

impl Document {
    fn path(&self) -> PathBuf {
        match self {
            Self::Compiled(pdf) => pdf.path(),
            Self::File(path) => path.clone(),
        }
    }
    fn name(&self) -> String {
        let path = match self {
            Self::Compiled(pdf) => pdf.main.with_extension("pdf"),
            Self::File(path) => path.clone(),
        };
        path.file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    }
}

pub struct Inverse {
    pub pdf: Arc<Pdf>,
    pub position: PdfLocation,
    pub crop_origin: (f64, f64),
    pub word: Option<Word>,
}

struct State {
    current: Document,
    previous: Option<(u64, Document)>,
    // The embedded pane and browser tabs can finish painting at different times.
    visible: HashMap<String, (u64, Document, Instant)>,
    version: u64,
    file_stamp: Option<(SystemTime, u64)>,
    pending_stamp: Option<(SystemTime, u64)>,
    jump: Option<(u64, PdfLocation, bool)>,
    sequence: u64,
}

impl State {
    fn document(&self, revision: u64) -> Option<&Document> {
        if revision == self.version {
            Some(&self.current)
        } else {
            self.previous
                .as_ref()
                .and_then(|(v, doc)| (*v == revision).then_some(doc))
                .or_else(|| {
                    self.visible
                        .values()
                        .find_map(|(v, doc, _)| (*v == revision).then_some(doc))
                })
        }
    }

    fn note_visible(&mut self, query: &str) {
        self.visible
            .retain(|_, (_, _, seen)| seen.elapsed() < Duration::from_secs(120));
        let Some((client, version)) = query.split_once('&') else {
            return;
        };
        let Some(client) = client
            .strip_prefix("reader=")
            .filter(|id| id.len() == 36 && id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-'))
        else {
            return;
        };
        let Some(version) = version
            .strip_prefix("visible=")
            .and_then(|v| v.parse().ok())
        else {
            return;
        };
        if let Some((previous, _, seen)) = self.visible.get_mut(client) {
            if *previous == version {
                *seen = Instant::now();
                return;
            }
        }
        if let Some(doc @ Document::Compiled(_)) = self.document(version).cloned() {
            self.visible
                .insert(client.to_owned(), (version, doc, Instant::now()));
        }
    }
}

pub struct ReaderServer {
    server: Arc<Server>,
    state: Arc<Mutex<State>>,
    pub url: String,
}

type Assets = zip::ZipArchive<Cursor<&'static [u8]>>;
fn assets() -> &'static Assets {
    static ASSETS: OnceLock<Assets> = OnceLock::new();
    ASSETS.get_or_init(|| {
        Assets::new(Cursor::new(
            &include_bytes!("../../resources/pdfjs/pdfjs-6.2.108.zip")[..],
        ))
        .expect("packaged PDF.js distribution")
    })
}

fn stamp(doc: &Document) -> Option<(SystemTime, u64)> {
    let Document::File(path) = doc else {
        return None;
    };
    let info = fs::metadata(path).ok()?;
    Some((info.modified().ok()?, info.len()))
}

impl ReaderServer {
    pub fn start(document: Document, tx: UnboundedSender<Inverse>) -> io::Result<Self> {
        let server = Arc::new(Server::http(("127.0.0.1", 0)).map_err(io::Error::other)?);
        let mut nonce = [0u8; 24];
        SystemRandom::new()
            .fill(&mut nonce)
            .map_err(|_| io::Error::other("Cannot start private PDF viewer"))?;
        let prefix = format!("/{}/", hex::encode(nonce));
        let authority = server.server_addr().to_string();
        let url = format!("http://{authority}{prefix}web/reader.html");
        let state = Arc::new(Mutex::new(State {
            file_stamp: stamp(&document),
            pending_stamp: None,
            current: document,
            previous: None,
            visible: HashMap::new(),
            version: 1,
            jump: None,
            sequence: 0,
        }));
        let listener = server.clone();
        let shared = state.clone();
        std::thread::Builder::new()
            .name("pdf-reader".into())
            .spawn(move || {
                std::thread::scope(|scope| {
                    for _ in 0..3 {
                        scope.spawn(|| {
                            while let Ok(req) = listener.recv() {
                                let _ = handle(req, &authority, &prefix, &shared, &tx);
                            }
                        });
                    }
                })
            })?;
        Ok(Self { server, state, url })
    }

    pub fn publish(&self, pdf: Arc<Pdf>) {
        let mut state = self.state.lock().unwrap();
        let old = std::mem::replace(&mut state.current, Document::Compiled(pdf));
        state.previous = Some((state.version, old));
        state.version += 1;
        state.jump = None;
    }

    pub fn jump(&self, pos: PdfLocation, absolute: bool) {
        let mut state = self.state.lock().unwrap();
        state.sequence += 1;
        state.jump = Some((state.sequence, pos, absolute));
    }
}

impl Drop for ReaderServer {
    fn drop(&mut self) {
        for _ in 0..3 {
            self.server.unblock();
        }
    }
}

fn header(name: &str, value: &str) -> Header {
    Header::from_bytes(name, value).unwrap()
}
fn send(req: Request, data: Vec<u8>, mime: &str, cache: &str) -> io::Result<()> {
    req.respond(
        Response::from_data(data)
            .with_header(header("Content-Type", mime))
            .with_header(header("Cache-Control", cache))
            .with_header(header("Referrer-Policy", "no-referrer"))
            .with_header(header("X-Content-Type-Options", "nosniff")),
    )
}

#[derive(Deserialize)]
struct Hit {
    version: u64,
    page: usize,
    // Unrotated PDF coordinates with origin at the lower left.
    x: f64,
    y: f64,
    top: f64,
    left: f64,
    word: Option<Word>,
}

fn handle(
    mut req: Request,
    host: &str,
    prefix: &str,
    shared: &Mutex<State>,
    tx: &UnboundedSender<Inverse>,
) -> io::Result<()> {
    let get_header = |name: &'static str| {
        req.headers()
            .iter()
            .find(|h| h.field.equiv(name))
            .map(|h| h.value.as_str())
    };
    let route = req
        .url()
        .split('?')
        .next()
        .and_then(|path| path.strip_prefix(prefix))
        .map(str::to_owned);
    let Some(route) = route.filter(|_| get_header("Host") == Some(host)) else {
        return req.respond(Response::empty(404));
    };
    if req.method() == &Method::Post && route == "source" {
        if get_header("Origin") != Some(&format!("http://{host}"))
            || req.body_length().unwrap_or(usize::MAX) > 8192
        {
            return req.respond(Response::empty(403));
        }
        let hit: Result<Hit, _> = serde_json::from_reader(req.as_reader().take(8193));
        let Ok(hit) = hit else {
            return req.respond(Response::empty(400));
        };
        let state = shared.lock().unwrap();
        if let Some(Document::Compiled(pdf)) = state.document(hit.version) {
            if hit.page > 0 && pdf.has_sync {
                let _ = tx.unbounded_send(Inverse {
                    pdf: pdf.clone(),
                    position: PdfLocation {
                        page: hit.page,
                        x: hit.x,
                        y: hit.y,
                    },
                    crop_origin: (hit.left, hit.top),
                    word: hit.word,
                });
            }
        }
        return req.respond(Response::empty(204));
    }
    if req.method() != &Method::Get && req.method() != &Method::Head {
        return req.respond(Response::empty(405));
    }
    if route == "state" {
        let mut s = shared.lock().unwrap();
        if let Some((_, query)) = req.url().split_once('?') {
            s.note_visible(query);
        }
        let current = stamp(&s.current);
        if current.is_some() && s.file_stamp != current {
            // External compilers may truncate and rewrite a PDF in place.
            // Publish only once its size and timestamp settle across polls.
            if s.pending_stamp == current {
                s.version += 1;
                s.file_stamp = current;
                s.pending_stamp = None;
            } else {
                s.pending_stamp = current;
            }
        } else {
            s.pending_stamp = None;
        }
        let state = json!({
            "version": s.version,
            "name": s.current.name(),
            "sync": matches!(&s.current, Document::Compiled(pdf) if pdf.has_sync),
            "jump": s.jump.map(|(id, p, absolute)| json!({
                "id": id, "page": p.page, "x": p.x, "y": p.y, "absolute": absolute
            }))
        });
        drop(s);
        return send(
            req,
            state.to_string().into_bytes(),
            "application/json",
            "no-store",
        );
    }
    if route.starts_with("document/") {
        let state = shared.lock().unwrap();
        let revision = route
            .strip_prefix("document/")
            .and_then(|s| s.strip_suffix(".pdf"))
            .and_then(|s| s.parse::<u64>().ok());
        let document = revision.and_then(|v| state.document(v));
        let Some(document) = document else {
            return req.respond(Response::empty(404));
        };
        let file = fs::File::open(document.path());
        drop(state);
        return match file {
            Ok(file) => serve_pdf(req, file),
            Err(_) => req.respond(Response::empty(404)),
        };
    }
    let mut archive = assets().clone();
    let mut data = Vec::new();
    match route.as_str() {
        "web/reader.html" => {
            data.extend_from_slice(include_bytes!("../../resources/pdfjs/reader.html"))
        }
        "web/live.js" => data.extend_from_slice(include_bytes!("../../resources/pdfjs/live.js")),
        "web/live.css" => data.extend_from_slice(include_bytes!("../../resources/pdfjs/live.css")),
        "web/zmark.js" => data.extend_from_slice(include_bytes!("../../resources/pdfjs/reader.js")),
        "web/zmark.css" => {
            data.extend_from_slice(include_bytes!("../../resources/pdfjs/reader.css"))
        }
        path => {
            let Ok(mut member) = archive.by_name(path) else {
                return req.respond(Response::empty(404));
            };
            member.read_to_end(&mut data)?;
        }
    }
    if route == "web/viewer.html" {
        let html = String::from_utf8(data).map_err(io::Error::other)?;
        let bridge = concat!(
            "<link rel=\"stylesheet\" href=\"zmark.css\">",
            "<script src=\"zmark.js\"></script>",
            "<script src=\"viewer.mjs\"",
        );
        data = html
            .replace("<script src=\"viewer.mjs\"", bridge)
            .replace(
                "connect-src * blob: data:",
                "connect-src 'self' blob: data:",
            )
            .into_bytes();
    }
    let mime = match Path::new(&route).extension().and_then(|s| s.to_str()) {
        Some("mjs" | "js") => "text/javascript",
        Some("html") => "text/html; charset=utf-8",
        Some("css") => "text/css",
        Some("json") => "application/json",
        Some("ftl") => "text/plain; charset=utf-8",
        Some("svg") => "image/svg+xml",
        Some("wasm") => "application/wasm",
        Some("woff2") => "font/woff2",
        Some("png") => "image/png",
        Some("gif") => "image/gif",
        _ => "application/octet-stream",
    };
    send(req, data, mime, "private, max-age=86400")
}

fn serve_pdf(req: Request, mut file: fs::File) -> io::Result<()> {
    let size = file.metadata()?.len();
    let range = req
        .headers()
        .iter()
        .find(|h| h.field.equiv("Range"))
        .map(|h| h.value.as_str());
    let mut start = 0;
    let mut len = size;
    let mut status = 200;
    let mut headers = vec![
        header("Content-Type", "application/pdf"),
        header("Accept-Ranges", "bytes"),
        header("Cache-Control", "private, no-store"),
    ];
    if let Some(range) = range {
        let bounds = range
            .strip_prefix("bytes=")
            .and_then(|v| v.split_once('-'))
            .and_then(|(a, b)| {
                if a.is_empty() {
                    return Some((
                        size.saturating_sub(b.parse::<u64>().ok()?),
                        size.checked_sub(1)?,
                    ));
                }
                Some((
                    a.parse::<u64>().ok()?,
                    if b.is_empty() {
                        size.checked_sub(1)?
                    } else {
                        b.parse::<u64>().ok()?.min(size.checked_sub(1)?)
                    },
                ))
            });
        let Some((first, last)) = bounds.filter(|(a, b)| a <= b && *b < size) else {
            return req.respond(
                Response::empty(416)
                    .with_header(header("Content-Range", &format!("bytes */{size}"))),
            );
        };
        start = first;
        len = last - first + 1;
        status = 206;
        headers.push(header(
            "Content-Range",
            &format!("bytes {first}-{last}/{size}"),
        ));
    }
    file.seek(SeekFrom::Start(start))?;
    req.respond(Response::new(
        StatusCode(status),
        headers,
        file.take(len),
        usize::try_from(len).ok(),
        None,
    ))
}
