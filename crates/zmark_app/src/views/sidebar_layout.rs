use crate::theme::ThemeColors;
use gpui::prelude::*;
use gpui::{
    div, linear_color_stop, linear_gradient, px, rgb, Background, Div, Hsla, InteractiveElement,
    Stateful, Styled,
};

pub(super) const PANEL_RADIUS: f32 = 12.0;

pub(super) fn width(preferred: f32, viewport: f32) -> f32 {
    // Keep room for the document even when a previously wide window is resized.
    preferred.min((viewport - 240.0).max(zmark_core::config::MIN_DRAWER_WIDTH))
}

pub(super) fn sidebar(visible_width: f32, theme: &ThemeColors) -> Div {
    let sidebar = div()
        .relative()
        .w(px(visible_width))
        .flex_shrink_0()
        .h_full()
        .overflow_hidden();
    #[cfg(target_os = "macos")]
    let sidebar = sidebar.child(grain(theme.is_dark));
    #[cfg(not(target_os = "macos"))]
    let _ = theme;
    sidebar
}

pub(super) fn backdrop(theme: &ThemeColors, glass: u8) -> Background {
    if !cfg!(target_os = "macos") {
        return theme.bg.into();
    }

    // A little of the active palette carries into the neutral glass at either end.
    let (top, bottom, transmission) = if theme.is_dark {
        (0x323235, 0x252527, 0.46)
    } else {
        (0xf9f9f9, 0xededf0, 0.56)
    };
    let opacity = 1.0 - transmission * f32::from(glass) / 100.0;
    let tint = |color| {
        theme
            .bg
            .blend(Hsla::from(rgb(color)).opacity(0.70))
            .opacity(opacity)
    };
    linear_gradient(
        180.,
        linear_color_stop(tint(top), 0.),
        linear_color_stop(tint(bottom), 1.),
    )
}

pub(super) fn hover_fill(theme: &ThemeColors) -> Hsla {
    if !cfg!(target_os = "macos") {
        return theme.hover_bg();
    }
    if theme.is_dark {
        gpui::white().opacity(0.09)
    } else {
        gpui::black().opacity(0.05)
    }
}

pub(super) fn selection_fill(theme: &ThemeColors) -> Hsla {
    if !cfg!(target_os = "macos") {
        return theme.control_selection_bg();
    }
    if theme.is_dark {
        gpui::white().opacity(0.16)
    } else {
        gpui::black().opacity(0.10)
    }
}

#[cfg(target_os = "macos")]
fn grain(dark: bool) -> Div {
    use gpui::{canvas, point, size, Bounds, RenderImage};
    use std::sync::{Arc, LazyLock};

    // One fixed grayscale tile, drawn at two texels per logical point. Scrolling
    // and resizing only change the visible crop, never the pattern or its scale.
    const TILE: f32 = 128.;
    static TEXTURE: LazyLock<Arc<RenderImage>> = LazyLock::new(|| {
        let mut seed = 0xb47a_3c85u32;
        let pixels = image::RgbaImage::from_fn(256, 256, |_, _| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let difference = ((seed >> 24) as u8).abs_diff((seed >> 12) as u8);
            let alpha = (u16::from(difference) * 2 / 5) as u8;
            image::Rgba([0, 0, 0, alpha])
        });
        Arc::new(RenderImage::new(vec![image::Frame::new(pixels)]))
    });

    div()
        .absolute()
        .inset_0()
        .opacity(if dark { 1.0 } else { 0.22 })
        .child(
            canvas(
                |_, _, _| (),
                |bounds, _, window, _| {
                    let side = px(TILE);
                    let mut y = bounds.top();
                    while y < bounds.bottom() {
                        let mut x = bounds.left();
                        while x < bounds.right() {
                            let tile = Bounds::new(point(x, y), size(side, side));
                            if window
                                .paint_image(
                                    bounds,
                                    tile,
                                    Default::default(),
                                    TEXTURE.clone(),
                                    0,
                                    false,
                                )
                                .is_err()
                            {
                                return;
                            }
                            x += side;
                        }
                        y += side;
                    }
                },
            )
            .size_full(),
        )
}

pub(super) fn content_panel(id: &'static str, theme: &ThemeColors, radius: f32) -> Stateful<Div> {
    div()
        .id(id)
        .relative()
        .flex_1()
        .min_w(px(0.))
        .min_h(px(0.))
        .h_full()
        .rounded(px(radius))
        .bg(theme.surface)
        .when(radius > 0.0, |el| {
            el.border_l_1()
                .border_color(theme.text_primary.opacity(0.09))
        })
}
