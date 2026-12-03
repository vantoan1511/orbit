use std::rc::Rc;

use gpui::{
    App, ClickEvent, ElementId, FontWeight, IntoElement, RenderOnce, Rgba, SharedString,
    TestSupportExt as _, Window, div, prelude::*, px,
};

use crate::components::TRANSPARENT_RGBA;
use crate::components::render_shortcut_chip;
use crate::components::tooltip::{Tooltip, tooltip_view};
use crate::theme::{OrbitTheme, apply_text_step, rgba_u8};

/// Click callback invoked when an interactive [`Button`] is activated.
pub type ButtonClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// Visual hierarchy variants for [`Button`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ButtonVariant {
    Primary,
    #[default]
    Secondary,
    Ghost,
    Danger,
}

/// Vertical density and padding sizes for [`Button`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ButtonSize {
    Sm,
    #[default]
    Md,
}

/// Resolved token colors for rendering a [`Button`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ButtonStyle {
    pub bg: Rgba,
    pub hover_bg: Rgba,
    pub active_bg: Rgba,
    pub fg: Rgba,
    pub border: Rgba,
    pub shortcut_bg: Rgba,
    pub shortcut_fg: Rgba,
}

/// Resolves surface, hover, active, foreground, border, and shortcut chip colors for a [`Button`].
pub const fn resolve_button_style(
    variant: ButtonVariant,
    disabled: bool,
    loading: bool,
    theme: &OrbitTheme,
) -> ButtonStyle {
    if disabled || loading {
        let bg = match variant {
            ButtonVariant::Ghost => TRANSPARENT_RGBA,
            ButtonVariant::Primary | ButtonVariant::Secondary | ButtonVariant::Danger => {
                theme.surface.bg_panel
            }
        };
        let border = match variant {
            ButtonVariant::Ghost => TRANSPARENT_RGBA,
            ButtonVariant::Primary | ButtonVariant::Secondary | ButtonVariant::Danger => {
                theme.border.subtle
            }
        };
        return ButtonStyle {
            bg,
            hover_bg: bg,
            active_bg: bg,
            fg: theme.text.disabled,
            border,
            shortcut_bg: theme.surface.bg_panel,
            shortcut_fg: theme.text.disabled,
        };
    }

    match variant {
        ButtonVariant::Primary => ButtonStyle {
            bg: theme.accent.accent,
            hover_bg: theme.accent.hover,
            active_bg: theme.accent.active,
            fg: theme.text.on_accent,
            border: theme.accent.accent,
            shortcut_bg: theme.accent.active,
            shortcut_fg: theme.text.on_accent,
        },
        ButtonVariant::Secondary => ButtonStyle {
            bg: theme.surface.bg_elevated,
            hover_bg: theme.surface.bg_hover,
            active_bg: theme.surface.bg_active,
            fg: theme.text.primary,
            border: theme.border.default,
            shortcut_bg: theme.surface.bg_panel,
            shortcut_fg: theme.text.muted,
        },
        ButtonVariant::Ghost => ButtonStyle {
            bg: TRANSPARENT_RGBA,
            hover_bg: theme.surface.bg_hover,
            active_bg: theme.surface.bg_active,
            fg: theme.text.secondary,
            border: TRANSPARENT_RGBA,
            shortcut_bg: theme.surface.bg_elevated,
            shortcut_fg: theme.text.muted,
        },
        ButtonVariant::Danger => {
            let solid = theme.semantic.danger.solid;
            ButtonStyle {
                bg: solid,
                hover_bg: Rgba { a: 0.88, ..solid },
                active_bg: Rgba { a: 0.78, ..solid },
                fg: theme.text.on_accent,
                border: solid,
                shortcut_bg: rgba_u8(0, 0, 0, 0.16),
                shortcut_fg: theme.text.on_accent,
            }
        }
    }
}

/// Core interactive button atom styled strictly via `OrbitTheme`.
#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    label: SharedString,
    variant: ButtonVariant,
    size: ButtonSize,
    disabled: bool,
    loading: bool,
    shortcut_hint: Option<SharedString>,
    tooltip: Option<Tooltip>,
    on_click: Option<ButtonClickHandler>,
}

impl Button {
    /// Creates a medium secondary button with `id` and `label`.
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            variant: ButtonVariant::Secondary,
            size: ButtonSize::Md,
            disabled: false,
            loading: false,
            shortcut_hint: None,
            tooltip: None,
            on_click: None,
        }
    }

    /// Sets the visual hierarchy variant (`Primary`, `Secondary`, `Ghost`, or `Danger`).
    pub fn variant(mut self, variant: ButtonVariant) -> Self {
        self.variant = variant;
        self
    }

    /// Sets the button height and horizontal padding (`Sm` or `Md`).
    pub fn size(mut self, size: ButtonSize) -> Self {
        self.size = size;
        self
    }

    /// Disables pointer interaction and renders disabled typography tokens.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Marks the button as busy, suppressing interaction and showing a loading indicator.
    pub fn loading(mut self, loading: bool) -> Self {
        self.loading = loading;
        self
    }

    /// Displays an inline monospace shortcut hint chip inside the button.
    pub fn shortcut_hint(mut self, shortcut: impl Into<SharedString>) -> Self {
        self.shortcut_hint = Some(shortcut.into());
        self
    }

    /// Attaches a hover [`Tooltip`] to the button.
    pub fn tooltip(mut self, tooltip: Tooltip) -> Self {
        self.tooltip = Some(tooltip);
        self
    }

    /// Registers a click callback executed only when `is_interactive()` is true.
    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }

    /// Returns `true` when the button is neither disabled nor loading.
    pub fn is_interactive(&self) -> bool {
        !self.disabled && !self.loading
    }
}

impl RenderOnce for Button {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = OrbitTheme::get(cx);
        let style = resolve_button_style(self.variant, self.disabled, self.loading, theme);
        let interactive = self.is_interactive();

        let (height, padding_x, text_step) = match self.size {
            ButtonSize::Sm => (
                theme.typography.control_height_sm,
                theme.typography.control_padding_x_sm,
                theme.typography.size_xs,
            ),
            ButtonSize::Md => (
                theme.typography.control_height_md,
                theme.typography.control_padding_x_md,
                theme.typography.size_sm,
            ),
        };

        let mut el = apply_text_step(div(), text_step)
            .id(self.id)
            .h(height)
            .px(padding_x)
            .rounded(theme.radius.control)
            .bg(style.bg)
            .border_1()
            .border_color(style.border)
            .font(theme.typography.ui_font(FontWeight::MEDIUM))
            .text_color(style.fg)
            .flex()
            .flex_row()
            .items_center()
            .justify_center()
            .gap(theme.spacing.xs);

        if interactive {
            let hover_bg = style.hover_bg;
            let active_bg = style.active_bg;
            el = el
                .cursor_pointer()
                .hover(move |s| s.bg(hover_bg))
                .active(move |s| s.bg(active_bg));
            if let Some(handler) = self.on_click {
                el = el.on_click(move |event, window, cx| {
                    handler(event, window, cx);
                });
            }
        } else {
            el = el.cursor_default();
        }

        if let Some(tooltip) = self.tooltip {
            el = el.tooltip(tooltip_view(tooltip));
        }

        if self.loading {
            el = el.child(
                div()
                    .w(px(6.0))
                    .h(px(6.0))
                    .rounded(theme.radius.pill)
                    .border_1()
                    .border_color(style.fg)
                    .flex_shrink_0(),
            );
        }

        el = el.child(self.label);

        if let Some(shortcut) = self.shortcut_hint {
            el = el.child(render_shortcut_chip(
                shortcut,
                style.shortcut_fg,
                style.shortcut_bg,
                None,
                theme,
            ));
        }

        el.test_support()
    }
}

#[cfg(test)]
#[path = "../tests/button.rs"]
mod tests;
