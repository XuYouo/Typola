use gpui::*;

pub fn init_components(cx: &mut App) {
    if !cx.has_global::<gpui_component::Theme>() {
        gpui_component::init(cx);
        gpui_component::Theme::set_scrollbar_mode(
            gpui_component::scroll::ScrollbarMode::Hover,
            cx,
        );
        cx.bind_keys([KeyBinding::new("escape", crate::actions::CancelRename, Some("InlineRename"))]);
    }
}

/// Keeps gpui-component's root font (settings window, inputs, menus) on the
/// chosen body font, and restores its own default when none is chosen.
fn sync_component_font(cx: &mut App) {
    use gpui_component::Theme;
    static COMPONENT_DEFAULT: std::sync::OnceLock<SharedString> = std::sync::OnceLock::new();
    let default = COMPONENT_DEFAULT.get_or_init(|| Theme::global(cx).font_family.clone()).clone();
    let ui = crate::platform::ui_font();
    let wanted: SharedString = if ui == crate::platform::DEFAULT_UI_FONT { default } else { ui.into() };
    if Theme::global(cx).font_family != wanted {
        Theme::update(cx, |native| native.font_family = wanted);
    }
}

pub fn sync_component_theme(theme: &ThemeColors, cx: &mut App) {
    use gpui_component::{Theme, ThemeMode, scroll::ScrollbarMode};
    sync_component_font(cx);
    let mode = if theme.is_dark { ThemeMode::Dark } else { ThemeMode::Light };
    if Theme::global(cx).mode != mode {
        Theme::change(mode, None, cx);
    }
    let mut colors = Theme::global(cx).colors;
    colors.background = theme.surface;
    colors.foreground = theme.text_primary;
    colors.muted_foreground = theme.text_muted;
    colors.muted = theme.hover_bg();
    colors.accent = theme.control_selection_bg();
    colors.accent_foreground = theme.selection_text();
    colors.primary = theme.accent;
    colors.border = theme.border;
    colors.input = theme.border;
    colors.popover = theme.surface;
    colors.popover_foreground = theme.text_primary;
    colors.selection = theme.selection_bg();
    colors.caret = theme.text_primary.opacity(0.85);
    colors.scrollbar = gpui::transparent_black();
    colors.scrollbar_thumb = theme.text_muted.opacity(0.45);
    colors.scrollbar_thumb_hover = theme.text_muted.opacity(0.75);
    if colors != Theme::global(cx).colors || Theme::global(cx).scrollbar_mode != ScrollbarMode::Hover {
        Theme::update(cx, |native| {
            native.colors = colors;
            native.scrollbar_mode = ScrollbarMode::Hover;
        });
    }
}

#[derive(Debug, Clone)]
pub struct ThemeColors {
    #[allow(dead_code)]
    pub id: &'static str,
    #[allow(dead_code)]
    pub name: &'static str,
    pub is_dark: bool,
    pub native_selection: Option<(bool, Hsla, Hsla)>,
    pub bg: Hsla,
    pub surface: Hsla,
    pub border: Hsla,
    pub text_primary: Hsla,
    pub text_muted: Hsla,
    pub accent: Hsla,
    pub code_bg: Hsla,
    pub conflict_bg: Hsla,
    pub conflict_border: Hsla,
    pub syntax_keyword: Hsla,
    pub syntax_attribute: Hsla,
    pub syntax_function: Hsla,
    pub syntax_string: Hsla,
    pub syntax_number: Hsla,
    pub syntax_comment: Hsla,
    pub syntax_inline_code: Hsla,
    pub syntax_link: Hsla,
    pub syntax_bullet: Hsla,
    pub syntax_code: Hsla,
    /// Markdown heading text in the source editor.
    pub syntax_heading: Hsla,
    /// Bold text, inline code and HTML tags in the source editor.
    pub syntax_emphasis: Hsla,
}

pub struct PaletteDescriptor {
    pub id: &'static str,
    #[allow(dead_code)]
    pub name: &'static str,
    #[allow(dead_code)]
    pub preview_color: Hsla,
}

pub const ALL_PALETTES: &[PaletteDescriptor] = &[
    PaletteDescriptor { id: "notion", name: "Notion", preview_color: Hsla { h: 200.0 / 360.0, s: 0.7, l: 0.5, a: 1.0 } },
    PaletteDescriptor { id: "default", name: "Default", preview_color: Hsla { h: 12.0 / 360.0, s: 0.70, l: 0.52, a: 1.0 } },
    PaletteDescriptor { id: "claude", name: "Claude Warm", preview_color: Hsla { h: 35.0 / 360.0, s: 0.9, l: 0.5, a: 1.0 } },
    PaletteDescriptor { id: "macos", name: "macOS Vibrant", preview_color: Hsla { h: 211.0 / 360.0, s: 1.0, l: 0.45, a: 1.0 } },
    PaletteDescriptor { id: "tokyo-night", name: "Tokyo Night", preview_color: Hsla { h: 224.0 / 360.0, s: 0.88, l: 0.72, a: 1.0 } },
    PaletteDescriptor { id: "nord", name: "Nord", preview_color: Hsla { h: 193.0 / 360.0, s: 0.43, l: 0.67, a: 1.0 } },
    PaletteDescriptor { id: "github", name: "GitHub Light", preview_color: Hsla { h: 212.0 / 360.0, s: 0.92, l: 0.45, a: 1.0 } },
    PaletteDescriptor { id: "solarized", name: "Solarized Light", preview_color: Hsla { h: 44.0 / 360.0, s: 0.85, l: 0.5, a: 1.0 } },
    PaletteDescriptor { id: "one-dark", name: "One Dark Pro", preview_color: Hsla { h: 220.0 / 360.0, s: 0.60, l: 0.55, a: 1.0 } },
];

pub trait HslaExt {
    fn lighten(&self, amount: f32) -> Hsla;
}

impl HslaExt for Hsla {
    fn lighten(&self, amount: f32) -> Hsla {
        Hsla {
            h: self.h,
            s: self.s,
            l: (self.l + amount).clamp(0.0, 1.0),
            a: self.a,
        }
    }
}

impl ThemeColors {
    /// Adaptive selection background:
    /// In default and claude palettes, slightly warm-tinted selection background per Phase H specification.
    /// Other light palettes keep a neutral translucent tint. Other dark palettes tint the
    /// selection with their accent: a 7% text-colour wash had only 1.1-1.4:1 contrast against
    /// the surface and was nearly invisible.
    pub fn selection_bg(&self) -> Hsla {
        if let Some((_, background, _)) = self.native_selection { return background; }
        match self.id {
            "default" => {
                if self.is_dark {
                    Hsla { h: 32.0 / 360.0, s: 0.35, l: 0.60, a: 0.26 }
                } else {
                    Hsla { h: 38.0 / 360.0, s: 0.70, l: 0.52, a: 0.40 }
                }
            }
            "claude" => {
                if self.is_dark {
                    Hsla { h: 35.0 / 360.0, s: 0.45, l: 0.60, a: 0.26 }
                } else {
                    Hsla { h: 35.0 / 360.0, s: 0.75, l: 0.52, a: 0.40 }
                }
            }
            _ if self.is_dark => self
                .accent
                .opacity(if self.id == "solarized" { 0.26 } else { 0.30 }),
            _ => self.accent.opacity(0.30),
        }
    }

    /// Shared control selection, independent of document text selection.
    pub fn destructive_text(&self) -> Hsla {
        if self.is_dark { rgb(0xff8a80).into() } else { rgb(0xb42318).into() }
    }

    pub fn control_selection_bg(&self) -> Hsla {
        // Only Default uses warm gray; other palettes retain their own accent tint.
        let (tint, weight) = if self.id == "default" {
            (if self.is_dark { rgb(0xb5b2a5) } else { rgb(0xd4cfb7) },
             if self.is_dark { 0.24 } else { 0.52 })
        } else {
            (self.accent.to_rgb(), if self.is_dark { 0.20 } else { 0.12 })
        };
        let base = self.surface.to_rgb();
        let mut weighted = base;
        weighted.r += (tint.r - base.r) * weight;
        weighted.g += (tint.g - base.g) * weight;
        weighted.b += (tint.b - base.b) * weight;
        weighted.a = 1.0;
        weighted.into()
    }

    /// Adaptive hover background: subtle translucent highlight
    pub fn hover_bg(&self) -> Hsla {
        self.text_primary.opacity(0.04)
    }

    /// Neutral structural colors for reading blocks.
    pub fn blockquote_border(&self) -> Hsla {
        self.text_primary.opacity(0.15)
    }

    pub fn blockquote_bg(&self) -> Hsla {
        self.text_primary.opacity(0.02)
    }

    pub fn table_header_bg(&self) -> Hsla {
        self.text_primary.opacity(0.02)
    }

    pub fn table_border(&self) -> Hsla {
        self.text_primary.opacity(0.08)
    }

    pub fn table_row_border(&self) -> Hsla {
        self.text_primary.opacity(0.06)
    }

    pub fn heading_rule(&self) -> Hsla {
        self.text_primary.opacity(0.08)
    }

    pub fn text_selection_foreground(&self) -> Hsla {
        self.native_selection.map(|(_, _, foreground)| foreground).unwrap_or(self.text_primary)
    }

    pub fn refresh_native_selection(&mut self, active: bool) {
        if self.native_selection.is_none_or(|(was_active, _, _)| was_active != active) {
            self.native_selection = crate::platform::text_selection_colors(self.is_dark, active)
                .map(|(background, foreground)| (active, background, foreground));
        }
    }

    /// Adaptive selection text color: primary foreground
    pub fn selection_text(&self) -> Hsla {
        if self.id == "solarized" {
            if self.is_dark { rgb(0xeee8d5).into() } else { rgb(0x073642).into() }
        } else { self.text_primary }
    }

    /// Resolves semantic color for a syntax role in code blocks and editor.
    pub fn syntax_color_for_role(&self, role: zmark_core::syntax::SyntaxRole) -> Hsla {
        match role {
            zmark_core::syntax::SyntaxRole::Plain => self.syntax_code,
            zmark_core::syntax::SyntaxRole::Keyword => self.syntax_keyword,
            zmark_core::syntax::SyntaxRole::Attribute => self.syntax_attribute,
            zmark_core::syntax::SyntaxRole::Function => self.syntax_function,
            zmark_core::syntax::SyntaxRole::String => self.syntax_string,
            zmark_core::syntax::SyntaxRole::Number => self.syntax_number,
            zmark_core::syntax::SyntaxRole::Comment => self.syntax_comment,
        }
    }

    /// Adaptive segmented control track background:
    /// - Light mode: `text_primary.opacity(0.06)`
    /// - Dark mode: `surface.lighten(0.03)`
    pub fn segmented_track_bg(&self) -> Hsla {
        if self.is_dark {
            self.surface.lighten(0.03)
        } else {
            self.text_primary.opacity(0.12)
        }
    }

    /// Adaptive segmented control active thumb background:
    /// - Light mode: `surface` (pure white card)
    /// - Dark mode: `surface.lighten(0.08)` (bright embossed layer)
    pub fn segmented_thumb_bg(&self) -> Hsla {
        if self.is_dark {
            self.surface.lighten(0.08)
        } else {
            self.surface
        }
    }

    /// Adaptive segmented control active thumb hairline border:
    /// - Light mode: `border.opacity(0.45)`
    /// - Dark mode: `border.opacity(0.65)`
    pub fn segmented_thumb_border(&self) -> Hsla {
        if self.is_dark {
            self.border.opacity(0.65)
        } else {
            self.border.opacity(0.45)
        }
    }

    /// Adaptive segmented control active thumb text color:
    /// High-contrast primary text color.
    pub fn segmented_thumb_text(&self) -> Hsla {
        self.selection_text()
    }

    /// Adaptive segmented control inactive option text color:
    /// Muted text color.
    pub fn segmented_inactive_text(&self) -> Hsla {
        self.text_muted
    }

    /// Parses a `#rrggbb` or `rrggbb` hex string into an opaque `Hsla` color.
    pub fn parse_hex_rgb(input: &str) -> Option<Hsla> {
        let normalized = zmark_core::config::normalize_hex_rgb(input)?;
        let value = u32::from_str_radix(&normalized[1..], 16).ok()?;
        Some(rgb(value).into())
    }

    /// Formats an `Hsla` color as lowercase `#rrggbb`.
    pub fn hsla_to_hex(color: Hsla) -> String {
        let c = color.to_rgb();
        let r = (c.r.clamp(0.0, 1.0) * 255.0).round() as u8;
        let g = (c.g.clamp(0.0, 1.0) * 255.0).round() as u8;
        let b = (c.b.clamp(0.0, 1.0) * 255.0).round() as u8;
        format!("#{r:02x}{g:02x}{b:02x}")
    }

    /// Returns whether `palette_id` names a built-in palette or the custom palette.
    pub fn is_valid_palette_id(palette_id: &str) -> bool {
        palette_id == zmark_core::config::CUSTOM_PALETTE_ID
            || ALL_PALETTES.iter().any(|p| p.id == palette_id)
    }

    /// Returns the color assigned to a customizable slot.
    pub fn slot(&self, slot: zmark_core::config::CustomColorSlot) -> Hsla {
        use zmark_core::config::CustomColorSlot;
        match slot {
            CustomColorSlot::Bg => self.bg,
            CustomColorSlot::Surface => self.surface,
            CustomColorSlot::Border => self.border,
            CustomColorSlot::TextPrimary => self.text_primary,
            CustomColorSlot::TextMuted => self.text_muted,
            CustomColorSlot::Accent => self.accent,
            CustomColorSlot::CodeBg => self.code_bg,
            CustomColorSlot::SyntaxHeading => self.syntax_heading,
            CustomColorSlot::SyntaxEmphasis => self.syntax_emphasis,
            CustomColorSlot::SyntaxInlineCode => self.syntax_inline_code,
            CustomColorSlot::SyntaxLink => self.syntax_link,
            CustomColorSlot::SyntaxBullet => self.syntax_bullet,
            CustomColorSlot::SyntaxCode => self.syntax_code,
            CustomColorSlot::SyntaxKeyword => self.syntax_keyword,
            CustomColorSlot::SyntaxFunction => self.syntax_function,
            CustomColorSlot::SyntaxAttribute => self.syntax_attribute,
            CustomColorSlot::SyntaxString => self.syntax_string,
            CustomColorSlot::SyntaxNumber => self.syntax_number,
            CustomColorSlot::SyntaxComment => self.syntax_comment,
        }
    }

    /// Returns a mutable reference to a customizable slot's color.
    pub fn slot_mut(&mut self, slot: zmark_core::config::CustomColorSlot) -> &mut Hsla {
        use zmark_core::config::CustomColorSlot;
        match slot {
            CustomColorSlot::Bg => &mut self.bg,
            CustomColorSlot::Surface => &mut self.surface,
            CustomColorSlot::Border => &mut self.border,
            CustomColorSlot::TextPrimary => &mut self.text_primary,
            CustomColorSlot::TextMuted => &mut self.text_muted,
            CustomColorSlot::Accent => &mut self.accent,
            CustomColorSlot::CodeBg => &mut self.code_bg,
            CustomColorSlot::SyntaxHeading => &mut self.syntax_heading,
            CustomColorSlot::SyntaxEmphasis => &mut self.syntax_emphasis,
            CustomColorSlot::SyntaxInlineCode => &mut self.syntax_inline_code,
            CustomColorSlot::SyntaxLink => &mut self.syntax_link,
            CustomColorSlot::SyntaxBullet => &mut self.syntax_bullet,
            CustomColorSlot::SyntaxCode => &mut self.syntax_code,
            CustomColorSlot::SyntaxKeyword => &mut self.syntax_keyword,
            CustomColorSlot::SyntaxFunction => &mut self.syntax_function,
            CustomColorSlot::SyntaxAttribute => &mut self.syntax_attribute,
            CustomColorSlot::SyntaxString => &mut self.syntax_string,
            CustomColorSlot::SyntaxNumber => &mut self.syntax_number,
            CustomColorSlot::SyntaxComment => &mut self.syntax_comment,
        }
    }

    /// Exports this theme's customizable slots as `#rrggbb` hex strings.
    pub fn to_custom_palette(&self) -> zmark_core::config::CustomThemePalette {
        let mut out = zmark_core::config::CustomThemePalette::default();
        for &slot in &zmark_core::config::CustomColorSlot::ALL {
            out.set(slot, Some(Self::hsla_to_hex(self.slot(slot))));
        }
        out
    }

    /// Builds a custom theme from saved hex overrides, falling back per slot to Default.
    pub fn from_custom_palette(
        custom: &zmark_core::config::CustomThemePalette,
        is_dark: bool,
    ) -> Self {
        let mut theme = Self::default_palette(is_dark);
        theme.id = zmark_core::config::CUSTOM_PALETTE_ID;
        theme.name = "Custom";
        for &slot in &zmark_core::config::CustomColorSlot::ALL {
            if let Some(hex) = custom.get(slot).and_then(Self::parse_hex_rgb) {
                *theme.slot_mut(slot) = hex;
            }
        }
        theme
    }

    /// Resolves the active theme from full user preferences, including custom overrides.
    pub fn resolve_preferences(
        preferences: &zmark_core::config::Preferences,
        is_dark: bool,
    ) -> Self {
        if preferences.palette == zmark_core::config::CUSTOM_PALETTE_ID {
            Self::from_custom_palette(preferences.custom_theme.variant(is_dark), is_dark)
        } else {
            Self::resolve(&preferences.palette, is_dark)
        }
    }

    pub fn resolve(palette_id: &str, is_dark: bool) -> Self {
        match palette_id {
            "notion" => Self::notion(is_dark),
            "default" | "miaoyan" => Self::default_palette(is_dark),
            "claude" => Self::claude_warm(is_dark),
            "macos" => Self::macos(is_dark),
            "tokyo-night" => Self::tokyo_night(is_dark),
            "nord" => Self::nord(is_dark),
            "github" => Self::github(is_dark),
            "solarized" => Self::solarized(is_dark),
            "one-dark" => Self::one_dark(is_dark),
            zmark_core::config::CUSTOM_PALETTE_ID => {
                let mut theme = Self::default_palette(is_dark);
                theme.id = zmark_core::config::CUSTOM_PALETTE_ID;
                theme.name = "Custom";
                theme
            }
            _ => Self::default_palette(is_dark),
        }
    }

    /// Neutral paper, warm charcoal and a restrained blue accent inspired by
    /// royc01/notion-theme. Uses the same semantic roles as every other palette.
    pub fn notion(is_dark: bool) -> Self {
        let mut theme = Self::default_palette(is_dark);
        theme.id = "notion";
        theme.name = "Notion";
        let colors = if is_dark {
            [0x202020, 0x191919, 0x373737, 0xe6e6e5, 0x9b9b9b, 0x529cca, 0x252525]
        } else {
            [0xf7f7f5, 0xffffff, 0xe9e9e7, 0x37352f, 0x787774, 0x2383e2, 0xf7f6f3]
        };
        theme.bg = rgb(colors[0]).into();
        theme.surface = rgb(colors[1]).into();
        theme.border = rgb(colors[2]).into();
        theme.text_primary = rgb(colors[3]).into();
        theme.text_muted = rgb(colors[4]).into();
        theme.accent = rgb(colors[5]).into();
        theme.code_bg = rgb(colors[6]).into();
        theme.syntax_heading = theme.text_primary;
        theme.syntax_emphasis = theme.text_primary;
        theme.syntax_code = theme.text_primary;
        theme.syntax_inline_code = rgb(if is_dark { 0xeb5757 } else { 0xd44c47 }).into();
        theme.syntax_link = theme.accent;
        theme.syntax_bullet = theme.text_primary;
        theme
    }

    pub fn default_palette(is_dark: bool) -> Self {
        if is_dark {
            Self {
                id: "default",
                name: "Default",
                is_dark: true,
                bg: rgb(0x181716).into(),      // Warm deep espresso (#181716)
                surface: rgb(0x21201e).into(), // Warm dark stone surface (#21201E)
                border: rgb(0x32302d).into(),  // Warm dark hairline divider (#32302D)
                text_primary: rgb(0xf3f1ed).into(), // Warm light stone text (#F3F1ED)
                text_muted: rgb(0x938e86).into(),   // Warm muted secondary text (#938E86)
                accent: rgb(0xe26543).into(),  // Warm terracotta coral highlight (#E26543)
                code_bg: rgb(0x282623).into(),
                conflict_bg: rgb(0x382218).into(),
                conflict_border: rgb(0x5e3322).into(),
                syntax_keyword: rgb(0xe28c8c).into(),
                syntax_attribute: rgb(0x9bb7d4).into(),
                syntax_function: rgb(0x7fb0ff).into(),
                syntax_string: rgb(0xa8c79a).into(),
                syntax_number: rgb(0xe0b080).into(),
                syntax_comment: rgb(0x949494).into(),
                syntax_inline_code: rgb(0xf3f1ed).into(),
                syntax_link: rgb(0x6fb3aa).into(),
                syntax_bullet: rgb(0x8c8c8c).into(),
                syntax_code: rgb(0xd8d4cc).into(),
                syntax_heading: rgb(0xb69cf0).into(),
                native_selection: None,
                syntax_emphasis: rgb(0xd9b45a).into(),
            }
        } else {
            Self {
                id: "default",
                name: "Default",
                is_dark: false,
                bg: rgb(0xf5f4f0).into(),      // Warm stone paper for window & sidebar (#F5F4F0)
                surface: rgb(0xffffff).into(), // Pure crisp white paper canvas (#FFFFFF)
                border: rgb(0xe6e4de).into(),  // Delicate warm stone hairline divider (#E6E4DE)
                text_primary: rgb(0x2c2c2c).into(), // Neutral carbon text (#2C2C2C)
                text_muted: rgb(0x8c8c8c).into(),   // Neutral secondary text (#8C8C8C)
                accent: rgb(0xd9532f).into(),  // Warm Terracotta Coral matching Logo (#D9532F)
                code_bg: rgb(0xf6f5ef).into(), // Warm paper code block (#F6F5EF)
                conflict_bg: rgb(0xfef3e8).into(),
                conflict_border: rgb(0xfcd9b8).into(),
                syntax_keyword: rgb(0xa43f3f).into(),
                syntax_attribute: rgb(0x4a6785).into(),
                syntax_function: rgb(0x265bbe).into(),
                syntax_string: rgb(0x4f6f52).into(),
                syntax_number: rgb(0x8a5a2b).into(),
                syntax_comment: rgb(0x626c77).into(), // >=4.5:1 on code_bg
                syntax_inline_code: rgb(0x2c2c2c).into(),
                syntax_link: rgb(0x3a7a74).into(), // teal, 4.5:1 on code_bg
                syntax_bullet: rgb(0x8c8c8c).into(), // Markdown markers fade into the page
                syntax_code: rgb(0x3e4a56).into(),
                syntax_heading: rgb(0x5e3db3).into(), // violet headings
                native_selection: None,
                syntax_emphasis: rgb(0x7a5f12).into(), // gold bold / inline code
            }
        }
    }

    pub fn claude_warm(is_dark: bool) -> Self {
        if is_dark {
            Self {
                id: "claude",
                name: "Claude Warm",
                is_dark: true,
                bg: rgb(0x1a1917).into(),
                surface: rgb(0x24221f).into(),
                border: rgb(0x36332e).into(),
                text_primary: rgb(0xeae7e1).into(),
                text_muted: rgb(0x9e978c).into(),
                accent: rgb(0xf59e0b).into(),
                code_bg: rgb(0x2c2925).into(),
                conflict_bg: rgb(0x451a03).into(),
                conflict_border: rgb(0xb45309).into(),
                syntax_keyword: rgb(0xd2a8ff).into(),
                syntax_attribute: rgb(0x9bb7d4).into(),
                syntax_function: rgb(0x9bb7d4).into(),
                syntax_string: rgb(0xe5c07b).into(),
                syntax_number: rgb(0xf39c6b).into(),
                syntax_comment: rgb(0xa8a29e).into(),
                syntax_inline_code: rgb(0xfafaf9).into(),
                syntax_link: rgb(0xfbbf24).into(),
                syntax_bullet: rgb(0xfbbf24).into(),
                syntax_code: rgb(0xe5b567).into(),
                syntax_heading: rgb(0xd2a8ff).into(),
                native_selection: None,
                syntax_emphasis: rgb(0xf39c6b).into(),
            }
        } else {
            Self {
                id: "claude",
                name: "Claude Warm",
                is_dark: false,
                bg: rgb(0xfaf9f6).into(),
                surface: rgb(0xf3efea).into(),
                border: rgb(0xe6dfd5).into(),
                text_primary: rgb(0x2a2723).into(),
                text_muted: rgb(0x797369).into(),
                accent: rgb(0xd97706).into(),
                code_bg: rgb(0xf6f5ef).into(),
                conflict_bg: rgb(0xfef3c7).into(),
                conflict_border: rgb(0xf59e0b).into(),
                syntax_keyword: rgb(0x7d56b3).into(),
                syntax_attribute: rgb(0x596a88).into(),
                syntax_function: rgb(0x596a88).into(),
                syntax_string: rgb(0x8a6b12).into(),
                syntax_number: rgb(0x995b2b).into(),
                syntax_comment: rgb(0x676d65).into(),
                syntax_inline_code: rgb(0x292524).into(),
                syntax_link: rgb(0xb45309).into(),
                syntax_bullet: rgb(0xd97706).into(),
                syntax_code: rgb(0x6b4e1b).into(),
                syntax_heading: rgb(0x7d56b3).into(),
                native_selection: None,
                syntax_emphasis: rgb(0x995b2b).into(),
            }
        }
    }

    pub fn macos(is_dark: bool) -> Self {
        if is_dark {
            Self {
                id: "macos",
                name: "macOS Vibrant",
                is_dark: true,
                bg: rgb(0x1c1c1e).into(),
                surface: rgb(0x2c2c2e).into(),
                border: rgb(0x3a3a3c).into(),
                text_primary: rgb(0xf5f5f7).into(),
                text_muted: rgb(0x8e8e93).into(),
                accent: rgb(0x2997ff).into(),
                code_bg: rgb(0x252528).into(),
                conflict_bg: rgb(0x451a03).into(),
                conflict_border: rgb(0xb45309).into(),
                syntax_keyword: rgb(0xc76cf5).into(),
                syntax_attribute: rgb(0x64d2ff).into(),
                syntax_function: rgb(0x64d2ff).into(),
                syntax_string: rgb(0x30d158).into(),
                syntax_number: rgb(0xff9f0a).into(),
                syntax_comment: rgb(0x98989d).into(),
                syntax_inline_code: rgb(0xffffff).into(),
                syntax_link: rgb(0x0a84ff).into(),
                syntax_bullet: rgb(0x0a84ff).into(),
                syntax_code: rgb(0x70b0ff).into(),
                syntax_heading: rgb(0xc76cf5).into(),
                native_selection: None,
                syntax_emphasis: rgb(0xff9f0a).into(),
            }
        } else {
            Self {
                id: "macos",
                name: "macOS Vibrant",
                is_dark: false,
                bg: rgb(0xeeeeef).into(),
                surface: rgb(0xffffff).into(),
                border: rgb(0xdcdce0).into(),
                text_primary: rgb(0x1d1d1f).into(),
                text_muted: rgb(0x86868b).into(),
                accent: rgb(0x0071e3).into(),
                code_bg: rgb(0xf0f0f2).into(),
                conflict_bg: rgb(0xfef3c7).into(),
                conflict_border: rgb(0xf59e0b).into(),
                syntax_keyword: rgb(0x7b1fa2).into(),
                syntax_attribute: rgb(0x00695c).into(),
                syntax_function: rgb(0x00695c).into(),
                syntax_string: rgb(0x1b5e20).into(),
                syntax_number: rgb(0xbf360c).into(),
                syntax_comment: rgb(0x546e7a).into(),
                syntax_inline_code: rgb(0x1c1c1e).into(),
                syntax_link: rgb(0x007aff).into(),
                syntax_bullet: rgb(0x007aff).into(),
                syntax_code: rgb(0x1b4d89).into(),
                syntax_heading: rgb(0x7b1fa2).into(),
                native_selection: None,
                syntax_emphasis: rgb(0xbf360c).into(),
            }
        }
    }

    pub fn tokyo_night(is_dark: bool) -> Self {
        if is_dark {
            Self {
                id: "tokyo-night",
                name: "Tokyo Night",
                is_dark: true,
                bg: rgb(0x1a1b26).into(),
                surface: rgb(0x1f2335).into(),
                border: rgb(0x292e42).into(),
                text_primary: rgb(0xc0caf5).into(),
                text_muted: rgb(0x7aa2f7).into(),
                accent: rgb(0x7aa2f7).into(),
                code_bg: rgb(0x24283b).into(),
                conflict_bg: rgb(0x441b22).into(),
                conflict_border: rgb(0xf7768e).into(),
                syntax_keyword: rgb(0xbb9af7).into(),
                syntax_attribute: rgb(0x7dcfff).into(),
                syntax_function: rgb(0x7dcfff).into(),
                syntax_string: rgb(0x9ece6a).into(),
                syntax_number: rgb(0xff9e64).into(),
                syntax_comment: rgb(0xa9b1d6).into(),
                syntax_inline_code: rgb(0xc0caf5).into(),
                syntax_link: rgb(0x7dcfff).into(),
                syntax_bullet: rgb(0x7aa2f7).into(),
                syntax_code: rgb(0x8ba4e8).into(),
                syntax_heading: rgb(0xbb9af7).into(),
                native_selection: None,
                syntax_emphasis: rgb(0xff9e64).into(),
            }
        } else {
            Self {
                id: "tokyo-night",
                name: "Tokyo Night",
                is_dark: false,
                bg: rgb(0xe1e2e7).into(),
                surface: rgb(0xd5d6db).into(),
                border: rgb(0xb4b5b9).into(),
                text_primary: rgb(0x343b58).into(),
                text_muted: rgb(0x565f89).into(),
                accent: rgb(0x3d59a1).into(),
                code_bg: rgb(0xe1e2e7).into(),
                conflict_bg: rgb(0xfde8e8).into(),
                conflict_border: rgb(0xf7768e).into(),
                syntax_keyword: rgb(0x5a32a3).into(),
                syntax_attribute: rgb(0x145a55).into(),
                syntax_function: rgb(0x145a55).into(),
                syntax_string: rgb(0x2b4c1c).into(),
                syntax_number: rgb(0x8a2034).into(),
                syntax_comment: rgb(0x4a4e69).into(),
                syntax_inline_code: rgb(0x343b58).into(),
                syntax_link: rgb(0x2e7de9).into(),
                syntax_bullet: rgb(0x2e7de9).into(),
                syntax_code: rgb(0x2e4374).into(),
                syntax_heading: rgb(0x5a32a3).into(),
                native_selection: None,
                syntax_emphasis: rgb(0x8a2034).into(),
            }
        }
    }

    pub fn nord(is_dark: bool) -> Self {
        if is_dark {
            Self {
                id: "nord",
                name: "Nord",
                is_dark: true,
                bg: rgb(0x2e3440).into(),
                surface: rgb(0x3b4252).into(),
                border: rgb(0x434c5e).into(),
                text_primary: rgb(0xeceff4).into(),
                text_muted: rgb(0xd8dee9).into(),
                accent: rgb(0x88c0d0).into(),
                code_bg: rgb(0x3b4252).into(),
                conflict_bg: rgb(0x4c3238).into(),
                conflict_border: rgb(0xbf616a).into(),
                syntax_keyword: rgb(0xcdabe1).into(),
                syntax_attribute: rgb(0x88c0d0).into(),
                syntax_function: rgb(0x88c0d0).into(),
                syntax_string: rgb(0xbbe2a3).into(),
                syntax_number: rgb(0xebcb8b).into(),
                syntax_comment: rgb(0xb8c5db).into(),
                syntax_inline_code: rgb(0xeceff4).into(),
                syntax_link: rgb(0x88c0d0).into(),
                syntax_bullet: rgb(0x88c0d0).into(),
                syntax_code: rgb(0x98c4d8).into(),
                syntax_heading: rgb(0xcdabe1).into(),
                native_selection: None,
                syntax_emphasis: rgb(0xebcb8b).into(),
            }
        } else {
            Self {
                id: "nord",
                name: "Nord",
                is_dark: false,
                bg: rgb(0xeceff4).into(),
                surface: rgb(0xe5e9f0).into(),
                border: rgb(0xd8dee9).into(),
                text_primary: rgb(0x2e3440).into(),
                text_muted: rgb(0x4c566a).into(),
                accent: rgb(0x5e81ac).into(),
                code_bg: rgb(0xe5e9f0).into(),
                conflict_bg: rgb(0xfbedee).into(),
                conflict_border: rgb(0xbf616a).into(),
                syntax_keyword: rgb(0x7c4d7e).into(),
                syntax_attribute: rgb(0x2e6b7d).into(),
                syntax_function: rgb(0x2e6b7d).into(),
                syntax_string: rgb(0x3b6e4c).into(),
                syntax_number: rgb(0x8b4726).into(),
                syntax_comment: rgb(0x4c566a).into(),
                syntax_inline_code: rgb(0x2e3440).into(),
                syntax_link: rgb(0x88c0d0).into(),
                syntax_bullet: rgb(0x5e81ac).into(),
                syntax_code: rgb(0x3b5373).into(),
                syntax_heading: rgb(0x7c4d7e).into(),
                native_selection: None,
                syntax_emphasis: rgb(0x8b4726).into(),
            }
        }
    }

    pub fn github(is_dark: bool) -> Self {
        if is_dark {
            Self {
                id: "github",
                name: "GitHub Modern",
                is_dark: true,
                bg: rgb(0x0d1117).into(),
                surface: rgb(0x161b22).into(),
                border: rgb(0x30363d).into(),
                text_primary: rgb(0xe6edf3).into(),
                text_muted: rgb(0x848d97).into(),
                accent: rgb(0x2f81f7).into(),
                code_bg: rgb(0x1f242c).into(),
                conflict_bg: rgb(0x3d1d20).into(),
                conflict_border: rgb(0xf85149).into(),
                syntax_keyword: rgb(0xff7b72).into(),
                syntax_attribute: rgb(0x79c0ff).into(),
                syntax_function: rgb(0x79c0ff).into(),
                syntax_string: rgb(0xa5d6ff).into(),
                syntax_number: rgb(0xffa657).into(),
                syntax_comment: rgb(0x8b949e).into(),
                syntax_inline_code: rgb(0xc9d1d9).into(),
                syntax_link: rgb(0x58a6ff).into(),
                syntax_bullet: rgb(0x58a6ff).into(),
                syntax_code: rgb(0xd0d7de).into(),
                syntax_heading: rgb(0xff7b72).into(),
                native_selection: None,
                syntax_emphasis: rgb(0xffa657).into(),
            }
        } else {
            Self {
                id: "github",
                name: "GitHub Modern",
                is_dark: false,
                bg: rgb(0xf4f6f8).into(),
                surface: rgb(0xffffff).into(),
                border: rgb(0xd0d7de).into(),
                text_primary: rgb(0x1f2328).into(),
                text_muted: rgb(0x656d76).into(),
                accent: rgb(0x0969da).into(),
                code_bg: rgb(0xf1f5f9).into(),
                conflict_bg: rgb(0xffebe9).into(),
                conflict_border: rgb(0xcf222e).into(),
                syntax_keyword: rgb(0xcf222e).into(),
                syntax_attribute: rgb(0x0550ae).into(),
                syntax_function: rgb(0x0550ae).into(),
                syntax_string: rgb(0x0a3069).into(),
                syntax_number: rgb(0x953800).into(),
                syntax_comment: rgb(0x57606a).into(),
                syntax_inline_code: rgb(0x24292f).into(),
                syntax_link: rgb(0x0969da).into(),
                syntax_bullet: rgb(0x0969da).into(),
                syntax_code: rgb(0x24292f).into(),
                syntax_heading: rgb(0xcf222e).into(),
                native_selection: None,
                syntax_emphasis: rgb(0x953800).into(),
            }
        }
    }

    pub fn solarized(is_dark: bool) -> Self {
        if is_dark {
            Self {
                id: "solarized",
                name: "Solarized",
                is_dark: true,
                bg: rgb(0x002b36).into(),
                surface: rgb(0x073642).into(),
                border: rgb(0x586e75).into(),
                text_primary: rgb(0x839496).into(),
                text_muted: rgb(0x657b83).into(),
                accent: rgb(0x2aa198).into(),
                code_bg: rgb(0x073642).into(),
                conflict_bg: rgb(0x3e1f24).into(),
                conflict_border: rgb(0xdc322f).into(),
                syntax_keyword: rgb(0x99ad00).into(),
                syntax_attribute: rgb(0x35b5ab).into(),
                syntax_function: rgb(0x35b5ab).into(),
                syntax_string: rgb(0x3ec2b7).into(),
                syntax_number: rgb(0xf279b2).into(),
                syntax_comment: rgb(0x93a1a1).into(),
                syntax_inline_code: rgb(0x93a1a1).into(),
                syntax_link: rgb(0x6c71c4).into(),
                syntax_bullet: rgb(0x2aa198).into(),
                syntax_code: rgb(0x93a1a1).into(),
                syntax_heading: rgb(0x99ad00).into(),
                native_selection: None,
                syntax_emphasis: rgb(0xf279b2).into(),
            }
        } else {
            Self {
                id: "solarized",
                name: "Solarized",
                is_dark: false,
                bg: rgb(0xfdf6e3).into(),
                surface: rgb(0xeee8d5).into(),
                border: rgb(0x93a1a1).into(),
                text_primary: rgb(0x586e75).into(),
                text_muted: rgb(0x93a1a1).into(),
                accent: rgb(0x268bd2).into(),
                code_bg: rgb(0xeee8d5).into(),
                conflict_bg: rgb(0xfdf0ed).into(),
                conflict_border: rgb(0xdc322f).into(),
                syntax_keyword: rgb(0x586e00).into(),
                syntax_attribute: rgb(0x1a6b63).into(),
                syntax_function: rgb(0x1a6b63).into(),
                syntax_string: rgb(0x19665f).into(),
                syntax_number: rgb(0xb53900).into(),
                syntax_comment: rgb(0x475b62).into(),
                syntax_inline_code: rgb(0x073642).into(),
                syntax_link: rgb(0x6c71c4).into(),
                syntax_bullet: rgb(0x268bd2).into(),
                syntax_code: rgb(0x475b62).into(),
                syntax_heading: rgb(0x586e00).into(),
                native_selection: None,
                syntax_emphasis: rgb(0xb53900).into(),
            }
        }
    }

    pub fn one_dark(is_dark: bool) -> Self {
        if is_dark {
            Self {
                id: "one-dark",
                name: "One Dark Pro",
                is_dark: true,
                bg: rgb(0x21252b).into(),
                surface: rgb(0x282c34).into(),
                border: rgb(0x353b45).into(),
                text_primary: rgb(0xabb2bf).into(),
                text_muted: rgb(0x5c6370).into(),
                accent: rgb(0x61afef).into(),
                code_bg: rgb(0x1e2227).into(),
                conflict_bg: rgb(0x451a03).into(),
                conflict_border: rgb(0xb45309).into(),
                syntax_keyword: rgb(0xc678dd).into(),
                syntax_attribute: rgb(0x61afef).into(),
                syntax_function: rgb(0x61afef).into(),
                syntax_string: rgb(0x98c379).into(),
                syntax_number: rgb(0xd19a66).into(),
                syntax_comment: rgb(0x8e939d).into(),
                syntax_inline_code: rgb(0xabb2bf).into(),
                syntax_link: rgb(0x61afef).into(),
                syntax_bullet: rgb(0x61afef).into(),
                syntax_code: rgb(0xabb2bf).into(),
                syntax_heading: rgb(0xc678dd).into(),
                native_selection: None,
                syntax_emphasis: rgb(0xd19a66).into(),
            }
        } else {
            Self {
                id: "one-dark",
                name: "One Dark Pro",
                is_dark: false,
                bg: rgb(0xfafafa).into(),
                surface: rgb(0xf0f0f0).into(),
                border: rgb(0xe0e0e0).into(),
                text_primary: rgb(0x383a42).into(),
                text_muted: rgb(0xa0a1a7).into(),
                accent: rgb(0x4078f2).into(),
                code_bg: rgb(0xf4f4f4).into(),
                conflict_bg: rgb(0xfef2f2).into(),
                conflict_border: rgb(0xfecaca).into(),
                syntax_keyword: rgb(0xa626a4).into(),
                syntax_attribute: rgb(0x2d5bc2).into(),
                syntax_function: rgb(0x2d5bc2).into(),
                syntax_string: rgb(0x2f6e2e).into(),
                syntax_number: rgb(0x8a5b00).into(),
                syntax_comment: rgb(0x6a6d75).into(),
                syntax_inline_code: rgb(0x383a42).into(),
                syntax_link: rgb(0x4078f2).into(),
                syntax_bullet: rgb(0x4078f2).into(),
                syntax_code: rgb(0x383a42).into(),
                syntax_heading: rgb(0xa626a4).into(),
                native_selection: None,
                syntax_emphasis: rgb(0x8a5b00).into(),
            }
        }
    }
}
