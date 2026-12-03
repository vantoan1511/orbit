use gpui::{
    App, FontWeight, IntoElement, Pixels, RenderOnce, Rgba, SharedString, Window, div, prelude::*,
    px,
};

use crate::theme::{OrbitTheme, SemanticShade, apply_text_step};

/// Semantic status tone mapped to `OrbitTheme::semantic`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum StatusTone {
    #[default]
    Neutral,
    Success,
    Warning,
    Danger,
    Info,
}

/// Visual presentation variant for [`Badge`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum BadgeVariant {
    #[default]
    Soft,
    Outline,
    Inline,
}

/// Resolved token colors for rendering a [`Badge`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BadgeStyle {
    pub dot_color: Rgba,
    pub text_color: Rgba,
    pub bg_color: Option<Rgba>,
    pub border_color: Option<Rgba>,
}

/// Maps a [`StatusTone`] to its paired solid, soft, and border shades in `theme`.
pub const fn resolve_status_shade(tone: StatusTone, theme: &OrbitTheme) -> SemanticShade {
    match tone {
        StatusTone::Neutral => theme.semantic.neutral,
        StatusTone::Success => theme.semantic.success,
        StatusTone::Warning => theme.semantic.warning,
        StatusTone::Danger => theme.semantic.danger,
        StatusTone::Info => theme.semantic.info,
    }
}

/// Resolves foreground, background, and border colors for a [`Badge`].
pub const fn resolve_badge_style(
    tone: StatusTone,
    variant: BadgeVariant,
    theme: &OrbitTheme,
) -> BadgeStyle {
    let shade = resolve_status_shade(tone, theme);
    let text_color = match tone {
        StatusTone::Neutral => match variant {
            BadgeVariant::Inline => theme.text.muted,
            BadgeVariant::Soft | BadgeVariant::Outline => theme.text.secondary,
        },
        StatusTone::Success | StatusTone::Warning | StatusTone::Danger | StatusTone::Info => {
            shade.solid
        }
    };
    let (bg_color, border_color) = match variant {
        BadgeVariant::Soft => (Some(shade.soft), Some(shade.border)),
        BadgeVariant::Outline => (None, Some(shade.border)),
        BadgeVariant::Inline => (None, None),
    };

    BadgeStyle {
        dot_color: shade.solid,
        text_color,
        bg_color,
        border_color,
    }
}

/// Compact circular semantic status indicator dot.
#[derive(IntoElement)]
pub struct StatusDot {
    tone: StatusTone,
    size: Pixels,
    pulse_ring: bool,
}

impl StatusDot {
    /// Creates a status dot with default `6px` diameter and the given semantic `tone`.
    pub fn new(tone: StatusTone) -> Self {
        Self {
            tone,
            size: px(6.0),
            pulse_ring: false,
        }
    }

    /// Updates the semantic tone of the dot.
    pub fn tone(mut self, tone: StatusTone) -> Self {
        self.tone = tone;
        self
    }

    /// Sets the diameter of the inner indicator dot.
    pub fn size(mut self, size: Pixels) -> Self {
        self.size = size;
        self
    }

    /// Enables or disables a translucent outer status halo ring around the dot.
    pub fn pulse_ring(mut self, pulse_ring: bool) -> Self {
        self.pulse_ring = pulse_ring;
        self
    }
}

impl RenderOnce for StatusDot {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = OrbitTheme::get(cx);
        let shade = resolve_status_shade(self.tone, theme);

        let dot = div()
            .w(self.size)
            .h(self.size)
            .rounded(theme.radius.pill)
            .flex_shrink_0()
            .bg(shade.solid);

        if self.pulse_ring {
            let ring_size = self.size + theme.spacing.xs;
            div()
                .w(ring_size)
                .h(ring_size)
                .rounded(theme.radius.pill)
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .bg(shade.soft)
                .child(dot)
                .into_any_element()
        } else {
            dot.into_any_element()
        }
    }
}

/// Compact semantic status or count badge.
#[derive(IntoElement)]
pub struct Badge {
    label: SharedString,
    tone: StatusTone,
    variant: BadgeVariant,
    with_dot: bool,
    tabular: bool,
}

impl Badge {
    /// Creates a soft neutral badge with `label`.
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self {
            label: label.into(),
            tone: StatusTone::Neutral,
            variant: BadgeVariant::Soft,
            with_dot: false,
            tabular: false,
        }
    }

    /// Sets the semantic tone of the badge.
    pub fn tone(mut self, tone: StatusTone) -> Self {
        self.tone = tone;
        self
    }

    /// Sets the presentation variant (`Soft`, `Outline`, or `Inline`).
    pub fn variant(mut self, variant: BadgeVariant) -> Self {
        self.variant = variant;
        self
    }

    /// Shows or hides the leading [`StatusDot`].
    pub fn with_dot(mut self, with_dot: bool) -> Self {
        self.with_dot = with_dot;
        self
    }

    /// Enables tabular numerals (`tnum`) for numeric badges and counters.
    pub fn tabular(mut self, tabular: bool) -> Self {
        self.tabular = tabular;
        self
    }
}

impl RenderOnce for Badge {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = OrbitTheme::get(cx);
        let style = resolve_badge_style(self.tone, self.variant, theme);

        let font = if self.tabular {
            theme.typography.tabular_ui_font(match self.variant {
                BadgeVariant::Inline => FontWeight::MEDIUM,
                BadgeVariant::Soft | BadgeVariant::Outline => FontWeight::SEMIBOLD,
            })
        } else {
            theme.typography.ui_font(match self.variant {
                BadgeVariant::Inline => FontWeight::MEDIUM,
                BadgeVariant::Soft | BadgeVariant::Outline => FontWeight::SEMIBOLD,
            })
        };

        let mut el = apply_text_step(div(), theme.typography.size_xs)
            .font(font)
            .text_color(style.text_color)
            .flex()
            .flex_row()
            .items_center()
            .gap(theme.spacing.xs);

        if self.variant != BadgeVariant::Inline {
            el = el
                .px(theme.spacing.sm)
                .py(px(2.0))
                .rounded(theme.radius.control);
        }

        if let Some(bg) = style.bg_color {
            el = el.bg(bg);
        }
        if let Some(border) = style.border_color {
            el = el.border_1().border_color(border);
        }
        if self.with_dot {
            el = el.child(StatusDot::new(self.tone));
        }

        el.child(self.label)
    }
}

#[cfg(test)]
#[path = "../tests/badge.rs"]
mod tests;
