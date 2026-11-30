//! Query the map belonging to the exact PDF snapshot shown in the preview.
use super::{run, tool, Pdf};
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

#[derive(serde::Deserialize)]
pub struct Word {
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
    pub fn page_origin(&self, page: usize) -> Option<(f64, f64)> {
        super::pages::media_origin(&self.path(), page)
    }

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

    pub fn source_at(&self, pos: PdfLocation, word: Option<Word>) -> io::Result<SourceLocation> {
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
                word,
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
