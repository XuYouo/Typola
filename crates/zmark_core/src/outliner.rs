//! File-backed outline domain. Markdown is readable; identities and graph edges
//! live in a versioned sidecar. No database or upstream application code.
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    io,
    path::{Path, PathBuf},
};

pub const MARKER: &str = "<!-- zmark:outline v1 -->";
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Node {
    pub id: String,
    pub depth: usize,
    pub text: String,
    pub note: String,
    pub done: Option<bool>,
    pub collapsed: bool,
    pub starred: bool,
    pub mirror: Option<String>,
}
impl Node {
    pub fn new(depth: usize, text: impl Into<String>) -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            depth,
            text: text.into(),
            note: String::new(),
            done: None,
            collapsed: false,
            starred: false,
            mirror: None,
        }
    }
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Outline {
    pub nodes: Vec<Node>,
}
#[derive(Serialize, Deserialize)]
struct Sidecar {
    version: u32,
    revisions: Vec<Outline>,
}
fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

impl Outline {
    pub fn new() -> Self {
        Self {
            nodes: vec![Node::new(0, "")],
        }
    }
    pub fn index(&self, id: &str) -> Option<usize> {
        self.nodes.iter().position(|n| n.id == id)
    }
    pub fn end(&self, i: usize) -> usize {
        (i + 1..self.nodes.len())
            .find(|&j| self.nodes[j].depth <= self.nodes[i].depth)
            .unwrap_or(self.nodes.len())
    }
    /// Visible rows in tree order. A focused root obeys the same collapse state
    /// as every other branch; descendant flags survive folding an ancestor.
    pub fn visible_indices(&self, zoom: Option<&str>) -> Vec<usize> {
        let root = zoom.and_then(|id| self.index(id));
        let range = root.unwrap_or(0)..root.map_or(self.nodes.len(), |i| self.end(i));
        let mut rows = Vec::new();
        let mut hidden_until = 0;
        for i in range {
            if i < hidden_until {
                continue;
            }
            rows.push(i);
            if self.nodes[i].collapsed {
                hidden_until = self.end(i);
            }
        }
        rows
    }

    pub fn source(&self, i: usize) -> usize {
        self.nodes[i]
            .mirror
            .as_deref()
            .and_then(|id| self.index(id))
            .unwrap_or(i)
    }
    pub fn validate(&self) -> io::Result<()> {
        if self.nodes.is_empty() || self.nodes.len() > 100_000 {
            return Err(invalid("Outline exceeds 100,000 nodes"));
        }
        let mut ids = HashSet::new();
        for (i, n) in self.nodes.iter().enumerate() {
            if n.text.contains('\0')
                || n.note.contains('\0')
                || n.id.is_empty()
                || !ids.insert(&n.id)
                || n.depth > 128
                || (i == 0 && n.depth != 0)
                || (i > 0 && n.depth > self.nodes[i - 1].depth + 1)
            {
                return Err(invalid("Invalid outline identity or hierarchy"));
            }
            if let Some(target) = &n.mirror {
                let j = self
                    .index(target)
                    .ok_or_else(|| invalid("Missing mirror source"))?;
                if i == j || self.nodes[j].mirror.is_some() || self.end(i) != i + 1 {
                    return Err(invalid(
                        "Mirrors must be leaves referencing an original node",
                    ));
                }
            }
        }
        Ok(())
    }
    pub fn markdown(&self) -> String {
        let mut out = format!("{MARKER}\n\n");
        for (i, n) in self.nodes.iter().enumerate() {
            let value = &self.nodes[self.source(i)];
            let prefix = "  ".repeat(n.depth);
            out.push_str(&prefix);
            out.push_str("- ");
            if let Some(done) = value.done {
                out.push_str(if done { "[x] " } else { "[ ] " });
            }
            let mut lines = value.text.split('\n');
            out.push_str(lines.next().unwrap_or(""));
            out.push('\n');
            for line in lines {
                out.push_str(&format!("{prefix}  {line}\n"));
            }
            for line in value.note.lines() {
                out.push_str(&format!("{prefix}  > {line}\n"));
            }
        }
        out
    }
    pub fn import_markdown(text: &str) -> Self {
        let mut result = Self::default();
        for line in text.lines().filter(|l| l.trim() != MARKER) {
            if line.trim().is_empty() {
                continue;
            }
            let stripped = line.trim_start();
            let spaces = line.len() - stripped.len();
            let item = stripped
                .strip_prefix("- ")
                .or_else(|| stripped.strip_prefix("* "))
                .or_else(|| stripped.strip_prefix("+ "));
            if item.is_none() && spaces > 0 && !result.nodes.is_empty() {
                let last = result.nodes.last_mut().unwrap();
                if let Some(note) = stripped.strip_prefix("> ") {
                    if !last.note.is_empty() {
                        last.note.push('\n');
                    }
                    last.note.push_str(note);
                } else {
                    last.text.push('\n');
                    last.text.push_str(stripped);
                }
                continue;
            }
            let max = result.nodes.last().map_or(0, |n| n.depth + 1);
            let mut node = Node::new((spaces / 2).min(max).min(128), item.unwrap_or(stripped));
            if node.text.starts_with("[ ] ")
                || node.text.starts_with("[x] ")
                || node.text.starts_with("[X] ")
            {
                node.done = Some(!node.text.starts_with("[ ] "));
                node.text = node.text[4..].to_owned();
            }
            result.nodes.push(node);
        }
        if result.nodes.is_empty() {
            result.nodes.push(Node::new(0, ""));
        }
        result
    }
    pub fn insert_after(&mut self, i: usize) -> String {
        let n = Node::new(self.nodes[i].depth, "");
        let id = n.id.clone();
        self.nodes.insert(self.end(i), n);
        id
    }
    pub fn indent(&mut self, i: usize, outdent: bool) {
        let depth = self.nodes[i].depth;
        let end = self.end(i);
        if outdent {
            if depth == 0 {
                return;
            }
            // Outdent after the parent's remaining children to avoid stealing them.
            let parent = (0..i).rev().find(|&j| self.nodes[j].depth < depth).unwrap();
            let stop = self.end(parent);
            let mut branch: Vec<_> = self.nodes.drain(i..end).collect();
            for n in &mut branch {
                n.depth -= 1;
            }
            self.nodes
                .splice(stop - (end - i)..stop - (end - i), branch);
        } else if i > 0 && depth < 128 {
            if let Some(prev) = (0..i).rev().find(|&j| self.nodes[j].depth <= depth) {
                if self.nodes[prev].depth != depth
                    || self.nodes[prev].mirror.is_some()
                    || self.nodes[i..end].iter().any(|n| n.depth == 128)
                {
                    return;
                }
                self.nodes[prev].collapsed = false;
                for n in &mut self.nodes[i..end] {
                    n.depth += 1;
                }
            }
        }
    }
    pub fn move_sibling(&mut self, i: usize, up: bool) {
        let end = self.end(i);
        let depth = self.nodes[i].depth;
        if up {
            if let Some(prev) = (0..i).rev().find(|&j| self.nodes[j].depth <= depth) {
                if self.nodes[prev].depth == depth {
                    self.nodes[prev..end].rotate_right(end - i);
                }
            }
        } else if end < self.nodes.len() && self.nodes[end].depth == depth {
            let stop = self.end(end);
            self.nodes[i..stop].rotate_left(end - i);
        }
    }
    pub fn delete(&mut self, i: usize) {
        let end = self.end(i);
        let removed: HashSet<_> = self.nodes[i..end].iter().map(|n| n.id.clone()).collect();
        // Surviving mirrors become independent snapshots before their source disappears.
        for j in 0..self.nodes.len() {
            if self.nodes[j]
                .mirror
                .as_ref()
                .is_some_and(|id| removed.contains(id))
            {
                let value = self.nodes[self.source(j)].clone();
                self.nodes[j].text = value.text;
                self.nodes[j].note = value.note;
                self.nodes[j].done = value.done;
                self.nodes[j].mirror = None;
            }
        }
        self.nodes.drain(i..end);
        if self.nodes.is_empty() {
            self.nodes.push(Node::new(0, ""));
        }
    }
    pub fn mirror_after(&mut self, i: usize, target: &str) -> Option<String> {
        let target = self.source(self.index(target)?);
        let mut node = Node::new(self.nodes[i].depth, "");
        node.mirror = Some(self.nodes[target].id.clone());
        let id = node.id.clone();
        self.nodes.insert(self.end(i), node);
        Some(id)
    }
    pub fn backlinks(&self, target: &str) -> Vec<usize> {
        self.nodes
            .iter()
            .enumerate()
            .filter(|(_, n)| {
                n.text.contains(&format!("[[{target}|"))
                    || n.text.contains(&format!("[[{target}]]"))
                    || n.text.contains(&format!("(#{target})"))
            })
            .map(|(i, _)| i)
            .collect()
    }
    pub fn matches(&self, i: usize, query: &str) -> bool {
        let n = &self.nodes[self.source(i)];
        let text = format!("{} {}", n.text, n.note).to_lowercase();
        query.split_whitespace().all(|word| match word {
            "is:done" => n.done == Some(true),
            "is:open" => n.done == Some(false),
            "is:todo" => n.done.is_some(),
            "has:note" => !n.note.is_empty(),
            "is:starred" => self.nodes[i].starred,
            _ => {
                if let Some(exclude) = word.strip_prefix('-') {
                    !text.contains(&exclude.to_lowercase())
                } else {
                    text.contains(&word.to_lowercase())
                }
            }
        })
    }
    pub fn import_opml(text: &str) -> io::Result<Self> {
        let doc = roxmltree::Document::parse(text).map_err(|e| invalid(e.to_string()))?;
        let body = doc
            .descendants()
            .find(|n| n.has_tag_name("body"))
            .ok_or_else(|| invalid("OPML body missing"))?;
        let mut result = Self::default();
        let ns = "https://github.com/wesleyel/flowie/ns/opml/1";
        let mut remap = std::collections::HashMap::new();
        for item in body.descendants().filter(|n| n.has_tag_name("outline")) {
            let depth = item
                .ancestors()
                .skip(1)
                .take_while(|n| *n != body)
                .filter(|n| n.has_tag_name("outline"))
                .count();
            if depth > 128 || result.nodes.len() >= 100_000 {
                return Err(invalid("OPML exceeds outline limits"));
            }
            let mut node = Node::new(depth, item.attribute("text").unwrap_or(""));
            node.note = item.attribute("_note").unwrap_or("").to_owned();
            node.done = item.attribute("_checked").map(|v| v == "true");
            if let Some(id) = item.attribute((ns, "id")).or_else(|| item.attribute("id")) {
                if remap.insert(id.to_owned(), node.id.clone()).is_some() {
                    return Err(invalid("Duplicate OPML identity"));
                }
            }
            node.mirror = item
                .attribute((ns, "mirrorOf"))
                .or_else(|| item.attribute("mirrorOf"))
                .map(str::to_owned);
            result.nodes.push(node);
        }
        for node in &mut result.nodes {
            node.mirror = node.mirror.as_ref().and_then(|id| remap.get(id).cloned());
            for (old, new) in &remap {
                node.text = node
                    .text
                    .replace(&format!("flowie:{old}"), &format!("#{new}"))
                    .replace(&format!("[[{old}"), &format!("[[{new}"));
            }
        }
        if result.nodes.is_empty() {
            return Ok(Self::new());
        }
        result.validate()?;
        Ok(result)
    }
    pub fn opml(&self) -> String {
        fn esc(s: &str) -> String {
            s.replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;")
                .replace('"', "&quot;")
                .replace('\n', "&#10;")
        }
        let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<opml version=\"2.0\" xmlns:flowie=\"https://github.com/wesleyel/flowie/ns/opml/1\"><head><title>ZMark</title></head><body>\n");
        let mut open = 0;
        for (i, n) in self.nodes.iter().enumerate() {
            while open > n.depth {
                out.push_str("</outline>\n");
                open -= 1;
            }
            let value = &self.nodes[self.source(i)];
            out.push_str(&format!(
                "<outline text=\"{}\" _note=\"{}\" flowie:id=\"{}\"",
                esc(&value.text),
                esc(&value.note),
                esc(&n.id)
            ));
            if let Some(done) = value.done {
                out.push_str(&format!(" _checked=\"{done}\""));
            }
            if let Some(id) = &n.mirror {
                out.push_str(&format!(" flowie:mirrorOf=\"{}\"", esc(id)));
            }
            out.push_str(">\n");
            open += 1;
        }
        while open > 0 {
            out.push_str("</outline>\n");
            open -= 1;
        }
        out.push_str("</body></opml>\n");
        out
    }
}

pub fn sidecar_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(".zmark.json");
    PathBuf::from(name)
}
pub fn read(path: &Path, markdown: &str) -> io::Result<(Option<Outline>, Option<String>)> {
    let raw = match std::fs::read_to_string(sidecar_path(path)) {
        Ok(raw) => raw,
        Err(e) if e.kind() == io::ErrorKind::NotFound && !markdown.starts_with(MARKER) => {
            return Ok((None, None))
        }
        Err(e) => {
            return Err(io::Error::new(
                e.kind(),
                format!("大纲元数据无法读取，请将 .md 与 .md.zmark.json 放在一起：{e}"),
            ))
        }
    };
    let sidecar: Sidecar = serde_json::from_str(&raw).map_err(|e| invalid(e.to_string()))?;
    if sidecar.version != 1 {
        return Err(invalid("Unsupported outline metadata version"));
    }
    for outline in &sidecar.revisions {
        outline.validate()?;
    }
    let outline = sidecar.revisions.into_iter().find(|o| o.markdown() == markdown)
        .ok_or_else(|| invalid("Markdown 已被外部修改，与大纲元数据不一致；请通过导入 Markdown 创建副本，原文件保留。"))?;
    Ok((Some(outline), Some(raw)))
}
/// Write metadata first with both revisions. If the body write fails or the
/// process stops, readers select the revision matching the body still on disk.
pub fn prepare_save(
    path: &Path,
    outline: &Outline,
    previous: Option<&Outline>,
    expected: Option<&str>,
    new_path: bool,
) -> io::Result<String> {
    outline.validate()?;
    let path = sidecar_path(path);
    let actual = match std::fs::read_to_string(&path) {
        Ok(s) => Some(s),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(e),
    };
    if (new_path && actual.is_some()) || (!new_path && actual.as_deref() != expected) {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "Outline metadata changed on disk",
        ));
    }
    let mut revisions = vec![outline.clone()];
    if let Some(previous) = previous.filter(|p| *p != outline) {
        revisions.push(previous.clone());
    }
    let raw = serde_json::to_string_pretty(&Sidecar {
        version: 1,
        revisions,
    })
    .map_err(|e| invalid(e.to_string()))?;
    crate::file_ops::atomic_write(&path, raw.as_bytes(), actual.is_some())?;
    Ok(raw)
}
