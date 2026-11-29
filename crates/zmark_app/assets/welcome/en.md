# Welcome to ZMark

![ZMark Live Workspace](zmark-asset://welcome/hero.svg)

> A fast, native local Markdown editor and reading workspace built with **Rust + GPUI**.<br/>Edit the rendered document directly; Markdown formatting updates as you type.

[toc]

---

## 1. What ZMark Can Do

1. **Open Files & Manage Drafts**: Press `Cmd+O` to open a local `.md` file, press `Cmd+N` to start a draft, or simply **drag & drop Markdown files, folders, and local images** straight into the window.
2. **Live Markdown: edit headings, lists and formatted text directly in one canvas.**
3. **Workspace Sidebar & Interactive TOC**: Press `Cmd+Shift+B` to toggle the sidebar, attach folders with instant fuzzy search, and press `Cmd+Shift+O` to flip between **Files** and **Outline** — plus inline `[toc]` markers render as clickable directory cards right inside your document.
4. **Save, Rename & Standalone Export**: Press `Cmd+S` to save, **double-click the header title** to rename inline, and press `Cmd+Shift+E` to export clean, self-contained HTML.
5. **8 Palettes & Rebindable Shortcuts**: Press `Cmd+,` for Settings — pick from 8 curated light/dark palettes, customize 19 color slots, and **click any shortcut pill to record your own keybindings**.
6. **Vector SVG & HiDPI Lightbox**: Click any local image, built-in vector illustration, or Mermaid diagram to open the **zoomable HiDPI lightbox**.

---

## 2. What's New

Try each one, then change its `[ ]` to `[x]` by clicking its checkbox:

- [ ] **Separate body and code fonts**: press `Cmd+,` to open Settings, then pick a **Body Font** and a **Code Font** under **Appearance → Fonts**. Both lists can be searched. The body font is also used for the interface.
- [ ] Reading width: choose a column width in Settings → Editor & Save.
- [ ] **Resize the sidebar**: press `Cmd+Shift+B` to show the sidebar, then drag its right edge. Double-click to restore the default width.
- [ ] **Pin files you use often**: right-click a file or folder in the sidebar and choose **Pin to Top**. It moves to the top of its folder.
- [ ] **Lightbox gestures**: click an illustration or diagram further down. Zoom with the mouse wheel or a trackpad pinch, and pan with two fingers on a Mac trackpad. Scrolling follows your system's scroll direction.
- [ ] **Turn on the tab bar**: press `Cmd+,` for Settings and switch on **Show tab bar** under **Editor & Save**. Open documents become tabs in the header; drag to reorder and press `Ctrl+Tab` to cycle.
- [ ] Notion theme and smooth caret: choose Notion in Settings → Appearance. Reduced Motion disables the animation.
- [ ] **Open files quickly**: press `Cmd+O` to pick a file, or click **Open File or Folder** at the top of the sidebar to pick a file or add a whole folder. You can also **drag** a `.md` file or a folder from Finder or your file manager straight into the window; a folder shows up in the sidebar.
- [ ] **Pick up where you left off**: launching ZMark reopens the files you had open when you quit. Double-clicking a `.md` file in Finder or your file manager opens that file directly.

> **About this guide:** once you close the welcome page, it won't open again on its own. To see it again, go to **Settings → About → Welcome guide** and click **Restore guide**.

---

## 3. Common Markdown Syntax Playground

### 1. Text Formatting, Line Breaks, Quotes & Links

- Inline styling: **Bold text**, *italic text*, ~~strikethrough~~, and `inline code`.
- HTML `<br/>` support: Use `<br/>` inline to force a line break, or on its own line to add clean vertical breathing room.
- Editing & search shortcuts: `Cmd+B` toggles bold, `Cmd+Shift+7` toggles numbered lists; `Cmd+F` finds in document (`Cmd+G` / `Cmd+Shift+G` next/previous).
- Project links: [ZMark on GitHub](https://github.com/2716190547/zmark) · [Releases](https://github.com/2716190547/zmark/releases)

> **Local-first by design:** ZMark renders adaptive tables, task lists, multi-language code blocks, vector SVGs, and Mermaid diagrams 100% locally in milliseconds.

### 2. Lists & Interactive Checklists

- [x] Launch ZMark and explore `Welcome to ZMark.md`
- [ ] Click any heading in the inline Table of Contents card above to jump
- [ ] Press `Cmd+Shift+B` to open the sidebar and add a local folder
- [ ] Press `Cmd+,` to switch palettes or record custom shortcuts
  - Nested items indent and continue automatically
  - Change `[ ]` to `[x]` on the left to check off tasks live

### 3. Adaptive Tables & Default Shortcuts

| Feature | Default Shortcut (Mac / Win & Linux) | Notes |
| --- | --- | --- |
| Open File / New Draft | `Cmd+O` / `Cmd+N` | Work with folders and scratch drafts side by side |
| Sidebar / Toggle Outline | `Cmd+Shift+B` / `Cmd+Shift+O` | Fast folder tree, fuzzy filter & heading outline |
| Find in Document | `Cmd+F` (`Cmd+G` next) | Live match counter and highlighted jumps |
| Export Standalone HTML | `Cmd+Shift+E` | Clean standalone HTML with embedded typography CSS |
| Open Settings | `Cmd+,` | Custom theme editor, typography & shortcut rebinding |

### 4. Syntax-Highlighted Code Blocks (One-Click Copy)

```rust
fn main() {
    let app = "ZMark";
    let stack = ["Rust", "GPUI", "pulldown-cmark", "rusty-mermaid"];
    println!("{app} built with {stack:?}");
}
```

```json
{
  "editor": "ZMark",
  "views": ["live"],
  "tocBlock": true,
  "vectorSvgLightbox": true
}
```

### 5. Try It: Click the Vector Postcard Below to Zoom!

![Vector Island Postcard · Click to Open Lightbox](zmark-asset://welcome/lightbox-badge.svg)

<br/>

### 6. Native Mermaid Diagrams (Click to Zoom Too)

```mermaid
flowchart LR
    Write["Write Markdown & Mermaid"] --> Parse["Fast Local AST Parse"]
    Parse --> Split["Smooth Sync Split View"]
    Parse --> Outline["Outline & TOC Navigation"]
    Split --> Export["Export Standalone HTML"]
    Split --> Lightbox["Click Any Visual to Zoom"]
```
