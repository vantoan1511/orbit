use std::cell::Cell;
use std::rc::Rc;

use gpui::component::{
    Sizable as _,
    input::{Input, InputState},
};
use gpui::{
    AnyElement, App, ElementId, Entity, FocusHandle, Focusable as _, IntoElement, SharedString,
    Window, prelude::*, px,
};
use lucide_icons::Icon;

use crate::icons::render_icon;
use crate::theme::OrbitTheme;

/// Configuration for rendering a stock gpui-kit `Input` with Orbit defaults.
pub struct TextInputProps<'a> {
    pub id: ElementId,
    pub state: &'a Entity<InputState>,
    pub prefix_icon: Option<Icon>,
    pub cleanable: bool,
    pub mask_toggle: bool,
    pub small: bool,
    pub appearance: bool,
    pub bordered: bool,
    pub disabled: bool,
}

impl<'a> TextInputProps<'a> {
    pub fn new(id: impl Into<ElementId>, state: &'a Entity<InputState>) -> Self {
        Self {
            id: id.into(),
            state,
            prefix_icon: None,
            cleanable: false,
            mask_toggle: false,
            small: true,
            appearance: true,
            bordered: true,
            disabled: false,
        }
    }

    pub fn prefix_icon(mut self, icon: Icon) -> Self {
        self.prefix_icon = Some(icon);
        self
    }

    pub fn cleanable(mut self, cleanable: bool) -> Self {
        self.cleanable = cleanable;
        self
    }

    pub fn mask_toggle(mut self, mask_toggle: bool) -> Self {
        self.mask_toggle = mask_toggle;
        self
    }

    pub fn small(mut self, small: bool) -> Self {
        self.small = small;
        self
    }

    pub fn appearance(mut self, appearance: bool) -> Self {
        self.appearance = appearance;
        self
    }

    pub fn bordered(mut self, bordered: bool) -> Self {
        self.bordered = bordered;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

/// Creates a stock `InputState` entity with an optional placeholder.
pub fn create_text_input_state(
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

/// Clears an `InputState` value (e.g., when opening/closing a search popover).
pub fn clear_text_input(state: &Entity<InputState>, window: &mut Window, cx: &mut App) {
    state.update(cx, |input, cx| {
        input.set_value("", window, cx);
    });
}

/// Programmatically sets an `InputState` value while optionally suppressing `InputEvent::Change` handlers.
pub fn set_text_input_value(
    state: &Entity<InputState>,
    value: impl Into<SharedString>,
    suppress: Option<&Rc<Cell<bool>>>,
    window: &mut Window,
    cx: &mut App,
) {
    let value: SharedString = value.into();
    if state.read(cx).value() == value {
        return;
    }
    if let Some(flag) = suppress {
        flag.set(true);
    }
    state.update(cx, |input, cx| {
        input.set_value(value, window, cx);
    });
    if let Some(flag) = suppress {
        flag.set(false);
    }
}

/// Focuses an `InputState`'s underlying `FocusHandle`.
pub fn focus_text_input(state: &Entity<InputState>, window: &mut Window, cx: &mut App) {
    text_input_focus_handle(state, cx).focus(window, cx);
}

/// Sets an `InputState` value, focuses it, and selects all text.
pub fn focus_and_select_all_text_input(
    state: &Entity<InputState>,
    value: impl Into<SharedString>,
    window: &mut Window,
    cx: &mut App,
) {
    let value: SharedString = value.into();
    state.update(cx, |input, cx| {
        input.set_value(value, window, cx);
        input.focus(window, cx);
        input.select_all(window, cx);
    });
}

/// Returns the underlying `FocusHandle` of an `InputState`.
pub fn text_input_focus_handle(state: &Entity<InputState>, cx: &App) -> FocusHandle {
    state.read(cx).focus_handle(cx)
}

/// Renders a stock `gpui::component::input::Input` configured from `TextInputProps`.
pub fn render_text_input(props: TextInputProps<'_>, theme: &OrbitTheme) -> AnyElement {
    let mut input = Input::new(props.state)
        .id(props.id)
        .cleanable(props.cleanable)
        .appearance(props.appearance)
        .bordered(props.bordered)
        .disabled(props.disabled);

    if props.small {
        input = input.small();
    }
    if props.mask_toggle {
        input = input.mask_toggle();
    }
    if let Some(icon) = props.prefix_icon {
        input = input.prefix(render_icon(icon, px(13.0), theme.text.muted));
    }

    input.into_any_element()
}

#[cfg(test)]
#[path = "../tests/text_input.rs"]
mod tests;
