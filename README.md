<div align="center">

<img src="assets/macos-icon.png" alt="ZMark Logo" width="112" height="112" />

# ZMark

**Fast, native local-first Markdown editor, reader, and Mermaid diagram workspace built with Rust & GPUI.**

[![Release](https://img.shields.io/github/v/release/2716190547/zmark?label=Release&color=E06C44&style=flat-square)](https://github.com/2716190547/zmark/releases)
[![Build Desktop](https://img.shields.io/github/actions/workflow/status/2716190547/zmark/build-desktop.yml?branch=dev&label=CI%20Build&style=flat-square)](https://github.com/2716190547/zmark/actions/workflows/build-desktop.yml)
[![Rust](https://img.shields.io/badge/Rust-1.100.0-DEA584?logo=rust&logoColor=white&style=flat-square)](rust-toolchain.toml)
[![GPUI](https://img.shields.io/badge/UI-GPUI%20GPU%20Native-3B82F6?style=flat-square)](https://crates.io/crates/gpui)
[![License](https://img.shields.io/badge/License-MIT%20OR%20Apache--2.0-6B7280?style=flat-square)](#license)
[![Platform](https://img.shields.io/badge/Platform-macOS%20%7C%20Windows%20%7C%20Linux-4B5563?style=flat-square)](#download-and-install)
[![Languages](https://img.shields.io/badge/i18n-10%20Locales-10B981?style=flat-square)](#highlights)

[English](README.md) · [简体中文](README.zh-CN.md) · [Download Installers](https://github.com/2716190547/zmark/releases/tag/v0.2.16) · [Gitee Mirror](https://gitee.com/zeng_sc/zmark-releases/releases) · [GitHub Repo](https://github.com/2716190547/zmark)

</div>

---

## Why ZMark?

**ZMark** is an offline-first desktop Markdown and source-text workspace engineered for speed, typography clarity, and visual architecture notes—without Electron memory overhead or cloud lock-in.

- **GPU-Native Desktop UI**: Built on Rust and **GPUI**, keeping startup instant and scrolling crisp across long technical specs, code listings, and nested diagrams.
- **Live Markdown Editing**: Write directly in the rendered document. Headings, emphasis, links, lists and tables update while typing, with native text input, undo and local Markdown saving.
- **Built-in Mermaid & HiDPI Lightbox**: Render `flowchart` / Mermaid diagrams locally to crisp SVGs and click any diagram or local image to inspect it in a zoomable lightbox.
- **Your Folders, Your Rules**: Manage multiple local folder roots, external files, and unsaved drafts side by side—all files stay directly on your disk.

---

## Highlights

| Area | Capabilities |
| --- | --- |
| **Live Writing** | One editable Markdown canvas replaces Source / Split / Preview. Incrementally cached source projections and visible-line text layout keep caret animation separate from parsing. Optional tab bar, drag-and-drop files and images, auto-save, session restoration and native IME input remain available. |
| **Markdown & Code Engine** | CJK and Latin bold/italic, emphasis around Chinese quotation marks, `==highlight==`, reference links, footnotes, scripts, task lists, alerts and aligned table columns (Tab / Shift+Tab between cells). The caret reveals inline delimiters. Offline MathJax 4 renders inline and display equations, AMS alignments and chemical notation. A live preview stays below the TeX you are editing. Prose wraps at Unicode line breaks and keeps emoji sequences together. Type `$$` on an empty line and press Enter to start a math block. Supports `[toc]`, `<br>`, common inline HTML styles and syntax-highlighted code. [Rendering sample](docs/examples/markdown-rendering.md). Non-Markdown files retain the text editor. Copy preserves the selected Markdown. |
| **Mermaid & Local Media** | Native local `rusty-mermaid` SVG rendering with UTF-8/CJK label support; local PNG/JPEG/GIF/WebP/SVG previews (relative to document, absolute path, or built-in `zmark-asset://` vector illustrations); double-click an image or click a diagram to zoom and pan in the HiDPI Lightbox. |
| **Workspace & Navigation** | Multi-root folder tree, loose external files, and scratch drafts; fast filename filtering (`Files`) and one-click toggle to document heading tree (`Outline`); Shift / Cmd / Ctrl multi-select, batch hide with 5-second undo, Move to Trash, inline double-click rename, pinning files and folders to the top of their folder, a drag-resizable sidebar edge, and in-document highlighted Find (`Cmd+F` / `Ctrl+F`). |
| **Themes & Typography** | Light, Dark and System appearance; **Notion** joins the existing palettes and Custom Theme Editor. Proportional body text, scaled headings, separate code font, adjustable reading width, font size and line height. The 2px caret glides over 180ms and pulses on a 2-second cycle. During Markdown IME composition it stays solid and follows the marked text immediately. Reduced Motion keeps the caret steady. Select **Settings → Appearance → Notion**. |
| **Local Wallpapers** | **Settings → Appearance → Wallpaper** imports a local image with adjustable transparency and blur. Light and Dark modes remember separate wallpapers and effects; a shared recent list lets you reuse up to 20 imported images. [Storage and behavior](docs/adr/0046-local-wallpapers.md). |
| **Rebindable Shortcuts & Welcome** | **14 customizable shortcuts** with live keystroke recording, `Backspace` unbinding, and conflict detection/replacement in **Settings → Shortcuts**; a named welcome showcase document (`Welcome to ZMark.md`) with interactive `[toc]` navigation and vector SVG illustrations, shown until you close it and restorable from **Settings → About**. |
| **i18n & Export** | **10 UI languages** (`Auto`, English, 简体中文, 繁體中文, 日本語, 한국어, Français, Deutsch, Español, Русский, Português) and standalone HTML export (`Cmd+Shift+E` / `Ctrl+Shift+E`). |

---

### Local outline notebooks

Outline notebooks appear alongside Markdown files in the sidebar with a distinct outline icon; click a file to edit it directly. Sidebar file labels hide extensions and metadata companions. Create a notebook from the sidebar “+” or a folder's context menu. The native editor supports nesting, folding, zoom, branch reordering, tasks, stars, links/backlinks and mirrors within a notebook, search, daily journal nodes, and Markdown/OPML import and export. Notes use a readable `.md` file with a companion `.md.zmark.json` for node identities and metadata; move both files together. See [format, interaction guide and current scope](docs/adr/0044-file-backed-outliner.md).

### LaTeX and live PDF preview

Open a `.tex` file or choose **New LaTeX document** from the sidebar **+** menu. The title bar switches between source, side-by-side editing, and PDF preview. Right-click the split button to swap the source and PDF panes. ZMark remembers their order and the expanded folders in the sidebar. After a 350 ms typing pause, ZMark builds the current buffers with local `latexmk`. While PDF.js renders the visible pages from a successful build, the previous PDF stays on screen. The reader swaps them at the same reading position and zoom. On an error, the diagnostic appears above the last successful PDF. Use the download button to export the compiled PDF.

The bundled PDF.js reader fits each page to the pane width and scrolls continuously by default. Drag to select and copy text, use the magnifier to search the document, or jump with the page number, thumbnails, or document outline. **File → Open** also opens an existing PDF in its own reader window.

The engine menu in the top-right corner offers **Auto**, **pdfLaTeX**, **XeLaTeX**, and **LuaLaTeX**. ZMark remembers the selection locally for each main document and its chapters. Auto honors the main file’s `% !TeX program` directive, then checks for a successful build record. Without either it starts with LuaLaTeX and retries recognized engine incompatibilities with a compatible engine.

Double-click PDF text to open its source chapter at the corresponding position. Cmd-click on macOS and Ctrl-click on Windows or Linux also work. Generated content such as equations can map to a source line. To go from the editor to the PDF, click the pin in the PDF toolbar or press `Cmd+Alt+J` (`Ctrl+Alt+J` on Windows and Linux). A marker appears on the matching page.

The project tree shows editable chapters, bibliographies, classes, and styles. Use `% !TeX root = ../main.tex` in a chapter to select the main document. Install a TeX distribution with `latexmk`, the selected engine, and `synctex`. Existing PDFs open without a TeX installation. The embedded reader uses WebKit on macOS, WebView2 on Windows, and WebKitGTK 4.1 on Linux/X11. Native Wayland sessions can open the same reader in the browser. On Windows and Linux, optional Poppler `pdfinfo` improves SyncTeX positioning on cropped pages.

## Architecture & Tech Stack

```mermaid
flowchart LR
    Files["Local Files & Folders"] --> Core["zmark_core"]
    subgraph CoreEngine["Core Engine (zmark_core)"]
        Core --> AST["pulldown-cmark (SIMD AST & Anchors)"]
        Core --> Syntax["syntect + two-face Highlighting"]
        Core --> Mermaid["rusty-mermaid (SVG Diagrams)"]
        Core --> Export["Standalone HTML Exporter"]
        Core --> Config["TOML Config, i18n (10 Locales) & Keymap"]
    end
    AST --> App["zmark_app (GPUI Desktop Workspace)"]
    Syntax --> App
    Mermaid --> App
    Config --> App
    App --> Views["Live Markdown · Text Editor · Sidebar & Outline · Lightbox · Settings"]
```

| Layer | Technology | Role in ZMark |
| --- | --- | --- |
| **Language & Toolchain** | **Rust `1.100.0`** | Memory-safe native binaries across macOS, Windows, and Linux (`rust-toolchain.toml`). |
| **Desktop UI Framework** | **GPUI** (`gpui-pre =0.3.12`, `gpui-component =0.9.1`) | GPU-accelerated native windowing, text layout, action keymaps, color pickers, and custom themes. |
| **Markdown AST & Anchors** | **`pulldown-cmark 0.13`** (SIMD) | Fast CommonMark/GFM parsing mapped to source line anchors for split scroll synchronization. |
| **Code Syntax Highlighting** | **`syntect 5.3`** + **`two-face 0.5.2`** | Broad multi-language syntax grammar support (`onig` on macOS, `fancy-regex` on Windows/Linux). |
| **Diagram Rendering** | **`rusty-mermaid 0.2.0`** + **`usvg 0.45.1`** | Pure-local Mermaid flowchart-to-SVG compilation (with vendored UTF-8 fix) and crisp HiDPI rasterization. |
| **Image Decoding** | **`image 0.25.10`** + macOS ImageIO | Local PNG, JPEG, GIF, and WebP previews with bounded texture budgets and fast cleanup. |
| **Config & Serialization** | **`serde`**, **`toml 0.8`**, **`serde_json`**, **`ring`** | Persistent `config.toml` preferences, sparse custom shortcuts, and signed release update checks. |

### Repository Layout

```text
ZMark/
├── crates/
│   ├── zmark_core/        # Markdown AST & source anchors, HTML export, Mermaid, syntect, i18n, config
│   ├── zmark_app/         # GPUI desktop workspace, split editor/preview, sidebar drawer, lightbox, settings
│   └── release_tool/      # Release packaging & signed update feed utilities
├── vendor/
│   └── rusty-mermaid-diagrams/  # Vendored UTF-8/CJK char-slicing fix for Mermaid parsing
├── packaging/             # macOS, Windows Inno Setup, and Linux desktop metadata
├── scripts/               # Local bundling (bundle_macos.sh), gate checks (full_gate.sh), release scripts
└── docs/                  # Release notes, ADRs, and maintenance guides
```

---

## Download and Install

**Current release: `v0.2.16`** · [Release Notes](docs/releases/v0.2.16.md)

Download installers directly from [GitHub Releases](https://github.com/2716190547/zmark/releases/tag/v0.2.16). Users in mainland China can also download the macOS ZIP, Windows installer, and update feeds via the [Gitee Mirror](https://gitee.com/zeng_sc/zmark-releases/releases) (DMG and Linux packages are hosted on GitHub). Releases up to v0.2.12 remain in the archived [zmark-releases](https://github.com/2716190547/zmark-releases/releases) repository.

| Platform | Architecture | Package | Install Instructions |
| --- | --- | --- | --- |
| **macOS** | Apple Silicon (`arm64`) | `.zip` / `.dmg` | Extract or mount and drag `ZMark.app` into `/Applications`. |
| **Windows** | `x86_64` | Setup `.exe` | Run the installer wizard. |
| **Linux** | `x86_64` | `.deb` / `.tar.gz` | Install via `apt` / `dpkg`, or extract the archive and run `usr/bin/zmark_app`. |

> [!NOTE]
> The macOS bundle is Ad-Hoc signed (not Apple-notarized), and the Windows installer has no publisher code signature. Native local image previews do not fetch remote HTTP/HTTPS URLs; reference images locally relative to your Markdown file or via an absolute disk path (plus built-in `zmark-asset://` welcome SVGs). Exported HTML embeds typography CSS, interactive `[toc]` anchor navigation, and `<br>` line breaks, while keeping image paths as references and Mermaid blocks as fenced code.

---

## Default Keyboard Shortcuts

Settings opens in the main window. Select **Back to workspace** at the top of the settings sidebar to return to your document. Drag the sidebar divider on either page to adjust the shared width. On macOS, **Settings → Appearance → Sidebar glass intensity** controls how much of the background behind the window shows through.

Every shortcut below can be inspected and rebound interactively in **Settings → Shortcuts** (click any key pill to record, `Backspace` to clear, `Esc` to cancel):

| Action | macOS | Windows / Linux |
| --- | --- | --- |
| Open file | `Cmd+O` | `Ctrl+O` |
| New draft | `Cmd+N` | `Ctrl+N` |
| Save document | `Cmd+S` | `Ctrl+S` |
| Close active document | `Cmd+W` | `Ctrl+W` |
| Export standalone HTML | `Cmd+Shift+E` | `Ctrl+Shift+E` |

| Toggle sidebar drawer | `Cmd+Shift+B` | `Ctrl+Shift+B` |
| Switch Files ↔ Outline tab | `Cmd+Shift+O` | `Ctrl+Shift+O` |
| Undo sidebar removal (within 5s) | `Cmd+Option+Z` | `Ctrl+Alt+Z` |
| Open Settings | `Cmd+,` | `Ctrl+,` |
| Find in document | `Cmd+F` | `Ctrl+F` |
| Next / Previous match | `Cmd+G` / `Cmd+Shift+G` (or `F3` / `Shift+F3`) | `Ctrl+G` / `Ctrl+Shift+G` (or `F3` / `Shift+F3`) |
| Bold (Markdown) | `Cmd+B` | `Ctrl+B` |
| Numbered list (Markdown) | `Cmd+Shift+7` | `Ctrl+Shift+7` |
| Exit multiselect / close Find / close Modal | `Esc` | `Esc` |

---

## Build from Source

Active development lives on the `dev` branch and syncs to `master`. `rust-toolchain.toml` pins **Rust `1.100.0`** so Cargo selects the exact toolchain automatically under `rustup`.

```sh
git clone https://github.com/2716190547/zmark.git
cd zmark
cargo run -p zmark_app
```

Platform build dependencies (such as Ubuntu `wayland` / `x11` / `fontconfig` libraries) are documented in [`.github/workflows/build-desktop.yml`](.github/workflows/build-desktop.yml).

### Useful Development & Release Scripts

- **Fast parallel & grouped development tests (`all|fast|core|state|editor|preview|media|lightbox|obs`)**:
  ```sh
  ./scripts/dev_check.sh fast
  ```
- **macOS staging bundle (install into `/Applications/ZMark.app`)**:
  ```sh
  ./scripts/bundle_macos.sh --install
  ```
  Local development installs check for stable releases only when you choose **Check for updates** in **About**, even if a stable update was previously downloaded.
- **Full pre-release verification gate (workspace tests + Phase H/I observation tests + bundle)**:
  ```sh
  ./scripts/full_gate.sh --bundle
  ```
- **Release & artifact guide**: see [`docs/releases/README.md`](docs/releases/README.md) and [`docs/plans/theme-selection-and-memory-audit.md`](docs/plans/theme-selection-and-memory-audit.md).

---

## License

ZMark is dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.

Unless you explicitly state otherwise, any contribution you submit to this project is licensed as above, without any additional terms or conditions.

Third-party components keep their own licenses: the UI icons come from [Lucide](https://lucide.dev/) ([ISC](crates/zmark_app/assets/icons/LICENSE-LUCIDE)), and `vendor/rusty-mermaid-diagrams` is a patched copy of [rusty-mermaid](https://github.com/base58ed/rusty-mermaid) ([MIT](vendor/rusty-mermaid-diagrams/LICENSE)).

---

## Friends

- [LINUX DO](https://linux.do/): a sincere, friendly and professional tech community

Live editor design and reference source commits: [ADR 0042](docs/adr/0042-live-markdown-editor.md). Incremental edits, background parsing and isolated caret rendering: [ADR 0043](docs/adr/0043-live-rendering-performance.md).

On macOS, appearance, fonts, layout, saving and language preferences are also available in the native menu bar. Command+Q uses the unsaved-document confirmation flow from any window. See [ADR 0044](docs/adr/0044-macos-settings-and-menu-bar.md).
