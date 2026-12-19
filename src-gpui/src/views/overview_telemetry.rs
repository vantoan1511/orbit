use std::rc::Rc;

use gpui::component::progress::{Progress, ProgressCircle};
use gpui::component::{Sizable as _, Size};
use gpui::{AnyElement, App, FontWeight, Rgba, SharedString, Window, div, prelude::*, px};
use orbit_core::kubernetes::models::EventInfo;
use orbit_core::kubernetes::overview::{
    ClusterTelemetry, ConsumerEntry, ResourceUtilization, TelemetrySource,
};

use crate::components::{
    ResourceDrawerTabId, ResourceDrawerTarget, SemanticStatus, StatusBadgeVariant,
    render_status_badge, resource_drawer_target_for_event,
};
use crate::navigation::WorkspaceView;
use crate::state::{
    ClusterOverviewState, OverviewLoadStatus, TopConsumerMetric, TopConsumerScope,
};
use crate::theme::{OrbitTheme, apply_text_step};
use crate::views::overview::NavigateCallback;

pub type OpenDrawerCallback =
    Rc<dyn Fn(ResourceDrawerTarget, ResourceDrawerTabId, &mut Window, &mut App)>;
pub type SetMetricCallback = Rc<dyn Fn(TopConsumerMetric, &mut Window, &mut App)>;
pub type SetScopeCallback = Rc<dyn Fn(TopConsumerScope, &mut Window, &mut App)>;

pub fn utilization_status_color(percent: f64, theme: &OrbitTheme) -> Rgba {
    if percent >= 90.0 {
        theme.semantic.danger.solid
    } else if percent >= 70.0 {
        theme.semantic.warning.solid
    } else {
        theme.semantic.success.solid
    }
}

pub fn select_top_consumers(
    telemetry: &ClusterTelemetry,
    metric: TopConsumerMetric,
    scope: TopConsumerScope,
) -> &[ConsumerEntry] {
    match (metric, scope) {
        (TopConsumerMetric::Cpu, TopConsumerScope::Pods) => &telemetry.top_pods_cpu,
        (TopConsumerMetric::Memory, TopConsumerScope::Pods) => &telemetry.top_pods_memory,
        (TopConsumerMetric::Cpu, TopConsumerScope::Nodes) => &telemetry.top_nodes_cpu,
        (TopConsumerMetric::Memory, TopConsumerScope::Nodes) => &telemetry.top_nodes_memory,
    }
}

pub fn render_utilization_row(overview: &ClusterOverviewState, theme: &OrbitTheme) -> AnyElement {
    let telemetry = overview.telemetry.as_ref();
    let loading = telemetry.is_none() && overview.telemetry_status == OverviewLoadStatus::Loading;
    let source_label = match telemetry.map(|t| t.source) {
        Some(TelemetrySource::LiveMetrics) => "Live • Metrics Server",
        Some(TelemetrySource::PodRequests) => "Requests • Metrics Server unavailable",
        Some(TelemetrySource::Unavailable) => "Telemetry unavailable",
        None if loading => "Loading telemetry...",
        None => "Telemetry unavailable",
    };

    let cpu = telemetry.map(|t| &t.cpu);
    let memory = telemetry.map(|t| &t.memory);
    let err_msg = overview
        .telemetry_error
        .as_deref()
        .or_else(|| telemetry.and_then(|t| t.error.as_deref()));

    let row = div()
        .flex()
        .flex_wrap()
        .gap_3()
        .child(render_utilization_card(
            "overview-cpu-utilization",
            "CPU Utilization",
            cpu,
            source_label,
            loading,
            theme,
        ))
        .child(render_utilization_card(
            "overview-memory-utilization",
            "Memory Utilization",
            memory,
            source_label,
            loading,
            theme,
        ));

    if let Some(err) = err_msg {
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(row)
            .child(
                apply_text_step(div(), theme.typography.size_xs)
                    .px_3()
                    .py_1p5()
                    .rounded(theme.style.radius_control)
                    .bg(theme.semantic.warning.soft)
                    .text_color(theme.semantic.warning.solid)
                    .truncate()
                    .child(format!("Telemetry warning: {err}")),
            )
            .into_any_element()
    } else {
        row.into_any_element()
    }
}

fn render_utilization_card(
    id: &'static str,
    title: &'static str,
    util: Option<&ResourceUtilization>,
    source_label: &'static str,
    loading: bool,
    theme: &OrbitTheme,
) -> AnyElement {
    let percent = util.map(|u| u.percent).unwrap_or(0.0);
    let color = utilization_status_color(percent, theme);
    let pct_label = if util.is_some() {
        format!("{:.0}%", percent)
    } else {
        "—".to_string()
    };
    let ratio_label = match util {
        Some(u) if u.allocatable > 0.0 => {
            format!("{} / {}", u.formatted_used, u.formatted_allocatable)
        }
        Some(u) => format!("{} / —", u.formatted_used),
        None => "—".to_string(),
    };

    theme
        .style_card(div().id(id))
        .flex_1()
        .min_w(px(300.0))
        .p_4()
        .flex()
        .items_center()
        .gap_4()
        .child(
            div()
                .relative()
                .w(px(64.0))
                .h(px(64.0))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    ProgressCircle::new(SharedString::from(format!("{id}-circle")))
                        .with_size(Size::Size(px(64.0)))
                        .color(color)
                        .loading(loading)
                        .value(percent as f32),
                )
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            apply_text_step(div(), theme.typography.size_sm)
                                .font(theme.typography.tabular_ui_font(FontWeight::SEMIBOLD))
                                .text_color(theme.text.primary)
                                .child(pct_label),
                        ),
                ),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_1p5()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(
                            apply_text_step(div(), theme.typography.size_sm)
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text.primary)
                                .child(title),
                        )
                        .child(
                            apply_text_step(div(), theme.typography.size_xs)
                                .font(theme.typography.tabular_ui_font(FontWeight::MEDIUM))
                                .text_color(theme.text.secondary)
                                .child(ratio_label),
                        ),
                )
                .child(
                    Progress::new(SharedString::from(format!("{id}-bar")))
                        .with_size(Size::Small)
                        .color(color)
                        .loading(loading)
                        .value(percent as f32),
                )
                .child(
                    apply_text_step(div(), theme.typography.size_xs)
                        .text_color(theme.text.muted)
                        .child(source_label),
                ),
        )
        .into_any_element()
}

pub fn render_operational_row(
    overview: &ClusterOverviewState,
    theme: &OrbitTheme,
    on_navigate: NavigateCallback,
    on_open_drawer: OpenDrawerCallback,
    on_set_metric: SetMetricCallback,
    on_set_scope: SetScopeCallback,
) -> AnyElement {
    div()
        .flex()
        .flex_wrap()
        .gap_3()
        .child(render_top_consumers_card(
            overview,
            theme,
            Rc::clone(&on_open_drawer),
            on_set_metric,
            on_set_scope,
        ))
        .child(render_warning_events_card(
            overview,
            theme,
            on_navigate,
            on_open_drawer,
        ))
        .into_any_element()
}

fn render_toggle_pill(
    id: &'static str,
    label: &'static str,
    active: bool,
    theme: &OrbitTheme,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    let (bg, text_color) = if active {
        (theme.accent.soft, theme.accent.accent)
    } else {
        (theme.surface.bg_panel, theme.text.secondary)
    };
    let hover_bg = theme.surface.bg_hover;

    div()
        .id(id)
        .px_2()
        .py_0p5()
        .rounded(theme.style.radius_control)
        .bg(bg)
        .border_1()
        .border_color(if active {
            theme.accent.accent
        } else {
            theme.border.subtle
        })
        .cursor_pointer()
        .hover(move |s| s.bg(hover_bg))
        .on_click(move |_, window, cx| on_click(window, cx))
        .child(
            apply_text_step(div(), theme.typography.size_xs)
                .font_weight(FontWeight::MEDIUM)
                .text_color(text_color)
                .child(label),
        )
        .into_any_element()
}

fn render_top_consumers_card(
    overview: &ClusterOverviewState,
    theme: &OrbitTheme,
    on_open_drawer: OpenDrawerCallback,
    on_set_metric: SetMetricCallback,
    on_set_scope: SetScopeCallback,
) -> AnyElement {
    let metric = overview.telemetry_metric;
    let scope = overview.telemetry_scope;
    let set_cpu = Rc::clone(&on_set_metric);
    let set_mem = Rc::clone(&on_set_metric);
    let set_pods = Rc::clone(&on_set_scope);
    let set_nodes = Rc::clone(&on_set_scope);

    let header = div()
        .flex()
        .items_center()
        .justify_between()
        .gap_2()
        .flex_wrap()
        .child(
            apply_text_step(div(), theme.typography.size_sm)
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text.primary)
                .child("Top Consumers"),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(render_toggle_pill(
                            "overview-consumers-metric-cpu",
                            "CPU",
                            metric == TopConsumerMetric::Cpu,
                            theme,
                            move |window, cx| set_cpu(TopConsumerMetric::Cpu, window, cx),
                        ))
                        .child(render_toggle_pill(
                            "overview-consumers-metric-mem",
                            "Memory",
                            metric == TopConsumerMetric::Memory,
                            theme,
                            move |window, cx| set_mem(TopConsumerMetric::Memory, window, cx),
                        )),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(render_toggle_pill(
                            "overview-consumers-scope-pods",
                            "Pods",
                            scope == TopConsumerScope::Pods,
                            theme,
                            move |window, cx| set_pods(TopConsumerScope::Pods, window, cx),
                        ))
                        .child(render_toggle_pill(
                            "overview-consumers-scope-nodes",
                            "Nodes",
                            scope == TopConsumerScope::Nodes,
                            theme,
                            move |window, cx| set_nodes(TopConsumerScope::Nodes, window, cx),
                        )),
                ),
        );

    let mut card = theme
        .style_card(div().id("overview-top-consumers"))
        .flex_1()
        .min_w(px(340.0))
        .p_4()
        .flex()
        .flex_col()
        .gap_3()
        .child(header);

    let Some(telemetry) = overview.telemetry.as_ref() else {
        let msg = if overview.telemetry_status == OverviewLoadStatus::Loading {
            "Loading top consumers..."
        } else {
            "Install metrics-server to view live pod/node consumption"
        };
        return card
            .child(
                apply_text_step(div(), theme.typography.size_xs)
                    .text_color(theme.text.muted)
                    .child(msg),
            )
            .into_any_element();
    };

    if telemetry.source != TelemetrySource::LiveMetrics {
        return card
            .child(
                apply_text_step(div(), theme.typography.size_xs)
                    .text_color(theme.text.muted)
                    .child("Install metrics-server to view live pod/node consumption"),
            )
            .into_any_element();
    }

    let entries = select_top_consumers(telemetry, metric, scope);
    if entries.is_empty() {
        return card
            .child(
                apply_text_step(div(), theme.typography.size_xs)
                    .text_color(theme.text.muted)
                    .child("No consumption data available"),
            )
            .into_any_element();
    }

    let max_raw = entries
        .iter()
        .map(|e| e.value_raw)
        .max()
        .unwrap_or(1)
        .max(1) as f32;
    let hover_bg = theme.surface.bg_hover;
    let bar_color = match metric {
        TopConsumerMetric::Cpu => theme.accent.accent,
        TopConsumerMetric::Memory => theme.semantic.info.solid,
    };

    let mut list = div().flex().flex_col().gap_2();
    for (idx, entry) in entries.iter().enumerate() {
        let open_cb = Rc::clone(&on_open_drawer);
        let target = match scope {
            TopConsumerScope::Pods => entry.namespace.clone().map(|ns| ResourceDrawerTarget::Pod {
                name: entry.name.clone(),
                namespace: ns,
            }),
            TopConsumerScope::Nodes => Some(ResourceDrawerTarget::Node {
                name: entry.name.clone(),
            }),
        };
        let bar_pct = (entry.value_raw as f32 / max_raw) * 100.0;
        let subtitle = match scope {
            TopConsumerScope::Pods => entry.namespace.clone().unwrap_or_default(),
            TopConsumerScope::Nodes => format!("{}% of allocatable", entry.share_pct),
        };

        let mut row = div()
            .id(SharedString::from(format!("overview-consumer-row-{idx}")))
            .px_2()
            .py_1p5()
            .rounded(theme.style.radius_control)
            .hover(move |s| s.bg(hover_bg))
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                apply_text_step(div(), theme.typography.size_xs)
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(theme.text.primary)
                                    .truncate()
                                    .child(entry.name.clone()),
                            )
                            .when(!subtitle.is_empty(), |el| {
                                el.child(
                                    apply_text_step(div(), theme.typography.size_xs)
                                        .text_color(theme.text.muted)
                                        .truncate()
                                        .child(subtitle),
                                )
                            }),
                    )
                    .child(
                        apply_text_step(div(), theme.typography.size_xs)
                            .font(theme.typography.tabular_ui_font(FontWeight::MEDIUM))
                            .text_color(theme.text.secondary)
                            .flex_shrink_0()
                            .child(entry.formatted_value.clone()),
                    ),
            )
            .child(
                Progress::new(SharedString::from(format!("overview-consumer-bar-{idx}")))
                    .with_size(Size::XSmall)
                    .color(bar_color)
                    .value(bar_pct),
            );

        if let Some(drawer_target) = target {
            row = row.cursor_pointer().on_click(move |_, window, cx| {
                open_cb(
                    drawer_target.clone(),
                    ResourceDrawerTabId::Overview,
                    window,
                    cx,
                );
            });
        }

        list = list.child(row);
    }

    card = card.child(list);
    card.into_any_element()
}

fn render_warning_events_card(
    overview: &ClusterOverviewState,
    theme: &OrbitTheme,
    on_navigate: NavigateCallback,
    on_open_drawer: OpenDrawerCallback,
) -> AnyElement {
    let nav_all = Rc::clone(&on_navigate);
    let hover_bg = theme.surface.bg_hover;

    let header = div()
        .flex()
        .items_center()
        .justify_between()
        .gap_2()
        .child(
            apply_text_step(div(), theme.typography.size_sm)
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text.primary)
                .child("Warning Events"),
        )
        .child(
            div()
                .id("overview-warning-events-view-all")
                .px_2()
                .py_0p5()
                .rounded(theme.style.radius_control)
                .border_1()
                .border_color(theme.border.subtle)
                .cursor_pointer()
                .hover(move |s| s.bg(hover_bg))
                .on_click(move |_, window, cx| nav_all(WorkspaceView::Events, window, cx))
                .child(
                    apply_text_step(div(), theme.typography.size_xs)
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.text.secondary)
                        .child("View All"),
                ),
        );

    let mut card = theme
        .style_card(div().id("overview-warning-events"))
        .flex_1()
        .min_w(px(340.0))
        .p_4()
        .flex()
        .flex_col()
        .gap_3()
        .child(header);

    let warnings: &[EventInfo] = overview
        .telemetry
        .as_ref()
        .map(|t| t.warning_events.as_slice())
        .unwrap_or(&[]);

    if warnings.is_empty() {
        let msg = if overview.telemetry.is_none()
            && overview.telemetry_status == OverviewLoadStatus::Loading
        {
            "Loading warning events..."
        } else {
            "No active warning events in the cluster"
        };
        return card
            .child(
                apply_text_step(div(), theme.typography.size_xs)
                    .text_color(theme.text.muted)
                    .child(msg),
            )
            .into_any_element();
    }

    let mut list = div().flex().flex_col().gap_1p5();
    for (idx, event) in warnings.iter().enumerate() {
        let open_cb = Rc::clone(&on_open_drawer);
        let nav_cb = Rc::clone(&on_navigate);
        let target = resource_drawer_target_for_event(event);
        let object_label = if event.object_name.is_empty() {
            event.object_kind.clone()
        } else {
            format!("{}/{}", event.object_kind, event.object_name)
        };

        let row = div()
            .id(SharedString::from(format!("overview-warning-row-{idx}")))
            .px_2()
            .py_1p5()
            .rounded(theme.style.radius_control)
            .cursor_pointer()
            .hover(move |s| s.bg(hover_bg))
            .on_click(move |_, window, cx| {
                if let Some(ref drawer_target) = target {
                    open_cb(
                        drawer_target.clone(),
                        ResourceDrawerTabId::Overview,
                        window,
                        cx,
                    );
                } else {
                    nav_cb(WorkspaceView::Events, window, cx);
                }
            })
            .flex()
            .flex_col()
            .gap_0p5()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(render_status_badge(
                                event.reason.clone(),
                                SemanticStatus::Warning,
                                StatusBadgeVariant::Pill,
                                theme,
                            ))
                            .child(
                                apply_text_step(div(), theme.typography.size_xs)
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(theme.text.primary)
                                    .truncate()
                                    .child(object_label),
                            ),
                    )
                    .child(
                        apply_text_step(div(), theme.typography.size_xs)
                            .text_color(theme.text.muted)
                            .flex_shrink_0()
                            .child(event.time.clone()),
                    ),
            )
            .child(
                apply_text_step(div(), theme.typography.size_xs)
                    .text_color(theme.text.secondary)
                    .truncate()
                    .child(event.message.clone()),
            );

        list = list.child(row);
    }

    card = card.child(list);
    card.into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{AccentColor, SemanticColorsPreference, ThemeMode, UiStyle};
    use gpui::WindowAppearance;
    use orbit_core::kubernetes::overview::ConsumerEntry;

    fn test_theme() -> OrbitTheme {
        OrbitTheme::resolve(
            ThemeMode::Dark,
            UiStyle::Flat,
            AccentColor::Blue,
            SemanticColorsPreference::default(),
            WindowAppearance::Dark,
        )
    }

    #[test]
    fn test_utilization_status_color_thresholds() {
        let theme = test_theme();
        assert_eq!(
            utilization_status_color(0.0, &theme),
            theme.semantic.success.solid
        );
        assert_eq!(
            utilization_status_color(69.9, &theme),
            theme.semantic.success.solid
        );
        assert_eq!(
            utilization_status_color(70.0, &theme),
            theme.semantic.warning.solid
        );
        assert_eq!(
            utilization_status_color(89.9, &theme),
            theme.semantic.warning.solid
        );
        assert_eq!(
            utilization_status_color(90.0, &theme),
            theme.semantic.danger.solid
        );
        assert_eq!(
            utilization_status_color(100.0, &theme),
            theme.semantic.danger.solid
        );
    }

    #[test]
    fn test_top_consumer_selection_returns_matching_slice() {
        let entry = |name: &str| ConsumerEntry {
            name: name.to_string(),
            namespace: None,
            value_raw: 1,
            formatted_value: "1".to_string(),
            share_pct: 1,
        };
        let telemetry = ClusterTelemetry {
            source: TelemetrySource::LiveMetrics,
            top_pods_cpu: vec![entry("pod-cpu")],
            top_pods_memory: vec![entry("pod-mem")],
            top_nodes_cpu: vec![entry("node-cpu")],
            top_nodes_memory: vec![entry("node-mem")],
            ..Default::default()
        };

        assert_eq!(
            select_top_consumers(&telemetry, TopConsumerMetric::Cpu, TopConsumerScope::Pods)[0]
                .name,
            "pod-cpu"
        );
        assert_eq!(
            select_top_consumers(
                &telemetry,
                TopConsumerMetric::Memory,
                TopConsumerScope::Pods
            )[0]
            .name,
            "pod-mem"
        );
        assert_eq!(
            select_top_consumers(&telemetry, TopConsumerMetric::Cpu, TopConsumerScope::Nodes)[0]
                .name,
            "node-cpu"
        );
        assert_eq!(
            select_top_consumers(
                &telemetry,
                TopConsumerMetric::Memory,
                TopConsumerScope::Nodes
            )[0]
            .name,
            "node-mem"
        );
    }
}
