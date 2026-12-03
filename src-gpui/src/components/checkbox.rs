use std::rc::Rc;

use gpui::component::{Disableable as _, Sizable as _, checkbox::Checkbox};
use gpui::{AnyElement, App, ElementId, IntoElement, SharedString, Window};

pub type CheckboxChangeCallback = Rc<dyn Fn(bool, &mut Window, &mut App)>;

/// Configuration for rendering a stock gpui-kit `Checkbox` with Orbit defaults.
pub struct CheckboxProps {
    pub id: ElementId,
    pub checked: bool,
    pub indeterminate: bool,
    pub disabled: bool,
    pub small: bool,
    pub label: Option<SharedString>,
    pub accessibility_label: Option<SharedString>,
    pub tooltip: Option<SharedString>,
    pub on_change: Option<CheckboxChangeCallback>,
}

impl CheckboxProps {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            checked: false,
            indeterminate: false,
            disabled: false,
            small: true,
            label: None,
            accessibility_label: None,
            tooltip: None,
            on_change: None,
        }
    }

    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = checked;
        self
    }

    pub fn indeterminate(mut self, indeterminate: bool) -> Self {
        self.indeterminate = indeterminate;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn small(mut self, small: bool) -> Self {
        self.small = small;
        self
    }

    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn accessibility_label(mut self, label: impl Into<SharedString>) -> Self {
        self.accessibility_label = Some(label.into());
        self
    }

    pub fn tooltip(mut self, tooltip: impl Into<SharedString>) -> Self {
        self.tooltip = Some(tooltip.into());
        self
    }

    pub fn on_change(mut self, cb: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(cb));
        self
    }
}

/// Renders a stock `gpui::component::checkbox::Checkbox` configured from `CheckboxProps`.
pub fn render_checkbox(props: CheckboxProps) -> AnyElement {
    let mut cb = Checkbox::new(props.id)
        .checked(props.checked)
        .indeterminate(props.indeterminate)
        .disabled(props.disabled);

    if props.small {
        cb = cb.small();
    }
    if let Some(label) = props.label {
        cb = cb.label(label);
    }
    if let Some(accessibility_label) = props.accessibility_label {
        cb = cb.accessibility_label(accessibility_label);
    }
    if let Some(tooltip) = props.tooltip {
        cb = cb.tooltip(tooltip);
    }
    if let Some(on_change) = props.on_change {
        cb = cb.on_change(move |checked, window, cx| (on_change)(*checked, window, cx));
    }

    cb.into_any_element()
}

#[cfg(test)]
#[path = "../tests/checkbox.rs"]
mod tests;
