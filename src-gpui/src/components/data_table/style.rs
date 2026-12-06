use std::cmp::Ordering;

use gpui::{
    Font, FontWeight, Rgba, Styled, px,
};

use crate::theme::OrbitTheme;
use super::*;

pub fn sort_rows_stable<T, F>(rows: &mut [T], sort: Option<&SortState>, mut cmp_by_col: F)
where
    F: FnMut(&T, &T, &str) -> Ordering,
{
    let Some(sort_state) = sort else {
        return;
    };
    let col_id = sort_state.column_id.as_str();
    let direction = sort_state.direction;
    rows.sort_by(|a, b| {
        let ord = cmp_by_col(a, b, col_id);
        match direction {
            SortDirection::Asc => ord,
            SortDirection::Desc => ord.reverse(),
        }
    });
}

pub fn apply_column_width<E: Styled>(mut el: E, width: ColumnWidth) -> E {
    match width {
        ColumnWidth::Fixed(w) => el.w(w).flex_shrink_0(),
        ColumnWidth::Flex { weight, min_width } => {
            el = el.min_w(min_width).flex_basis(px(0.0));
            el.style().flex_grow = Some(weight.max(0.0));
            el
        }
    }
}

pub fn apply_column_alignment<E: Styled>(el: E, align: ColumnAlign) -> E {
    match align {
        ColumnAlign::Left => el.justify_start().text_left(),
        ColumnAlign::Right => el.justify_end().text_right(),
        ColumnAlign::Center => el.justify_center().text_center(),
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TableHeaderStyle {
    pub text_color: Rgba,
    pub font_weight: FontWeight,
    pub icon_color: Rgba,
}

/// 3-tier ink contract for table headers:
/// - Inactive header: `theme.text.muted`, `FontWeight::MEDIUM`, muted sort indicator.
/// - Active sort header: `theme.text.primary`, `FontWeight::MEDIUM`, accent sort indicator.
pub fn resolve_table_header_style(is_active_sort: bool, theme: &OrbitTheme) -> TableHeaderStyle {
    if is_active_sort {
        TableHeaderStyle {
            text_color: theme.text.primary,
            font_weight: FontWeight::MEDIUM,
            icon_color: theme.accent.accent,
        }
    } else {
        TableHeaderStyle {
            text_color: theme.text.muted,
            font_weight: FontWeight::MEDIUM,
            icon_color: theme.text.muted,
        }
    }
}

/// Right-aligned columns place the sort icon BEFORE the header label so the label's
/// right edge aligns pixel-flush with right-aligned numeric cell digits below.
/// Left and Center columns place the sort icon AFTER the header label.
pub fn table_header_icon_before_label(align: ColumnAlign) -> bool {
    align == ColumnAlign::Right
}

/// Returns tabular monospace font (`FontWeight::NORMAL`, `tnum = 1`) for monospace/numeric
/// columns (`col.monospace == true`), or `None` to inherit standard UI typography.
pub fn resolve_table_cell_font(col: &TableColumn, theme: &OrbitTheme) -> Option<Font> {
    if col.monospace {
        Some(theme.typography.mono_font(FontWeight::NORMAL))
    } else {
        None
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DataTableSurfaceStyle {
    pub background: Rgba,
    pub header_background: Rgba,
    pub top_hairline: Rgba,
    pub header_separator: Rgba,
    pub row_separator: Rgba,
    pub uses_card_chrome: bool,
}

pub fn resolve_data_table_surface_style(theme: &OrbitTheme) -> DataTableSurfaceStyle {
    DataTableSurfaceStyle {
        background: theme.surface.bg_app,
        header_background: theme.surface.bg_panel,
        top_hairline: theme.border.default,
        header_separator: theme.border.default,
        row_separator: theme.border.subtle,
        uses_card_chrome: false,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RowHoverActionSpec {
    pub show_quick_yaml: bool,
    pub show_more_actions: bool,
}

impl RowHoverActionSpec {
    pub const fn is_visible(&self) -> bool {
        self.show_quick_yaml || self.show_more_actions
    }
}

pub const fn resolve_row_hover_actions(
    has_quick_yaml: bool,
    has_context_menu: bool,
) -> RowHoverActionSpec {
    RowHoverActionSpec {
        show_quick_yaml: has_quick_yaml,
        show_more_actions: has_context_menu,
    }
}
