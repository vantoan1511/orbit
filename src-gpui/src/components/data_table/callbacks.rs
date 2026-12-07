use std::rc::Rc;

use gpui::{AnyElement, App, ClickEvent, MouseDownEvent, SharedString, Window};
use lucide_icons::Icon;

use super::*;
use crate::theme::OrbitTheme;

pub type SortCallback = Rc<dyn Fn(SharedString, &ClickEvent, &mut Window, &mut App)>;
pub type RowClickCallback = Rc<dyn Fn(usize, SharedString, &ClickEvent, &mut Window, &mut App)>;
pub type RowContextMenuCallback =
    Rc<dyn Fn(usize, SharedString, &MouseDownEvent, &mut Window, &mut App)>;
pub type PageChangeCallback = Rc<dyn Fn(usize, usize, &mut Window, &mut App)>;
pub type RowSelectToggleCallback = Rc<dyn Fn(usize, SharedString, bool, &mut Window, &mut App)>;
pub type SelectAllToggleCallback = Rc<dyn Fn(bool, &mut Window, &mut App)>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BulkActionSeverity {
    Secondary,
    Danger,
}

#[derive(Clone)]
pub struct BulkActionButtonSpec {
    pub id: SharedString,
    pub label: SharedString,
    pub icon: Icon,
    pub severity: BulkActionSeverity,
    pub on_click: TableActionCallback,
}

#[derive(Clone)]
pub struct BulkActionsBarConfig {
    pub actions: Vec<BulkActionButtonSpec>,
    pub on_clear_selection: TableActionCallback,
}

#[derive(Clone)]
pub struct EmptyStateAction {
    pub label: SharedString,
    pub icon: Icon,
    pub on_click: TableActionCallback,
}

pub struct DataTableCallbacks<K, C>
where
    K: 'static + Fn(usize) -> String,
    C: 'static + Fn(usize, &TableColumn, &OrbitTheme) -> AnyElement,
{
    pub row_key: K,
    pub render_cell: C,
    pub on_sort: Option<SortCallback>,
    pub on_row_click: Option<RowClickCallback>,
    pub on_row_context_menu: Option<RowContextMenuCallback>,
    pub on_row_quick_yaml: Option<RowClickCallback>,
    pub on_page_change: Option<PageChangeCallback>,
    pub on_empty_action: Option<EmptyStateAction>,
    pub on_toggle_row_select: Option<RowSelectToggleCallback>,
    pub on_toggle_select_all: Option<SelectAllToggleCallback>,
    pub bulk_actions: Option<BulkActionsBarConfig>,
}

impl<K, C> DataTableCallbacks<K, C>
where
    K: 'static + Fn(usize) -> String,
    C: 'static + Fn(usize, &TableColumn, &OrbitTheme) -> AnyElement,
{
    pub fn new(row_key: K, render_cell: C) -> Self {
        Self {
            row_key,
            render_cell,
            on_sort: None,
            on_row_click: None,
            on_row_context_menu: None,
            on_row_quick_yaml: None,
            on_page_change: None,
            on_empty_action: None,
            on_toggle_row_select: None,
            on_toggle_select_all: None,
            bulk_actions: None,
        }
    }

    pub fn on_sort(
        mut self,
        callback: impl 'static + Fn(SharedString, &ClickEvent, &mut Window, &mut App),
    ) -> Self {
        self.on_sort = Some(Rc::new(callback));
        self
    }

    pub fn on_row_click(
        mut self,
        callback: impl 'static + Fn(usize, SharedString, &ClickEvent, &mut Window, &mut App),
    ) -> Self {
        self.on_row_click = Some(Rc::new(callback));
        self
    }

    pub fn on_row_context_menu(
        mut self,
        callback: impl 'static + Fn(usize, SharedString, &MouseDownEvent, &mut Window, &mut App),
    ) -> Self {
        self.on_row_context_menu = Some(Rc::new(callback));
        self
    }

    pub fn on_row_quick_yaml(
        mut self,
        callback: impl 'static + Fn(usize, SharedString, &ClickEvent, &mut Window, &mut App),
    ) -> Self {
        self.on_row_quick_yaml = Some(Rc::new(callback));
        self
    }

    pub fn on_page_change(
        mut self,
        callback: impl 'static + Fn(usize, usize, &mut Window, &mut App),
    ) -> Self {
        self.on_page_change = Some(Rc::new(callback));
        self
    }

    pub fn on_empty_action(mut self, action: EmptyStateAction) -> Self {
        self.on_empty_action = Some(action);
        self
    }

    pub fn on_toggle_row_select(
        mut self,
        callback: impl 'static + Fn(usize, SharedString, bool, &mut Window, &mut App),
    ) -> Self {
        self.on_toggle_row_select = Some(Rc::new(callback));
        self
    }

    pub fn on_toggle_select_all(
        mut self,
        callback: impl 'static + Fn(bool, &mut Window, &mut App),
    ) -> Self {
        self.on_toggle_select_all = Some(Rc::new(callback));
        self
    }

    pub fn bulk_actions(mut self, config: Option<BulkActionsBarConfig>) -> Self {
        self.bulk_actions = config;
        self
    }
}

#[derive(Debug, Clone)]
pub struct TableFilterChipOption {
    pub value: &'static str,
    pub label: &'static str,
}

#[derive(Debug, Clone)]
pub struct TableFilterChipGroup {
    pub key: &'static str,
    pub default_value: &'static str,
    pub options: Vec<TableFilterChipOption>,
}

pub type TableActionCallback = Rc<dyn Fn(&mut Window, &mut App)>;
pub type TableBoolCallback = Rc<dyn Fn(bool, &mut Window, &mut App)>;
pub type TableExtraFilterCallback = Rc<dyn Fn(String, String, &mut Window, &mut App)>;
pub type TableColumnToggleCallback = Rc<dyn Fn(String, bool, &mut Window, &mut App)>;

pub struct TableToolbarCallbacks {
    pub search_input: Option<gpui::Entity<gpui::component::input::InputState>>,
    pub on_focus_search: TableBoolCallback,
    pub on_clear_search: TableActionCallback,
    pub on_extra_filter: TableExtraFilterCallback,
    pub on_clear_filters: TableActionCallback,
    pub on_toggle_columns_popover: TableActionCallback,
}

pub struct ColumnConfigCallbacks {
    pub on_close: TableActionCallback,
    pub on_toggle_column: TableColumnToggleCallback,
    pub on_toggle_all: TableBoolCallback,
    pub on_reset_defaults: TableActionCallback,
}

pub struct DataTableEnhancementCallbacks {
    pub on_page_change: PageChangeCallback,
    pub toolbar: TableToolbarCallbacks,
    pub column_config: ColumnConfigCallbacks,
    pub bulk_actions: Option<BulkActionsBarConfig>,
}
