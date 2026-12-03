use std::rc::Rc;

use gpui::{
    App, ElementId, FontWeight, IntoElement, RenderOnce, Rgba, SharedString, TestSupportExt as _,
    Window, div, prelude::*, px,
};

use crate::components::TRANSPARENT_RGBA;
use crate::components::badge::{Badge, BadgeVariant, StatusTone};
use crate::components::tooltip::{Tooltip, tooltip_view};
use crate::theme::{OrbitTheme, apply_text_step};

/// Callback invoked when an enabled tab is clicked.
pub type TabSelectHandler = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;

/// Visual style variants for [`Tabs`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum TabVariant {
    #[default]
    Underline,
    Segmented,
}

/// Configuration for a single tab entry inside [`Tabs`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabItem {
    pub id: SharedString,
    pub label: SharedString,
    pub badge: Option<SharedString>,
    pub disabled: bool,
    pub tooltip: Option<SharedString>,
}

impl TabItem {
    /// Creates an enabled tab entry with `id` and display `label`.
    pub fn new(id: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            badge: None,
            disabled: false,
            tooltip: None,
        }
    }

    /// Attaches an optional trailing count or status badge label.
    pub fn badge(mut self, badge: impl Into<SharedString>) -> Self {
        self.badge = Some(badge.into());
        self
    }

    /// Disables selection and dims typography for this tab.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Attaches a hover tooltip string to this tab.
    pub fn tooltip(mut self, tooltip: impl Into<SharedString>) -> Self {
        self.tooltip = Some(tooltip.into());
        self
    }
}

/// Resolved token colors for rendering a single tab item.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TabStyle {
    pub bg: Rgba,
    pub hover_bg: Rgba,
    pub fg: Rgba,
    pub indicator_color: Option<Rgba>,
    pub border_color: Option<Rgba>,
}

/// Resolves background, hover, foreground, indicator, and border tokens for a tab item.
pub const fn resolve_tab_style(
    is_active: bool,
    disabled: bool,
    variant: TabVariant,
    theme: &OrbitTheme,
) -> TabStyle {
    if disabled {
        return TabStyle {
            bg: TRANSPARENT_RGBA,
            hover_bg: TRANSPARENT_RGBA,
            fg: theme.text.disabled,
            indicator_color: None,
            border_color: None,
        };
    }

    match (variant, is_active) {
        (TabVariant::Underline, true) => TabStyle {
            bg: TRANSPARENT_RGBA,
            hover_bg: theme.surface.bg_hover,
            fg: theme.text.primary,
            indicator_color: Some(theme.accent.accent),
            border_color: None,
        },
        (TabVariant::Underline, false) => TabStyle {
            bg: TRANSPARENT_RGBA,
            hover_bg: theme.surface.bg_hover,
            fg: theme.text.muted,
            indicator_color: None,
            border_color: None,
        },
        (TabVariant::Segmented, true) => TabStyle {
            bg: theme.surface.bg_card,
            hover_bg: theme.surface.bg_card,
            fg: theme.text.primary,
            indicator_color: None,
            border_color: Some(theme.border.default),
        },
        (TabVariant::Segmented, false) => TabStyle {
            bg: TRANSPARENT_RGBA,
            hover_bg: theme.surface.bg_hover,
            fg: theme.text.muted,
            indicator_color: None,
            border_color: None,
        },
    }
}

/// Horizontal tab strip supporting `Underline` and `Segmented` variants.
#[derive(IntoElement)]
pub struct Tabs {
    id: ElementId,
    items: Vec<TabItem>,
    active_id: SharedString,
    variant: TabVariant,
    on_select: Option<TabSelectHandler>,
}

impl Tabs {
    /// Creates an empty `Underline` tab strip with `id`.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            items: Vec::new(),
            active_id: SharedString::default(),
            variant: TabVariant::Underline,
            on_select: None,
        }
    }

    /// Replaces the tab list with `items`.
    pub fn items(mut self, items: impl IntoIterator<Item = TabItem>) -> Self {
        self.items = items.into_iter().collect();
        self
    }

    /// Appends a single [`TabItem`].
    pub fn item(mut self, item: TabItem) -> Self {
        self.items.push(item);
        self
    }

    /// Sets the currently active tab identifier.
    pub fn active_id(mut self, active_id: impl Into<SharedString>) -> Self {
        self.active_id = active_id.into();
        self
    }

    /// Sets the visual variant (`Underline` or `Segmented`).
    pub fn variant(mut self, variant: TabVariant) -> Self {
        self.variant = variant;
        self
    }

    /// Registers a callback invoked when an enabled tab is clicked.
    pub fn on_select(
        mut self,
        handler: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_select = Some(Rc::new(handler));
        self
    }
}

fn render_tab_item(
    tabs_id: &ElementId,
    item: TabItem,
    is_active: bool,
    variant: TabVariant,
    on_select: Option<TabSelectHandler>,
    theme: &OrbitTheme,
) -> impl IntoElement {
    let style = resolve_tab_style(is_active, item.disabled, variant, theme);
    let weight = if is_active {
        FontWeight::SEMIBOLD
    } else {
        FontWeight::MEDIUM
    };

    let mut tab_el = apply_text_step(div(), theme.typography.size_xs)
        .id((tabs_id.clone(), item.id.clone()))
        .relative()
        .px(theme.spacing.sm)
        .h(match variant {
            TabVariant::Underline => theme.typography.control_height_sm,
            TabVariant::Segmented => px(28.0),
        })
        .bg(style.bg)
        .font(theme.typography.ui_font(weight))
        .text_color(style.fg)
        .flex()
        .flex_row()
        .items_center()
        .gap(theme.spacing.xs)
        .flex_shrink_0();

    if variant == TabVariant::Segmented {
        tab_el = tab_el.rounded(theme.radius.control);
    }
    if let Some(border) = style.border_color {
        tab_el = tab_el.border_1().border_color(border);
    }
    if let Some(tooltip) = item.tooltip {
        tab_el = tab_el.tooltip(tooltip_view(Tooltip::new(tooltip)));
    }

    if item.disabled {
        tab_el = tab_el.cursor_default();
    } else {
        let hover_bg = style.hover_bg;
        tab_el = tab_el.cursor_pointer().hover(move |s| s.bg(hover_bg));
        if let Some(handler) = on_select {
            let tab_id = item.id.clone();
            tab_el = tab_el.on_click(move |_event, window, cx| handler(&tab_id, window, cx));
        }
    }

    tab_el = tab_el.child(item.label);

    if let Some(badge) = item.badge {
        let tone = if is_active && !item.disabled {
            StatusTone::Info
        } else {
            StatusTone::Neutral
        };
        tab_el = tab_el.child(
            Badge::new(badge)
                .tone(tone)
                .variant(BadgeVariant::Soft)
                .tabular(true),
        );
    }

    if let Some(indicator) = style.indicator_color {
        tab_el = tab_el.child(
            div()
                .absolute()
                .bottom_0()
                .left_0()
                .right_0()
                .h(theme.border_width.focus)
                .bg(indicator),
        );
    }

    tab_el.test_support()
}

impl RenderOnce for Tabs {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = OrbitTheme::get(cx).clone();

        let mut container = match self.variant {
            TabVariant::Underline => div()
                .id(self.id.clone())
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .gap(theme.spacing.xs)
                .border_b_1()
                .border_color(theme.border.default),
            TabVariant::Segmented => div()
                .id(self.id.clone())
                .flex()
                .flex_row()
                .items_center()
                .gap(px(2.0))
                .p(px(2.0))
                .bg(theme.surface.bg_panel)
                .border_1()
                .border_color(theme.border.default)
                .rounded(theme.radius.control),
        };

        for item in self.items {
            let is_active = item.id == self.active_id;
            container = container.child(render_tab_item(
                &self.id,
                item,
                is_active,
                self.variant,
                self.on_select.clone(),
                &theme,
            ));
        }

        container
    }
}

#[cfg(test)]
#[path = "../tests/tabs.rs"]
mod tests;
