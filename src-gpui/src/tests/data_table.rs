use std::cmp::Ordering;
use std::rc::Rc;

use gpui::component::table::{ColumnSort, TableDelegate, TableState};
use gpui::{FontWeight, IntoElement, div, prelude::*, px};
use lucide_icons::Icon;

use super::*;
use crate::theme::OrbitTheme;

#[derive(Debug, Clone, PartialEq, Eq)]
struct SamplePodRow {
    id: usize,
    name: &'static str,
    restarts: u32,
}

#[test]
fn test_data_table_sort_cycle_and_selection_state() {
    let mut state = DataTableState::new();
    assert_eq!(state.sort, None);
    assert_eq!(state.selected_row_key, None);

    state.toggle_sort("name");
    assert_eq!(
        state.sort,
        Some(SortState {
            column_id: "name".to_string(),
            direction: SortDirection::Asc,
        })
    );

    state.toggle_sort("name");
    assert_eq!(
        state.sort,
        Some(SortState {
            column_id: "name".to_string(),
            direction: SortDirection::Desc,
        })
    );

    state.toggle_sort("name");
    assert_eq!(state.sort, None);

    state.toggle_sort("name");
    state.toggle_sort("name");
    assert_eq!(
        state.sort.as_ref().map(|s| s.direction),
        Some(SortDirection::Desc)
    );
    state.toggle_sort("restarts");
    assert_eq!(
        state.sort,
        Some(SortState {
            column_id: "restarts".to_string(),
            direction: SortDirection::Asc,
        })
    );

    state.select_row("default/pod-a");
    assert!(state.is_selected("default/pod-a"));
    assert!(!state.is_selected("default/pod-b"));

    state.clear_selection();
    assert!(!state.is_selected("default/pod-a"));
    assert_eq!(state.selected_row_key, None);
}

#[test]
fn test_sort_rows_stable_orders_asc_desc_and_preserves_ties() {
    let base_rows = vec![
        SamplePodRow {
            id: 1,
            name: "pod-b",
            restarts: 2,
        },
        SamplePodRow {
            id: 2,
            name: "pod-a",
            restarts: 5,
        },
        SamplePodRow {
            id: 3,
            name: "pod-c",
            restarts: 2,
        },
    ];

    let cmp = |a: &SamplePodRow, b: &SamplePodRow, col: &str| match col {
        "name" => a.name.cmp(b.name),
        "restarts" => a.restarts.cmp(&b.restarts),
        _ => Ordering::Equal,
    };

    let mut rows_asc = base_rows.clone();
    let sort_asc = SortState {
        column_id: "restarts".to_string(),
        direction: SortDirection::Asc,
    };
    sort_rows_stable(&mut rows_asc, Some(&sort_asc), cmp);
    assert_eq!(
        rows_asc.iter().map(|r| r.id).collect::<Vec<_>>(),
        vec![1, 3, 2]
    );

    let mut rows_desc = base_rows.clone();
    let sort_desc = SortState {
        column_id: "restarts".to_string(),
        direction: SortDirection::Desc,
    };
    sort_rows_stable(&mut rows_desc, Some(&sort_desc), cmp);
    assert_eq!(
        rows_desc.iter().map(|r| r.id).collect::<Vec<_>>(),
        vec![2, 1, 3]
    );

    let mut rows_none = base_rows.clone();
    sort_rows_stable(&mut rows_none, None, cmp);
    assert_eq!(rows_none, base_rows);
}

#[test]
fn test_table_body_mode_transitions_for_loading_empty_and_populated() {
    let mut state = DataTableState::new();
    assert_eq!(state.empty_message.as_ref(), DEFAULT_EMPTY_MESSAGE);

    state.loading = true;
    assert_eq!(state.body_mode(0), TableBodyMode::LoadingSkeleton);
    assert_eq!(state.body_mode(5), TableBodyMode::Rows);

    state.loading = false;
    assert_eq!(state.body_mode(0), TableBodyMode::Empty);
    assert_eq!(state.body_mode(5), TableBodyMode::Rows);
}

#[test]
fn test_data_table_body_mode_distinguishes_cold_load_empty_rows_and_warm_refresh() {
    let mut state = DataTableState::new();

    state.loading = true;
    state.refreshing = false;
    assert_eq!(state.body_mode(0), TableBodyMode::LoadingSkeleton);

    state.loading = false;
    state.refreshing = false;
    assert_eq!(state.body_mode(0), TableBodyMode::Empty);
    assert_eq!(state.body_mode(5), TableBodyMode::Rows);

    state.loading = false;
    state.refreshing = true;
    assert_eq!(state.body_mode(5), TableBodyMode::RefreshingRows);

    // Populated table must NEVER revert to loading skeleton during refresh
    state.loading = true;
    state.refreshing = true;
    assert_eq!(state.body_mode(5), TableBodyMode::RefreshingRows);
}

#[test]
fn test_data_table_keyboard_row_selection_navigation_and_pagination_sync() {
    let keys: Vec<String> = ["r0", "r1", "r2", "r3", "r4"]
        .into_iter()
        .map(String::from)
        .collect();
    let mut state = DataTableState::new().with_pagination();
    state.pagination.page_size = 2;

    // Empty list returns None and leaves selection untouched
    assert_eq!(state.move_selection_by_delta(1, &[]), None);
    assert_eq!(state.selected_row_key, None);

    // Down from unselected -> selects first row
    assert_eq!(state.move_selection_by_delta(1, &keys), Some(0));
    assert_eq!(state.selected_row_key.as_deref(), Some("r0"));
    assert_eq!(state.pagination.first, 0);

    // Down -> r1 (same page)
    assert_eq!(state.move_selection_by_delta(1, &keys), Some(1));
    assert_eq!(state.selected_row_key.as_deref(), Some("r1"));
    assert_eq!(state.pagination.first, 0);

    // Down -> r2 (advances to page 2)
    assert_eq!(state.move_selection_by_delta(1, &keys), Some(2));
    assert_eq!(state.selected_row_key.as_deref(), Some("r2"));
    assert_eq!(state.pagination.first, 2);

    // Up -> r1 (returns to page 1)
    assert_eq!(state.move_selection_by_delta(-1, &keys), Some(1));
    assert_eq!(state.selected_row_key.as_deref(), Some("r1"));
    assert_eq!(state.pagination.first, 0);

    // Clamp at top
    assert_eq!(state.move_selection_by_delta(-1, &keys), Some(0));
    assert_eq!(state.move_selection_by_delta(-1, &keys), Some(0));
    assert_eq!(state.selected_row_key.as_deref(), Some("r0"));

    // Clamp at bottom
    state.selected_row_key = Some("r4".to_string());
    assert_eq!(state.move_selection_by_delta(1, &keys), Some(4));
    assert_eq!(state.selected_row_key.as_deref(), Some("r4"));
    assert_eq!(state.pagination.first, 4);

    // Up from unselected -> selects last row
    state.clear_selection();
    assert_eq!(state.move_selection_by_delta(-1, &keys), Some(4));
    assert_eq!(state.selected_row_key.as_deref(), Some("r4"));
}

#[test]
fn test_column_alignment_and_header_sort_indicator_helpers() {
    let col_name = TableColumn::new("name", "Name").flex_width(2.0, px(180.0));
    let col_restarts = TableColumn::new("restarts", "Restarts")
        .fixed_width(px(90.0))
        .right_numeric();
    let col_actions = TableColumn::new("actions", "Actions")
        .fixed_width(px(80.0))
        .align(ColumnAlign::Center)
        .sortable(false);

    assert_eq!(col_name.align, ColumnAlign::Left);
    assert!(!col_name.monospace);
    assert!(col_name.sortable);

    assert_eq!(col_restarts.align, ColumnAlign::Right);
    assert!(col_restarts.monospace);
    assert!(col_restarts.sortable);

    assert_eq!(col_actions.align, ColumnAlign::Center);
    assert!(!col_actions.sortable);

    let mut state = DataTableState::new();
    assert_eq!(
        state.sort_indicator_for_column(&col_name).map(char::from),
        Some(char::from(Icon::ArrowUpDown))
    );
    assert!(state.sort_indicator_for_column(&col_actions).is_none());

    state.toggle_sort("name");
    assert_eq!(
        state.sort_indicator_for_column(&col_name).map(char::from),
        Some(char::from(Icon::ArrowUp))
    );
    assert_eq!(
        state
            .sort_indicator_for_column(&col_restarts)
            .map(char::from),
        Some(char::from(Icon::ArrowUpDown))
    );

    state.toggle_sort("name");
    assert_eq!(
        state.sort_indicator_for_column(&col_name).map(char::from),
        Some(char::from(Icon::ArrowDown))
    );
}

#[test]
fn test_data_table_callbacks_accept_optional_row_context_menu_handler() {
    let default_callbacks = DataTableCallbacks::new(
        |idx| format!("row-{idx}"),
        |_, _, _| div().into_any_element(),
    );
    assert!(default_callbacks.on_row_context_menu.is_none());

    let with_ctx = DataTableCallbacks::new(
        |idx| format!("row-{idx}"),
        |_, _, _| div().into_any_element(),
    )
    .on_row_context_menu(|_, _, _, _, _| {});
    assert!(with_ctx.on_row_context_menu.is_some());
}

#[test]
fn test_data_table_row_click_callback_builder_preserves_state_expectations() {
    let with_both = DataTableCallbacks::new(
        |idx| format!("row-{idx}"),
        |_, _, _| div().into_any_element(),
    )
    .on_row_click(|_, _, _, _, _| {})
    .on_row_context_menu(|_, _, _, _, _| {});

    assert!(with_both.on_row_click.is_some());
    assert!(with_both.on_row_context_menu.is_some());
}

#[test]
fn test_table_header_style_uses_muted_inactive_and_primary_active_without_bolding() {
    use crate::theme::{AccentColor, SemanticColorsPreference, ThemeMode, UiStyle};

    for (mode, appearance) in [
        (ThemeMode::Light, gpui::WindowAppearance::Light),
        (ThemeMode::Dark, gpui::WindowAppearance::Dark),
    ] {
        let theme = OrbitTheme::resolve(
            mode,
            UiStyle::Flat,
            AccentColor::Blue,
            SemanticColorsPreference::default(),
            appearance,
        );

        let inactive = resolve_table_header_style(false, &theme);
        assert_eq!(inactive.text_color, theme.text.muted);
        assert_eq!(inactive.font_weight, FontWeight::MEDIUM);
        assert_eq!(inactive.icon_color, theme.text.muted);

        let active = resolve_table_header_style(true, &theme);
        assert_eq!(active.text_color, theme.text.primary);
        assert_eq!(active.font_weight, FontWeight::MEDIUM);
        assert_eq!(active.icon_color, theme.accent.accent);
    }
}

#[test]
fn test_table_header_icon_order_aligns_edges_for_left_center_and_right_columns() {
    assert!(table_header_icon_before_label(ColumnAlign::Right));
    assert!(!table_header_icon_before_label(ColumnAlign::Left));
    assert!(!table_header_icon_before_label(ColumnAlign::Center));
}

#[test]
fn test_table_cell_font_enables_tabular_numerals_for_right_numeric_and_monospace_columns() {
    use crate::theme::{AccentColor, SemanticColorsPreference, ThemeMode, UiStyle};

    let theme = OrbitTheme::resolve(
        ThemeMode::Dark,
        UiStyle::Flat,
        AccentColor::Blue,
        SemanticColorsPreference::default(),
        gpui::WindowAppearance::Dark,
    );

    let col_name = TableColumn::new("name", "Name");
    let col_replicas = TableColumn::new("replicas", "Replicas").right_numeric();
    let col_actions = TableColumn::new("actions", "Actions").align(ColumnAlign::Center);

    assert!(resolve_table_cell_font(&col_name, &theme).is_none());
    assert!(resolve_table_cell_font(&col_actions, &theme).is_none());

    let font = resolve_table_cell_font(&col_replicas, &theme)
        .expect("right_numeric column should resolve tabular monospace font");
    assert_eq!(font.weight, FontWeight::NORMAL);
    assert!(
        font.features
            .tag_value_list()
            .iter()
            .any(|(tag, val)| tag == "tnum" && *val == 1)
    );
}

#[test]
fn test_table_dimensions_follow_4pt_8pt_scale() {
    assert_eq!(TABLE_HEADER_HEIGHT % 4.0, 0.0);
    assert_eq!(TABLE_ROW_HEIGHT % 4.0, 0.0);
    assert_eq!(TABLE_HEADER_HEIGHT, 32.0);
    assert!((32.0..=36.0).contains(&TABLE_ROW_HEIGHT));
    assert_eq!(RESOURCE_VIEW_HORIZONTAL_PADDING, 16.0);
    assert_eq!(RESOURCE_VIEW_HORIZONTAL_PADDING % 4.0, 0.0);
    assert_eq!(TOOLBAR_VERTICAL_PADDING, 8.0);
    assert_eq!(TOOLBAR_VERTICAL_PADDING % 4.0, 0.0);
    assert_eq!(TABLE_OUTER_PADDING, 8.0);
    assert_eq!(TABLE_OUTER_PADDING % 4.0, 0.0);
    assert_eq!(TOOLBAR_CONTROL_HEIGHT, 28.0);
    assert_eq!(TOOLBAR_CONTROL_HEIGHT % 4.0, 0.0);
}

#[test]
fn test_data_table_surface_style_uses_full_bleed_hairlines_without_card_chrome() {
    use crate::theme::{AccentColor, SemanticColorsPreference, ThemeMode, UiStyle};

    for (mode, appearance) in [
        (ThemeMode::Light, gpui::WindowAppearance::Light),
        (ThemeMode::Dark, gpui::WindowAppearance::Dark),
    ] {
        let theme = OrbitTheme::resolve(
            mode,
            UiStyle::Flat,
            AccentColor::Blue,
            SemanticColorsPreference::default(),
            appearance,
        );
        let style = resolve_data_table_surface_style(&theme);
        assert!(!style.uses_card_chrome);
        assert_eq!(style.background, theme.surface.bg_app);
        assert_eq!(style.header_background, theme.surface.bg_panel);
        assert_eq!(style.top_hairline, theme.border.default);
        assert_eq!(style.header_separator, theme.border.default);
        assert_eq!(style.row_separator, theme.border.subtle);
        assert_ne!(style.background, style.header_background);
    }
}

#[test]
fn test_row_hover_actions_and_quick_yaml_callback_builder() {
    let none = resolve_row_hover_actions(false, false);
    assert!(!none.is_visible());
    assert!(!none.show_quick_yaml);
    assert!(!none.show_more_actions);

    let both = resolve_row_hover_actions(true, true);
    assert!(both.is_visible());
    assert!(both.show_quick_yaml);
    assert!(both.show_more_actions);

    let more_only = resolve_row_hover_actions(false, true);
    assert!(more_only.is_visible());
    assert!(!more_only.show_quick_yaml);
    assert!(more_only.show_more_actions);

    let callbacks = DataTableCallbacks::new(
        |idx| format!("row-{idx}"),
        |_, _, _| div().into_any_element(),
    )
    .on_row_quick_yaml(|_, _, _, _, _| {});
    assert!(callbacks.on_row_quick_yaml.is_some());
}

#[test]
fn test_paginate_rows_range_client_slicing_and_clamping() {
    let first_page = paginate_rows_range(95, 0, 25, PaginationMode::Client);
    assert_eq!(first_page.range, 0..25);
    assert_eq!(first_page.clamped_first, 0);
    assert_eq!(first_page.page, 0);
    assert_eq!(first_page.total_pages, 4);
    assert_eq!(first_page.total_records, 95);

    let last_page = paginate_rows_range(95, 75, 25, PaginationMode::Client);
    assert_eq!(last_page.range, 75..95);
    assert_eq!(last_page.clamped_first, 75);
    assert_eq!(last_page.page, 3);
    assert_eq!(last_page.total_pages, 4);

    let clamped = paginate_rows_range(95, 150, 25, PaginationMode::Client);
    assert_eq!(clamped.range, 75..95);
    assert_eq!(clamped.clamped_first, 75);
    assert_eq!(clamped.page, 3);
    assert_eq!(clamped.total_pages, 4);

    let empty = paginate_rows_range(0, 50, 25, PaginationMode::Client);
    assert_eq!(empty.range, 0..0);
    assert_eq!(empty.clamped_first, 0);
    assert_eq!(empty.page, 0);
    assert_eq!(empty.total_pages, 1);
    assert_eq!(empty.total_records, 0);
}

#[test]
fn test_paginate_rows_range_lazy_mode_uses_total_records_without_reslicing() {
    let lazy = paginate_rows_range(25, 50, 25, PaginationMode::Lazy { total_records: 250 });
    assert_eq!(lazy.range, 0..25);
    assert_eq!(lazy.clamped_first, 50);
    assert_eq!(lazy.page, 2);
    assert_eq!(lazy.total_pages, 10);
    assert_eq!(lazy.total_records, 250);
}

#[test]
fn test_column_visibility_respects_locked_columns_and_reset_defaults() {
    let columns = vec![
        TableColumn::new("name", "Name").locked(true),
        TableColumn::new("status", "Status"),
        TableColumn::new("node", "Node").default_visible(false),
    ];

    let mut state = DataTableState::new();
    state.reset_columns(&columns);
    assert!(!state.has_custom_columns(&columns));
    assert_eq!(
        state
            .visible_columns(&columns)
            .iter()
            .map(|c| c.id.as_ref())
            .collect::<Vec<_>>(),
        vec!["name", "status"]
    );

    // Showing all columns when one has default_visible(false) is a custom state
    state.set_all_columns_visible(&columns, true);
    assert!(state.has_custom_columns(&columns));
    state.reset_columns(&columns);
    assert!(!state.has_custom_columns(&columns));

    // Locked column ignores toggle_column
    assert!(!state.toggle_column("name", true));
    assert!(!state.hidden_columns.contains("name"));

    // Non-locked column toggles
    assert!(state.toggle_column("status", false));
    assert!(state.hidden_columns.contains("status"));
    assert!(state.has_custom_columns(&columns));

    // set_all_columns_visible(false) keeps locked column visible
    state.set_all_columns_visible(&columns, false);
    assert!(!state.hidden_columns.contains("name"));
    assert!(state.hidden_columns.contains("status"));
    assert!(state.hidden_columns.contains("node"));

    // reset_columns restores default_visible
    state.reset_columns(&columns);
    assert!(!state.has_custom_columns(&columns));
    assert!(!state.hidden_columns.contains("status"));
    assert!(state.hidden_columns.contains("node"));
}

#[test]
fn test_table_filter_state_active_detection_clear_and_page_reset() {
    let mut state = DataTableState::new().with_pagination();
    state.pagination.first = 50;

    assert!(!state.has_active_filters(&[("status", "All")]));

    state.set_search_query("nginx");
    assert_eq!(state.pagination.first, 0);
    assert!(state.has_active_filters(&[("status", "All")]));

    state.pagination.first = 25;
    state.set_extra_filter("status", "Running");
    assert_eq!(state.pagination.first, 0);
    assert!(state.has_active_filters(&[("status", "All")]));

    state.pagination.first = 75;
    state.clear_filters();
    assert_eq!(state.pagination.first, 0);
    assert!(state.filters.search_query.is_empty());
    assert!(state.filters.extra_filters.is_empty());
    assert!(!state.has_active_filters(&[("status", "All")]));
}

#[test]
fn test_data_table_state_hydrates_and_serializes_persisted_preferences() {
    use orbit_core::config::{
        PersistedClusterTableFilters, PersistedSortDirection, PersistedTableConfig,
        PersistedTablePreferences,
    };
    use std::collections::HashMap;

    let mut prefs = PersistedTablePreferences::default();
    prefs.tables.insert(
        "pods".to_string(),
        PersistedTableConfig {
            page_size: Some(100),
            hidden_columns: vec!["node".to_string()],
            sort_column: Some("name".to_string()),
            sort_direction: Some(PersistedSortDirection::Desc),
            ..Default::default()
        },
    );
    let mut extra = HashMap::new();
    extra.insert("status".to_string(), "Running".to_string());
    let mut cluster_map = HashMap::new();
    cluster_map.insert(
        "pods".to_string(),
        PersistedClusterTableFilters {
            search_query: "api".to_string(),
            extra_filters: extra,
        },
    );
    prefs.clusters.insert("prod-ctx".to_string(), cluster_map);

    let columns = vec![
        TableColumn::new("name", "Name").locked(true),
        TableColumn::new("node", "Node"),
    ];

    let mut state = DataTableState::new().with_pagination();
    state.hydrate_from_preferences("pods", Some("prod-ctx"), &prefs, &columns);

    assert_eq!(state.pagination.page_size, 100);
    assert!(state.hidden_columns.contains("node"));
    assert_eq!(
        state.sort,
        Some(SortState {
            column_id: "name".to_string(),
            direction: SortDirection::Desc,
        })
    );
    assert_eq!(state.filters.search_query, "api");
    assert_eq!(
        state
            .filters
            .extra_filters
            .get("status")
            .map(String::as_str),
        Some("Running")
    );

    let config_out = state.to_persisted_config();
    assert_eq!(config_out.page_size, Some(100));
    assert_eq!(config_out.hidden_columns, vec!["node".to_string()]);
    assert_eq!(config_out.sort_column.as_deref(), Some("name"));
    assert_eq!(
        config_out.sort_direction,
        Some(PersistedSortDirection::Desc)
    );

    let filters_out = state.to_persisted_filters();
    assert_eq!(filters_out.search_query, "api");
    assert_eq!(
        filters_out.extra_filters.get("status").map(String::as_str),
        Some("Running")
    );
}

#[test]
fn test_paginator_report_label_formats_populated_and_empty_ranges() {
    let populated = paginate_rows_range(95, 0, 25, PaginationMode::Client);
    assert_eq!(format_paginator_report(&populated), "Showing 1–25 of 95");

    let partial = paginate_rows_range(95, 75, 25, PaginationMode::Client);
    assert_eq!(format_paginator_report(&partial), "Showing 76–95 of 95");

    let empty = paginate_rows_range(0, 0, 25, PaginationMode::Client);
    assert_eq!(format_paginator_report(&empty), "Showing 0 of 0");
}

#[test]
fn test_data_table_callbacks_accept_optional_page_change_handler() {
    let callbacks = DataTableCallbacks::new(
        |idx| format!("row-{idx}"),
        |_, _, _| div().into_any_element(),
    )
    .on_page_change(|_, _, _, _| {});
    assert!(callbacks.on_page_change.is_some());
}

#[test]
fn test_visible_columns_filters_out_hidden_but_retains_locked_columns_for_render() {
    let cols = vec![
        TableColumn::new("name", "Name").locked(true),
        TableColumn::new("namespace", "Namespace"),
        TableColumn::new("status", "Status"),
        TableColumn::new("age", "Age"),
    ];
    let mut state = DataTableState::new();
    state.hidden_columns.insert("name".to_string()); // should be retained due to locked
    state.hidden_columns.insert("status".to_string());

    let visible = state.visible_columns(&cols);
    assert_eq!(
        visible.iter().map(|c| c.id.as_ref()).collect::<Vec<_>>(),
        vec!["name", "namespace", "age"]
    );
}

#[test]
fn test_column_width_clamping_and_layout_resolution() {
    assert_eq!(
        clamp_column_width(10.0, DEFAULT_MIN_COLUMN_WIDTH),
        DEFAULT_MIN_COLUMN_WIDTH
    );
    assert_eq!(
        clamp_column_width(2500.0, DEFAULT_MIN_COLUMN_WIDTH),
        MAX_COLUMN_WIDTH
    );
    assert_eq!(
        clamp_column_width(f32::NAN, DEFAULT_MIN_COLUMN_WIDTH),
        DEFAULT_MIN_COLUMN_WIDTH
    );
    assert_eq!(
        clamp_column_width(f32::INFINITY, DEFAULT_MIN_COLUMN_WIDTH),
        DEFAULT_MIN_COLUMN_WIDTH
    );
    assert_eq!(clamp_column_width(240.0, DEFAULT_MIN_COLUMN_WIDTH), 240.0);

    let col_flex = TableColumn::new("name", "Name").flex_width(2.0, px(160.0));
    let col_fixed = TableColumn::new("age", "Age").fixed_width(px(80.0));

    let mut state = DataTableState::new();
    assert_eq!(state.resolve_column_width(&col_flex), col_flex.width);
    assert_eq!(state.resolve_column_width(&col_fixed), col_fixed.width);

    state.column_widths.insert("name".to_string(), 320.0);
    state.column_widths.insert("age".to_string(), 12.0);
    assert_eq!(
        state.resolve_column_width(&col_flex),
        ColumnWidth::Fixed(px(320.0))
    );
    assert_eq!(
        state.resolve_column_width(&col_fixed),
        ColumnWidth::Fixed(px(DEFAULT_MIN_COLUMN_WIDTH))
    );
}

#[test]
fn test_column_widths_hydration_serialization_and_reset_defaults() {
    use orbit_core::config::{PersistedTableConfig, PersistedTablePreferences};
    use std::collections::HashMap;

    let cols = vec![
        TableColumn::new("name", "Name").locked(true),
        TableColumn::new("status", "Status"),
    ];
    let mut widths = HashMap::new();
    widths.insert("name".to_string(), 310);
    widths.insert("status".to_string(), 10);
    widths.insert("unknown".to_string(), 200);

    let mut prefs = PersistedTablePreferences::default();
    prefs.tables.insert(
        "pods".to_string(),
        PersistedTableConfig {
            column_widths: widths,
            ..Default::default()
        },
    );

    let mut state = DataTableState::new();
    state.hydrate_from_preferences("pods", None, &prefs, &cols);
    assert_eq!(state.column_widths.get("name").copied(), Some(310.0));
    assert_eq!(
        state.column_widths.get("status").copied(),
        Some(cols[1].min_resize_width())
    );
    assert!(!state.column_widths.contains_key("unknown"));
    assert!(state.has_custom_columns(&cols));

    let persisted = state.to_persisted_config();
    assert_eq!(persisted.column_widths.get("name").copied(), Some(310));
    assert_eq!(
        persisted.column_widths.get("status").copied(),
        Some(cols[1].min_resize_width().round() as u32)
    );

    state.reset_columns(&cols);
    assert!(state.column_widths.is_empty());
    assert!(!state.has_custom_columns(&cols));
    assert!(state.to_persisted_config().column_widths.is_empty());
}

#[test]
fn test_resolved_visible_columns_applies_custom_widths() {
    let cols = vec![
        TableColumn::new("name", "Name").flex_width(2.0, px(140.0)),
        TableColumn::new("age", "Age").fixed_width(px(80.0)),
    ];
    let mut state = DataTableState::new();
    state.column_widths.insert("name".to_string(), 260.0);
    let resolved = state.resolved_visible_columns(&cols);
    assert_eq!(resolved.len(), 2);
    assert_eq!(resolved[0].width, ColumnWidth::Fixed(px(260.0)));
    assert_eq!(resolved[1].width, ColumnWidth::Fixed(px(80.0)));
}

#[test]
fn test_to_kit_column_maps_width_bounds_alignment_and_sort() {
    let col = TableColumn::new("cpu", "CPU")
        .flex_width(1.0, px(80.0))
        .right_numeric();
    let mut state = DataTableState::new();
    state.column_widths.insert("cpu".to_string(), 140.0);
    state.sort = Some(SortState {
        column_id: "cpu".to_string(),
        direction: SortDirection::Desc,
    });

    let kit_col = to_kit_column(&col, &state);
    assert_eq!(kit_col.key.as_ref(), "cpu");
    assert_eq!(kit_col.name.as_ref(), "CPU");
    assert_eq!(kit_col.width, px(140.0));
    assert_eq!(kit_col.min_width, px(80.0));
    assert_eq!(kit_col.max_width, px(MAX_COLUMN_WIDTH));
    assert_eq!(kit_col.align, gpui::TextAlign::Right);
    assert_eq!(
        kit_col.sort,
        Some(gpui::component::table::ColumnSort::Descending)
    );
    assert!(kit_col.resizable);
    assert!(!kit_col.movable);

    let non_sortable = TableColumn::new("actions", "").sortable(false);
    assert_eq!(
        column_sort_from_state(&non_sortable, state.sort.as_ref()),
        None
    );
    assert_eq!(
        sort_direction_from_kit(gpui::component::table::ColumnSort::Ascending),
        Some(SortDirection::Asc)
    );
    assert_eq!(
        sort_direction_from_kit(gpui::component::table::ColumnSort::Descending),
        Some(SortDirection::Desc)
    );
    assert_eq!(
        sort_direction_from_kit(gpui::component::table::ColumnSort::Default),
        None
    );
}

#[gpui::test]
fn test_orbit_table_delegate_counts_columns_rows_and_sorts(cx: &mut gpui::TestAppContext) {
    type SortSpy = Rc<std::cell::RefCell<Option<(String, Option<SortDirection>)>>>;
    let sort_spy: SortSpy = Rc::new(std::cell::RefCell::new(None));
    let sort_spy_clone = sort_spy.clone();

    let cols = vec![
        TableColumn::new("name", "Name").flex_width(2.0, px(120.0)),
        TableColumn::new("status", "Status").fixed_width(px(100.0)),
        TableColumn::new("age", "Age").right_numeric(),
    ];
    let state = DataTableState::new();
    let theme = OrbitTheme::from_config(
        &orbit_core::config::OrbitConfig::default(),
        gpui::WindowAppearance::Dark,
    );

    let delegate = OrbitTableDelegate::new(
        cols,
        5,
        2,
        Rc::new(|idx| format!("row-{idx}")),
        Rc::new(|row_idx, col, _| {
            div()
                .child(format!("{row_idx}:{}", col.id))
                .into_any_element()
        }),
        &state,
        theme,
    )
    .with_on_sort(Rc::new(move |col_id, dir, _window, _cx| {
        *sort_spy_clone.borrow_mut() = Some((col_id.to_string(), dir));
    }));

    let window_handle = cx.open_window(Default::default(), |_, _| gpui::Empty);

    let table_entity = window_handle
        .update(cx, |_, window, cx| {
            cx.new(|cx| TableState::new(delegate, window, cx))
        })
        .expect("table entity should be created");

    window_handle
        .update(cx, |_, window, cx| {
            table_entity.update(cx, |table, cx| {
                assert_eq!(table.delegate().columns_count(cx), 4);
                assert_eq!(table.delegate().rows_count(cx), 5);
                assert_eq!(
                    table.delegate().column(0, cx).key.as_ref(),
                    SELECTION_COLUMN_ID
                );
                assert_eq!(table.delegate().column(2, cx).key.as_ref(), "status");

                assert!(table.delegate_mut().fit_column(0, window, cx).is_none());
                let fitted = table.delegate_mut().fit_column(1, window, cx);
                assert!(fitted.is_some());
                let fitted_px = f32::from(fitted.unwrap());
                assert!((120.0..=MAX_COLUMN_WIDTH).contains(&fitted_px));

                table
                    .delegate_mut()
                    .perform_sort(3, ColumnSort::Descending, window, cx);
            });
        })
        .expect("table update should succeed");

    assert_eq!(
        *sort_spy.borrow(),
        Some(("age".to_string(), Some(SortDirection::Desc)))
    );
}

#[test]
fn test_apply_column_widths_changed_clamps_and_persists() {
    let cols = vec![
        TableColumn::new("name", "Name").fixed_width(px(120.0)),
        TableColumn::new("status", "Status").fixed_width(px(100.0)),
        TableColumn::new("age", "Age").right_numeric(),
    ];
    let mut state = DataTableState::new();
    let widths = vec![px(10.0), px(220.0), px(9999.0)];

    assert!(state.apply_kit_column_widths(&cols, &widths));
    assert_eq!(
        state.column_widths.get("name").copied(),
        Some(cols[0].min_resize_width())
    );
    assert_eq!(state.column_widths.get("status").copied(), Some(220.0));
    assert_eq!(
        state.column_widths.get("age").copied(),
        Some(MAX_COLUMN_WIDTH)
    );

    let persisted = state.to_persisted_config();
    assert_eq!(
        persisted.column_widths.get("name").copied(),
        Some(cols[0].min_resize_width().round() as u32)
    );
    assert_eq!(persisted.column_widths.get("status").copied(), Some(220));
    assert_eq!(
        persisted.column_widths.get("age").copied(),
        Some(MAX_COLUMN_WIDTH.round() as u32)
    );

    // Second identical call reports no changes
    assert!(!state.apply_kit_column_widths(&cols, &widths));
    assert_eq!(
        state.sync_selected_row(&["a".to_string(), "b".to_string()]),
        None
    );
    state.select_row("b");
    assert_eq!(
        state.sync_selected_row(&["a".to_string(), "b".to_string()]),
        Some(1)
    );
}

#[test]
fn test_min_resize_width_respects_flex_min_width_and_bounds() {
    let col_flex = TableColumn::new("name", "Name").flex_width(2.0, px(160.0));
    let col_flex_low = TableColumn::new("tiny", "Tiny").flex_width(1.0, px(20.0));
    let col_flex_high = TableColumn::new("huge", "Huge").flex_width(1.0, px(2000.0));
    let col_fixed = TableColumn::new("age", "Age").fixed_width(px(90.0));

    assert_eq!(col_flex.min_resize_width(), 160.0);
    assert_eq!(col_flex_low.min_resize_width(), DEFAULT_MIN_COLUMN_WIDTH);
    assert_eq!(col_flex_high.min_resize_width(), MAX_COLUMN_WIDTH);
    assert_eq!(col_fixed.min_resize_width(), DEFAULT_MIN_COLUMN_WIDTH);
}

#[test]
fn test_hydrated_column_max_width_and_viewport_clamping() {
    use orbit_core::config::{PersistedTableConfig, PersistedTablePreferences};
    use std::collections::HashMap;

    let cols = vec![
        TableColumn::new("name", "Name").flex_width(2.0, px(120.0)),
        TableColumn::new("status", "Status").fixed_width(px(90.0)),
        TableColumn::new("wide_min", "Wide").flex_width(1.0, px(200.0)),
    ];
    let mut widths = HashMap::new();
    widths.insert("name".to_string(), 1100);
    widths.insert("status".to_string(), 90);
    widths.insert("wide_min".to_string(), 500);

    let mut prefs = PersistedTablePreferences::default();
    prefs.tables.insert(
        "pods".to_string(),
        PersistedTableConfig {
            column_widths: widths,
            ..Default::default()
        },
    );

    let mut state = DataTableState::new();
    state.hydrate_from_preferences("pods", None, &prefs, &cols);
    assert_eq!(HYDRATED_COLUMN_MAX_VIEWPORT_RATIO, 0.6_f32);
    assert_eq!(hydrated_column_max_width(120.0, 800.0), 480.0);
    assert_eq!(hydrated_column_max_width(200.0, 300.0), 200.0);

    assert!(state.clamp_column_widths_for_viewport(&cols, 800.0));
    assert_eq!(state.column_widths.get("name").copied(), Some(480.0));
    assert_eq!(state.column_widths.get("status").copied(), Some(90.0));
    assert_eq!(state.column_widths.get("wide_min").copied(), Some(480.0));
    assert!(!state.clamp_column_widths_for_viewport(&cols, 800.0));

    // Narrower than min_width: never clamp below min_width
    assert!(state.clamp_column_widths_for_viewport(&cols, 300.0));
    assert_eq!(state.column_widths.get("wide_min").copied(), Some(200.0));
}

#[test]
fn test_to_kit_column_sets_unpinned_horizontal_scroll_and_bounds() {
    let col = TableColumn::new("name", "Name").flex_width(2.0, px(140.0));
    let state = DataTableState::new();
    let kit_col = to_kit_column(&col, &state);
    assert_eq!(kit_col.fixed, None);
    assert!(kit_col.resizable);
    assert!(!kit_col.movable);
    assert_eq!(kit_col.min_width, px(col.min_resize_width()));
    assert_eq!(kit_col.max_width, px(MAX_COLUMN_WIDTH));
    assert_eq!(kit_col.width, px(resolve_table_column_px(&col, &state)));
}

#[test]
fn test_resolved_fallback_columns_match_kit_column_widths() {
    let cols = vec![
        TableColumn::new("name", "Name").flex_width(2.0, px(160.0)),
        TableColumn::new("status", "Status").flex_width(1.0, px(80.0)),
        TableColumn::new("age", "Age").fixed_width(px(72.0)),
    ];
    let mut state = DataTableState::new();
    // Default (unresized) widths
    let fallback_default = state.resolved_fallback_columns(&cols);
    for (raw, fb) in cols.iter().zip(fallback_default.iter()) {
        assert_eq!(
            fb.width,
            ColumnWidth::Fixed(to_kit_column(raw, &state).width)
        );
    }

    // Custom resized widths
    state.column_widths.insert("name".to_string(), 310.0);
    state.column_widths.insert("age".to_string(), 96.0);
    let fallback_resized = state.resolved_fallback_columns(&cols);
    for (raw, fb) in cols.iter().zip(fallback_resized.iter()) {
        assert_eq!(
            fb.width,
            ColumnWidth::Fixed(to_kit_column(raw, &state).width)
        );
    }
}

#[test]
fn test_resolve_selection_header_state_all_cases() {
    assert_eq!(
        resolve_selection_header_state(0, 0),
        SelectionHeaderState::Unchecked
    );
    assert_eq!(
        resolve_selection_header_state(3, 0),
        SelectionHeaderState::Unchecked
    );
    assert_eq!(
        resolve_selection_header_state(3, 1),
        SelectionHeaderState::Indeterminate
    );
    assert_eq!(
        resolve_selection_header_state(3, 3),
        SelectionHeaderState::Checked
    );
    assert_eq!(
        resolve_selection_header_state(3, 5),
        SelectionHeaderState::Checked
    );
}

#[test]
fn test_selection_kit_column_is_non_selectable_fixed_width() {
    let col = selection_kit_column();
    assert_eq!(col.key.as_ref(), SELECTION_COLUMN_ID);
    assert_eq!(col.width, px(SELECTION_COLUMN_WIDTH));
    assert_eq!(col.min_width, px(SELECTION_COLUMN_WIDTH));
    assert_eq!(col.max_width, px(SELECTION_COLUMN_WIDTH));
    assert!(!col.resizable);
    assert!(!col.movable);
    assert!(!col.selectable);
}

#[test]
fn test_data_table_state_checked_row_helpers() {
    let mut state = DataTableState::new().with_selection(true);
    assert!(state.selection_enabled);
    assert_eq!(state.checked_row_count(), 0);
    assert_eq!(
        state.selection_header_state(["a", "b", "c"]),
        SelectionHeaderState::Unchecked
    );

    state.select_row("a");
    assert!(state.toggle_row_checked("b"));
    assert!(state.is_row_checked("b"));
    assert!(!state.is_row_checked("a"));
    assert_eq!(state.selected_row_key.as_deref(), Some("a"));
    assert_eq!(
        state.selection_header_state(["a", "b", "c"]),
        SelectionHeaderState::Indeterminate
    );

    state.set_all_rows_checked(["a", "b", "c"], true);
    assert_eq!(state.checked_row_count(), 3);
    assert_eq!(
        state.selection_header_state(["a", "b", "c"]),
        SelectionHeaderState::Checked
    );

    state.set_all_rows_checked(["a", "b"], false);
    assert_eq!(state.checked_row_count(), 1);
    assert!(state.is_row_checked("c"));

    state.clear_checked_rows();
    assert_eq!(state.checked_row_count(), 0);
    assert_eq!(state.selected_row_key.as_deref(), Some("a"));
}

#[test]
fn test_apply_kit_column_widths_skips_leading_selection_column() {
    let cols = vec![
        TableColumn::new("name", "Name").fixed_width(px(120.0)),
        TableColumn::new("status", "Status").fixed_width(px(100.0)),
    ];
    let mut state = DataTableState::new().with_selection(true);
    let widths = vec![px(SELECTION_COLUMN_WIDTH), px(220.0), px(140.0)];

    assert!(state.apply_kit_column_widths(&cols, &widths));
    assert_eq!(state.column_widths.get("name").copied(), Some(220.0));
    assert_eq!(state.column_widths.get("status").copied(), Some(140.0));
    assert!(!state.column_widths.contains_key(SELECTION_COLUMN_ID));
}

#[test]
fn test_orbit_table_delegate_prepends_selection_column_when_enabled() {
    let cols = vec![
        TableColumn::new("name", "Name").fixed_width(px(160.0)),
        TableColumn::new("status", "Status").fixed_width(px(100.0)),
    ];
    let state = DataTableState::new().with_selection(true);
    let theme = OrbitTheme::resolve(
        crate::theme::ThemeMode::Dark,
        crate::theme::UiStyle::Flat,
        crate::theme::AccentColor::Blue,
        crate::theme::SemanticColorsPreference::default(),
        gpui::WindowAppearance::Dark,
    );
    let delegate = OrbitTableDelegate::new(
        cols.clone(),
        2,
        0,
        Rc::new(|i| format!("row-{i}")),
        Rc::new(|_, _, _| div().into_any_element()),
        &state,
        theme,
    );

    assert_eq!(delegate.kit_columns.len(), cols.len() + 1);
    assert_eq!(delegate.kit_columns[0].key.as_ref(), SELECTION_COLUMN_ID);
    assert!(!delegate.kit_columns[0].selectable);
    assert!(!delegate.kit_columns[0].resizable);
    assert!(!delegate.kit_columns[0].movable);
    assert_eq!(delegate.kit_columns[1].key.as_ref(), "name");
    assert_eq!(delegate.kit_columns[2].key.as_ref(), "status");
    assert_eq!(delegate.data_col_index(0), None);
    assert_eq!(delegate.data_col_index(1), Some(0));
    assert_eq!(delegate.data_col_index(2), Some(1));
}

#[test]
fn test_orbit_table_delegate_without_selection_preserves_column_indices() {
    let cols = vec![
        TableColumn::new("name", "Name").fixed_width(px(160.0)),
        TableColumn::new("status", "Status").fixed_width(px(100.0)),
    ];
    let state = DataTableState::new().with_selection(false);
    let theme = OrbitTheme::resolve(
        crate::theme::ThemeMode::Dark,
        crate::theme::UiStyle::Flat,
        crate::theme::AccentColor::Blue,
        crate::theme::SemanticColorsPreference::default(),
        gpui::WindowAppearance::Dark,
    );
    let delegate = OrbitTableDelegate::new(
        cols.clone(),
        2,
        0,
        Rc::new(|i| format!("row-{i}")),
        Rc::new(|_, _, _| div().into_any_element()),
        &state,
        theme,
    );

    assert_eq!(delegate.kit_columns.len(), cols.len());
    assert_eq!(delegate.kit_columns[0].key.as_ref(), "name");
    assert_eq!(delegate.data_col_index(0), Some(0));
    assert_eq!(delegate.data_col_index(1), Some(1));
}

#[test]
fn test_orbit_table_delegate_header_selection_state_computation() {
    let cols = vec![TableColumn::new("name", "Name").fixed_width(px(160.0))];
    let mut state = DataTableState::new().with_selection(true);
    let theme = OrbitTheme::resolve(
        crate::theme::ThemeMode::Dark,
        crate::theme::UiStyle::Flat,
        crate::theme::AccentColor::Blue,
        crate::theme::SemanticColorsPreference::default(),
        gpui::WindowAppearance::Dark,
    );

    // Page 2: row_offset = 2, row_count = 3 -> visible keys: row-2, row-3, row-4
    let make_delegate = |state: &DataTableState| {
        OrbitTableDelegate::new(
            cols.clone(),
            3,
            2,
            Rc::new(|i| format!("row-{i}")),
            Rc::new(|_, _, _| div().into_any_element()),
            state,
            theme.clone(),
        )
    };

    // Checked key outside visible page -> Unchecked
    state.set_row_checked("row-0", true);
    assert_eq!(
        make_delegate(&state).header_selection_state(),
        SelectionHeaderState::Unchecked
    );

    // One visible key checked -> Indeterminate
    state.set_row_checked("row-3", true);
    assert_eq!(
        make_delegate(&state).header_selection_state(),
        SelectionHeaderState::Indeterminate
    );

    // All visible keys checked -> Checked
    state.set_row_checked("row-2", true);
    state.set_row_checked("row-4", true);
    assert_eq!(
        make_delegate(&state).header_selection_state(),
        SelectionHeaderState::Checked
    );
}

#[test]
fn test_reconcile_checked_rows_prunes_deleted_and_preserves_existing() {
    let mut state = DataTableState::new();
    state.set_row_checked("a", true);
    state.set_row_checked("b", true);
    state.set_row_checked("c", true);

    assert!(state.reconcile_checked_rows(["b", "c", "d"]));
    assert_eq!(state.checked_row_count(), 2);
    assert!(!state.is_row_checked("a"));
    assert!(state.is_row_checked("b"));
    assert!(state.is_row_checked("c"));
    assert!(!state.is_row_checked("d"));

    // Reconciling again against the same set is a no-op
    assert!(!state.reconcile_checked_rows(["b", "c", "d"]));
    assert_eq!(state.checked_row_count(), 2);

    // Reconciling when empty is a no-op
    state.clear_checked_rows();
    assert!(!state.reconcile_checked_rows(["b", "c"]));
}

#[test]
fn test_should_show_bulk_actions_toolbar_predicate() {
    let mut state = DataTableState::new();
    assert!(!should_show_bulk_actions_toolbar(&state, true));
    assert!(!should_show_bulk_actions_toolbar(&state, false));

    state.set_row_checked("default/web", true);
    assert!(should_show_bulk_actions_toolbar(&state, true));
    assert!(!should_show_bulk_actions_toolbar(&state, false));

    state.selection_enabled = false;
    assert!(!should_show_bulk_actions_toolbar(&state, true));
}

#[test]
fn test_data_table_pending_rows_lifecycle_and_delegate_sync() {
    use crate::state::PendingMutationKind;

    assert!(PendingMutationKind::Delete.dims_row());
    assert!(!PendingMutationKind::Scale.dims_row());
    assert!(!PendingMutationKind::UpdateImage.dims_row());
    assert!(!PendingMutationKind::Restart.dims_row());
    assert!(!PendingMutationKind::TriggerCronJob.dims_row());

    let mut state = DataTableState::new();
    assert_eq!(state.pending_row_action("default/web"), None);

    state.set_row_pending("default/web", PendingMutationKind::Scale);
    state.set_row_pending("default/api", PendingMutationKind::Delete);
    assert_eq!(
        state.pending_row_action("default/web"),
        Some(PendingMutationKind::Scale)
    );
    assert_eq!(
        state.pending_row_action("default/api"),
        Some(PendingMutationKind::Delete)
    );

    let cols = vec![TableColumn::new("name", "Name").fixed_width(px(160.0))];
    let theme = OrbitTheme::resolve(
        crate::theme::ThemeMode::Dark,
        crate::theme::UiStyle::Flat,
        crate::theme::AccentColor::Blue,
        crate::theme::SemanticColorsPreference::default(),
        gpui::WindowAppearance::Dark,
    );
    let delegate = OrbitTableDelegate::new(
        cols,
        2,
        0,
        Rc::new(|i| if i == 0 { "default/web" } else { "default/api" }.to_string()),
        Rc::new(|_, _, _| div().into_any_element()),
        &state,
        theme,
    );
    assert_eq!(
        delegate.pending_action_at(0),
        Some(PendingMutationKind::Scale)
    );
    assert_eq!(
        delegate.pending_action_at(1),
        Some(PendingMutationKind::Delete)
    );
    assert_eq!(delegate.pending_action_at(2), None);

    state.clear_row_pending("default/web");
    assert_eq!(state.pending_row_action("default/web"), None);
    assert_eq!(
        state.pending_row_action("default/api"),
        Some(PendingMutationKind::Delete)
    );

    state.clear_all_pending_rows();
    assert_eq!(state.pending_row_action("default/api"), None);
}

#[test]
fn delegate_header_selection_and_pending_checks_skip_row_key_when_empty() {
    use std::cell::Cell;

    let state = DataTableState::new();
    let cols = vec![TableColumn::new("name", "Name").fixed_width(px(160.0))];
    let theme = OrbitTheme::resolve(
        crate::theme::ThemeMode::Dark,
        crate::theme::UiStyle::Flat,
        crate::theme::AccentColor::Blue,
        crate::theme::SemanticColorsPreference::default(),
        gpui::WindowAppearance::Dark,
    );

    let key_calls = Rc::new(Cell::new(0usize));
    let key_calls_cb = Rc::clone(&key_calls);
    let delegate = OrbitTableDelegate::new(
        cols,
        1_000,
        0,
        Rc::new(move |i| {
            key_calls_cb.set(key_calls_cb.get() + 1);
            format!("default/pod-{i}")
        }),
        Rc::new(|_, _, _| div().into_any_element()),
        &state,
        theme,
    );

    assert_eq!(delegate.header_selection_state(), SelectionHeaderState::Unchecked);
    assert_eq!(
        key_calls.get(),
        0,
        "header_selection_state must not invoke row_key when checked_row_keys is empty"
    );

    for row_ix in 0..1_000 {
        assert_eq!(delegate.pending_action_at(row_ix), None);
    }
    assert_eq!(
        key_calls.get(),
        0,
        "pending_action_at must not invoke row_key when pending_rows is empty"
    );
}

#[test]
fn delegate_header_selection_caches_non_empty_checked_state() {
    use std::cell::Cell;
    use std::collections::HashSet;

    let mut state = DataTableState::new();
    state.set_row_checked("default/pod-0", true);
    let cols = vec![TableColumn::new("name", "Name").fixed_width(px(160.0))];
    let theme = OrbitTheme::resolve(
        crate::theme::ThemeMode::Dark,
        crate::theme::UiStyle::Flat,
        crate::theme::AccentColor::Blue,
        crate::theme::SemanticColorsPreference::default(),
        gpui::WindowAppearance::Dark,
    );

    let key_calls = Rc::new(Cell::new(0usize));
    let key_calls_cb = Rc::clone(&key_calls);
    let mut delegate = OrbitTableDelegate::new(
        cols,
        2,
        0,
        Rc::new(move |i| {
            key_calls_cb.set(key_calls_cb.get() + 1);
            format!("default/pod-{i}")
        }),
        Rc::new(|_, _, _| div().into_any_element()),
        &state,
        theme,
    );

    let calls_after_new = key_calls.get();
    assert_eq!(
        delegate.header_selection_state(),
        SelectionHeaderState::Indeterminate
    );
    assert_eq!(
        delegate.header_selection_state(),
        SelectionHeaderState::Indeterminate
    );
    assert_eq!(
        key_calls.get(),
        calls_after_new,
        "repeated header_selection_state reads must use cached value without calling row_key"
    );

    let mut all_checked = HashSet::new();
    all_checked.insert("default/pod-0".to_string());
    all_checked.insert("default/pod-1".to_string());
    delegate.sync_selection(true, all_checked, None, None);
    assert_eq!(delegate.header_selection_state(), SelectionHeaderState::Checked);

    delegate.sync_selection(true, HashSet::new(), None, None);
    assert_eq!(
        delegate.header_selection_state(),
        SelectionHeaderState::Unchecked
    );
}

#[test]
fn test_orbit_table_delegate_loading_and_empty_state_fields() {
    let mut state = DataTableState::new();
    state.loading = true;
    state.empty_message = "No jobs found".into();

    let cols = vec![TableColumn::new("name", "Name").fixed_width(px(160.0))];
    let theme = OrbitTheme::resolve(
        crate::theme::ThemeMode::Dark,
        crate::theme::UiStyle::Flat,
        crate::theme::AccentColor::Blue,
        crate::theme::SemanticColorsPreference::default(),
        gpui::WindowAppearance::Dark,
    );

    let mut delegate = OrbitTableDelegate::new(
        cols,
        0,
        0,
        Rc::new(|i| format!("default/job-{i}")),
        Rc::new(|_, _, _| div().into_any_element()),
        &state,
        theme,
    );

    assert!(delegate.loading);
    assert_eq!(delegate.empty_message.as_ref(), "No jobs found");
    assert_eq!(delegate.table_id.as_ref(), "data-table");

    delegate.loading = false;
    delegate.row_count = 0;
    assert!(!delegate.loading);
    assert_eq!(delegate.row_count, 0);
}

#[test]
fn test_column_popover_snapshot_counts_and_locked_columns() {
    let columns = vec![
        TableColumn::new("name", "Name").locked(true),
        TableColumn::new("namespace", "Namespace"),
        TableColumn::new("strategy", "Strategy"),
    ];
    let mut state = DataTableState::new();
    // Even if a locked column id is present in hidden_columns, it must remain visible.
    state.hidden_columns.insert("name".to_string());
    state.hidden_columns.insert("strategy".to_string());

    let snapshot = ColumnPopoverSnapshot::from_state(&columns, &state);
    assert!(!snapshot.all_unlocked_visible);
    assert_eq!(snapshot.visible_count, 2);
    assert_eq!(snapshot.total_count, 3);
    assert!(snapshot.has_custom);

    assert_eq!(snapshot.items.len(), 3);
    assert_eq!(snapshot.items[0].id.as_ref(), "name");
    assert!(snapshot.items[0].locked);
    assert!(snapshot.items[0].is_visible);

    assert_eq!(snapshot.items[1].id.as_ref(), "namespace");
    assert!(!snapshot.items[1].locked);
    assert!(snapshot.items[1].is_visible);

    assert_eq!(snapshot.items[2].id.as_ref(), "strategy");
    assert!(!snapshot.items[2].locked);
    assert!(!snapshot.items[2].is_visible);
}

struct ColumnsPopoverTestView {
    columns: Vec<TableColumn>,
    state: DataTableState,
    theme: OrbitTheme,
}

impl gpui::Render for ColumnsPopoverTestView {
    fn render(
        &mut self,
        _window: &mut gpui::Window,
        _cx: &mut gpui::Context<Self>,
    ) -> impl IntoElement {
        let callbacks = ColumnConfigCallbacks {
            on_open_change: Rc::new(|_, _, _| {}),
            on_toggle_column: Rc::new(|_, _, _, _| {}),
            on_toggle_all: Rc::new(|_, _, _| {}),
            on_reset_defaults: Rc::new(|_, _| {}),
        };
        div()
            .size_full()
            .child(render_columns_popover_button(
                "test-table",
                &self.columns,
                &self.state,
                &self.theme,
                callbacks,
            ))
    }
}

#[gpui::test]
fn test_render_columns_popover_button_closed_and_open(cx: &mut gpui::TestAppContext) {
    let columns = vec![
        TableColumn::new("name", "Name").locked(true),
        TableColumn::new("namespace", "Namespace"),
        TableColumn::new("strategy", "Strategy"),
    ];
    let theme = OrbitTheme::resolve(
        crate::theme::ThemeMode::Dark,
        crate::theme::UiStyle::Flat,
        crate::theme::AccentColor::Blue,
        crate::theme::SemanticColorsPreference::default(),
        gpui::WindowAppearance::Dark,
    );

    cx.update(|cx| {
        gpui::init(cx);
        crate::theme::kit_bridge::sync_kit_theme(&theme, cx);
    });

    let mut closed_state = DataTableState::new();
    closed_state.config_popover_open = false;

    let (view, visual_cx) = cx.add_window_view(|_window, _cx| ColumnsPopoverTestView {
        columns: columns.clone(),
        state: closed_state,
        theme: theme.clone(),
    });
    visual_cx.refresh().expect("closed popover should render");

    visual_cx.update(|_window, cx| {
        view.update(cx, |v, cx| {
            v.state.config_popover_open = true;
            cx.notify();
        });
    });
    visual_cx.refresh().expect("open popover should render");
}
