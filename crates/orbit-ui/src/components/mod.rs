pub mod badge;
pub mod button;
pub mod input;
pub mod tabs;
pub mod tooltip;

use gpui::{Div, FontWeight, Rgba, SharedString, div, prelude::*, px};

use crate::theme::{OrbitTheme, apply_text_step, rgba_u8};

pub(crate) const TRANSPARENT_RGBA: Rgba = rgba_u8(0, 0, 0, 0.0);

pub(crate) fn render_shortcut_chip(
    shortcut: SharedString,
    fg: Rgba,
    bg: Rgba,
    border: Option<Rgba>,
    theme: &OrbitTheme,
) -> Div {
    let mut chip = apply_text_step(div(), theme.typography.size_3xs)
        .font(theme.typography.mono_font(FontWeight::MEDIUM))
        .text_color(fg)
        .bg(bg)
        .rounded(theme.radius.control)
        .px(theme.spacing.xs)
        .py(px(1.0))
        .flex_shrink_0();

    if let Some(border_color) = border {
        chip = chip.border_1().border_color(border_color);
    }

    chip.child(shortcut)
}
