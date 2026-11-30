<div align="center">

<img src="assets/macos-icon.png" alt="ZMark Logo" width="112" height="112" />

# ZMark

**基于 Rust 与 GPUI 打造的原生极速本地 Markdown 编辑器、阅读工作台与 Mermaid 图表工作室。**

[![Release](https://img.shields.io/github/v/release/2716190547/zmark?label=Release&color=E06C44&style=flat-square)](https://github.com/2716190547/zmark/releases)
[![Build Desktop](https://img.shields.io/github/actions/workflow/status/2716190547/zmark/build-desktop.yml?branch=dev&label=CI%20Build&style=flat-square)](https://github.com/2716190547/zmark/actions/workflows/build-desktop.yml)
[![Rust](https://img.shields.io/badge/Rust-1.100.0-DEA584?logo=rust&logoColor=white&style=flat-square)](rust-toolchain.toml)
[![GPUI](https://img.shields.io/badge/UI-GPUI%20GPU%20Native-3B82F6?style=flat-square)](https://crates.io/crates/gpui)
[![License](https://img.shields.io/badge/License-MIT%20OR%20Apache--2.0-6B7280?style=flat-square)](#许可协议)
[![Platform](https://img.shields.io/badge/Platform-macOS%20%7C%20Windows%20%7C%20Linux-4B5563?style=flat-square)](#下载与安装)
[![Languages](https://img.shields.io/badge/i18n-10%20%E7%A7%8D%E8%AF%AD%E8%A8%80-10B981?style=flat-square)](#核心特性)

[简体中文](README.zh-CN.md) · [English](README.md) · [下载安装包](https://github.com/2716190547/zmark/releases/tag/v0.2.16) · [Gitee 国内镜像](https://gitee.com/zeng_sc/zmark-releases/releases) · [GitHub 源码仓库](https://github.com/2716190547/zmark)

</div>

---

## 为什么选择 ZMark？

**ZMark** 是一款专注于**本机文件、瞬时响应与原生排印质感**的桌面 Markdown 与纯文本工作台，告别浏览器内核高内存占用与云端账号绑定。

- **GPU 原生桌面界面**：采用 Rust 与 **GPUI** 构建，冷启动毫秒级响应，长篇技术文档、多代码块与复杂流程图滚动丝滑跟手。
- **所见即所得编辑**：直接在排版后的正文中写作，标题、强调、链接、列表和表格随输入更新；保存为原生 Markdown，继续使用原有撤销与中文输入链路。
- **原生 Mermaid 图表与高清灯箱**：无需外接浏览器，全本机将 Mermaid 流程图渲染为矢量 SVG；点击任意本地图片或流程图即可开启支持缩放与拖拽的高清灯箱。
- **纯本地文件夹与草稿工作流**：在一个侧栏里同时管理多个工作区文件夹、外部单文件与未保存草稿，数据完全保存在您的磁盘中。

---

## 核心特性

| 模块 | 能力说明 |
| --- | --- |
| **本地大纲笔记** | 与 Markdown 共用左栏文件列表，文件名隐藏扩展名及 JSON 附件，以层级图标区分大纲，单击直接编辑；左栏“＋”或文件夹右键菜单可新建大纲。支持层级、折叠、聚焦、拖动排序、任务、收藏、同文件双链与镜像、搜索、日记以及 Markdown/OPML 导入导出。正文保存为 `.md`，稳定节点与镜像等信息保存在配套 `.md.zmark.json`；文件管理器中移动时需携带两份文件。[使用说明与当前范围](docs/adr/0044-file-backed-outliner.md)。 |
| **实时编辑** | 统一编辑画布替代源码／分屏／预览切换；增量复用 Markdown 投影，仅对可见行做原生文字排版。保留可选标签条、拖放文件与图片、自动保存、会话恢复和原生中文输入。 |
| **Markdown 与源码支持** | 支持中英文粗斜体、含中文引号和书名号的强调、`==高亮==`、跨段引用链接、脚注、上下标、任务列表、提示引用和按列对齐的表格（Tab／Shift+Tab 切换单元格）。光标移入行内标记可直接编辑。离线 MathJax 4 排版行内公式、独立公式、AMS 对齐环境和化学式，编辑 TeX 时可在下方看到结果。中英文按 Unicode 换行，组合字符和 emoji 保持完整。在空行输入 `$$` 后按回车即可开始写公式块。支持 `[toc]`、`<br>`、常用 HTML 行内样式和代码高亮。[打开排版样张](docs/examples/markdown-rendering.md)。非 Markdown 文件继续使用纯文本编辑器。复制保留选区中的 Markdown。 |
| **Mermaid 与本地媒体** | 基于 `rusty-mermaid` 本机渲染流程图（内置 UTF-8 中文节点修复）；支持 PNG / JPEG / GIF / WebP / SVG 本地图片及内置 `zmark-asset://` 矢量插图（macOS 大图使用原生 ImageIO 缩略解码）；点击任意图表或图片进入 HiDPI 灯箱放大检视。 |
| **工作区侧栏与大纲检索** | 侧栏分工作区文件夹、外部文件与草稿三组展示；支持按文件名实时模糊过滤，并可通过快捷键在**文件夹树**与**文档标题大纲**间快速互切；支持 Shift / Cmd / Ctrl 多选、批量移除（5 秒内可撤销）、移入废纸篓、双击标题原地重命名、将文件或文件夹置顶到所在文件夹最前、拖动边缘调整侧栏宽度以及文档内高亮查找。 |
| **主题调色板与字体排印** | 在原有配色与自定义主题之外新增 **Notion**，支持浅色／深色／跟随系统；正文采用比例字体与分级标题，代码单独使用等宽字体，字号、行高、阅读栏宽可调。2px 光标平滑移动耗时 180ms，呼吸周期为 2 秒。Markdown 输入拼音时，光标常亮并与拼音同步移动。开启减少动态效果后光标保持静态。在「设置 → 外观 → Notion」切换。 |
| **本地壁纸** | 在「设置 → 外观 → 壁纸」选择本地图片，调整透明度和磨砂程度。白天、黑夜分别保存壁纸与效果，跟随应用主题切换；「最近使用」共享最多 20 张已导入图片，点击即可复用。[存储与交互说明](docs/adr/0046-local-wallpapers.md)。 |
| **快捷键自定义与欢迎示例** | 内置 **14 项可点击重录快捷键**，支持 `Backspace` 清空、`Esc` 取消以及冲突检测一键覆盖；首次启动打开具名欢迎示范文档（`欢迎使用 ZMark.md`），内含交互式 `[toc]` 目录与内置矢量 SVG 插画；关闭后不再自动出现，可在「设置 > 关于」中重新打开。 |
| **多语言与 HTML 导出** | 界面与欢迎文档全面覆盖 **10 种语言**（跟随系统、简体中文、繁體中文、English、日本語、한국어、Français、Deutsch、Español、Русский、Português），并支持一键导出排版美观的独立 HTML。 |

---

### LaTeX 与实时 PDF 预览

打开已有的 `.tex`，或从侧栏的「＋」选择「新建 LaTeX 文档」。标题栏的源码、双栏、预览图标分别用于编辑源码、对照 PDF 和单独阅读 PDF。右键点击双栏图标可以交换源码和 PDF 的位置。ZMark 会记住左右顺序和侧栏文件夹的展开状态。在双栏中停笔约 350 毫秒后，ZMark 会将未保存的修改交给本机 `latexmk`。新 PDF 的可见页在后台绘制，画好后在原来的阅读位置和缩放比例下切换。编译出错时显示诊断，并保留上一版 PDF。点击下载图标可选择 PDF 的导出位置。

内置 PDF.js 阅读器默认适合栏宽，可以连续上下滚动。拖选正文即可复制，点击放大镜可搜索全文，也可通过页码、缩略图和文档大纲跳转。「文件 → 打开」可以在独立窗口中阅读已有的 PDF。

右上角的引擎菜单可为当前主文档选择「自动」、pdfLaTeX、XeLaTeX 或 LuaLaTeX。选择会保存在本机，同一工程的章节共用该设置。「自动」优先读取主文件的 `% !TeX program = xelatex` 等声明，再参考成功编译记录。没有记录时先用 LuaLaTeX，遇到可识别的引擎兼容错误会换用相应引擎。

双击 PDF 正文可以打开对应的章节并将光标移到源码。macOS 也支持 ⌘ 单击，Windows 和 Linux 支持 Ctrl 单击。公式、宏展开等位置按 SyncTeX 映射到源行。要从源码返回 PDF，点击 PDF 工具栏的图钉，或按 `⌘⌥J`（Windows、Linux 为 `Ctrl+Alt+J`），对应页面会显示定位标记。

LaTeX 工程侧栏显示章节、参考文献、文档类和样式等源文件。多文件项目可在章节顶部写 `% !TeX root = ../main.tex`。编译和双向定位需要包含 `latexmk`、所选引擎和 `synctex` 的 TeX 发行版。直接阅读已有 PDF 无需安装 TeX。内嵌阅读器在 macOS 使用 WebKit，在 Windows 使用 WebView2，在 Linux/X11 使用 WebKitGTK 4.1。原生 Wayland 会话可在浏览器中打开同一阅读器。Windows 和 Linux 可选装 Poppler 的 `pdfinfo`，用于校正裁剪过的页面上的 SyncTeX 坐标。

## 架构与技术栈

```mermaid
flowchart LR
    Files["本地 Markdown 与代码文件"] --> Core["zmark_core"]
    subgraph CoreEngine["核心解析与工具层 (zmark_core)"]
        Core --> AST["pulldown-cmark (SIMD AST 与源行锚点)"]
        Core --> Syntax["syntect + two-face 多语言高亮"]
        Core --> Mermaid["rusty-mermaid (本地 SVG 图表)"]
        Core --> Export["独立 HTML 导出器"]
        Core --> Config["TOML 配置、10 语种 i18n 与键位映射"]
    end
    AST --> App["zmark_app (GPUI 桌面工作台)"]
    Syntax --> App
    Mermaid --> App
    Config --> App
    App --> Views["实时 Markdown · 纯文本 · 侧栏与大纲 · 灯箱 · 设置"]
```

| 层级 | 核心组件 | 在 ZMark 中的职责 |
| --- | --- | --- |
| **语言与工具链** | **Rust `1.100.0`** | 统一产出 macOS、Windows 与 Linux 原生二进制（版本由 `rust-toolchain.toml` 锁定）。 |
| **桌面 UI 引擎** | **GPUI** (`gpui-pre =0.3.12`, `gpui-component =0.9.1`) | GPU 硬件加速窗口绘制、跨平台文字排版、动作级快捷键分发与取色器组件。 |
| **Markdown 与同步锚点** | **`pulldown-cmark 0.13`** (SIMD) | 高性能 CommonMark / GFM 解析并生成源码行锚点，用于导航与导出。 |
| **代码语法高亮** | **`syntect 5.3`** + **`two-face 0.5.2`** | 覆盖主流编程语言与标记语言高亮（macOS 启用 `onig`，Windows/Linux 启用 `fancy-regex`）。 |
| **Mermaid 与矢量渲染** | **`rusty-mermaid 0.2.0`** + **`usvg 0.45.1`** | 本地将 Mermaid 转为 SVG（附带仓库内中文 UTF-8 修复补丁）并按显示尺寸 HiDPI 栅格化。 |
| **本地图像解码** | **`image 0.25.10`** + macOS ImageIO | 高效解码 PNG、JPEG、GIF、WebP，按纹理预算控制内存并在切走或隐藏时及时释放。 |
| **配置与发布校验** | **`serde`**, **`toml 0.8`**, **`serde_json`**, **`ring`** | 管理 `config.toml` 用户偏好、稀疏快捷键覆写与带签名更新校验。 |

### 代码目录结构

```text
ZMark/
├── crates/
│   ├── zmark_core/        # Markdown AST 与行锚点、HTML 导出、Mermaid、syntect、i18n、配置持久化
│   ├── zmark_app/         # GPUI 桌面工作台、实时编辑、侧栏与大纲、灯箱与设置页
│   └── release_tool/      # 发行打包与签名更新清单工具
├── vendor/
│   └── rusty-mermaid-diagrams/  # 修复 Mermaid 非 ASCII / 中文字符切片越界问题的本地补丁
├── packaging/             # macOS Bundle、Windows Inno Setup 与 Linux 桌面打包配置
├── scripts/               # 本机打包脚本 (bundle_macos.sh)、全量门禁 (full_gate.sh) 与发布脚本
└── docs/                  # 版本更新说明、架构决策记录 (ADR) 与测试维护规范
```

---

## 下载与安装

**当前最新版本：`v0.2.16`** · [版本更新说明](docs/releases/v0.2.16.md)

可从 [GitHub Releases](https://github.com/2716190547/zmark/releases/tag/v0.2.16) 下载对应系统安装包；国内网络也可通过 [Gitee 发行镜像](https://gitee.com/zeng_sc/zmark-releases/releases) 获取 macOS ZIP、Windows 安装包与签名更新清单（DMG 与 Linux 安装包请前往 GitHub 下载）。v0.2.12 及更早版本保留在已归档的 [zmark-releases](https://github.com/2716190547/zmark-releases/releases) 仓库。

| 平台 | 架构 | 安装包格式 | 安装说明 |
| --- | --- | --- | --- |
| **macOS** | Apple Silicon (`arm64`) | `.zip` / `.dmg` | 解压或打开镜像，将 `ZMark.app` 拖入「应用程序」目录即可。 |
| **Windows** | `x86_64` | Setup `.exe` | 双击运行安装向导完成安装。 |
| **Linux** | `x86_64` | `.deb` / `.tar.gz` | 通过 `apt` / `dpkg` 安装 `.deb`，或解压压缩包后运行 `usr/bin/zmark_app`。 |

> [!NOTE]
> macOS 应用包当前为 Ad-Hoc 本地签名（未经过 Apple 公证），Windows 安装程序暂无商业发布者代码签名。预览窗格出于隐私与性能考虑不请求远程网络图片 URL，请使用相对当前文档路径或绝对路径引用本地图片（内置欢迎页矢量图通过 `zmark-asset://` 加载）。导出 HTML 会内嵌排版样式表、`[toc]` 锚点导航与 `<br>` 换行，图片路径保持引用不变，Mermaid 块保留为代码形式。

---

## 默认快捷键速查

设置在主窗口内打开。点击设置左栏顶部的「返回主页面」，即可回到刚才的文档。拖动分隔线可以调整左栏宽度，设置页和文档页共用这个宽度。在 macOS 上，可在「设置 → 外观 → 侧栏玻璃强度」调节窗后颜色的透出程度。

以下所有操作均可在应用内「**设置 → 快捷键**」中点击按钮重新录制（`Backspace` 清空、`Esc` 取消，支持冲突替换）：

| 操作 | macOS | Windows / Linux |
| --- | --- | --- |
| 打开文件 | `Cmd+O` | `Ctrl+O` |
| 新建草稿 | `Cmd+N` | `Ctrl+N` |
| 保存文档 | `Cmd+S` | `Ctrl+S` |
| 关闭当前文档 | `Cmd+W` | `Ctrl+W` |
| 导出独立 HTML | `Cmd+Shift+E` | `Ctrl+Shift+E` |

| 展开 / 收起侧栏 | `Cmd+Shift+B` | `Ctrl+Shift+B` |
| 切换文件夹与文档大纲 | `Cmd+Shift+O` | `Ctrl+Shift+O` |
| 撤销侧栏移除（5 秒内） | `Cmd+Option+Z` | `Ctrl+Alt+Z` |
| 打开设置页 | `Cmd+,` | `Ctrl+,` |
| 当前文档内查找 | `Cmd+F` | `Ctrl+F` |
| 下一个 / 上一个匹配 | `Cmd+G` / `Cmd+Shift+G`（或 `F3` / `Shift+F3`） | `Ctrl+G` / `Ctrl+Shift+G`（或 `F3` / `Shift+F3`） |
| 加粗（Markdown） | `Cmd+B` | `Ctrl+B` |
| 有序列表（Markdown） | `Cmd+Shift+7` | `Ctrl+Shift+7` |
| 退出多选 / 关闭查找 / 关闭弹窗 | `Esc` | `Esc` |

---

## 从源码构建

日常开发位于公开仓库的 `dev` 分支，并定期合入 `master`。项目通过 `rust-toolchain.toml` 锁定 **Rust `1.100.0`**，`rustup` 会自动切换到正确版本：

```sh
git clone https://github.com/2716190547/zmark.git
cd zmark
cargo run -p zmark_app
```

Linux 等平台的系统构建依赖见 [`.github/workflows/build-desktop.yml`](.github/workflows/build-desktop.yml)。

### 常用开发与构建脚本

- **开发期并行与分组快速测试（支持 `all|fast|core|state|editor|preview|media|lightbox|obs`）**：
  ```sh
  ./scripts/dev_check.sh fast
  ```
- **macOS 本机构建并安装到 `/Applications/ZMark.app`**：
  ```sh
  ./scripts/bundle_macos.sh --install
  ```
  本机开发版可在「关于」中手动检查正式版更新。启动时会保留当前开发版本，即使已有下载好的正式版更新。
- **发布前全量门禁校验（workspace 全量测试 + Phase H/I 专项 + 打包）**：
  ```sh
  ./scripts/full_gate.sh --bundle
  ```
- **发布与性能文档**：参阅 [`docs/releases/README.md`](docs/releases/README.md) 与 [`docs/plans/theme-selection-and-memory-audit.md`](docs/plans/theme-selection-and-memory-audit.md)。

---

## 许可协议

ZMark 采用 [MIT](LICENSE-MIT) 或 [Apache-2.0](LICENSE-APACHE) 双许可，使用者可任选其一。

除非另有声明，你提交给本项目的贡献均按上述双许可授权，不附加其他条款。

第三方组件保留各自的许可：界面图标来自 [Lucide](https://lucide.dev/)（[ISC](crates/zmark_app/assets/icons/LICENSE-LUCIDE)）；`vendor/rusty-mermaid-diagrams` 是 [rusty-mermaid](https://github.com/base58ed/rusty-mermaid) 的修补副本（[MIT](vendor/rusty-mermaid-diagrams/LICENSE)）。

---

## 友情链接

- [LINUX DO](https://linux.do/)：真诚、友善、团结、专业的技术社区

实时编辑架构与参考源码版本见 [ADR 0042](docs/adr/0042-live-markdown-editor.md)；增量编辑、后台解析与独立光标绘制见 [ADR 0043](docs/adr/0043-live-rendering-performance.md)。

macOS 原生菜单栏可直接配置外观、字体、排版、保存和语言；任意窗口下 Command+Q 均进入未保存文档确认流程。详见 [ADR 0044](docs/adr/0044-macos-settings-and-menu-bar.md)。
