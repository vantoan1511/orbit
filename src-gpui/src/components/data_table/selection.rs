
use gpui::component::table::Column as KitColumn;
use gpui::{
    AnyElement, ElementId, InteractiveElement,
    IntoElement, MouseButton,
    StatefulInteractiveElement, Styled, div,
    prelude::*, px,
};

use crate::components::checkbox::{CheckboxProps, render_checkbox};
use super::*;


#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectionHeaderState {
    Unchecked,
    Indeterminate,
    Checked,
}

pub fn resolve_selection_header_state(
    total_visible: usize,
    selected_visible: usize,
) -> SelectionHeaderState {
    if total_visible == 0 || selected_visible == 0 {
        SelectionHeaderState::Unchecked
    } else if selected_visible >= total_visible {
        SelectionHeaderState::Checked
    } else {
        SelectionHeaderState::Indeterminate
    }
}

pub fn selection_kit_column() -> KitColumn {
    KitColumn::new(SELECTION_COLUMN_ID, "")
        .width(px(SELECTION_COLUMN_WIDTH))
        .min_width(px(SELECTION_COLUMN_WIDTH))
        .max_width(px(SELECTION_COLUMN_WIDTH))
        .text_center()
        .p_0()
        .resizable(false)
        .movable(false)
        .selectable(false)
}

pub(super) fn build_kit_columns(columns: &[TableColumn], state: &DataTableState) -> Vec<KitColumn> {
    let mut kit_columns = Vec::with_capacity(columns.len() + usize::from(state.selection_enabled));
    if state.selection_enabled {
        kit_columns.push(selection_kit_column());
    }
    kit_columns.extend(columns.iter().map(|col| to_kit_column(col, state)));
    kit_columns
}

pub(super) fn render_selection_checkbox_cell(id: ElementId, props: CheckboxProps) -> AnyElement {
    div()
        .id(id)
        .w_full()
        .h_full()
        .flex()
        .items_center()
        .justify_center()
        .on_mouse_down(MouseButton::Left, |_, _, cx| {
            cx.stop_propagation();
        })
        .on_click(|_, _, cx| {
            cx.stop_propagation();
        })
        .child(render_checkbox(props))
        .into_any_element()
}
