use std::cmp::Ordering;
use std::rc::Rc;

use gpui::{
    AnyElement, App, ClickEvent, ElementId, FontWeight, MouseDownEvent, SharedString, Window, div,
    prelude::*, px,
};
use lucide_icons::Icon;
use orbit_core::kubernetes::models::NodeInfo;

use crate::components::data_table::{
    DataTableCallbacks, DataTableEnhancementCallbacks, SortState, TableColumn,
    TableFilterChipGroup, TableFilterChipOption, TableFilterState, render_enhanced_data_table,
    sort_rows_stable,
};
use crate::components::{
    ContextMenuEntry, ContextMenuItem, StatusBadgeVariant, render_status_badge,
    render_status_badge_from_str,
};
use crate::state::{NodesLoadStatus, NodesState};
use crate::theme::{OrbitTheme, apply_text_step};
use crate::views::{
    parse_age_seconds, render_resource_error_banner, render_resource_error_state,
    render_resource_table_layout, render_resource_view_header, render_truncated_cell,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodesPresentationMode {
    Table,
    ErrorCard,
}

pub fn node_columns() -> Vec<TableColumn> {
    vec![
        TableColumn::new("name", "Name")
            .flex_width(1.8, px(150.0))
            .locked(true),
        TableColumn::new("status", "Status").fixed_width(px(175.0)),
        TableColumn::new("role", "Role").fixed_width(px(120.0)),
        TableColumn::new("version", "Version")
            .fixed_width(px(125.0))
            .monospace(true),
        TableColumn::new("cpu", "CPU")
            .fixed_width(px(135.0))
            .right_numeric(),
        TableColumn::new("memory", "Memory")
            .fixed_width(px(140.0))
            .right_numeric(),
        TableColumn::new("pods", "Pods")
            .fixed_width(px(90.0))
            .right_numeric(),
        TableColumn::new("age", "Age")
            .fixed_width(px(76.0))
            .right_numeric(),
    ]
}

fn compare_nodes_by_col(a: &NodeInfo, b: &NodeInfo, col_id: &str) -> Ordering {
    let tie_break = || {
        a.name
            .to_ascii_lowercase()
            .cmp(&b.name.to_ascii_lowercase())
    };

    match col_id {
        "name" => tie_break(),
        "status" => a
            .status
            .to_ascii_lowercase()
            .cmp(&b.status.to_ascii_lowercase())
            .then_with(|| a.is_cordoned.cmp(&b.is_cordoned))
            .then_with(tie_break),
        "role" => a
            .role
            .to_ascii_lowercase()
            .cmp(&b.role.to_ascii_lowercase())
            .then_with(tie_break),
        "version" => a
            .version
            .to_ascii_lowercase()
            .cmp(&b.version.to_ascii_lowercase())
            .then_with(tie_break),
        "cpu" => a.cpu_pct.total_cmp(&b.cpu_pct).then_with(tie_break),
        "memory" => a.mem_pct.total_cmp(&b.mem_pct).then_with(tie_break),
        "pods" => a
            .pods_count
            .cmp(&b.pods_count)
            .then_with(|| a.pods_limit.cmp(&b.pods_limit))
            .then_with(tie_break),
        "age" => parse_age_seconds(&a.uptime)
            .cmp(&parse_age_seconds(&b.uptime))
            .then_with(tie_break),
        _ => tie_break(),
    }
}

pub fn sort_nodes<'a>(nodes: &'a [NodeInfo], sort: Option<&SortState>) -> Vec<&'a NodeInfo> {
    filter_and_sort_nodes_with_filters(nodes, &TableFilterState::default(), sort)
}

pub fn filter_and_sort_nodes_with_filters<'a>(
    nodes: &'a [NodeInfo],
    filters: &TableFilterState,
    sort: Option<&SortState>,
) -> Vec<&'a NodeInfo> {
    let query = filters.search_query.trim().to_ascii_lowercase();
    let status_filter = filters
        .extra_filters
        .get("status")
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty() && s != "all");

    let mut rows: Vec<&'a NodeInfo> = nodes
        .iter()
        .filter(|node| match status_filter.as_deref() {
            Some("cordoned") => node.is_cordoned,
            Some(status) => node.status.to_ascii_lowercase() == status,
            None => true,
        })
        .filter(|node| {
            if query.is_empty() {
                return true;
            }
            node.name.to_ascii_lowercase().contains(&query)
                || node.status.to_ascii_lowercase().contains(&query)
                || node.role.to_ascii_lowercase().contains(&query)
                || node.version.to_ascii_lowercase().contains(&query)
                || (node.is_cordoned && "cordoned".contains(&query))
        })
        .collect();
    if sort.is_some() {
        sort_rows_stable(&mut rows, sort, |a, b, col_id| {
            compare_nodes_by_col(a, b, col_id)
        });
    } else {
        rows.sort_by_key(|a| a.name.to_ascii_lowercase());
    }
    rows
}

pub fn nodes_empty_message(state: &NodesState) -> &'static str {
    if state.nodes.is_empty() {
        "No nodes found in this cluster."
    } else {
        "No nodes match the active filters."
    }
}

pub fn nodes_presentation_mode(state: &NodesState) -> NodesPresentationMode {
    if state.status == NodesLoadStatus::Error && state.nodes.is_empty() {
        NodesPresentationMode::ErrorCard
    } else {
        NodesPresentationMode::Table
    }
}

fn render_node_cell(
    row_idx: usize,
    node: &NodeInfo,
    col: &TableColumn,
    theme: &OrbitTheme,
) -> AnyElement {
    match col.id.as_ref() {
        "name" => render_truncated_cell(
            ElementId::NamedInteger(SharedString::from("node-name"), row_idx as u64),
            node.name.clone(),
            Some(SharedString::from(node.name.clone())),
            theme.text.primary,
            FontWeight::MEDIUM,
            false,
            theme,
        ),
        "status" => div()
            .flex()
            .items_center()
            .gap_1p5()
            .min_w(px(0.0))
            .child(render_status_badge_from_str(
                &node.status,
                StatusBadgeVariant::Inline,
                theme,
            ))
            .when(node.is_cordoned, |el| {
                el.child(render_status_badge(
                    "Cordoned",
                    crate::components::SemanticStatus::Warning,
                    StatusBadgeVariant::Pill,
                    theme,
                ))
            })
            .into_any_element(),
        "role" => render_truncated_cell(
            ElementId::NamedInteger(SharedString::from("node-role"), row_idx as u64),
            node.role.clone(),
            None,
            theme.text.secondary,
            FontWeight::NORMAL,
            false,
            theme,
        ),
        "version" => render_truncated_cell(
            ElementId::NamedInteger(SharedString::from("node-ver"), row_idx as u64),
            node.version.clone(),
            None,
            theme.text.secondary,
            FontWeight::NORMAL,
            true,
            theme,
        ),
        "cpu" => apply_text_step(div(), theme.typography.size_xs)
            .font(theme.typography.mono_font(FontWeight::NORMAL))
            .text_color(theme.text.primary)
            .truncate()
            .child(format!(
                "{:.1}% ({}/{}C)",
                node.cpu_pct, node.cpu_used, node.cpu_total
            ))
            .into_any_element(),
        "memory" => apply_text_step(div(), theme.typography.size_xs)
            .font(theme.typography.mono_font(FontWeight::NORMAL))
            .text_color(theme.text.primary)
            .truncate()
            .child(format!(
                "{:.1}% ({}/{}G)",
                node.mem_pct, node.mem_used, node.mem_total
            ))
            .into_any_element(),
        "pods" => apply_text_step(div(), theme.typography.size_xs)
            .font(theme.typography.mono_font(FontWeight::NORMAL))
            .text_color(theme.text.primary)
            .child(format!("{}/{}", node.pods_count, node.pods_limit))
            .into_any_element(),
        "age" => apply_text_step(div(), theme.typography.size_xs)
            .font(theme.typography.mono_font(FontWeight::NORMAL))
            .text_color(theme.text.muted)
            .child(node.uptime.clone())
            .into_any_element(),
        _ => div().into_any_element(),
    }
}

#[allow(clippy::too_many_arguments)]
pub fn build_node_context_menu_entries(
    node: &NodeInfo,
    on_copy_name: impl 'static + Fn(&mut Window, &mut App),
    on_refresh: impl 'static + Fn(&mut Window, &mut App),
    on_view_details: impl 'static + Fn(&mut Window, &mut App),
    on_view_yaml: impl 'static + Fn(&mut Window, &mut App),
    on_edit: impl 'static + Fn(&mut Window, &mut App),
    on_toggle_cordon: impl 'static + Fn(&mut Window, &mut App),
    on_drain: impl 'static + Fn(&mut Window, &mut App),
    on_delete: impl 'static + Fn(&mut Window, &mut App),
) -> Vec<ContextMenuEntry> {
    let (cordon_id, cordon_label, cordon_icon) = if node.is_cordoned {
        ("uncordon-node", "Uncordon Node", Icon::Play)
    } else {
        ("cordon-node", "Cordon Node", Icon::Pause)
    };
    vec![
        ContextMenuEntry::Item(
            ContextMenuItem::new("copy-name", "Copy Name")
                .icon(Icon::Copy)
                .on_select(on_copy_name),
        ),
        ContextMenuEntry::Item(
            ContextMenuItem::new("refresh", "Refresh")
                .icon(Icon::RefreshCw)
                .on_select(on_refresh),
        ),
        ContextMenuEntry::Separator,
        ContextMenuEntry::Item(
            ContextMenuItem::new("view-details", "View Details")
                .icon(Icon::Info)
                .on_select(on_view_details),
        ),
        ContextMenuEntry::Item(
            ContextMenuItem::new("view-yaml", "View YAML")
                .icon(Icon::FileCode)
                .on_select(on_view_yaml),
        ),
        ContextMenuEntry::Item(
            ContextMenuItem::new("edit", "Edit")
                .icon(Icon::Pencil)
                .on_select(on_edit),
        ),
        ContextMenuEntry::Separator,
        ContextMenuEntry::Item(
            ContextMenuItem::new(cordon_id, cordon_label)
                .icon(cordon_icon)
                .on_select(on_toggle_cordon),
        ),
        ContextMenuEntry::Item(
            ContextMenuItem::new("drain-node", "Drain Node...")
                .icon(Icon::ArrowDownToLine)
                .on_select(on_drain),
        ),
        ContextMenuEntry::Separator,
        ContextMenuEntry::Item(
            ContextMenuItem::new("delete-node", "Delete Node")
                .icon(Icon::Trash2)
                .danger(true)
                .on_select(on_delete),
        ),
    ]
}

pub fn cached_filtered_nodes(state: &NodesState) -> Rc<Vec<NodeInfo>> {
    let key = crate::state::RowCacheKey::from_table(state.data_revision, 0, &state.table, 0);
    state.row_cache.get_or_compute(key, || {
        filter_and_sort_nodes_with_filters(
            &state.nodes,
            &state.table.filters,
            state.table.sort.as_ref(),
        )
        .into_iter()
        .cloned()
        .collect()
    })
}

#[allow(clippy::too_many_arguments)]
pub fn render_nodes_view(
    state: &NodesState,
    theme: &OrbitTheme,
    on_sort: impl 'static + Fn(SharedString, &ClickEvent, &mut Window, &mut App),
    on_row_click: impl 'static + Fn(usize, SharedString, &ClickEvent, &mut Window, &mut App),
    on_row_quick_yaml: impl 'static + Fn(usize, SharedString, &ClickEvent, &mut Window, &mut App),
    on_row_context_menu: impl 'static
    + Fn(SharedString, &NodeInfo, &MouseDownEvent, &mut Window, &mut App),
    on_refresh: impl 'static + Fn(&mut Window, &mut App),
    enhancements: Option<DataTableEnhancementCallbacks>,
) -> AnyElement {
    let columns = node_columns();
    let filtered_rows = cached_filtered_nodes(state);
    let total_count = state.nodes.len();
    let visible_count = filtered_rows.len();
    let is_loading = state.status == NodesLoadStatus::Loading;
    let on_refresh_rc: super::ActionCallback = Rc::new(on_refresh);

    let count_label = if visible_count == total_count {
        format!("{total_count} nodes")
    } else {
        format!("{visible_count} of {total_count} nodes")
    };

    let header = render_resource_view_header(count_label, None, None, theme);

    let error_banner = state.error_message.as_ref().map(|message| {
        render_resource_error_banner(
            "nodes-retry-btn",
            format!("Failed to load nodes: {message}"),
            is_loading,
            theme,
            on_refresh_rc.clone(),
        )
    });

    let filter_groups = [TableFilterChipGroup {
        key: "status",
        default_value: "All",
        options: vec![
            TableFilterChipOption {
                value: "All",
                label: "All",
            },
            TableFilterChipOption {
                value: "Ready",
                label: "Ready",
            },
            TableFilterChipOption {
                value: "NotReady",
                label: "NotReady",
            },
            TableFilterChipOption {
                value: "Cordoned",
                label: "Cordoned",
            },
        ],
    }];

    let body = match nodes_presentation_mode(state) {
        NodesPresentationMode::ErrorCard => {
            let message = state
                .error_message
                .clone()
                .unwrap_or_else(|| "Unknown error".to_string());
            render_resource_error_state(
                "nodes-retry-btn",
                "Unable to Load Nodes",
                message,
                is_loading,
                theme,
                on_refresh_rc,
            )
        }
        NodesPresentationMode::Table => {
            let mut table_state = state.table.clone();
            table_state.loading = is_loading && state.nodes.is_empty();
            table_state.refreshing = is_loading && !state.nodes.is_empty();
            table_state.empty_message = SharedString::from(nodes_empty_message(state));

            let key_rows = filtered_rows.clone();
            let cell_rows = filtered_rows.clone();
            let ctx_rows = filtered_rows.clone();
            let has_table_filters = table_state.has_active_filters(&[("status", "All")]);
            let empty_action = crate::views::build_empty_state_action(
                has_table_filters,
                enhancements
                    .as_ref()
                    .map(|e| e.toolbar.on_clear_filters.clone()),
                on_refresh_rc,
            );
            let callbacks = DataTableCallbacks::new(
                move |idx| {
                    key_rows
                        .get(idx)
                        .map(|node| node.name.clone())
                        .unwrap_or_default()
                },
                move |idx, col, col_theme| {
                    cell_rows
                        .get(idx)
                        .map(|node| render_node_cell(idx, node, col, col_theme))
                        .unwrap_or_else(|| div().into_any_element())
                },
            )
            .on_sort(on_sort)
            .on_row_click(on_row_click)
            .on_row_quick_yaml(on_row_quick_yaml)
            .on_empty_action(empty_action)
            .on_row_context_menu(move |idx, row_key, event, window, cx| {
                if let Some(node) = ctx_rows.get(idx) {
                    on_row_context_menu(row_key, node, event, window, cx);
                }
            });

            render_enhanced_data_table(
                "nodes-table",
                "Filter nodes...",
                &filter_groups,
                &columns,
                visible_count,
                &table_state,
                theme,
                callbacks,
                enhancements,
            )
        }
    };

    let visible_error_banner = if nodes_presentation_mode(state) == NodesPresentationMode::Table {
        error_banner
    } else {
        None
    };

    render_resource_table_layout(header, None, visible_error_banner, body)
}

pub fn filter_events_for_node<'a>(
    events: &'a [orbit_core::kubernetes::models::EventInfo],
    node: &NodeInfo,
) -> Vec<&'a orbit_core::kubernetes::models::EventInfo> {
    events
        .iter()
        .filter(|ev| {
            (ev.object_kind == "Node" && ev.object_name == node.name)
                || ev.message.contains(&node.name)
        })
        .collect()
}

fn render_node_resource_bar(
    label: &'static str,
    pct: f64,
    used: &str,
    total: &str,
    theme: &OrbitTheme,
) -> AnyElement {
    let clamped = pct.clamp(0.0, 100.0) as f32;
    let bar_color = if clamped >= 85.0 {
        theme.semantic.danger.solid
    } else if clamped >= 70.0 {
        theme.semantic.warning.solid
    } else {
        theme.accent.accent
    };

    div()
        .w_full()
        .p_2p5()
        .rounded(theme.style.radius_control)
        .bg(theme.surface.bg_panel)
        .border_1()
        .border_color(theme.border.default)
        .flex()
        .flex_col()
        .gap_1p5()
        .child(
            div()
                .w_full()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    apply_text_step(div(), theme.typography.size_xs)
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.text.secondary)
                        .child(label),
                )
                .child(
                    apply_text_step(div(), theme.typography.size_xs)
                        .font(theme.typography.mono_font(FontWeight::MEDIUM))
                        .text_color(theme.text.primary)
                        .child(format!("{used} / {total} ({pct:.0}%)")),
                ),
        )
        .child(
            div()
                .w_full()
                .h(px(6.0))
                .rounded_full()
                .bg(theme.surface.control_bg)
                .overflow_hidden()
                .child(
                    div()
                        .h_full()
                        .w(gpui::relative(clamped / 100.0))
                        .bg(bar_color),
                ),
        )
        .into_any_element()
}

pub fn render_node_drawer_overview(node: &NodeInfo, theme: &OrbitTheme) -> AnyElement {
    let pods_pct = if node.pods_limit > 0 {
        (node.pods_count as f64 / node.pods_limit as f64) * 100.0
    } else {
        0.0
    };

    let utilization = div()
        .w_full()
        .flex()
        .flex_col()
        .gap_2()
        .child(render_node_resource_bar(
            "CPU",
            node.cpu_pct,
            &node.cpu_used,
            &node.cpu_total,
            theme,
        ))
        .child(render_node_resource_bar(
            "Memory",
            node.mem_pct,
            &node.mem_used,
            &node.mem_total,
            theme,
        ))
        .child(render_node_resource_bar(
            "Pods",
            pods_pct,
            &node.pods_count.to_string(),
            &node.pods_limit.to_string(),
            theme,
        ))
        .into_any_element();

    let mut summary_rows = vec![
        ("Name", node.name.clone(), true),
        ("Status", node.status.clone(), false),
        ("Role", node.role.clone(), false),
        ("Kubelet Version", node.version.clone(), true),
        (
            "Cordoned",
            if node.is_cordoned { "Yes" } else { "No" }.to_string(),
            false,
        ),
        ("Uptime", node.uptime.clone(), true),
        ("Images Cached", node.images_count.to_string(), true),
    ];
    if let Some(created) = node.created_at.as_ref().filter(|s| !s.is_empty()) {
        summary_rows.push(("Created", created.clone(), true));
    }

    let system_section = node.node_info.as_ref().map(|sys| {
        crate::views::render_drawer_section(
            "SYSTEM INFO",
            crate::views::render_drawer_key_values(
                vec![
                    ("OS Image", sys.os_image.clone(), false),
                    ("Kernel", sys.kernel_version.clone(), true),
                    ("Runtime", sys.container_runtime_version.clone(), true),
                    ("Architecture", sys.architecture.clone(), true),
                ],
                theme,
            ),
            theme,
        )
    });

    let addresses_section = if node.addresses.is_empty() {
        None
    } else {
        Some(crate::views::render_drawer_section(
            "ADDRESSES",
            crate::views::render_drawer_key_values(
                node.addresses
                    .iter()
                    .map(|addr| {
                        let label: &'static str = match addr.type_.as_str() {
                            "InternalIP" => "InternalIP",
                            "ExternalIP" => "ExternalIP",
                            "Hostname" => "Hostname",
                            _ => "Address",
                        };
                        (label, addr.address.clone(), true)
                    })
                    .collect(),
                theme,
            ),
            theme,
        ))
    };

    let conditions_section = if node.conditions.is_empty() {
        None
    } else {
        Some(crate::views::render_drawer_section(
            "CONDITIONS",
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap_2()
                .children(node.conditions.iter().map(|cond| {
                    div()
                        .w_full()
                        .p_2p5()
                        .rounded(theme.style.radius_control)
                        .bg(theme.surface.bg_panel)
                        .border_1()
                        .border_color(theme.border.default)
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    apply_text_step(div(), theme.typography.size_xs)
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.text.primary)
                                        .child(cond.type_.clone()),
                                )
                                .child(
                                    apply_text_step(div(), theme.typography.size_2xs)
                                        .text_color(theme.text.secondary)
                                        .child(cond.status.clone()),
                                ),
                        )
                        .when_some(cond.message.as_ref(), |el, msg| {
                            el.child(
                                apply_text_step(div(), theme.typography.size_2xs)
                                    .text_color(theme.text.muted)
                                    .child(msg.clone()),
                            )
                        })
                }))
                .into_any_element(),
            theme,
        ))
    };

    let taints_section = if node.taints.is_empty() {
        None
    } else {
        let mono = theme.typography.mono_font(FontWeight::NORMAL);
        Some(crate::views::render_drawer_section(
            "TAINTS",
            div()
                .flex()
                .flex_wrap()
                .gap_1p5()
                .children(node.taints.iter().map(|t| {
                    let val = t.value.as_deref().unwrap_or("");
                    let label = if val.is_empty() {
                        format!("{}:{}", t.key, t.effect)
                    } else {
                        format!("{}={}:{}", t.key, val, t.effect)
                    };
                    apply_text_step(div(), theme.typography.size_2xs)
                        .px_2()
                        .py_0p5()
                        .rounded(theme.style.radius_control)
                        .bg(theme.surface.control_bg)
                        .border_1()
                        .border_color(theme.border.default)
                        .font(mono.clone())
                        .text_color(theme.text.primary)
                        .child(label)
                }))
                .into_any_element(),
            theme,
        ))
    };

    div()
        .id("node-drawer-overview")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .p_4()
        .flex()
        .flex_col()
        .gap_4()
        .child(crate::views::render_drawer_section(
            "RESOURCE UTILIZATION",
            utilization,
            theme,
        ))
        .child(crate::views::render_drawer_section(
            "SUMMARY",
            crate::views::render_drawer_key_values(summary_rows, theme),
            theme,
        ))
        .when_some(addresses_section, |el, sec| el.child(sec))
        .when_some(system_section, |el, sec| el.child(sec))
        .when_some(conditions_section, |el, sec| el.child(sec))
        .when_some(taints_section, |el, sec| el.child(sec))
        .child(crate::views::render_drawer_kv_badges(
            "LABELS",
            &node.labels_map,
            "No labels",
            theme,
        ))
        .child(crate::views::render_drawer_kv_badges(
            "ANNOTATIONS",
            &node.annotations,
            "No annotations",
            theme,
        ))
        .into_any_element()
}

pub fn render_node_drawer_events(
    events: &[orbit_core::kubernetes::models::EventInfo],
    status: crate::components::DrawerEventsLoadStatus,
    error: Option<&str>,
    on_refresh: Option<crate::views::DrawerVoidCallback>,
    node: &NodeInfo,
    theme: &OrbitTheme,
) -> AnyElement {
    let matched = filter_events_for_node(events, node);
    crate::views::render_drawer_events_list(
        &matched,
        status,
        error,
        "No events found for this node.",
        on_refresh,
        theme,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::components::data_table::{ColumnAlign, SortDirection};

    #[allow(clippy::too_many_arguments)]
    fn make_node(
        name: &str,
        status: &str,
        role: &str,
        version: &str,
        is_cordoned: bool,
        cpu_pct: f64,
        cpu_used: &str,
        cpu_total: &str,
        mem_pct: f64,
        mem_used: &str,
        mem_total: &str,
        pods_count: i32,
        pods_limit: i32,
        uptime: &str,
    ) -> NodeInfo {
        NodeInfo {
            name: name.to_string(),
            status: status.to_string(),
            role: role.to_string(),
            version: version.to_string(),
            cpu_pct,
            cpu_used: cpu_used.to_string(),
            cpu_total: cpu_total.to_string(),
            mem_pct,
            mem_used: mem_used.to_string(),
            mem_total: mem_total.to_string(),
            pods_count,
            pods_limit,
            uptime: uptime.to_string(),
            created_at: None,
            labels: Vec::new(),
            labels_map: Default::default(),
            annotations: Default::default(),
            is_cordoned,
            node_info: None,
            addresses: Vec::new(),
            conditions: Vec::new(),
            taints: Vec::new(),
            capacity: None,
            allocatable: None,
            images_count: 0,
        }
    }

    #[test]
    fn test_node_columns_cover_required_fields_and_numeric_alignment() {
        let cols = node_columns();
        let ids: Vec<&str> = cols.iter().map(|c| c.id.as_ref()).collect();
        assert_eq!(
            ids,
            vec![
                "name", "status", "role", "version", "cpu", "memory", "pods", "age"
            ]
        );

        for numeric_id in ["cpu", "memory", "pods", "age"] {
            let col = cols
                .iter()
                .find(|c| c.id.as_ref() == numeric_id)
                .expect("numeric column");
            assert_eq!(col.align, ColumnAlign::Right, "{numeric_id} right aligned");
            assert!(col.monospace, "{numeric_id} monospace");
        }
    }

    #[test]
    fn test_sort_nodes_handles_status_role_cpu_memory_pods_and_age() {
        let cp = make_node(
            "node-a",
            "Ready",
            "control-plane",
            "v1.30.2",
            false,
            15.0,
            "1.2",
            "8",
            40.0,
            "12.8",
            "32",
            18,
            110,
            "5d",
        );
        let worker_cordoned = make_node(
            "node-b", "Ready", "worker", "v1.29.8", true, 72.5, "5.8", "8", 80.0, "25.6", "32", 45,
            110, "45s",
        );
        let worker_not_ready = make_node(
            "node-c", "NotReady", "worker", "v1.31.0", false, 5.0, "0.4", "8", 10.0, "3.2", "32",
            2, 110, "Unknown",
        );
        let nodes = vec![
            worker_cordoned.clone(),
            worker_not_ready.clone(),
            cp.clone(),
        ];

        let by_cpu_desc = sort_nodes(
            &nodes,
            Some(&SortState {
                column_id: "cpu".to_string(),
                direction: SortDirection::Desc,
            }),
        );
        assert_eq!(
            by_cpu_desc
                .iter()
                .map(|n| n.name.as_str())
                .collect::<Vec<_>>(),
            vec!["node-b", "node-a", "node-c"]
        );

        let by_mem_asc = sort_nodes(
            &nodes,
            Some(&SortState {
                column_id: "memory".to_string(),
                direction: SortDirection::Asc,
            }),
        );
        assert_eq!(
            by_mem_asc
                .iter()
                .map(|n| n.name.as_str())
                .collect::<Vec<_>>(),
            vec!["node-c", "node-a", "node-b"]
        );

        let by_pods_desc = sort_nodes(
            &nodes,
            Some(&SortState {
                column_id: "pods".to_string(),
                direction: SortDirection::Desc,
            }),
        );
        assert_eq!(
            by_pods_desc
                .iter()
                .map(|n| n.name.as_str())
                .collect::<Vec<_>>(),
            vec!["node-b", "node-a", "node-c"]
        );

        let by_age_asc = sort_nodes(
            &nodes,
            Some(&SortState {
                column_id: "age".to_string(),
                direction: SortDirection::Asc,
            }),
        );
        assert_eq!(
            by_age_asc
                .iter()
                .map(|n| n.name.as_str())
                .collect::<Vec<_>>(),
            vec!["node-b", "node-a", "node-c"]
        );

        let by_status_asc = sort_nodes(
            &nodes,
            Some(&SortState {
                column_id: "status".to_string(),
                direction: SortDirection::Asc,
            }),
        );
        assert_eq!(
            by_status_asc
                .iter()
                .map(|n| n.name.as_str())
                .collect::<Vec<_>>(),
            vec!["node-c", "node-a", "node-b"]
        );

        let by_role_asc = sort_nodes(
            &nodes,
            Some(&SortState {
                column_id: "role".to_string(),
                direction: SortDirection::Asc,
            }),
        );
        assert_eq!(
            by_role_asc
                .iter()
                .map(|n| n.name.as_str())
                .collect::<Vec<_>>(),
            vec!["node-a", "node-b", "node-c"]
        );
    }

    #[test]
    fn test_nodes_view_empty_and_error_presentation_modes() {
        let mut state = NodesState::default();
        assert_eq!(
            nodes_empty_message(&state),
            "No nodes found in this cluster."
        );
        assert_eq!(
            nodes_presentation_mode(&state),
            NodesPresentationMode::Table
        );

        state.status = NodesLoadStatus::Error;
        state.error_message = Some("forbidden".to_string());
        assert_eq!(
            nodes_presentation_mode(&state),
            NodesPresentationMode::ErrorCard
        );

        state.nodes.push(make_node(
            "node-1", "Ready", "worker", "v1.30.2", false, 10.0, "1", "8", 20.0, "4", "16", 5, 110,
            "2d",
        ));
        assert_eq!(
            nodes_presentation_mode(&state),
            NodesPresentationMode::Table
        );
        assert_eq!(
            nodes_empty_message(&state),
            "No nodes match the active filters."
        );
    }

    #[test]
    fn test_filter_events_for_node_matches_object_name_or_message() {
        let node = make_node(
            "node-1", "Ready", "worker", "v1.30.2", false, 10.0, "1", "8", 20.0, "4", "16", 5, 110,
            "2d",
        );
        let events = vec![
            orbit_core::kubernetes::models::EventInfo {
                uid: "1".to_string(),
                name: String::new(),
                time: "1m".to_string(),
                r#type: "Normal".to_string(),
                reason: "NodeReady".to_string(),
                object_name: "node-1".to_string(),
                object_kind: "Node".to_string(),
                message: "Node node-1 status is now: NodeReady".to_string(),
                namespace: String::new(),
                source: "kubelet".to_string(),
                first_seen: String::new(),
                last_seen: String::new(),
                count: 1,
                labels: Default::default(),
                annotations: Default::default(),
            },
            orbit_core::kubernetes::models::EventInfo {
                uid: "2".to_string(),
                name: String::new(),
                time: "1m".to_string(),
                r#type: "Normal".to_string(),
                reason: "Scheduled".to_string(),
                object_name: "web-1".to_string(),
                object_kind: "Pod".to_string(),
                message: "Successfully assigned default/web-1 to node-1".to_string(),
                namespace: "default".to_string(),
                source: "scheduler".to_string(),
                first_seen: String::new(),
                last_seen: String::new(),
                count: 1,
                labels: Default::default(),
                annotations: Default::default(),
            },
            orbit_core::kubernetes::models::EventInfo {
                uid: "3".to_string(),
                name: String::new(),
                time: "1m".to_string(),
                r#type: "Normal".to_string(),
                reason: "Scheduled".to_string(),
                object_name: "web-2".to_string(),
                object_kind: "Pod".to_string(),
                message: "Successfully assigned default/web-2 to node-2".to_string(),
                namespace: "default".to_string(),
                source: "scheduler".to_string(),
                first_seen: String::new(),
                last_seen: String::new(),
                count: 1,
                labels: Default::default(),
                annotations: Default::default(),
            },
        ];

        let filtered = filter_events_for_node(&events, &node);
        assert_eq!(filtered.len(), 2);
        assert_eq!(filtered[0].uid, "1");
        assert_eq!(filtered[1].uid, "2");
    }

    #[test]
    fn test_build_node_context_menu_entries_enables_delete() {
        let node = make_node(
            "worker-1", "Ready", "worker", "v1.30.0", false, 10.0, "1", "8", 20.0, "4", "16", 5,
            110, "5d",
        );
        let entries = build_node_context_menu_entries(
            &node,
            |_, _| {},
            |_, _| {},
            |_, _| {},
            |_, _| {},
            |_, _| {},
            |_, _| {},
            |_, _| {},
            |_, _| {},
        );
        let delete_item = entries
            .iter()
            .find_map(|e| match e {
                ContextMenuEntry::Item(item) if item.id.as_ref() == "delete-node" => Some(item),
                _ => None,
            })
            .expect("delete-node item");
        assert!(delete_item.danger);
        assert!(!delete_item.disabled);
        assert!(delete_item.on_select.is_some());
    }

    #[test]
    fn test_node_context_menu_shows_cordon_or_uncordon_and_drain() {
        let uncordoned = make_node(
            "worker-1", "Ready", "worker", "v1.30.0", false, 10.0, "1", "8", 20.0, "4", "16", 5,
            110, "5d",
        );
        let entries = build_node_context_menu_entries(
            &uncordoned,
            |_, _| {},
            |_, _| {},
            |_, _| {},
            |_, _| {},
            |_, _| {},
            |_, _| {},
            |_, _| {},
            |_, _| {},
        );
        assert!(entries.iter().any(|e| matches!(
            e,
            ContextMenuEntry::Item(item) if item.id.as_ref() == "cordon-node" && item.label.as_ref() == "Cordon Node"
        )));
        assert!(entries.iter().any(|e| matches!(
            e,
            ContextMenuEntry::Item(item) if item.id.as_ref() == "drain-node" && item.label.as_ref() == "Drain Node..."
        )));

        let cordoned = make_node(
            "worker-2", "Ready", "worker", "v1.30.0", true, 10.0, "1", "8", 20.0, "4", "16", 5,
            110, "5d",
        );
        let cordoned_entries = build_node_context_menu_entries(
            &cordoned,
            |_, _| {},
            |_, _| {},
            |_, _| {},
            |_, _| {},
            |_, _| {},
            |_, _| {},
            |_, _| {},
            |_, _| {},
        );
        assert!(cordoned_entries.iter().any(|e| matches!(
            e,
            ContextMenuEntry::Item(item) if item.id.as_ref() == "uncordon-node" && item.label.as_ref() == "Uncordon Node"
        )));
        assert!(cordoned_entries.iter().any(|e| matches!(
            e,
            ContextMenuEntry::Item(item) if item.id.as_ref() == "drain-node" && item.label.as_ref() == "Drain Node..."
        )));
    }

    #[test]
    fn test_node_columns_locks_name() {
        let cols = node_columns();
        let name_col = cols
            .iter()
            .find(|c| c.id.as_ref() == "name")
            .expect("name column");
        assert!(name_col.locked);
    }

    #[test]
    fn test_filter_and_sort_nodes_with_filters_search_status_and_cordoned() {
        let nodes = vec![
            make_node(
                "control-plane-1",
                "Ready",
                "control-plane",
                "v1.31.2",
                false,
                12.0,
                "1",
                "8",
                25.0,
                "4",
                "16",
                10,
                110,
                "10d",
            ),
            make_node(
                "worker-1", "Ready", "worker", "v1.30.0", true, 30.0, "2", "8", 40.0, "6", "16",
                20, 110, "5d",
            ),
            make_node(
                "worker-2", "NotReady", "worker", "v1.30.0", false, 5.0, "0.5", "8", 15.0, "2",
                "16", 2, 110, "2d",
            ),
        ];

        let mut filters = TableFilterState {
            search_query: "V1.31".to_string(),
            ..Default::default()
        };
        let by_version = filter_and_sort_nodes_with_filters(&nodes, &filters, None);
        assert_eq!(by_version.len(), 1);
        assert_eq!(by_version[0].name, "control-plane-1");

        filters.search_query = "cordoned".to_string();
        let by_cordoned_search = filter_and_sort_nodes_with_filters(&nodes, &filters, None);
        assert_eq!(by_cordoned_search.len(), 1);
        assert_eq!(by_cordoned_search[0].name, "worker-1");

        filters.search_query.clear();
        filters
            .extra_filters
            .insert("status".to_string(), "Cordoned".to_string());
        let by_cordoned_chip = filter_and_sort_nodes_with_filters(&nodes, &filters, None);
        assert_eq!(by_cordoned_chip.len(), 1);
        assert_eq!(by_cordoned_chip[0].name, "worker-1");

        filters
            .extra_filters
            .insert("status".to_string(), "NotReady".to_string());
        let by_not_ready = filter_and_sort_nodes_with_filters(&nodes, &filters, None);
        assert_eq!(by_not_ready.len(), 1);
        assert_eq!(by_not_ready[0].name, "worker-2");

        filters
            .extra_filters
            .insert("status".to_string(), "All".to_string());
        let all = filter_and_sort_nodes_with_filters(&nodes, &filters, None);
        assert_eq!(all.len(), 3);
    }
}
