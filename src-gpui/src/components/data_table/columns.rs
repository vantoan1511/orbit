
use gpui::component::table::{
    Column as KitColumn, ColumnSort,
};
use gpui::{Pixels, SharedString, TextAlign, px};

use super::*;

pub fn clamp_column_width(width: f32, min_width: f32) -> f32 {
    let floor = if min_width.is_finite() {
        min_width.clamp(DEFAULT_MIN_COLUMN_WIDTH, MAX_COLUMN_WIDTH)
    } else {
        DEFAULT_MIN_COLUMN_WIDTH
    };
    if !width.is_finite() {
        return floor;
    }
    width.clamp(floor, MAX_COLUMN_WIDTH)
}

pub fn hydrated_column_max_width(min_width: f32, container_width: f32) -> f32 {
    let floor = clamp_column_width(min_width, DEFAULT_MIN_COLUMN_WIDTH);
    if !container_width.is_finite() || container_width <= 0.0 {
        return floor;
    }
    let viewport_cap = (container_width * HYDRATED_COLUMN_MAX_VIEWPORT_RATIO)
        .round()
        .clamp(DEFAULT_MIN_COLUMN_WIDTH, MAX_COLUMN_WIDTH);
    viewport_cap.max(floor)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ColumnAlign {
    #[default]
    Left,
    Right,
    Center,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ColumnWidth {
    Fixed(Pixels),
    Flex { weight: f32, min_width: Pixels },
}

impl Default for ColumnWidth {
    fn default() -> Self {
        Self::Flex {
            weight: 1.0,
            min_width: px(120.0),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortDirection {
    Asc,
    Desc,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SortState {
    pub column_id: String,
    pub direction: SortDirection,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TableColumn {
    pub id: SharedString,
    pub header: SharedString,
    pub width: ColumnWidth,
    pub align: ColumnAlign,
    pub sortable: bool,
    pub monospace: bool,
    pub default_visible: bool,
    pub locked: bool,
}

impl TableColumn {
    pub fn new(id: impl Into<SharedString>, header: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            header: header.into(),
            width: ColumnWidth::default(),
            align: ColumnAlign::Left,
            sortable: true,
            monospace: false,
            default_visible: true,
            locked: false,
        }
    }

    pub fn fixed_width(mut self, width: Pixels) -> Self {
        self.width = ColumnWidth::Fixed(width);
        self
    }

    pub fn flex_width(mut self, weight: f32, min_width: Pixels) -> Self {
        self.width = ColumnWidth::Flex { weight, min_width };
        self
    }

    pub fn align(mut self, align: ColumnAlign) -> Self {
        self.align = align;
        self
    }

    pub fn right_numeric(mut self) -> Self {
        self.align = ColumnAlign::Right;
        self.monospace = true;
        self
    }

    pub fn sortable(mut self, sortable: bool) -> Self {
        self.sortable = sortable;
        self
    }

    pub fn monospace(mut self, monospace: bool) -> Self {
        self.monospace = monospace;
        self
    }

    pub fn default_visible(mut self, default_visible: bool) -> Self {
        self.default_visible = if self.locked { true } else { default_visible };
        self
    }

    pub fn locked(mut self, locked: bool) -> Self {
        self.locked = locked;
        if locked {
            self.default_visible = true;
        }
        self
    }

    pub fn min_resize_width(&self) -> f32 {
        match self.width {
            ColumnWidth::Flex { min_width, .. } => {
                f32::from(min_width).clamp(DEFAULT_MIN_COLUMN_WIDTH, MAX_COLUMN_WIDTH)
            }
            ColumnWidth::Fixed(_) => DEFAULT_MIN_COLUMN_WIDTH,
        }
    }
}

pub fn column_sort_from_state(col: &TableColumn, sort: Option<&SortState>) -> Option<ColumnSort> {
    if !col.sortable {
        return None;
    }
    match sort {
        Some(active) if active.column_id == col.id.as_ref() => Some(match active.direction {
            SortDirection::Asc => ColumnSort::Ascending,
            SortDirection::Desc => ColumnSort::Descending,
        }),
        _ => Some(ColumnSort::Default),
    }
}

pub fn sort_direction_from_kit(sort: ColumnSort) -> Option<SortDirection> {
    match sort {
        ColumnSort::Ascending => Some(SortDirection::Asc),
        ColumnSort::Descending => Some(SortDirection::Desc),
        ColumnSort::Default => None,
    }
}

pub fn resolve_table_column_px(col: &TableColumn, state: &DataTableState) -> f32 {
    let min_w = col.min_resize_width();
    match state.resolve_column_width(col) {
        ColumnWidth::Fixed(w) => clamp_column_width(f32::from(w), min_w),
        ColumnWidth::Flex { min_width, .. } => {
            clamp_column_width(f32::from(min_width).max(120.0), min_w)
        }
    }
}

pub fn to_kit_column(col: &TableColumn, state: &DataTableState) -> KitColumn {
    let min_w = col.min_resize_width();
    let width = resolve_table_column_px(col, state);

    let mut kit_col = KitColumn::new(col.id.clone(), col.header.clone())
        .width(px(width))
        .min_width(px(min_w))
        .max_width(px(MAX_COLUMN_WIDTH))
        .resizable(true)
        .movable(false);

    kit_col.align = match col.align {
        ColumnAlign::Left => TextAlign::Left,
        ColumnAlign::Right => TextAlign::Right,
        ColumnAlign::Center => TextAlign::Center,
    };
    kit_col.sort = column_sort_from_state(col, state.sort.as_ref());
    kit_col
}
