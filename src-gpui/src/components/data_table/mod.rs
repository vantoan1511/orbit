
use orbit_core::config::{MAX_TABLE_COLUMN_WIDTH, MIN_TABLE_COLUMN_WIDTH};


pub const TABLE_HEADER_HEIGHT: f32 = 32.0;
pub const TABLE_ROW_HEIGHT: f32 = 36.0;
pub const SELECTION_COLUMN_ID: &str = "__select__";
pub const SELECTION_COLUMN_WIDTH: f32 = 36.0;
pub const TABLE_PAGINATOR_HEIGHT: f32 = 32.0;
pub const TOOLBAR_CONTROL_HEIGHT: f32 = 28.0;
pub const TOOLBAR_SEARCH_WIDTH: f32 = 220.0;
/// Canonical horizontal inset (16px = `px_4()`) for resource view headers, toolbars, error banners, and paginators.
pub const RESOURCE_VIEW_HORIZONTAL_PADDING: f32 = 16.0;
/// Canonical vertical padding (8px = `py_2()`) for table toolbars, establishing the toolbar-to-table gap.
pub const TOOLBAR_VERTICAL_PADDING: f32 = 8.0;
/// Full-bleed DataTable outer padding/margin (0px): table frame sits flush edge-to-edge under header/toolbar.
pub const TABLE_OUTER_PADDING: f32 = 0.0;
pub const COLUMN_POPOVER_WIDTH: f32 = 240.0;
pub const COLUMN_POPOVER_MAX_HEIGHT: f32 = 260.0;
pub const DEFAULT_SKELETON_ROWS: usize = 6;
pub const DEFAULT_EMPTY_MESSAGE: &str = "No resources found.";
pub const DEFAULT_MIN_COLUMN_WIDTH: f32 = MIN_TABLE_COLUMN_WIDTH as f32;
pub const MAX_COLUMN_WIDTH: f32 = MAX_TABLE_COLUMN_WIDTH as f32;
pub const HYDRATED_COLUMN_MAX_VIEWPORT_RATIO: f32 = 0.6;

mod callbacks;
mod columns;
mod delegate;
mod paginator;
mod render;
mod selection;
mod state;
mod style;
mod table;
mod toolbar;

pub use callbacks::*;
pub use columns::*;
pub use delegate::*;
pub use paginator::*;
pub use render::*;
pub use selection::*;
pub use state::*;
pub use style::*;
pub use table::*;
pub use toolbar::*;

#[cfg(test)]
#[path = "../../tests/data_table.rs"]
mod tests;
