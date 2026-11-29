use crate::theme::ThemeColors;
use gpui::prelude::*;
use gpui::{div, px, Div, Hsla, InteractiveElement, Stateful, Styled};

pub(super) const PANEL_RADIUS: f32 = 12.0;

pub(super) fn width(preferred: f32, viewport: f32) -> f32 {
    // Keep room for the document even when a previously wide window is resized.
    preferred.min((viewport - 240.0).max(zmark_core::config::MIN_DRAWER_WIDTH))
}

pub(super) fn sidebar(visible_width: f32) -> Div {
    div().w(px(visible_width)).flex_shrink_0().h_full().overflow_hidden()
}

pub(super) fn backdrop(theme: &ThemeColors, glass: u8) -> Hsla {
    if cfg!(target_os = "macos") {
        // Keep some palette tint even over very bright or very dark windows.
        theme.bg.opacity(1.0 - 0.76 * f32::from(glass) / 100.0)
    } else {
        theme.bg
    }
}

pub(super) fn content_panel(id: &'static str, theme: &ThemeColors, radius: f32) -> Stateful<Div> {
    div().id(id).relative().flex_1().min_w(px(0.)).min_h(px(0.)).h_full()
        .rounded(px(radius)).bg(theme.surface)
        .when(radius > 0.0, |el| el.border_l_1().border_color(theme.text_primary.opacity(0.09)))
}
