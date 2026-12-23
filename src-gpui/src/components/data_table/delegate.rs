use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use gpui::component::table::{Column as KitColumn, ColumnSort, TableDelegate, TableState};
use gpui::{
    AnyElement, App, ElementId, IntoElement, Pixels, SharedString, Stateful, Styled, Window, div,
    prelude::*, px,
};

use super::*;
use crate::components::checkbox::CheckboxProps;
use crate::theme::OrbitTheme;

pub type KitSortCallback = Rc<dyn Fn(SharedString, Option<SortDirection>, &mut Window, &mut App)>;
pub type RowKeyFn = Rc<dyn Fn(usize) -> String>;
pub type RenderCellFn = Rc<dyn Fn(usize, &TableColumn, &OrbitTheme) -> AnyElement>;

pub struct OrbitTableDelegate {
    pub table_id: SharedString,
    pub columns: Vec<TableColumn>,
    pub kit_columns: Vec<KitColumn>,
    pub row_count: usize,
    pub row_offset: usize,
    pub data_revision: u64,
    pub loading: bool,
    pub empty_message: SharedString,
    pub on_empty_action: Option<EmptyStateAction>,
    pub row_key: RowKeyFn,
    pub render_cell: RenderCellFn,
    pub selected_row_key: Option<String>,
    pub selection_enabled: bool,
    pub checked_row_keys: HashSet<String>,
    cached_header_selection_state: SelectionHeaderState,
    pub pending_rows: HashMap<String, crate::state::PendingMutationKind>,
    pub sort: Option<SortState>,
    pub theme: OrbitTheme,
    pub on_sort: Option<KitSortCallback>,
    pub on_row_click: Option<RowClickCallback>,
    pub on_row_context_menu: Option<RowContextMenuCallback>,
    pub on_row_quick_yaml: Option<RowClickCallback>,
    pub on_toggle_row_select: Option<RowSelectToggleCallback>,
    pub on_toggle_select_all: Option<SelectAllToggleCallback>,
    default_on_toggle_row_select: Option<RowSelectToggleCallback>,
    default_on_toggle_select_all: Option<SelectAllToggleCallback>,
}

impl OrbitTableDelegate {
    pub fn new(
        columns: Vec<TableColumn>,
        row_count: usize,
        row_offset: usize,
        row_key: RowKeyFn,
        render_cell: RenderCellFn,
        state: &DataTableState,
        theme: OrbitTheme,
    ) -> Self {
        let kit_columns = build_kit_columns(&columns, state);
        let mut delegate = Self {
            table_id: "data-table".into(),
            columns,
            kit_columns,
            row_count,
            row_offset,
            data_revision: state.data_revision,
            loading: state.loading,
            empty_message: state.empty_message.clone(),
            on_empty_action: None,
            row_key,
            render_cell,
            selected_row_key: state.selected_row_key.clone(),
            selection_enabled: state.selection_enabled,
            checked_row_keys: state.checked_row_keys.clone(),
            cached_header_selection_state: SelectionHeaderState::Unchecked,
            pending_rows: state.pending_rows.clone(),
            sort: state.sort.clone(),
            theme,
            on_sort: None,
            on_row_click: None,
            on_row_context_menu: None,
            on_row_quick_yaml: None,
            on_toggle_row_select: None,
            on_toggle_select_all: None,
            default_on_toggle_row_select: None,
            default_on_toggle_select_all: None,
        };
        delegate.recompute_header_selection_state();
        delegate
    }

    pub fn set_default_selection_callbacks(
        &mut self,
        on_toggle_row_select: RowSelectToggleCallback,
        on_toggle_select_all: SelectAllToggleCallback,
    ) {
        self.default_on_toggle_row_select = Some(on_toggle_row_select);
        self.default_on_toggle_select_all = Some(on_toggle_select_all);
    }

    pub fn visible_row_keys(&self) -> Vec<String> {
        (0..self.row_count)
            .map(|local_ix| (self.row_key)(self.row_offset + local_ix))
            .collect()
    }

    pub fn data_col_index(&self, col_ix: usize) -> Option<usize> {
        if self.selection_enabled {
            col_ix.checked_sub(1)
        } else {
            Some(col_ix)
        }
    }

    pub(super) fn recompute_header_selection_state(&mut self) {
        if self.row_count == 0 || self.checked_row_keys.is_empty() {
            self.cached_header_selection_state = SelectionHeaderState::Unchecked;
            return;
        }
        let mut selected_visible = 0usize;
        for local_ix in 0..self.row_count {
            let key = (self.row_key)(self.row_offset + local_ix);
            if self.checked_row_keys.contains(&key) {
                selected_visible += 1;
            }
        }
        self.cached_header_selection_state =
            resolve_selection_header_state(self.row_count, selected_visible);
    }

    pub fn header_selection_state(&self) -> SelectionHeaderState {
        self.cached_header_selection_state
    }

    pub fn sync_selection(
        &mut self,
        selection_enabled: bool,
        checked_row_keys: HashSet<String>,
        on_toggle_row_select: Option<RowSelectToggleCallback>,
        on_toggle_select_all: Option<SelectAllToggleCallback>,
    ) {
        self.selection_enabled = selection_enabled;
        self.checked_row_keys = checked_row_keys;
        self.on_toggle_row_select = on_toggle_row_select;
        self.on_toggle_select_all = on_toggle_select_all;
        self.recompute_header_selection_state();
    }

    pub fn with_on_sort(mut self, on_sort: KitSortCallback) -> Self {
        self.on_sort = Some(on_sort);
        self
    }

    pub fn with_on_row_click(mut self, on_row_click: Option<RowClickCallback>) -> Self {
        self.on_row_click = on_row_click;
        self
    }

    pub fn with_on_row_context_menu(
        mut self,
        on_row_context_menu: Option<RowContextMenuCallback>,
    ) -> Self {
        self.on_row_context_menu = on_row_context_menu;
        self
    }

    pub fn with_on_row_quick_yaml(mut self, on_row_quick_yaml: Option<RowClickCallback>) -> Self {
        self.on_row_quick_yaml = on_row_quick_yaml;
        self
    }

    #[allow(clippy::too_many_arguments)]
    pub fn sync_from(
        &mut self,
        columns: Vec<TableColumn>,
        row_count: usize,
        row_offset: usize,
        row_key: RowKeyFn,
        render_cell: RenderCellFn,
        selected_row_key: Option<String>,
        sort: Option<SortState>,
        kit_columns: Vec<KitColumn>,
        theme: OrbitTheme,
    ) {
        self.kit_columns = kit_columns;
        self.columns = columns;
        self.row_count = row_count;
        self.row_offset = row_offset;
        self.row_key = row_key;
        self.render_cell = render_cell;
        self.selected_row_key = selected_row_key;
        self.sort = sort;
        self.theme = theme;
        self.recompute_header_selection_state();
    }

    pub fn row_key_at(&self, local_row_ix: usize) -> Option<(usize, SharedString)> {
        if local_row_ix >= self.row_count {
            return None;
        }
        let abs_row_ix = self.row_offset + local_row_ix;
        Some((abs_row_ix, SharedString::from((self.row_key)(abs_row_ix))))
    }

    pub fn pending_action_at(
        &self,
        local_row_ix: usize,
    ) -> Option<crate::state::PendingMutationKind> {
        if self.pending_rows.is_empty() {
            return None;
        }
        let (_, row_key) = self.row_key_at(local_row_ix)?;
        self.pending_rows.get(row_key.as_ref()).copied()
    }
}

impl TableDelegate for OrbitTableDelegate {
    fn columns_count(&self, _cx: &App) -> usize {
        self.kit_columns.len()
    }

    fn rows_count(&self, _cx: &App) -> usize {
        self.row_count
    }

    fn column(&self, col_ix: usize, _cx: &App) -> KitColumn {
        self.kit_columns.get(col_ix).cloned().unwrap_or_default()
    }

    fn render_th(
        &mut self,
        col_ix: usize,
        _window: &mut Window,
        _cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        if self.selection_enabled && col_ix == 0 {
            let header_state = self.header_selection_state();
            let mut props = CheckboxProps::new("dt-select-all-cb")
                .checked(header_state == SelectionHeaderState::Checked)
                .indeterminate(header_state == SelectionHeaderState::Indeterminate)
                .disabled(self.row_count == 0)
                .accessibility_label("Select all rows");
            if let Some(on_toggle_select_all) = self
                .on_toggle_select_all
                .clone()
                .or_else(|| self.default_on_toggle_select_all.clone())
            {
                props = props.on_change(move |next_checked, window, cx| {
                    (on_toggle_select_all)(next_checked, window, cx);
                });
            }
            return render_selection_checkbox_cell(
                ElementId::Name("dt-select-all-cell".into()),
                props,
            );
        }

        let Some(col) = self
            .data_col_index(col_ix)
            .and_then(|idx| self.columns.get(idx))
        else {
            return div().into_any_element();
        };
        let is_active = self
            .sort
            .as_ref()
            .is_some_and(|s| s.column_id == col.id.as_ref());
        let header_style = resolve_table_header_style(is_active, &self.theme);
        apply_column_alignment(div().w_full().min_w(px(0.0)), col.align)
            .flex()
            .items_center()
            .text_size(self.theme.typography.size_xs.font_size)
            .line_height(self.theme.typography.size_xs.line_height)
            .text_color(header_style.text_color)
            .font(self.theme.typography.ui_font(header_style.font_weight))
            .truncate()
            .child(col.header.clone())
            .into_any_element()
    }

    fn render_tr(
        &mut self,
        row_ix: usize,
        _window: &mut Window,
        _cx: &mut Context<TableState<Self>>,
    ) -> Stateful<gpui::Div> {
        let mut tr = div().id(("row", row_ix));
        if self
            .pending_action_at(row_ix)
            .is_some_and(|kind| kind.dims_row())
        {
            tr = tr.opacity(0.55);
        }
        tr
    }

    fn render_td(
        &mut self,
        row_ix: usize,
        col_ix: usize,
        _window: &mut Window,
        _cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        if self.selection_enabled && col_ix == 0 {
            let Some((abs_row_ix, row_key)) = self.row_key_at(row_ix) else {
                return div().into_any_element();
            };
            let checked = self.checked_row_keys.contains(row_key.as_ref());
            let mut props = CheckboxProps::new(ElementId::NamedInteger(
                "dt-row-select-cb".into(),
                abs_row_ix as u64,
            ))
            .checked(checked)
            .accessibility_label(format!("Select row {row_key}"));
            if let Some(on_toggle_row_select) = self
                .on_toggle_row_select
                .clone()
                .or_else(|| self.default_on_toggle_row_select.clone())
            {
                let key_for_cb = row_key.clone();
                props = props.on_change(move |next_checked, window, cx| {
                    (on_toggle_row_select)(
                        abs_row_ix,
                        key_for_cb.clone(),
                        next_checked,
                        window,
                        cx,
                    );
                });
            }
            return render_selection_checkbox_cell(
                ElementId::NamedInteger("dt-row-select-cell".into(), abs_row_ix as u64),
                props,
            );
        }

        let data_col_ix = self.data_col_index(col_ix);
        let Some(col) = data_col_ix.and_then(|idx| self.columns.get(idx)) else {
            return div().into_any_element();
        };
        let abs_row_ix = self.row_offset + row_ix;
        let raw_content = (self.render_cell)(abs_row_ix, col, &self.theme);
        let content = if data_col_ix == Some(0) && self.pending_action_at(row_ix).is_some() {
            render_pending_cell_content(raw_content, &self.theme)
        } else {
            raw_content
        };
        let cell_font = resolve_table_cell_font(col, &self.theme);
        apply_column_alignment(div().w_full().min_w(px(0.0)), col.align)
            .h_full()
            .flex()
            .items_center()
            .overflow_hidden()
            .text_size(self.theme.typography.size_xs.font_size)
            .line_height(self.theme.typography.size_xs.line_height)
            .text_color(self.theme.text.primary)
            .when_some(cell_font, |el, font| el.font(font))
            .child(content)
            .into_any_element()
    }

    fn perform_sort(
        &mut self,
        col_ix: usize,
        sort: ColumnSort,
        window: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) {
        let Some(data_ix) = self.data_col_index(col_ix) else {
            return;
        };
        let Some(col_id) = self.columns.get(data_ix).map(|c| c.id.clone()) else {
            return;
        };
        let mapped = sort_direction_from_kit(sort);
        self.sort = mapped.map(|direction| SortState {
            column_id: col_id.to_string(),
            direction,
        });
        let selection_enabled = self.selection_enabled;
        for (idx, kit_col) in self.kit_columns.iter_mut().enumerate() {
            let mapped_ix = if selection_enabled {
                idx.checked_sub(1)
            } else {
                Some(idx)
            };
            if let Some(col) = mapped_ix.and_then(|data_ix| self.columns.get(data_ix)) {
                kit_col.sort = column_sort_from_state(col, self.sort.as_ref());
            }
        }
        if let Some(on_sort) = self.on_sort.clone() {
            (on_sort)(col_id, mapped, window, cx);
        }
    }

    fn loading(&self, _cx: &App) -> bool {
        self.loading
    }

    fn render_empty(
        &mut self,
        _window: &mut Window,
        _cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        render_empty_state_with_action(
            self.table_id.as_ref(),
            self.empty_message.clone(),
            self.on_empty_action.as_ref(),
            &self.theme,
        )
    }

    fn fit_column(
        &mut self,
        col_ix: usize,
        _window: &mut Window,
        _cx: &mut Context<TableState<Self>>,
    ) -> Option<Pixels> {
        let _data_ix = self.data_col_index(col_ix)?;
        let kit_col = self.kit_columns.get(col_ix)?;
        let min_w = f32::from(kit_col.min_width);
        let target = clamp_column_width(min_w.max(120.0), min_w);
        Some(px(target))
    }
}
