//! Query the map belonging to the exact PDF snapshot shown in the preview.
use super::{pages::Geometry, run, tool, Pdf};
use std::{
    io,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};
use zmark_core::file_ops::is_latex_source;

pub struct SourceLocation {
    pub path: PathBuf,
    line: usize,
    column: usize,
    word: Option<Word>,
}

struct Word {
    text: String,
    character: usize,
    before: String,
    after: String,
}

fn tokens(text: &str) -> impl DoubleEndedIterator<Item = &str> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
}

impl SourceLocation {
    /// SyncTeX frequently reports only a paragraph line. Match a literal PDF word
    /// near that line when possible; generated equations and labels keep the map's position.
    pub fn cursor(&self, lines: &[String]) -> (usize, usize) {
        let line = self.line.min(lines.len().saturating_sub(1));
        let Some(word) = self.word.as_ref().filter(|w| !w.text.is_empty()) else {
            return (line, self.column);
        };
        let mut best = None;
        for (row, text) in lines
            .iter()
            .enumerate()
            .take(line.saturating_add(4))
            .skip(line.saturating_sub(3))
        {
            for (byte, token) in text.match_indices(&word.text) {
                let after = &text[byte + token.len()..];
                let before = &text[..byte];
                let joins = |a: Option<char>, b: Option<char>| {
                    a.is_some_and(|c| c.is_ascii_alphanumeric())
                        && b.is_some_and(|c| c.is_ascii_alphanumeric())
                };
                if joins(before.chars().next_back(), token.chars().next())
                    || joins(token.chars().next_back(), after.chars().next())
                {
                    continue;
                }
                let col = before.chars().count();
                // Adjacent words distinguish repeated occurrences on long TeX source lines.
                let neighbors = tokens(before)
                    .rev()
                    .zip(tokens(&word.before).rev())
                    .take(3)
                    .take_while(|(a, b)| a == b)
                    .count()
                    + tokens(after)
                        .zip(tokens(&word.after))
                        .take(3)
                        .take_while(|(a, b)| a == b)
                        .count();
                let score = (
                    usize::MAX - neighbors,
                    row.abs_diff(line),
                    col.abs_diff(self.column),
                );
                if best.is_none_or(|(prev, _)| score < prev) {
                    best = Some((score, (row, col + word.character)));
                }
            }
        }
        best.map_or((line, self.column), |(_, pos)| pos)
    }
}

#[derive(Clone, Copy)]
pub struct PdfLocation {
    pub page: usize,
    pub x: f64,
    pub y: f64,
}

fn field<'a>(record: &'a str, key: &str) -> Option<&'a str> {
    record.lines().find_map(|line| line.strip_prefix(key))
}

impl Pdf {
    fn query(&self, action: &str, args: &[&std::ffi::OsStr]) -> io::Result<String> {
        run(
            tool("synctex")?
                .current_dir(&self.work)
                .env_remove("SYNCTEX_EDITOR")
                .env_remove("SYNCTEX_VIEWER")
                .arg(action)
                .args(args),
            &AtomicBool::new(false),
        )
    }

    fn source_path(&self, input: &Path) -> Option<PathBuf> {
        let path = self.work.join(input);
        // Preserve the original filename even when an unopened chapter is staged as a symlink.
        let path = if let Ok(relative) = path.strip_prefix(&self.staged) {
            self.base.join(relative)
        } else {
            path
        }
        .canonicalize()
        .ok()?;
        (path.starts_with(&self.base) && is_latex_source(&path) && path.is_file()).then_some(path)
    }

    pub fn source_at(&self, pos: PdfLocation, geometry: Geometry) -> io::Result<SourceLocation> {
        let mut arg = std::ffi::OsString::from(format!("{}:{:.4}:{:.4}:", pos.page, pos.x, pos.y));
        arg.push(self.path());
        let output = self.query("edit", &["-o".as_ref(), &arg])?;
        for record in output.split("Input:").skip(1) {
            let Some(path) = record
                .lines()
                .next()
                .and_then(|raw| self.source_path(Path::new(raw)))
            else {
                continue;
            };
            let Some(line) = field(record, "Line:")
                .and_then(|s| s.parse::<usize>().ok())
                .and_then(|n| n.checked_sub(1))
            else {
                continue;
            };
            let column = field(record, "Column:")
                .and_then(|s| s.parse::<usize>().ok())
                .unwrap_or(0);
            return Ok(SourceLocation {
                path,
                line,
                column,
                word: clicked_word(&self.path(), pos, geometry),
            });
        }
        Err(io::Error::other(
            "SyncTeX: no editable source at this position",
        ))
    }

    pub fn locate(&self, path: &Path, line: usize, col: usize) -> io::Result<PdfLocation> {
        let root = self.main.parent().unwrap();
        let relative = path.strip_prefix(root).ok();
        let stage = self
            .staged
            .join(path.strip_prefix(&self.base).unwrap_or(path));
        let pdf = self.path();
        for candidate in [Some(stage.as_path()), Some(path), relative]
            .into_iter()
            .flatten()
        {
            let mut arg = std::ffi::OsString::from(format!("{}:{col}:", line + 1));
            arg.push(candidate);
            let output = self.query(
                "view",
                &["-i".as_ref(), &arg, "-o".as_ref(), pdf.as_os_str()],
            )?;
            if let Some((page, (x, y))) = field(&output, "Page:").and_then(|s| s.parse().ok()).zip(
                field(&output, "x:")
                    .and_then(|s| s.parse().ok())
                    .zip(field(&output, "y:").and_then(|s| s.parse().ok())),
            ) {
                return Ok(PdfLocation { page, x, y });
            }
        }
        Err(io::Error::other(
            "SyncTeX: no PDF position for this source line",
        ))
    }
}

#[cfg(target_os = "macos")]
#[link(name = "PDFKit", kind = "framework")]
extern "C" {}

#[cfg(target_os = "macos")]
fn clicked_word(path: &Path, pos: PdfLocation, geom: Geometry) -> Option<Word> {
    use cocoa::{
        base::{id, nil, NO},
        foundation::{NSPoint, NSRange, NSRect, NSString},
    };
    use objc::{class, msg_send, sel, sel_impl};
    use std::{
        ffi::{CStr, CString},
        os::unix::ffi::OsStrExt,
    };
    let path = CString::new(path.as_os_str().as_bytes()).ok()?;
    let (x, y) = geom.pdf_point(pos.x, pos.y);
    objc::rc::autoreleasepool(|| unsafe {
        let url: id = msg_send![class!(NSURL), fileURLWithFileSystemRepresentation:path.as_ptr() isDirectory:NO relativeToURL:nil];
        let alloc: id = msg_send![class!(PDFDocument), alloc];
        let doc: id = msg_send![alloc, initWithURL:url];
        let doc: id = msg_send![doc, autorelease];
        let page: id = msg_send![doc, pageAtIndex:pos.page-1];
        if page == nil {
            return None;
        }
        let point = NSPoint::new(x, y);
        let selected: id = msg_send![page, selectionForWordAtPoint:point];
        let ranges: usize = msg_send![selected, numberOfTextRangesOnPage:page];
        if ranges == 0 {
            return None;
        }
        let string: id = msg_send![selected, string];
        if string == nil {
            return None;
        }
        let utf8 = string.UTF8String();
        if utf8.is_null() {
            return None;
        }
        let text = CStr::from_ptr(utf8).to_str().ok()?.to_owned();
        let range: NSRange = msg_send![selected, rangeAtIndex:0usize onPage:page];
        let mut utf16 = 0;
        let mut character = 0;
        // PDFKit's characterIndexAtPoint uses a different order on some
        // multi-column pages. The word selection and its subranges share an order.
        for (i, ch) in text.chars().take(256).enumerate() {
            let len = ch.len_utf16() as _;
            if utf16 + len > range.length {
                break;
            }
            let glyph_range = NSRange::new(range.location + utf16, len);
            let glyph: id = msg_send![page, selectionForRange:glyph_range];
            let bounds: NSRect = msg_send![glyph, boundsForPage:page];
            if x >= bounds.origin.x
                && x <= bounds.origin.x + bounds.size.width
                && y >= bounds.origin.y
                && y <= bounds.origin.y + bounds.size.height
            {
                character = i;
                break;
            }
            utf16 += len;
        }
        let full: id = msg_send![page, string];
        let context = |r: NSRange| -> String {
            let part: id = msg_send![full,substringWithRange:r];
            let utf8 = part.UTF8String();
            if utf8.is_null() {
                String::new()
            } else {
                CStr::from_ptr(utf8).to_string_lossy().into_owned()
            }
        };
        let length: cocoa::foundation::NSUInteger = msg_send![full, length];
        let start = range.location.saturating_sub(80);
        let end = range.location.saturating_add(range.length);
        let (before, after) = if end <= length {
            (
                context(NSRange::new(start, range.location - start)),
                context(NSRange::new(end, (length - end).min(80))),
            )
        } else {
            (String::new(), String::new())
        };
        Some(Word {
            text,
            character,
            before,
            after,
        })
    })
}

#[cfg(not(target_os = "macos"))]
fn clicked_word(path: &Path, pos: PdfLocation, geom: Geometry) -> Option<Word> {
    // pdftotext's bounding boxes use the displayed media box at 72 dpi.
    let (x, y) = geom.display_media_point(pos.x, pos.y);
    let page = pos.page.to_string();
    let xml = run(
        tool("pdftotext")
            .ok()?
            .args(["-f", &page, "-l", &page, "-bbox"])
            .arg(path)
            .arg("-"),
        &AtomicBool::new(false),
    )
    .ok()?;
    let doc = roxmltree::Document::parse_with_options(
        &xml,
        roxmltree::ParsingOptions {
            allow_dtd: true,
            ..Default::default()
        },
    )
    .ok()?;
    doc.descendants()
        .filter(|n| n.has_tag_name("word"))
        .find_map(|n| {
            let edge = |name| n.attribute(name)?.parse::<f64>().ok();
            let (left, top, right, bottom) =
                (edge("xMin")?, edge("yMin")?, edge("xMax")?, edge("yMax")?);
            if x < left || x > right || y < top || y > bottom {
                return None;
            }
            Some(Word {
                text: n.text()?.to_owned(),
                character: 0,
                before: String::new(),
                after: String::new(),
            })
        })
}
