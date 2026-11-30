//! TextMate grammars from LaTeX Workshop 10.20.1 and the token rules of VS Code's
//! 2026 themes, including inherited rules. Keep syntax work off the GPUI thread.
use irosashi::{FontStyle, Registry, RegistryBuilder, Session, StateStack, Theme, TokenizeOptions};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, OnceLock};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TexStyle {
    pub color: Option<u32>,
    pub font: FontStyle,
}

#[derive(Clone)]
struct Run {
    end: usize,
    style: TexStyle,
}

#[derive(Default)]
pub struct Highlighted {
    source: Arc<Vec<String>>,
    runs: Vec<Arc<[Run]>>,
}

impl Highlighted {
    pub fn runs<'a>(
        &'a self,
        row: usize,
        text: &'a str,
    ) -> Option<impl Iterator<Item = (&'a str, TexStyle)>> {
        if self.source.get(row)? != text {
            return None;
        }
        let mut start = 0;
        Some(self.runs.get(row)?.iter().map(move |run| {
            let slice = &text[start..run.end];
            start = run.end;
            (slice, run.style)
        }))
    }

    pub fn is_current(&self, source: &Arc<Vec<String>>) -> bool {
        Arc::ptr_eq(&self.source, source)
    }
}

fn registry() -> &'static Arc<Registry> {
    static REGISTRY: OnceLock<Arc<Registry>> = OnceLock::new();
    REGISTRY.get_or_init(|| {
        let mut builder = RegistryBuilder::without_bundled_assets().without_default_tables();
        for (name, bytes) in [
            (
                "latex",
                &include_bytes!("../../resources/tex/LaTeX.json")[..],
            ),
            ("tex", include_bytes!("../../resources/tex/TeX.json")),
            ("bibtex", include_bytes!("../../resources/tex/Bibtex.json")),
            (
                "bst",
                include_bytes!("../../resources/tex/BibTeX-style.json"),
            ),
            ("doctex", include_bytes!("../../resources/tex/DocTeX.json")),
        ] {
            builder = builder.grammar(name, bytes).expect("bundled TeX grammar");
        }
        Arc::new(
            builder
                .theme(
                    "light",
                    &include_bytes!("../../resources/tex/2026-light.json")[..],
                )
                .unwrap()
                .theme(
                    "dark",
                    &include_bytes!("../../resources/tex/2026-dark.json")[..],
                )
                .unwrap()
                .build()
                .expect("bundled TeX themes"),
        )
    })
}

pub fn language(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "bib" => "bibtex",
        "bst" => "bst",
        "dtx" => "doctex",
        _ => "latex",
    }
}

// Bracket colors are an editor decoration layered over TextMate. LaTeX
// Workshop also registers multi-character pairs such as \left( and \right).
struct Brackets {
    symbols: Vec<String>,
    candidates: HashMap<u8, Vec<usize>>,
    pairs: Vec<(usize, usize)>,
    palette: [u32; 3],
}

impl Brackets {
    fn new(language: &str, dark: bool) -> Self {
        let mut languages: HashMap<String, Vec<[String; 2]>> =
            serde_json::from_str(include_str!("../../resources/tex/brackets.json")).unwrap();
        let pairs = languages.remove(language).unwrap();
        let mut symbols: Vec<_> = pairs.iter().flatten().cloned().collect();
        symbols.sort_by_key(|s| (std::cmp::Reverse(s.len()), s.clone()));
        symbols.dedup();
        let mut candidates: HashMap<u8, Vec<usize>> = HashMap::new();
        for (id, symbol) in symbols.iter().enumerate() {
            candidates.entry(symbol.as_bytes()[0]).or_default().push(id);
        }
        let id = |s: &str| symbols.iter().position(|v| v == s).unwrap();
        let pairs = pairs
            .iter()
            .map(|[open, close]| (id(open), id(close)))
            .collect();
        let palette = if dark {
            [0xffd700, 0xda70d6, 0x179fff]
        } else {
            [0x0431fa, 0x319331, 0x7b3814]
        };
        Self {
            symbols,
            candidates,
            pairs,
            palette,
        }
    }

    fn read(&self, rest: &str, stack: &mut Arc<Vec<usize>>) -> Option<(usize, u32)> {
        let candidates = self.candidates.get(rest.as_bytes().first()?)?;
        let id = *candidates.iter().find(|&&id| {
            let symbol = &self.symbols[id];
            rest.strip_prefix(symbol).is_some_and(|tail| {
                !symbol
                    .as_bytes()
                    .last()
                    .is_some_and(u8::is_ascii_alphabetic)
                    || !tail.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
            })
        })?;
        let depth = if stack
            .last()
            .is_some_and(|open| self.pairs.contains(&(*open, id)))
        {
            Arc::make_mut(stack).pop();
            stack.len()
        } else if self.pairs.iter().any(|(open, _)| *open == id) {
            let depth = stack.len();
            Arc::make_mut(stack).push(id);
            depth
        } else {
            return Some((self.symbols[id].len(), 0xff1212));
        };
        Some((
            self.symbols[id].len(),
            self.palette[depth % self.palette.len()],
        ))
    }
}

fn tagged_comment(rest: &str) -> Option<TexStyle> {
    let body = rest
        .strip_prefix('%')?
        .trim_start_matches('%')
        .trim_start_matches([' ', '\t']);
    let (color, font) = match body.as_bytes().first()? {
        b'!' => (0xff2d00, FontStyle::empty()),
        b'?' => (0x3498db, FontStyle::empty()),
        b'*' => (0x98c379, FontStyle::empty()),
        _ if body.starts_with("//") => (0x474747, FontStyle::STRIKETHROUGH),
        _ if body
            .get(..4)
            .is_some_and(|s| s.eq_ignore_ascii_case("todo")) =>
        {
            (0xff8c00, FontStyle::empty())
        }
        _ => return None,
    };
    Some(TexStyle {
        color: Some(color),
        font,
    })
}

fn add_run(runs: &mut Vec<Run>, end: usize, style: TexStyle) {
    if end <= runs.last().map_or(0, |run| run.end) {
        return;
    }
    if let Some(last) = runs.last_mut().filter(|r| r.style == style) {
        last.end = end;
    } else {
        runs.push(Run { end, style });
    }
}

pub struct Highlighter {
    session: Session,
    theme: Arc<Theme>,
    brackets: Brackets,
    states: Vec<(StateStack, Arc<Vec<usize>>)>,
    pub snapshot: Arc<Highlighted>,
}

impl Highlighter {
    pub fn new(language: &str, dark: bool) -> Self {
        let registry = registry();
        Self {
            session: Session::new(
                registry.grammar(language).expect("registered grammar"),
                registry.clone(),
            ),
            theme: registry
                .theme(if dark { "dark" } else { "light" })
                .expect("registered theme"),
            brackets: Brackets::new(language, dark),
            states: Vec::new(),
            snapshot: Arc::default(),
        }
    }

    pub fn update(&mut self, source: Arc<Vec<String>>) {
        let mut state = self.session.initial_state();
        let mut nesting = Arc::new(Vec::new());
        let mut states = Vec::with_capacity(source.len());
        let mut runs = Vec::with_capacity(source.len());
        for (row, line) in source.iter().enumerate() {
            let same_input = row == 0
                || self
                    .states
                    .get(row - 1)
                    .is_some_and(|(grammar, stack)| grammar == &state && stack == &nesting);
            if same_input && self.snapshot.source.get(row) == Some(line) {
                (state, nesting) = self.states[row].clone();
                runs.push(self.snapshot.runs[row].clone());
            } else {
                let parsed = self.session.tokenize_line(
                    line,
                    &state,
                    row == 0,
                    TokenizeOptions {
                        max_line_length: Some(20_000),
                    },
                );
                state = parsed.state;
                let mut row_runs: Vec<Run> = Vec::new();
                for token in parsed.tokens {
                    let resolved = self.session.style(&self.theme, token.scopes);
                    let color = resolved.color.and_then(|id| {
                        let hex = self.theme.color(id).trim_start_matches('#');
                        u32::from_str_radix(hex.get(..6)?, 16).ok()
                    });
                    let style = TexStyle {
                        color,
                        font: resolved.font_style,
                    };
                    let start = token.start.max(row_runs.last().map_or(0, |run| run.end));
                    if start >= token.end {
                        continue;
                    }
                    let scopes = self.session.scope_names(token.scopes);
                    let comment = scopes.iter().any(|s| s.starts_with("comment"));
                    if comment {
                        if let Some(tag) = tagged_comment(&line[start..]) {
                            add_run(&mut row_runs, line.len(), tag);
                            break;
                        }
                    }
                    let excluded = comment
                        || scopes.iter().any(|s| {
                            s.starts_with("string")
                                || matches!(
                                    *s,
                                    "keyword.control.ifnextchar.tex"
                                        | "punctuation.math.operator.tex"
                                )
                        });
                    if !excluded {
                        // An escaped brace or a sizing command may span several tokens.
                        let mut covered = start;
                        for (offset, _) in line[start..token.end].char_indices() {
                            let at = start + offset;
                            if at < covered {
                                continue;
                            }
                            if let Some((len, color)) =
                                self.brackets.read(&line[at..], &mut nesting)
                            {
                                add_run(&mut row_runs, at, style);
                                covered = at + len;
                                add_run(
                                    &mut row_runs,
                                    covered,
                                    TexStyle {
                                        color: Some(color),
                                        ..style
                                    },
                                );
                            }
                        }
                    }
                    add_run(&mut row_runs, token.end, style);
                }
                add_run(&mut row_runs, line.len(), TexStyle::default());
                runs.push(row_runs.into());
            }
            states.push((state.clone(), nesting.clone()));
        }
        self.states = states;
        self.snapshot = Arc::new(Highlighted { source, runs });
    }
}
