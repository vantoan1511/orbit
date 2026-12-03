use gpui::{
    AnyView, App, Context, FontWeight, IntoElement, Pixels, Render, SharedString, Window, div,
    prelude::*, px,
};

use crate::components::render_shortcut_chip;
use crate::theme::{OrbitTheme, apply_text_step};

const DEFAULT_TOOLTIP_MAX_WIDTH: Pixels = px(360.0);
const TRUNCATED_TOOLTIP_MAX_WIDTH: Pixels = px(480.0);

/// Overlay tooltip supporting wrapped long strings, monospace text, and keyboard shortcut hints.
#[derive(Debug, Clone, PartialEq)]
pub struct Tooltip {
    pub text: SharedString,
    pub shortcut: Option<SharedString>,
    pub monospace: bool,
    pub max_width: Pixels,
}

impl Tooltip {
    /// Creates a tooltip with Orbit's default width (`360px`) and UI typography.
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self {
            text: text.into(),
            shortcut: None,
            monospace: false,
            max_width: DEFAULT_TOOLTIP_MAX_WIDTH,
        }
    }

    /// Creates a wider (`480px`) tooltip tailored for full untruncated resource strings.
    pub fn truncated(full_text: impl Into<SharedString>) -> Self {
        Self::new(full_text).max_width(TRUNCATED_TOOLTIP_MAX_WIDTH)
    }

    /// Attaches a keyboard shortcut hint chip alongside the tooltip text.
    pub fn shortcut(mut self, shortcut: impl Into<SharedString>) -> Self {
        self.shortcut = Some(shortcut.into());
        self
    }

    /// Renders the tooltip body in Orbit's monospace font (`tnum` enabled).
    pub fn monospace(mut self, monospace: bool) -> Self {
        self.monospace = monospace;
        self
    }

    /// Sets the maximum width before tooltip text wraps across lines.
    pub fn max_width(mut self, max_width: Pixels) -> Self {
        self.max_width = max_width;
        self
    }
}

/// Builds a GPUI `.tooltip(...)` closure from an Orbit [`Tooltip`] configuration.
pub fn tooltip_view(tooltip: Tooltip) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    move |_window, cx| {
        let tooltip = tooltip.clone();
        cx.new(|_| tooltip).into()
    }
}

impl Render for Tooltip {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = OrbitTheme::get(cx);
        let body_font = if self.monospace {
            theme.typography.mono_font(FontWeight::NORMAL)
        } else {
            theme.typography.ui_font(FontWeight::NORMAL)
        };

        let body = apply_text_step(div(), theme.typography.size_2xs)
            .font(body_font)
            .text_color(theme.text.primary)
            .min_w_0()
            .child(self.text.clone());

        let mut container = theme
            .style_overlay(div())
            .px(theme.spacing.sm)
            .py(theme.spacing.xs)
            .max_w(self.max_width)
            .shadow_md()
            .flex()
            .flex_row()
            .items_center()
            .gap(theme.spacing.sm)
            .child(body);

        if let Some(shortcut) = &self.shortcut {
            let chip = render_shortcut_chip(
                shortcut.clone(),
                theme.text.muted,
                theme.surface.bg_elevated,
                Some(theme.border.default),
                theme,
            );
            container = container.child(chip);
        }

        container
    }
}

#[cfg(test)]
#[path = "../tests/tooltip.rs"]
mod tests;
