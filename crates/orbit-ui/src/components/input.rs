use std::rc::Rc;

use gpui::component::{FocusableExt as _, Sizable as _, input::Input as KitInput};
use gpui::{
    App, ElementId, Entity, FocusHandle, Focusable as _, FontWeight, IntoElement, Pixels,
    RenderOnce, Rgba, SharedString, TestSupportExt as _, Window, div, prelude::*, px,
};

pub use gpui::component::input::InputState;

use crate::components::render_shortcut_chip;
use crate::theme::{OrbitTheme, apply_text_step};

/// Callback invoked when an [`Input`] or [`SearchInput`] clear button is triggered.
pub type InputClearHandler = Rc<dyn Fn(&mut Window, &mut App)>;

/// Density and padding variants for [`Input`] and [`SearchInput`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum InputSize {
    Sm,
    #[default]
    Md,
}

/// Resolved token colors and border width for rendering an [`Input`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InputStyle {
    pub bg: Rgba,
    pub border_color: Rgba,
    pub border_width: Pixels,
    pub text_color: Rgba,
}

/// Resolves background, border color, focus ring width, and text color for an [`Input`].
pub const fn resolve_input_style(focused: bool, disabled: bool, theme: &OrbitTheme) -> InputStyle {
    if disabled {
        return InputStyle {
            bg: theme.surface.bg_panel,
            border_color: theme.border.subtle,
            border_width: theme.border_width.hairline,
            text_color: theme.text.disabled,
        };
    }

    if focused {
        InputStyle {
            bg: theme.surface.bg_input,
            border_color: theme.accent.accent,
            border_width: theme.border_width.focus,
            text_color: theme.text.primary,
        }
    } else {
        InputStyle {
            bg: theme.surface.bg_input,
            border_color: theme.border.input,
            border_width: theme.border_width.hairline,
            text_color: theme.text.primary,
        }
    }
}

/// Creates a GPUI `InputState` entity with an optional placeholder string.
pub fn create_input_state(
    placeholder: impl Into<SharedString>,
    window: &mut Window,
    cx: &mut App,
) -> Entity<InputState> {
    let placeholder: SharedString = placeholder.into();
    cx.new(|cx| {
        let state = InputState::new(window, cx);
        if placeholder.is_empty() {
            state
        } else {
            state.placeholder(placeholder)
        }
    })
}

/// Clears the text inside `state`.
pub fn clear_input(state: &Entity<InputState>, window: &mut Window, cx: &mut App) {
    state.update(cx, |input, cx| {
        input.set_value("", window, cx);
    });
}

/// Moves keyboard focus to `state`.
pub fn focus_input(state: &Entity<InputState>, window: &mut Window, cx: &mut App) {
    input_focus_handle(state, cx).focus(window, cx);
}

/// Returns the `FocusHandle` associated with `state`.
pub fn input_focus_handle(state: &Entity<InputState>, cx: &App) -> FocusHandle {
    state.read(cx).focus_handle(cx)
}

/// Orbit-themed single-line text input wrapping `gpui::component::input::Input`.
#[derive(IntoElement)]
pub struct Input {
    id: ElementId,
    state: Entity<InputState>,
    size: InputSize,
    disabled: bool,
    clearable: bool,
    prefix_text: Option<SharedString>,
    shortcut_hint: Option<SharedString>,
    on_clear: Option<InputClearHandler>,
}

impl Input {
    /// Creates a medium input bound to `state`.
    pub fn new(id: impl Into<ElementId>, state: &Entity<InputState>) -> Self {
        Self {
            id: id.into(),
            state: state.clone(),
            size: InputSize::Md,
            disabled: false,
            clearable: false,
            prefix_text: None,
            shortcut_hint: None,
            on_clear: None,
        }
    }

    /// Sets the input height and horizontal padding (`Sm` or `Md`).
    pub fn size(mut self, size: InputSize) -> Self {
        self.size = size;
        self
    }

    /// Disables text editing and clear interaction.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Shows an inline clear button whenever the field contains text.
    pub fn clearable(mut self, clearable: bool) -> Self {
        self.clearable = clearable;
        self
    }

    /// Renders a muted prefix label inside the leading edge of the input frame.
    pub fn prefix_text(mut self, prefix: impl Into<SharedString>) -> Self {
        self.prefix_text = Some(prefix.into());
        self
    }

    /// Renders a monospace shortcut hint chip inside the trailing edge when empty.
    pub fn shortcut_hint(mut self, shortcut: impl Into<SharedString>) -> Self {
        self.shortcut_hint = Some(shortcut.into());
        self
    }

    /// Registers an optional callback invoked after the clear button clears the field.
    pub fn on_clear(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_clear = Some(Rc::new(handler));
        self
    }
}

fn render_clear_button(
    input_id: ElementId,
    state: Entity<InputState>,
    on_clear: Option<InputClearHandler>,
    theme: &OrbitTheme,
) -> impl IntoElement {
    let hover_bg = theme.surface.bg_hover;
    let hover_fg = theme.text.primary;
    apply_text_step(div(), theme.typography.size_xs)
        .id((input_id, "clear"))
        .font(theme.typography.ui_font(FontWeight::MEDIUM))
        .text_color(theme.text.muted)
        .px(theme.spacing.xs)
        .py(px(2.0))
        .rounded(theme.radius.control)
        .cursor_pointer()
        .flex_shrink_0()
        .hover(move |s| s.bg(hover_bg).text_color(hover_fg))
        .on_click(move |_event, window, cx| {
            clear_input(&state, window, cx);
            if let Some(handler) = &on_clear {
                handler(window, cx);
            }
        })
        .child("×")
        .test_support()
}

impl RenderOnce for Input {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = OrbitTheme::get(cx).clone();
        let focused = !self.disabled && input_focus_handle(&self.state, cx).is_focused(window);
        let style = resolve_input_style(focused, self.disabled, &theme);
        let has_value = !self.state.read(cx).value().is_empty();

        let (height, padding_x) = match self.size {
            InputSize::Sm => (
                theme.typography.control_height_sm,
                theme.typography.control_padding_x_sm,
            ),
            InputSize::Md => (
                theme.typography.control_height_md,
                theme.typography.control_padding_x_md,
            ),
        };

        let mut field = KitInput::new(&self.state)
            .id((self.id.clone(), "field"))
            .appearance(false)
            .bordered(false)
            .focus_ring(false)
            .disabled(self.disabled);
        if self.size == InputSize::Sm {
            field = field.small();
        }

        let mut frame = div()
            .id(self.id.clone())
            .w_full()
            .h(height)
            .px(padding_x)
            .bg(style.bg)
            .border(style.border_width)
            .border_color(style.border_color)
            .rounded(theme.radius.control)
            .flex()
            .flex_row()
            .items_center()
            .gap(theme.spacing.xs);

        if let Some(prefix) = self.prefix_text {
            let prefix_color = if self.disabled {
                theme.text.disabled
            } else {
                theme.text.muted
            };
            frame = frame.child(
                apply_text_step(div(), theme.typography.size_xs)
                    .font(theme.typography.ui_font(FontWeight::MEDIUM))
                    .text_color(prefix_color)
                    .flex_shrink_0()
                    .child(prefix),
            );
        }

        frame = frame.child(div().flex_1().min_w_0().child(field));

        if self.clearable && !self.disabled && has_value {
            frame = frame.child(render_clear_button(
                self.id,
                self.state,
                self.on_clear,
                &theme,
            ));
        } else if let Some(shortcut) = self.shortcut_hint {
            let shortcut_fg = if self.disabled {
                theme.text.disabled
            } else {
                theme.text.muted
            };
            frame = frame.child(render_shortcut_chip(
                shortcut,
                shortcut_fg,
                theme.surface.bg_elevated,
                Some(theme.border.default),
                &theme,
            ));
        }

        frame
    }
}

/// Search-oriented wrapper around [`Input`] with a search prefix and clearable default.
#[derive(IntoElement)]
pub struct SearchInput {
    inner: Input,
}

impl SearchInput {
    /// Creates a clearable search input with a leading `"Search"` prefix.
    pub fn new(id: impl Into<ElementId>, state: &Entity<InputState>) -> Self {
        Self {
            inner: Input::new(id, state).prefix_text("Search").clearable(true),
        }
    }

    /// Sets the search input density (`Sm` or `Md`).
    pub fn size(mut self, size: InputSize) -> Self {
        self.inner = self.inner.size(size);
        self
    }

    /// Disables editing and clear interaction.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.inner = self.inner.disabled(disabled);
        self
    }

    /// Overrides whether the inline clear button is shown when non-empty.
    pub fn clearable(mut self, clearable: bool) -> Self {
        self.inner = self.inner.clearable(clearable);
        self
    }

    /// Displays an optional keyboard shortcut hint chip when empty (e.g. `"/"` or `"⌘K"`).
    pub fn shortcut_hint(mut self, shortcut: impl Into<SharedString>) -> Self {
        self.inner = self.inner.shortcut_hint(shortcut);
        self
    }

    /// Registers a callback invoked after clearing the search input.
    pub fn on_clear(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.inner = self.inner.on_clear(handler);
        self
    }

    /// Returns whether the clear button is enabled.
    pub fn is_clearable(&self) -> bool {
        self.inner.clearable
    }

    /// Returns the configured shortcut hint, if any.
    pub fn shortcut(&self) -> Option<&str> {
        self.inner.shortcut_hint.as_deref()
    }
}

impl RenderOnce for SearchInput {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        self.inner
    }
}

#[cfg(test)]
#[path = "../tests/input.rs"]
mod tests;
