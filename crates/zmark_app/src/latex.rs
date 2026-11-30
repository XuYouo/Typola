//! Build real PDFs from editor buffers in a private latexmk working directory.
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use tempfile::{NamedTempFile, TempDir};
use zmark_core::config::LatexEngine;
use zmark_core::file_ops::is_tex_document;

pub mod highlight;
mod pages;
pub(crate) mod reader;
mod reader_server;
pub use reader::{is_pdf, open_file as open_pdf_file};
pub(crate) use reader_server::{Document as ReaderDocument, Inverse};
pub(crate) mod sync;

pub struct Snapshot {
    pub active: PathBuf,
    pub workspace: Option<PathBuf>,
    pub preview_main: Option<PathBuf>,
    pub buffers: HashMap<PathBuf, String>,
}

fn directive<'a>(source: &'a str, key: &str) -> Option<&'a str> {
    source.lines().take(64).find_map(|line| {
        let line = line
            .trim_start_matches('\u{feff}')
            .trim_start()
            .strip_prefix('%')?
            .trim_start();
        let (name, value) = line.strip_prefix('!')?.split_once('=')?;
        let mut words = name.split_whitespace();
        (words.next()?.eq_ignore_ascii_case("tex")
            && words.next()?.eq_ignore_ascii_case(key)
            && words.next().is_none())
        .then(|| value.trim().trim_matches('"'))
    })
}

fn standalone(text: &str) -> bool {
    text.lines().any(|l| {
        l.split('%')
            .next()
            .unwrap_or("")
            .trim_start()
            .starts_with(r"\documentclass")
    })
}

// Resolve the common literal include forms. Macro-generated paths can use an
// explicit root directive when several documents share a directory.
fn mentions_input(source: &str, relative: &Path) -> bool {
    source.lines().any(|line| {
        let code = line.split('%').next().unwrap_or("");
        code.split('\\').skip(1).any(|command| {
            let Some((name, args)) = command.split_once('{') else {
                return false;
            };
            let ext = match name.trim() {
                "input" | "include" | "subfile" => "tex",
                "bibliography" | "addbibresource" => "bib",
                "usepackage" | "RequirePackage" => "sty",
                "bibliographystyle" => "bst",
                _ => return false,
            };
            let Some((args, _)) = args.split_once('}') else {
                return false;
            };
            args.split(',').any(|value| {
                let mut path = PathBuf::from(value.trim().trim_start_matches("./"));
                if path.extension().is_none() {
                    path.set_extension(ext);
                }
                path == relative
            })
        })
    })
}

impl Snapshot {
    fn header(&self, path: &Path) -> io::Result<String> {
        if let Some(text) = self.buffers.get(path) {
            return Ok(text.lines().take(200).collect::<Vec<_>>().join("\n"));
        }
        let mut bytes = Vec::new();
        fs::File::open(path)?
            .take(64 * 1024)
            .read_to_end(&mut bytes)?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }

    pub fn main_file(&self) -> io::Result<PathBuf> {
        let parent = self
            .active
            .parent()
            .ok_or_else(|| io::Error::other("Missing TeX project directory"))?;
        let mut target = self.active.clone();
        let mut followed = HashSet::new();
        loop {
            let source = self.header(&target)?;
            let Some(root) = directive(&source, "root") else {
                // A chapter reached through inverse search already belongs to this PDF,
                // even when several main documents include the same chapter.
                if target == self.active {
                    if let Some(main) = self.preview_main.as_ref().filter(|p| p.is_file()) {
                        return Ok(main.clone());
                    }
                }
                if target != self.active || (is_tex_document(&target) && standalone(&source)) {
                    return Ok(target);
                }
                break;
            };
            let mut next = target.parent().unwrap().join(root);
            if next.extension().is_none() {
                next.set_extension("tex");
            }
            let next = next.canonicalize().map_err(|err| {
                io::Error::other(format!("% !TeX root = {}: {err}", next.display()))
            })?;
            if !next.is_file() || !is_tex_document(&next) {
                return Err(io::Error::other(
                    "% !TeX root must identify a TeX source file",
                ));
            }
            if next == target {
                return Ok(target);
            }
            if !followed.insert(target) || followed.len() > 16 {
                return Err(io::Error::other(
                    "Check the chain of % !TeX root directives",
                ));
            }
            target = next;
        }
        for (depth, dir) in parent.ancestors().enumerate() {
            if self
                .workspace
                .as_ref()
                .map_or(depth > 2 || dir.parent().is_none(), |root| {
                    !dir.starts_with(root)
                })
            {
                break;
            }
            let mut candidates = Vec::new();
            let mut including = Vec::new();
            for entry in fs::read_dir(dir)?.flatten() {
                let path = entry.path();
                if !is_tex_document(&path) || !entry.file_type().is_ok_and(|t| t.is_file()) {
                    continue;
                }
                let Ok(source) = self.header(&path) else {
                    continue;
                };
                if standalone(&source) {
                    let relative = self.active.strip_prefix(dir).unwrap();
                    if mentions_input(&source, relative) {
                        including.push(path.clone());
                    }
                    candidates.push(path);
                }
            }
            if including.len() == 1 {
                return Ok(including.remove(0));
            }
            match candidates.len() {
                0 => continue,
                1 => return Ok(candidates.remove(0)),
                _ => {
                    return Err(io::Error::other(
                        "Multiple main files. Set % !TeX root = path/to/main.tex",
                    ))
                }
            }
        }
        if is_tex_document(&self.active) {
            Ok(self.active.clone())
        } else {
            Err(io::Error::other(
                "Set % !TeX root = path/to/main.tex to preview this file",
            ))
        }
    }
}

pub struct Pdf {
    directory: TempDir,
    staged: PathBuf,
    work: PathBuf,
    base: PathBuf,
    pub engine: LatexEngine,
    pub has_sync: bool,
    pub main: PathBuf,
}

impl Pdf {
    pub fn path(&self) -> PathBuf {
        self.directory.path().join("preview.pdf")
    }

    pub fn export(&self, destination: &Path) -> io::Result<()> {
        if !destination
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"))
        {
            return Err(io::Error::other("Choose a filename ending in .pdf"));
        }
        let mut temp = NamedTempFile::new_in(destination.parent().unwrap_or(Path::new(".")))?;
        io::copy(&mut fs::File::open(self.path())?, &mut temp)?;
        temp.persist(destination)?;
        Ok(())
    }
}

struct BuildDirectory {
    dir: TempDir,
    main: PathBuf,
    had_bibliography_overlay: bool,
    last_engine: Option<LatexEngine>,
}

#[derive(Default)]
pub struct Compiler {
    build: Option<BuildDirectory>,
}

impl Compiler {
    pub fn compile(
        &mut self,
        mut input: Snapshot,
        overrides: &std::collections::BTreeMap<PathBuf, LatexEngine>,
        cancel: &AtomicBool,
    ) -> io::Result<Pdf> {
        let main = input.main_file()?;
        let project = main
            .parent()
            .ok_or_else(|| io::Error::other("Missing project directory"))?;
        let header = input.header(&main)?;
        let explicit = match overrides.get(&main) {
            Some(engine) => Some(*engine),
            None => directive(&header, "program")
                .map(parse_engine)
                .transpose()?,
        };
        if self.build.as_ref().is_none_or(|b| b.main != main) {
            self.build = Some(BuildDirectory {
                dir: tempfile::tempdir()?,
                main: main.clone(),
                had_bibliography_overlay: false,
                last_engine: None,
            });
        }
        let build = self.build.as_mut().unwrap();
        // Mirror the path from the workspace to the main file so ../chapter and
        // ../bibliography references can also resolve to unsaved sibling buffers.
        let base = input
            .workspace
            .as_deref()
            .filter(|p| main.starts_with(p) && input.active.starts_with(p))
            .or_else(|| project.ancestors().find(|p| input.active.starts_with(p)))
            .unwrap_or(project);
        // Keep the exact inputs and their SyncTeX paths alive with the displayed PDF.
        let directory = tempfile::tempdir()?;
        let sources = directory.path().canonicalize()?.join("inputs");
        let work = sources.join(project.strip_prefix(base).unwrap());
        if !input.buffers.contains_key(&main) {
            input
                .buffers
                .insert(main.clone(), fs::read_to_string(&main)?);
        }
        let mut directories = HashSet::new();
        let mut has_bibliography_overlay = false;
        // Materialize all editor buffers before adding links. No editor write
        // or subsequent build can follow a stale link into the original tree.
        for (path, text) in input.buffers {
            let Ok(relative) = path.strip_prefix(base) else {
                continue;
            };
            let staged = sources.join(relative);
            fs::create_dir_all(staged.parent().unwrap())?;
            fs::write(staged, text)?;
            has_bibliography_overlay |= is_bibliography_input(&path);
            directories.extend(
                path.ancestors()
                    .skip(1)
                    .take_while(|p| p.starts_with(base))
                    .map(Path::to_owned),
            );
        }
        // Kpathsea bypasses TEXINPUTS for explicit ./ and ../ references.
        // Project only the directories split by editor buffers; whole untouched
        // directories (e.g. figures/) occupy one link, regardless of their size.
        for dir in directories {
            let dest = sources.join(dir.strip_prefix(base).unwrap());
            for entry in fs::read_dir(&dir)?.flatten() {
                if cancel.load(Ordering::Relaxed) {
                    return Err(io::Error::other("Cancelled"));
                }
                let name = entry.file_name();
                let path = entry.path();
                if name.to_string_lossy().starts_with('.')
                    || build.dir.path().starts_with(&path)
                    || directory.path().starts_with(&path)
                    || (dir == project && job_output(&main, &path))
                {
                    continue;
                }
                let dest = dest.join(name);
                if dest.exists() {
                    continue;
                }
                link_input(&path, &dest)?;
            }
        }
        let bibliography_changed = has_bibliography_overlay || build.had_bibliography_overlay;
        build.had_bibliography_overlay = has_bibliography_overlay;
        let first = explicit
            .or(build.last_engine)
            .or_else(|| previous_engine(&main))
            .unwrap_or(LatexEngine::Lua);
        let mut engine = first;
        let mut tried = Vec::new();
        loop {
            tried.push(engine);
            let out = build.dir.path().join(engine.label());
            fs::create_dir_all(&out)?;
            let job = out.join(main.file_name().unwrap());
            let mut cmd = tool("latexmk")?;
            cmd.current_dir(&work).args([
                "-norc",
                if bibliography_changed { "-g" } else { "-gt" },
                match engine {
                    LatexEngine::Pdf => "-pdf",
                    LatexEngine::Xe => "-xelatex",
                    LatexEngine::Lua => "-lualatex",
                },
                "-synctex=1",
                "-no-shell-escape",
                "-interaction=nonstopmode",
                "-halt-on-error",
                "-file-line-error",
            ]);
            cmd.arg(format!("-outdir={}", out.display()))
                .arg(Path::new(".").join(main.file_name().unwrap()));
            for key in ["TEXINPUTS", "BIBINPUTS", "BSTINPUTS", "LUAINPUTS"] {
                let mut paths = vec![PathBuf::from("."), work.clone(), project.to_owned()];
                if let Some(existing) = std::env::var_os(key) {
                    paths.extend(std::env::split_paths(&existing));
                }
                paths.push(PathBuf::new());
                cmd.env(key, std::env::join_paths(paths).map_err(io::Error::other)?);
            }
            if let Err(err) = run(&mut cmd, cancel) {
                let log = fs::File::open(job.with_extension("log"))
                    .and_then(|mut f| tail(&mut f))
                    .unwrap_or_default();
                let detail = diagnostic(&log).unwrap_or_else(|| err.to_string());
                if explicit.is_none() && !cancel.load(Ordering::Relaxed) {
                    if let Some(next) =
                        compatible_engine(&detail, engine).filter(|e| !tried.contains(e))
                    {
                        engine = next;
                        continue;
                    }
                }
                self.build = None;
                return Err(io::Error::other(format!("{} · {detail}", engine.label())));
            }
            fs::copy(
                job.with_extension("pdf"),
                directory.path().join("preview.pdf"),
            )?;
            // A document may explicitly disable SyncTeX. Its PDF can still be read and exported.
            let has_sync = match fs::copy(
                job.with_extension("synctex.gz"),
                directory.path().join("preview.synctex.gz"),
            ) {
                Ok(_) => true,
                Err(e) if e.kind() == io::ErrorKind::NotFound => false,
                Err(e) => return Err(e),
            };
            if explicit.is_none() {
                build.last_engine = Some(engine);
            }
            return Ok(Pdf {
                directory,
                staged: sources,
                has_sync,
                work,
                base: base.to_owned(),
                engine,
                main,
            });
        }
    }
}

fn parse_engine(name: &str) -> io::Result<LatexEngine> {
    [LatexEngine::Pdf, LatexEngine::Xe, LatexEngine::Lua]
        .into_iter()
        .find(|e| e.label().eq_ignore_ascii_case(name))
        .ok_or_else(|| io::Error::other(format!("Unsupported TeX engine: {name}")))
}

fn previous_engine(main: &Path) -> Option<LatexEngine> {
    let mut file = fs::File::open(main.with_extension("log")).ok()?;
    let mut header = [0; 128];
    let n = file.read(&mut header).ok()?;
    let header = String::from_utf8_lossy(&header[..n]);
    let engine = if header.starts_with("This is XeTeX") {
        LatexEngine::Xe
    } else if header.starts_with("This is pdfTeX") {
        LatexEngine::Pdf
    } else if header.starts_with("This is Lua") {
        LatexEngine::Lua
    } else {
        return None;
    };
    tail(&mut file)
        .ok()?
        .contains("Output written on ")
        .then_some(engine)
}

fn job_output(main: &Path, input: &Path) -> bool {
    let Some(stem) = main.file_stem().and_then(|s| s.to_str()) else {
        return false;
    };
    let suffix = input
        .file_name()
        .and_then(|s| s.to_str())
        .and_then(|s| s.strip_prefix(stem));
    matches!(
        suffix,
        Some(
            ".aux"
                | ".pdf"
                | ".xdv"
                | ".dvi"
                | ".out"
                | ".log"
                | ".synctex.gz"
                | ".toc"
                | ".lof"
                | ".lot"
                | ".fls"
                | ".fdb_latexmk"
                | ".blg"
                | ".bcf"
                | ".run.xml"
        )
    )
}

fn diagnostic(log: &str) -> Option<String> {
    let mut lines = log.lines().skip_while(|l| {
        !(l.starts_with('!')
            || l.contains(" Error:")
            || l.contains(": Undefined control sequence")
            || l.contains(": Missing "))
    });
    let first = lines.next()?;
    let mut diagnostic = first.to_owned();
    for line in lines.take(12) {
        if line.starts_with("Here is how much") || line.starts_with("!  ==>") {
            break;
        }
        if !line.trim().is_empty() {
            diagnostic.push('\n');
            diagnostic.extend(line.chars().take(300));
        }
        if line.starts_with("l.") {
            break;
        }
    }
    Some(diagnostic)
}

fn compatible_engine(detail: &str, engine: LatexEngine) -> Option<LatexEngine> {
    let d = detail.to_ascii_lowercase();
    if engine != LatexEngine::Pdf
        && d.contains("undefined control sequence")
        && [
            r"\pdfpage",
            r"\pdfoutput",
            r"\pdfminorversion",
            r"\pdfinfo",
            r"\pdfobj",
        ]
        .iter()
        .any(|primitive| d.contains(primitive))
    {
        Some(LatexEngine::Pdf)
    } else if engine != LatexEngine::Xe
        && (d.contains("xetex")
            || d.contains("xelatex")
            || d.contains("fontspec")
            || d.contains("unicode character"))
    {
        Some(LatexEngine::Xe)
    } else if engine != LatexEngine::Lua && (d.contains("luatex") || d.contains("lualatex")) {
        Some(LatexEngine::Lua)
    } else {
        None
    }
}

#[cfg(unix)]
fn link_input(path: &Path, dest: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(path, dest)
}

#[cfg(windows)]
fn link_input(path: &Path, dest: &Path) -> io::Result<()> {
    if path.is_dir() {
        junction::create(path, dest)
    } else if path.is_file() {
        // Developer Mode allows symlinks. NTFS hard links work without it on
        // the same volume; copy when the temporary directory is on another drive.
        std::os::windows::fs::symlink_file(path, dest)
            .or_else(|_| fs::hard_link(path, dest))
            .or_else(|_| fs::copy(path, dest).map(|_| ()))
    } else {
        Ok(())
    }
}

fn is_bibliography_input(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("bib") || ext.eq_ignore_ascii_case("bst"))
}

fn tool(name: &str) -> io::Result<Command> {
    let mut dirs: Vec<_> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    #[cfg(target_os = "macos")]
    dirs.extend(["/Library/TeX/texbin", "/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from));
    let exe = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    let path = dirs
        .iter()
        .filter(|d| d.is_absolute())
        .map(|d| d.join(&exe))
        .find(|p| p.is_file())
        .ok_or_else(|| {
            io::Error::other(format!(
                "Missing {name}. Install {} and reopen ZMark.",
                if matches!(name, "latexmk" | "synctex") {
                    "TeX Live (MacTeX on macOS)"
                } else {
                    "Poppler"
                }
            ))
        })?;
    let mut cmd = Command::new(path);
    cmd.env(
        "PATH",
        std::env::join_paths(dirs).map_err(io::Error::other)?,
    );
    Ok(cmd)
}

fn tail(file: &mut fs::File) -> io::Result<String> {
    let len = file.metadata()?.len();
    file.seek(SeekFrom::Start(len.saturating_sub(64 * 1024)))?;
    let mut buf = Vec::new();
    file.read_to_end(&mut buf)?;
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

fn run(cmd: &mut Command, cancel: &AtomicBool) -> io::Result<String> {
    let mut log = tempfile::tempfile()?;
    cmd.stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log.try_clone()?);
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(cmd, 0);
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(cmd, 0x08000000);
    let mut child = cmd.spawn()?;
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            let output = tail(&mut log)?;
            if status.success() {
                return Ok(output);
            }
            let lines = output.lines().rev().take(10).collect::<Vec<_>>();
            return Err(io::Error::other(
                lines.into_iter().rev().collect::<Vec<_>>().join("\n"),
            ));
        }
        if cancel.load(Ordering::Relaxed) || start.elapsed() > Duration::from_secs(120) {
            // latexmk starts a TeX engine and may also start a bibliography tool.
            #[cfg(unix)]
            unsafe {
                libc::kill(-(child.id() as i32), libc::SIGKILL);
            }
            #[cfg(windows)]
            {
                let _ = Command::new("taskkill")
                    .args(["/F", "/T", "/PID", &child.id().to_string()])
                    .output();
            }
            let _ = child.kill();
            let _ = child.wait();
            return Err(io::Error::other("TeX build cancelled or exceeded 120 s"));
        }
        std::thread::sleep(Duration::from_millis(35));
    }
}
