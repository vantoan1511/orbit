pub mod admission_webhooks;
pub mod configmaps;
pub mod crds;
pub mod cronjobs;
pub mod custom_resources;
pub mod daemonsets;
pub mod deployments;
pub mod edit;
pub mod edit_admission_webhook;
pub mod edit_hpa;
pub mod edit_network;
pub mod edit_network_policy;
pub mod edit_node;
pub mod edit_quota;
pub mod edit_workloads;
pub mod events;
pub mod helm_releases;
pub mod hpas;
pub mod ingresses;
pub mod jobs;
pub mod logs;
pub mod migration_welcome;
pub mod namespaces;
pub mod network_policies;
pub mod nodes;
pub mod offline;
pub mod overview;
pub mod overview_telemetry;
pub mod persistent_volume_claims;
pub mod persistent_volumes;
pub mod pod_security;
pub mod pods;
pub mod port_forward;
pub mod rbac;
pub mod replicasets;
pub mod resource_quotas;
pub mod secrets;
pub mod security_overview;
pub mod services;
pub mod settings;
pub mod statefulsets;
pub mod storage_classes;
pub mod storage_overview;
pub mod welcome;
pub mod whats_new;
pub mod workloads_overview;

use std::collections::BTreeMap;
use std::rc::Rc;

use gpui::component::{
    Disableable as _, IconName, Sizable as _,
    alert::Alert,
    button::{Button, ButtonVariants as _},
    description_list::{DescriptionItem, DescriptionList},
    empty::{
        Empty, EmptyContent, EmptyDescription, EmptyHeader, EmptyMedia, EmptyMediaVariant,
        EmptyTitle,
    },
    spinner::Spinner,
    tag::Tag,
};
use gpui::{
    AnyElement, App, ClickEvent, ElementId, FontWeight, Rgba, SharedString, Window, div,
    prelude::*, px,
};
use lucide_icons::Icon;
use orbit_core::kubernetes::models::{ContainerImageInfo, EventInfo};

use crate::components::context_menu::{ContextMenuEntry, ContextMenuItem};
use crate::components::status_badge::{StatusBadgeVariant, render_status_badge_from_str};
use crate::components::tooltip::TextTooltip;
use crate::icons::render_icon;
use crate::navigation::WorkspaceView;
use crate::state::NamespaceFilterState;
use crate::theme::{OrbitTheme, apply_text_step};

pub fn parse_age_seconds(age: &str) -> u64 {
    let trimmed = age.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("unknown") {
        return u64::MAX;
    }

    let (num_str, multiplier) = if let Some(n) = trimmed.strip_suffix('s') {
        (n, 1_u64)
    } else if let Some(n) = trimmed.strip_suffix('m') {
        (n, 60_u64)
    } else if let Some(n) = trimmed.strip_suffix('h') {
        (n, 3_600_u64)
    } else if let Some(n) = trimmed.strip_suffix('d') {
        (n, 86_400_u64)
    } else {
        return u64::MAX;
    };

    num_str
        .trim()
        .parse::<u64>()
        .map(|v| v.saturating_mul(multiplier))
        .unwrap_or(u64::MAX)
}

pub fn format_short_image(image: &str) -> String {
    let basename = image.rsplit('/').next().unwrap_or(image);
    if let Some((name_part, digest_part)) = basename.split_once('@') {
        if name_part.contains(':') {
            return name_part.to_string();
        }
        if let Some((algo, hash)) = digest_part.split_once(':') {
            if hash.chars().count() > 8 {
                let short_hash: String = hash.chars().take(8).collect();
                return format!("{name_part}@{algo}:{short_hash}…");
            }
            return format!("{name_part}@{algo}:{hash}");
        }
        if digest_part.chars().count() > 8 {
            let short_digest: String = digest_part.chars().take(8).collect();
            return format!("{name_part}@{short_digest}…");
        }
    }
    basename.to_string()
}

pub fn format_images_summary(images: &[String]) -> (String, usize) {
    let Some(first) = images.first() else {
        return ("-".to_string(), 0);
    };
    let short = format_short_image(first);
    let extra = images.len().saturating_sub(1);
    (short, extra)
}

pub fn format_images_tooltip(images: &[String]) -> Option<String> {
    let first = images.first()?;
    if images.len() > 1 || format_short_image(first) != *first {
        Some(images.join("\n"))
    } else {
        None
    }
}

pub fn format_images_for_clipboard(images: &[String]) -> Option<String> {
    let cleaned: Vec<&str> = images
        .iter()
        .map(|img| img.trim())
        .filter(|img| !img.is_empty())
        .collect();
    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned.join(", "))
    }
}

pub fn copy_image_context_menu_entry(
    images: &[String],
    on_copy_image: impl 'static + Fn(&mut Window, &mut App),
) -> ContextMenuEntry {
    let item = ContextMenuItem::new("copy-image", "Copy Image").icon(Icon::Copy);
    if format_images_for_clipboard(images).is_some() {
        ContextMenuEntry::Item(item.on_select(on_copy_image))
    } else {
        ContextMenuEntry::Item(item.disabled(true))
    }
}

pub fn clone_context_menu_entry(
    on_clone: impl 'static + Fn(&mut Window, &mut App),
) -> ContextMenuEntry {
    ContextMenuEntry::Item(
        ContextMenuItem::new("clone", "Clone")
            .icon(Icon::CopyPlus)
            .on_select(on_clone),
    )
}

pub fn render_truncated_cell(
    id: ElementId,
    text: impl Into<SharedString>,
    tooltip_text: Option<SharedString>,
    text_color: Rgba,
    weight: FontWeight,
    monospace: bool,
    theme: &OrbitTheme,
) -> AnyElement {
    let text_shared = text.into();
    div()
        .id(id)
        .min_w(px(0.0))
        .flex_1()
        .truncate()
        .text_color(text_color)
        .font_weight(weight)
        .when(monospace, |el| el.font(theme.typography.mono_font(weight)))
        .when_some(tooltip_text, |el, tip| {
            el.tooltip(move |_window, cx| {
                cx.new(|_| TextTooltip::new(tip.clone()).monospace(monospace))
                    .into()
            })
        })
        .child(text_shared)
        .into_any_element()
}

pub fn render_images_cell_content(images: &[String], theme: &OrbitTheme) -> AnyElement {
    let (primary, extra) = format_images_summary(images);

    div()
        .min_w(px(0.0))
        .flex_1()
        .flex()
        .items_center()
        .gap_1p5()
        .overflow_hidden()
        .child(
            div()
                .min_w(px(0.0))
                .flex_1()
                .truncate()
                .font(theme.typography.mono_font(FontWeight::NORMAL))
                .text_color(theme.text.secondary)
                .child(primary),
        )
        .when(extra > 0, |el| {
            el.child(
                apply_text_step(div(), theme.typography.size_3xs)
                    .flex_shrink_0()
                    .px_1p5()
                    .py(px(1.0))
                    .rounded(theme.style.radius_control)
                    .bg(theme.surface.control_bg)
                    .text_color(theme.text.muted)
                    .child(format!("+{extra}")),
            )
        })
        .into_any_element()
}

pub fn render_images_cell(id: ElementId, images: &[String], theme: &OrbitTheme) -> AnyElement {
    let tooltip_text = format_images_tooltip(images).map(SharedString::from);

    div()
        .id(id)
        .min_w(px(0.0))
        .flex_1()
        .flex()
        .items_center()
        .overflow_hidden()
        .when_some(tooltip_text, |el, tip| {
            el.tooltip(move |_window, cx| {
                cx.new(|_| TextTooltip::new(tip.clone()).monospace(true))
                    .into()
            })
        })
        .child(render_images_cell_content(images, theme))
        .into_any_element()
}

pub fn render_resource_view_header(
    count_label: impl Into<SharedString>,
    namespace_control: Option<AnyElement>,
    extra_controls: Option<AnyElement>,
    theme: &OrbitTheme,
) -> AnyElement {
    div()
        .w_full()
        .px_4()
        .py_1p5()
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_between()
        .gap_3()
        .child(
            div()
                .flex_shrink_0()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    apply_text_step(div(), theme.typography.size_xs)
                        .font(table_numeric_font(theme))
                        .text_color(theme.text.muted)
                        .child(count_label.into()),
                )
                .when_some(namespace_control, |el, control| el.child(control)),
        )
        .when_some(extra_controls, |el, controls| el.child(controls))
        .into_any_element()
}

pub fn render_resource_error_banner(
    retry_btn_id: &'static str,
    message: impl Into<SharedString>,
    is_loading: bool,
    theme: &OrbitTheme,
    on_retry: ActionCallback,
) -> AnyElement {
    div()
        .w_full()
        .px_4()
        .pb_3()
        .flex_shrink_0()
        .child(
            div()
                .w_full()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div().flex_1().min_w(px(0.0)).child(
                        Alert::error(
                            SharedString::from(format!("{retry_btn_id}-alert")),
                            message.into(),
                        )
                        .xsmall(),
                    ),
                )
                .child(render_action_button(
                    retry_btn_id,
                    Icon::RotateCcw,
                    "Retry",
                    is_loading,
                    theme,
                    on_retry,
                )),
        )
        .into_any_element()
}

/// Shared root container for all resource table views.
/// Enforces consistent flex column sizing, zero outer margin/padding, and vertical rhythm:
/// `[header] -> [optional toolbar] -> [optional error_banner] -> [body (DataTable or ErrorCard)]`.
pub fn render_resource_table_layout(
    header: AnyElement,
    toolbar: Option<AnyElement>,
    error_banner: Option<AnyElement>,
    body: AnyElement,
) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h(px(0.0))
        .gap_0()
        .child(header)
        .when_some(toolbar, |el, bar| el.child(bar))
        .when_some(error_banner, |el, banner| el.child(banner))
        .child(body)
        .into_any_element()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmptyStateRecoveryKind {
    ClearFilters,
    ClearNamespaceFilter,
    Refresh,
}

pub fn resolve_empty_state_recovery_kind(
    has_table_filters: bool,
    has_namespace_filter: bool,
) -> EmptyStateRecoveryKind {
    if has_table_filters {
        EmptyStateRecoveryKind::ClearFilters
    } else if has_namespace_filter {
        EmptyStateRecoveryKind::ClearNamespaceFilter
    } else {
        EmptyStateRecoveryKind::Refresh
    }
}

pub fn build_empty_state_action(
    has_table_filters: bool,
    on_clear_filters: Option<ActionCallback>,
    on_refresh: ActionCallback,
) -> crate::components::data_table::EmptyStateAction {
    match resolve_empty_state_recovery_kind(has_table_filters, false) {
        EmptyStateRecoveryKind::ClearFilters => {
            if let Some(clear_cb) = on_clear_filters {
                return crate::components::data_table::EmptyStateAction {
                    label: SharedString::from("Clear Filters"),
                    icon: Icon::RotateCcw,
                    on_click: clear_cb,
                };
            }
        }
        EmptyStateRecoveryKind::ClearNamespaceFilter | EmptyStateRecoveryKind::Refresh => {}
    }
    crate::components::data_table::EmptyStateAction {
        label: SharedString::from("Refresh"),
        icon: Icon::RefreshCw,
        on_click: on_refresh,
    }
}

pub fn render_resource_error_state(
    retry_btn_id: &'static str,
    title: impl Into<SharedString>,
    message: impl Into<SharedString>,
    is_loading: bool,
    theme: &OrbitTheme,
    on_retry: ActionCallback,
) -> AnyElement {
    div()
        .w_full()
        .p_4()
        .child(
            Empty::new()
                .header(
                    EmptyHeader::new()
                        .media(
                            EmptyMedia::new()
                                .with_variant(EmptyMediaVariant::Icon)
                                .child(render_icon(
                                    Icon::AlertTriangle,
                                    px(18.0),
                                    theme.semantic.danger.solid,
                                )),
                        )
                        .title(EmptyTitle::new().child(title.into()))
                        .description(EmptyDescription::new().child(message.into())),
                )
                .content(EmptyContent::new().child(render_action_button(
                    retry_btn_id,
                    Icon::RotateCcw,
                    "Retry",
                    is_loading,
                    theme,
                    on_retry,
                ))),
        )
        .into_any_element()
}

pub fn numeric_metric_text_color(theme: &OrbitTheme) -> Rgba {
    theme.text.primary
}

pub fn nonzero_metric_text_color(value: i32, theme: &OrbitTheme) -> Rgba {
    if value > 0 {
        theme.text.primary
    } else {
        theme.text.muted
    }
}

/// Canonical tabular monospace font for numeric/metric table cells (`FontWeight::NORMAL`, `tnum = 1`).
pub fn table_numeric_font(theme: &OrbitTheme) -> gpui::Font {
    theme.typography.mono_font(FontWeight::NORMAL)
}

/// Renders a right-aligned tabular numeric ratio cell (`current/total`) with primary numerator
/// ink and muted denominator ink.
pub fn render_ratio_metric_cell(
    current: impl Into<gpui::SharedString>,
    total: impl Into<gpui::SharedString>,
    theme: &OrbitTheme,
) -> AnyElement {
    let numeric_font = table_numeric_font(theme);
    let current = current.into();
    let total = total.into();

    apply_text_step(div(), theme.typography.size_xs)
        .w_full()
        .flex()
        .items_center()
        .justify_end()
        .child(
            div()
                .font(numeric_font.clone())
                .text_color(theme.text.primary)
                .child(current),
        )
        .child(
            div()
                .font(numeric_font)
                .text_color(theme.text.muted)
                .child(format!("/{total}")),
        )
        .into_any_element()
}

pub type ActionCallback = Rc<dyn Fn(&mut Window, &mut App)>;
pub type AddMenuCallback = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
pub type ValueCallback<T> = Rc<dyn Fn(T, &mut Window, &mut App)>;

pub fn resolve_create_namespace(
    namespaces: &NamespaceFilterState,
    view: WorkspaceView,
) -> Option<String> {
    let selected = namespaces.view_filter(view).selected;
    if selected.len() == 1
        && let Some(ns) = selected.first()
        && !ns.trim().is_empty()
    {
        return Some(ns.trim().to_string());
    }
    Some("default".to_string())
}

pub fn render_add_resource_button(
    id: &'static str,
    disabled: bool,
    on_click: ActionCallback,
) -> AnyElement {
    Button::new(id)
        .primary()
        .small()
        .icon(IconName::Plus)
        .label("Add")
        .disabled(disabled)
        .on_click(move |_, window, cx| on_click(window, cx))
        .into_any_element()
}

pub fn render_add_resource_menu_button(
    id: &'static str,
    disabled: bool,
    on_click: AddMenuCallback,
) -> AnyElement {
    Button::new(id)
        .primary()
        .small()
        .icon(IconName::Plus)
        .label("Add")
        .disabled(disabled)
        .on_click(move |event, window, cx| on_click(event, window, cx))
        .into_any_element()
}

pub fn render_action_button(
    id: &'static str,
    icon: Icon,
    label: &'static str,
    disabled: bool,
    theme: &OrbitTheme,
    on_click: ActionCallback,
) -> AnyElement {
    Button::new(id)
        .outline()
        .small()
        .disabled(disabled)
        .on_click(move |_, window, cx| on_click(window, cx))
        .child(
            div()
                .flex()
                .items_center()
                .gap_1p5()
                .child(render_icon(icon, px(13.0), theme.text.secondary))
                .child(label),
        )
        .into_any_element()
}

pub fn render_detail_row(
    label: &'static str,
    value: String,
    mono: bool,
    theme: &OrbitTheme,
) -> AnyElement {
    let value_el = apply_text_step(div(), theme.typography.size_xs)
        .text_color(theme.text.primary)
        .when(mono, |el| {
            el.font(theme.typography.mono_font(FontWeight::NORMAL))
        })
        .when(!mono, |el| el.font_weight(FontWeight::MEDIUM));

    div()
        .flex()
        .items_center()
        .justify_between()
        .gap_4()
        .py_1p5()
        .border_b_1()
        .border_color(theme.border.default)
        .child(
            apply_text_step(div(), theme.typography.size_xs)
                .text_color(theme.text.muted)
                .child(label),
        )
        .child(value_el.child(value))
        .into_any_element()
}

pub fn render_drawer_section(
    title: &'static str,
    body: AnyElement,
    theme: &OrbitTheme,
) -> AnyElement {
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            apply_text_step(div(), theme.typography.size_3xs)
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text.muted)
                .child(title),
        )
        .child(body)
        .into_any_element()
}

pub fn render_drawer_key_values(
    rows: Vec<(&'static str, String, bool)>,
    theme: &OrbitTheme,
) -> AnyElement {
    let mut list = DescriptionList::horizontal()
        .columns(1)
        .bordered(true)
        .small();
    for (label, value, mono) in rows {
        let item = if mono {
            DescriptionItem::new(label).value(
                apply_text_step(div(), theme.typography.size_xs)
                    .font(theme.typography.mono_font(FontWeight::NORMAL))
                    .text_color(theme.text.primary)
                    .truncate()
                    .child(value)
                    .into_any_element(),
            )
        } else {
            DescriptionItem::new(label).value(value)
        };
        list = list.child(item);
    }
    list.into_any_element()
}

pub fn render_drawer_kv_badges(
    title: &'static str,
    map: &BTreeMap<String, String>,
    empty_text: &'static str,
    theme: &OrbitTheme,
) -> AnyElement {
    let content = if map.is_empty() {
        apply_text_step(div(), theme.typography.size_xs)
            .text_color(theme.text.muted)
            .child(empty_text)
            .into_any_element()
    } else {
        div()
            .w_full()
            .flex()
            .flex_wrap()
            .gap_1p5()
            .children(
                map.iter()
                    .map(|(k, v)| Tag::secondary().small().child(format!("{k}={v}"))),
            )
            .into_any_element()
    };

    render_drawer_section(title, content, theme)
}

pub fn render_drawer_containers_section(
    containers: &[ContainerImageInfo],
    images: &[String],
    theme: &OrbitTheme,
) -> AnyElement {
    let content = if containers.is_empty() && images.is_empty() {
        Empty::new()
            .header(
                EmptyHeader::new()
                    .description(EmptyDescription::new().child("No containers reported.")),
            )
            .into_any_element()
    } else if !containers.is_empty() {
        let mut list = DescriptionList::horizontal()
            .columns(1)
            .bordered(true)
            .small();
        for c in containers {
            list = list.child(
                DescriptionItem::new(c.name.clone()).value(
                    Tag::secondary()
                        .small()
                        .child(c.image.clone())
                        .into_any_element(),
                ),
            );
        }
        list.into_any_element()
    } else {
        div()
            .w_full()
            .flex()
            .flex_wrap()
            .gap_1p5()
            .children(
                images
                    .iter()
                    .map(|img| Tag::secondary().small().child(img.clone())),
            )
            .into_any_element()
    };

    render_drawer_section("CONTAINERS & IMAGES", content, theme)
}

pub type DrawerVoidCallback = Rc<dyn Fn(&mut Window, &mut App)>;

pub fn render_drawer_events_list(
    events: &[&EventInfo],
    status: crate::components::DrawerEventsLoadStatus,
    error: Option<&str>,
    empty_message: &'static str,
    on_refresh: Option<DrawerVoidCallback>,
    theme: &OrbitTheme,
) -> AnyElement {
    use crate::components::DrawerEventsLoadStatus;

    let is_loading = matches!(
        status,
        DrawerEventsLoadStatus::Idle | DrawerEventsLoadStatus::Loading
    );

    let body = if is_loading && events.is_empty() {
        div()
            .w_full()
            .p_6()
            .flex()
            .items_center()
            .justify_center()
            .gap_2()
            .child(Spinner::new().small())
            .child(
                apply_text_step(div(), theme.typography.size_xs)
                    .text_color(theme.text.secondary)
                    .child("Loading events..."),
            )
            .into_any_element()
    } else if status == DrawerEventsLoadStatus::Error {
        let mut container = div().w_full().flex().flex_col().gap_3().child(
            div()
                .w_full()
                .p_3()
                .rounded_md()
                .border_1()
                .border_color(theme.semantic.danger.solid)
                .bg(theme.semantic.danger.soft)
                .text_xs()
                .text_color(theme.semantic.danger.solid)
                .child(format!(
                    "Failed to load events: {}",
                    error.unwrap_or("Unknown error.")
                )),
        );
        if let Some(cb) = on_refresh {
            container = container.child(
                div().child(
                    Button::new("drawer-events-retry-btn")
                        .label("Retry")
                        .small()
                        .on_click(move |_, window, cx| {
                            cb(window, cx);
                        }),
                ),
            );
        }
        container.into_any_element()
    } else {
        let count_label = if events.len() == 1 {
            "1 event".to_string()
        } else {
            format!("{} events", events.len())
        };
        let mut header = div()
            .w_full()
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .child(
                apply_text_step(div(), theme.typography.size_xs)
                    .text_color(theme.text.muted)
                    .child(count_label),
            );
        if let Some(cb) = on_refresh {
            header = header.child(
                Button::new("drawer-events-refresh-btn")
                    .label(if is_loading {
                        "Refreshing..."
                    } else {
                        "Refresh"
                    })
                    .small()
                    .ghost()
                    .disabled(is_loading)
                    .on_click(move |_, window, cx| {
                        cb(window, cx);
                    }),
            );
        }

        let content = if events.is_empty() {
            div()
                .w_full()
                .p_6()
                .flex()
                .items_center()
                .justify_center()
                .child(Empty::new().header(
                    EmptyHeader::new().description(EmptyDescription::new().child(empty_message)),
                ))
                .into_any_element()
        } else {
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap_2p5()
                .children(events.iter().map(|ev| {
                    div()
                        .w_full()
                        .p_3()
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
                                .gap_2()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .child(render_status_badge_from_str(
                                            &ev.r#type,
                                            StatusBadgeVariant::Pill,
                                            theme,
                                        ))
                                        .child(
                                            apply_text_step(div(), theme.typography.size_xs)
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(theme.text.primary)
                                                .child(ev.reason.clone()),
                                        ),
                                )
                                .child(
                                    apply_text_step(div(), theme.typography.size_2xs)
                                        .text_color(theme.text.muted)
                                        .child(format!("{} (x{})", ev.time, ev.count)),
                                ),
                        )
                        .child(
                            apply_text_step(div(), theme.typography.size_xs)
                                .text_color(theme.text.secondary)
                                .child(ev.message.clone()),
                        )
                        .child(
                            apply_text_step(div(), theme.typography.size_2xs)
                                .text_color(theme.text.muted)
                                .child(format!(
                                    "{}/{} · Source: {}",
                                    ev.object_kind, ev.object_name, ev.source
                                )),
                        )
                }))
                .into_any_element()
        };

        div()
            .w_full()
            .flex()
            .flex_col()
            .gap_3()
            .child(header)
            .child(content)
            .into_any_element()
    };

    div()
        .id("drawer-events-scroll")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .p_4()
        .flex()
        .flex_col()
        .gap_3()
        .child(body)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{AccentColor, SemanticColorsPreference, ThemeMode, UiStyle};

    #[test]
    fn test_numeric_and_nonzero_metric_text_colors_are_neutral() {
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
            let primary = numeric_metric_text_color(&theme);
            assert_eq!(primary, theme.text.primary);
            assert_ne!(primary, theme.semantic.success.solid);
            assert_ne!(primary, theme.semantic.warning.solid);

            assert_eq!(nonzero_metric_text_color(0, &theme), theme.text.muted);
            assert_eq!(nonzero_metric_text_color(3, &theme), theme.text.primary);
            assert_ne!(
                nonzero_metric_text_color(3, &theme),
                theme.semantic.success.solid
            );
            assert_ne!(
                nonzero_metric_text_color(3, &theme),
                theme.semantic.warning.solid
            );
        }
    }

    #[test]
    fn test_table_numeric_font_uses_normal_weight_and_tabular_numerals() {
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
            let font = table_numeric_font(&theme);
            assert_eq!(font.weight, FontWeight::NORMAL);
            assert!(
                font.features
                    .tag_value_list()
                    .iter()
                    .any(|(tag, val)| tag == "tnum" && *val == 1)
            );
        }
    }

    #[test]
    fn test_all_resource_table_views_enforce_column_alignment_and_tabular_monospace_contract() {
        use crate::components::data_table::{ColumnAlign, resolve_table_cell_font};

        let theme = OrbitTheme::resolve(
            ThemeMode::Dark,
            UiStyle::Flat,
            AccentColor::Blue,
            SemanticColorsPreference::default(),
            gpui::WindowAppearance::Dark,
        );

        let numeric_or_temporal_ids = [
            "replicas",
            "desired_current",
            "ready",
            "up_to_date",
            "available",
            "restarts",
            "cpu",
            "memory",
            "pods",
            "keys_count",
            "size",
            "mounted_pods",
            "capacity",
            "completions",
            "duration",
            "active",
            "last_schedule",
            "count",
            "last_seen",
            "violations",
            "min",
            "max",
            "current",
            "desired",
            "last_updated",
            "age",
            "local_port",
            "remote_port",
        ];

        let all_views: [(&str, Vec<crate::components::data_table::TableColumn>); 24] = [
            (
                "admission_webhooks",
                admission_webhooks::admission_webhook_columns(),
            ),
            ("configmaps", configmaps::configmap_columns()),
            ("cronjobs", cronjobs::cronjob_columns()),
            ("daemonsets", daemonsets::daemonset_columns()),
            ("deployments", deployments::deployment_columns()),
            ("events", events::event_columns()),
            ("hpas", hpas::hpa_columns()),
            ("ingresses", ingresses::ingress_columns()),
            ("jobs", jobs::job_columns()),
            ("namespaces", namespaces::namespace_columns()),
            (
                "network_policies",
                network_policies::network_policy_columns(),
            ),
            ("nodes", nodes::node_columns()),
            (
                "persistent_volume_claims",
                persistent_volume_claims::persistent_volume_claim_columns(),
            ),
            (
                "persistent_volumes",
                persistent_volumes::persistent_volume_columns(),
            ),
            ("pod_security", pod_security::pod_security_columns()),
            ("pods", pods::pod_columns()),
            ("port_forward", port_forward::port_forward_columns()),
            ("replicasets", replicasets::replicaset_columns()),
            ("resource_quotas", resource_quotas::resource_quota_columns()),
            ("secrets", secrets::secret_columns()),
            (
                "security_overview",
                security_overview::security_policy_columns(),
            ),
            ("services", services::service_columns()),
            ("statefulsets", statefulsets::statefulset_columns()),
            ("storage_classes", storage_classes::storage_class_columns()),
        ];

        for (view_name, cols) in all_views {
            for col in &cols {
                let col_id = col.id.as_ref();
                if numeric_or_temporal_ids.contains(&col_id) {
                    assert_eq!(
                        col.align,
                        ColumnAlign::Right,
                        "{view_name}.{col_id} must be right-aligned"
                    );
                    assert!(
                        col.monospace,
                        "{view_name}.{col_id} must enable monospace tabular formatting"
                    );
                    let font = resolve_table_cell_font(col, &theme)
                        .expect("numeric/temporal column must resolve a cell font");
                    assert_eq!(font.weight, FontWeight::NORMAL);
                    assert!(
                        font.features
                            .tag_value_list()
                            .iter()
                            .any(|(tag, val)| tag == "tnum" && *val == 1),
                        "{view_name}.{col_id} must enable OpenType tnum=1"
                    );
                } else {
                    assert_eq!(
                        col.align,
                        ColumnAlign::Left,
                        "{view_name}.{col_id} must be left-aligned"
                    );
                }
            }
        }
    }

    #[test]
    fn test_format_short_image_strips_registry_and_digest_preserving_tag() {
        assert_eq!(
            format_short_image(
                "registry.k8s.io/ingress-nginx/controller:v1.15.1@sha256:d94ceea78b0123456789abcdef"
            ),
            "controller:v1.15.1"
        );
        assert_eq!(format_short_image("ghcr.io/org/api:v1.2.3"), "api:v1.2.3");
        assert_eq!(format_short_image("nginx:latest"), "nginx:latest");
        assert_eq!(
            format_short_image("registry.k8s.io/pause@sha256:d94ceea78b0123456789abcdef"),
            "pause@sha256:d94ceea7…"
        );
        assert_eq!(
            format_short_image("localhost:5000/my-app:v2@sha256:abcdef0123456789"),
            "my-app:v2"
        );
    }

    #[test]
    fn test_format_images_tooltip_discloses_full_references_when_truncated_or_multiple() {
        assert_eq!(format_images_tooltip(&[]), None);
        assert_eq!(format_images_tooltip(&["nginx:latest".to_string()]), None);
        assert_eq!(
            format_images_tooltip(&["ghcr.io/org/api:v1.2.3@sha256:deadbeef".to_string()]),
            Some("ghcr.io/org/api:v1.2.3@sha256:deadbeef".to_string())
        );
        assert_eq!(
            format_images_tooltip(&["nginx:1.25".to_string(), "envoy:1.30".to_string()]),
            Some("nginx:1.25\nenvoy:1.30".to_string())
        );
    }

    #[test]
    fn test_resolve_empty_state_recovery_kind() {
        assert_eq!(
            resolve_empty_state_recovery_kind(true, true),
            EmptyStateRecoveryKind::ClearFilters
        );
        assert_eq!(
            resolve_empty_state_recovery_kind(true, false),
            EmptyStateRecoveryKind::ClearFilters
        );
        assert_eq!(
            resolve_empty_state_recovery_kind(false, true),
            EmptyStateRecoveryKind::ClearNamespaceFilter
        );
        assert_eq!(
            resolve_empty_state_recovery_kind(false, false),
            EmptyStateRecoveryKind::Refresh
        );
    }

    #[test]
    fn test_only_cluster_overview_renders_top_metric_cards_in_resource_views() {
        let data_table_views: [(&str, &str); 8] = [
            ("pods.rs", include_str!("pods.rs")),
            ("nodes.rs", include_str!("nodes.rs")),
            ("namespaces.rs", include_str!("namespaces.rs")),
            ("events.rs", include_str!("events.rs")),
            ("services.rs", include_str!("services.rs")),
            ("configmaps.rs", include_str!("configmaps.rs")),
            ("secrets.rs", include_str!("secrets.rs")),
            ("security_overview.rs", include_str!("security_overview.rs")),
        ];

        for (file, src) in data_table_views {
            assert!(
                !src.contains("render_summary_cards_row"),
                "{file} must not render top summary metric cards"
            );
            assert!(
                !src.contains("render_security_metrics_row"),
                "{file} must not render top security metric cards"
            );
        }

        let storage_overview_src = include_str!("storage_overview.rs");
        assert!(
            !storage_overview_src.contains("kpi_strip"),
            "storage_overview.rs must not render the 5-tile KPI strip"
        );
        assert!(
            !storage_overview_src.contains("StorageMetricTile"),
            "storage_overview.rs must remove dead StorageMetricTile struct"
        );

        let overview_src = include_str!("overview.rs");
        assert!(
            overview_src.contains("render_metric_cards"),
            "overview.rs must retain its top cluster metric cards"
        );
    }

    #[test]
    fn test_resource_view_header_omits_duplicated_title_and_subtitle() {
        let mod_src = include_str!("mod.rs");
        let header_fn_start = mod_src
            .find("pub fn render_resource_view_header(")
            .expect("render_resource_view_header must exist");
        let header_fn_end = mod_src[header_fn_start..]
            .find("pub fn render_resource_error_banner(")
            .expect("render_resource_error_banner must follow render_resource_view_header");
        let header_fn = &mod_src[header_fn_start..header_fn_start + header_fn_end];

        assert!(
            !header_fn.contains("title:") && !header_fn.contains("subtitle:"),
            "render_resource_view_header must not accept title or subtitle parameters"
        );
        assert!(
            header_fn.contains("py_1p5()"),
            "render_resource_view_header must use compact vertical padding (py_1p5)"
        );

        let resource_views: [(&str, &str); 24] = [
            (
                "admission_webhooks.rs",
                include_str!("admission_webhooks.rs"),
            ),
            ("configmaps.rs", include_str!("configmaps.rs")),
            ("cronjobs.rs", include_str!("cronjobs.rs")),
            ("daemonsets.rs", include_str!("daemonsets.rs")),
            ("deployments.rs", include_str!("deployments.rs")),
            ("events.rs", include_str!("events.rs")),
            ("hpas.rs", include_str!("hpas.rs")),
            ("ingresses.rs", include_str!("ingresses.rs")),
            ("jobs.rs", include_str!("jobs.rs")),
            ("namespaces.rs", include_str!("namespaces.rs")),
            ("network_policies.rs", include_str!("network_policies.rs")),
            ("nodes.rs", include_str!("nodes.rs")),
            (
                "persistent_volume_claims.rs",
                include_str!("persistent_volume_claims.rs"),
            ),
            (
                "persistent_volumes.rs",
                include_str!("persistent_volumes.rs"),
            ),
            ("pod_security.rs", include_str!("pod_security.rs")),
            ("pods.rs", include_str!("pods.rs")),
            ("port_forward.rs", include_str!("port_forward.rs")),
            ("replicasets.rs", include_str!("replicasets.rs")),
            ("resource_quotas.rs", include_str!("resource_quotas.rs")),
            ("secrets.rs", include_str!("secrets.rs")),
            ("security_overview.rs", include_str!("security_overview.rs")),
            ("services.rs", include_str!("services.rs")),
            ("statefulsets.rs", include_str!("statefulsets.rs")),
            ("storage_classes.rs", include_str!("storage_classes.rs")),
        ];

        for (file, src) in resource_views {
            if let Some(call_idx) = src.find("render_resource_view_header(") {
                let call_end = src[call_idx..]
                    .find(");")
                    .map(|offset| call_idx + offset)
                    .unwrap_or(src.len());
                let call_snippet = &src[call_idx..call_end];
                assert!(
                    !call_snippet.contains(".label()") && !call_snippet.contains(".description()"),
                    "{file} must not pass duplicated .label() or .description() to render_resource_view_header"
                );
            }
        }
    }

    #[test]
    fn test_all_resource_table_views_use_standardized_layout_without_ad_hoc_table_padding() {
        let mod_src = include_str!("mod.rs");
        let header_fn_start = mod_src
            .find("pub fn render_resource_view_header(")
            .expect("render_resource_view_header must exist");
        let header_fn_end = mod_src[header_fn_start..]
            .find("pub fn render_resource_error_banner(")
            .expect("render_resource_error_banner must follow render_resource_view_header");
        let header_fn = &mod_src[header_fn_start..header_fn_start + header_fn_end];
        assert!(
            header_fn.contains("px_4()") && header_fn.contains("py_1p5()"),
            "render_resource_view_header must preserve canonical px_4() and py_1p5() padding"
        );

        let resource_views: [(&str, &str); 24] = [
            (
                "admission_webhooks.rs",
                include_str!("admission_webhooks.rs"),
            ),
            ("configmaps.rs", include_str!("configmaps.rs")),
            ("cronjobs.rs", include_str!("cronjobs.rs")),
            ("daemonsets.rs", include_str!("daemonsets.rs")),
            ("deployments.rs", include_str!("deployments.rs")),
            ("events.rs", include_str!("events.rs")),
            ("hpas.rs", include_str!("hpas.rs")),
            ("ingresses.rs", include_str!("ingresses.rs")),
            ("jobs.rs", include_str!("jobs.rs")),
            ("namespaces.rs", include_str!("namespaces.rs")),
            ("network_policies.rs", include_str!("network_policies.rs")),
            ("nodes.rs", include_str!("nodes.rs")),
            (
                "persistent_volume_claims.rs",
                include_str!("persistent_volume_claims.rs"),
            ),
            (
                "persistent_volumes.rs",
                include_str!("persistent_volumes.rs"),
            ),
            ("pod_security.rs", include_str!("pod_security.rs")),
            ("pods.rs", include_str!("pods.rs")),
            ("port_forward.rs", include_str!("port_forward.rs")),
            ("replicasets.rs", include_str!("replicasets.rs")),
            ("resource_quotas.rs", include_str!("resource_quotas.rs")),
            ("secrets.rs", include_str!("secrets.rs")),
            ("security_overview.rs", include_str!("security_overview.rs")),
            ("services.rs", include_str!("services.rs")),
            ("statefulsets.rs", include_str!("statefulsets.rs")),
            ("storage_classes.rs", include_str!("storage_classes.rs")),
        ];

        for (file, src) in resource_views {
            assert!(
                src.contains("render_resource_table_layout("),
                "{file} must use render_resource_table_layout for consistent full-bleed table layout"
            );
        }

        let pf_src = include_str!("port_forward.rs");
        let pf_prod = pf_src.split("#[cfg(test)]").next().unwrap_or(pf_src);
        assert!(
            !pf_prod.contains(".px_4().pb_2()"),
            "port_forward.rs must not double-pad error_banner with .px_4().pb_2()"
        );
        assert!(
            !pf_prod.contains(".px_4()\n                .pb_4()")
                && !pf_prod.contains(".px_4().pb_4()"),
            "port_forward.rs must not inset the table with .px_4().pb_4()"
        );
        let pf_toolbar_start = pf_prod
            .find("fn render_port_forward_toolbar(")
            .expect("render_port_forward_toolbar must exist");
        let pf_toolbar_end = pf_prod[pf_toolbar_start..]
            .find("struct PortForwardCellCallbacks")
            .map(|offset| pf_toolbar_start + offset)
            .expect("PortForwardCellCallbacks must follow render_port_forward_toolbar");
        let pf_toolbar = &pf_prod[pf_toolbar_start..pf_toolbar_end];
        assert!(
            pf_toolbar.contains("TOOLBAR_CONTROL_HEIGHT")
                && pf_toolbar.contains("TOOLBAR_SEARCH_WIDTH"),
            "port_forward.rs toolbar must use canonical TOOLBAR_CONTROL_HEIGHT and TOOLBAR_SEARCH_WIDTH"
        );
        assert!(
            !pf_toolbar.contains("h(px(24.0))")
                && !pf_toolbar.contains("h(px(26.0))")
                && !pf_toolbar.contains("w(px(200.0))"),
            "port_forward.rs toolbar must not use ad-hoc 24px/26px/200px control dimensions"
        );
    }

    #[test]
    fn test_resource_view_header_uses_interactive_namespace_control_for_namespaced_views_only() {
        let mod_src = include_str!("mod.rs");
        let Some(header_fn_start) = mod_src.find("pub fn render_resource_view_header(") else {
            unreachable!("render_resource_view_header must exist");
        };
        let Some(header_fn_end) =
            mod_src[header_fn_start..].find("pub fn render_resource_error_banner(")
        else {
            unreachable!("render_resource_error_banner must follow render_resource_view_header");
        };
        let header_fn = &mod_src[header_fn_start..header_fn_start + header_fn_end];

        assert!(
            header_fn.contains("namespace_control: Option<AnyElement>"),
            "render_resource_view_header must accept namespace_control: Option<AnyElement>"
        );
        assert!(
            !header_fn.contains("format!(\"Namespace:"),
            "render_resource_view_header must not render a passive Namespace chip"
        );

        let non_namespaced_views: [(&str, &str); 6] = [
            (
                "admission_webhooks.rs",
                include_str!("admission_webhooks.rs"),
            ),
            ("namespaces.rs", include_str!("namespaces.rs")),
            ("nodes.rs", include_str!("nodes.rs")),
            (
                "persistent_volumes.rs",
                include_str!("persistent_volumes.rs"),
            ),
            ("port_forward.rs", include_str!("port_forward.rs")),
            ("storage_classes.rs", include_str!("storage_classes.rs")),
        ];

        for (file, src) in non_namespaced_views {
            let Some(call_idx) = src.find("render_resource_view_header(") else {
                unreachable!("{file} must call render_resource_view_header");
            };
            let call_end = src[call_idx..]
                .find(");")
                .map(|offset| call_idx + offset)
                .unwrap_or(src.len());
            let call_snippet = &src[call_idx..call_end];
            assert!(
                !call_snippet.contains("namespace_control")
                    && !call_snippet.contains("ns_filter")
                    && call_snippet.contains(", None,"),
                "{file} is non-namespaced and must pass None as the second argument to render_resource_view_header"
            );
        }

        let namespaced_views: [(&str, &str); 18] = [
            ("configmaps.rs", include_str!("configmaps.rs")),
            ("cronjobs.rs", include_str!("cronjobs.rs")),
            ("daemonsets.rs", include_str!("daemonsets.rs")),
            ("deployments.rs", include_str!("deployments.rs")),
            ("events.rs", include_str!("events.rs")),
            ("hpas.rs", include_str!("hpas.rs")),
            ("ingresses.rs", include_str!("ingresses.rs")),
            ("jobs.rs", include_str!("jobs.rs")),
            ("network_policies.rs", include_str!("network_policies.rs")),
            (
                "persistent_volume_claims.rs",
                include_str!("persistent_volume_claims.rs"),
            ),
            ("pod_security.rs", include_str!("pod_security.rs")),
            ("pods.rs", include_str!("pods.rs")),
            ("replicasets.rs", include_str!("replicasets.rs")),
            ("resource_quotas.rs", include_str!("resource_quotas.rs")),
            ("secrets.rs", include_str!("secrets.rs")),
            ("security_overview.rs", include_str!("security_overview.rs")),
            ("services.rs", include_str!("services.rs")),
            ("statefulsets.rs", include_str!("statefulsets.rs")),
        ];

        for (file, src) in namespaced_views {
            let Some(call_idx) = src.find("render_resource_view_header(") else {
                unreachable!("{file} must call render_resource_view_header");
            };
            let call_end = src[call_idx..]
                .find(");")
                .map(|offset| call_idx + offset)
                .unwrap_or(src.len());
            let call_snippet = &src[call_idx..call_end];
            assert!(
                call_snippet.contains("namespace_control"),
                "{file} is namespaced and must pass namespace_control to render_resource_view_header"
            );
        }
    }

    #[test]
    fn test_format_images_for_clipboard_handles_empty_single_multiple_and_whitespace() {
        assert_eq!(format_images_for_clipboard(&[]), None);
        assert_eq!(
            format_images_for_clipboard(&["   ".to_string(), "".to_string()]),
            None
        );
        assert_eq!(
            format_images_for_clipboard(&["nginx:1.25".to_string()]),
            Some("nginx:1.25".to_string())
        );
        assert_eq!(
            format_images_for_clipboard(&[
                " nginx:1.25 ".to_string(),
                "".to_string(),
                "busybox:1.36".to_string(),
            ]),
            Some("nginx:1.25, busybox:1.36".to_string())
        );
    }

    #[test]
    fn test_copy_image_context_menu_entry_enabled_and_disabled_states() {
        let ContextMenuEntry::Item(item) =
            copy_image_context_menu_entry(&["nginx:1.25".to_string()], |_, _| {})
        else {
            unreachable!("expected ContextMenuEntry::Item for enabled copy image entry");
        };
        assert_eq!(item.id.as_ref(), "copy-image");
        assert_eq!(item.label.as_ref(), "Copy Image");
        assert!(matches!(item.icon, Some(Icon::Copy)));
        assert!(!item.disabled);
        assert!(item.on_select.is_some());

        let ContextMenuEntry::Item(item) = copy_image_context_menu_entry(&[], |_, _| {}) else {
            unreachable!("expected ContextMenuEntry::Item for disabled copy image entry");
        };
        assert_eq!(item.id.as_ref(), "copy-image");
        assert_eq!(item.label.as_ref(), "Copy Image");
        assert!(matches!(item.icon, Some(Icon::Copy)));
        assert!(item.disabled);
        assert!(item.on_select.is_none());
    }

    #[test]
    fn test_resolve_create_namespace_uses_single_selected_or_defaults_to_default() {
        let mut ns_state = NamespaceFilterState::default();
        let _ = ns_state.begin_load_for_cluster("prod");
        assert_eq!(
            resolve_create_namespace(&ns_state, WorkspaceView::Deployments),
            Some("default".to_string())
        );

        let _ = ns_state.toggle_namespace_for_view(WorkspaceView::Deployments, "staging");
        assert_eq!(
            resolve_create_namespace(&ns_state, WorkspaceView::Deployments),
            Some("staging".to_string())
        );
        assert_eq!(
            resolve_create_namespace(&ns_state, WorkspaceView::Pods),
            Some("default".to_string())
        );

        let _ = ns_state.toggle_namespace_for_view(WorkspaceView::Deployments, "prod");
        assert_eq!(
            resolve_create_namespace(&ns_state, WorkspaceView::Deployments),
            Some("default".to_string())
        );
    }

    #[test]
    fn test_render_add_resource_button_uses_gpui_kit_button_variant_and_icon() {
        use gpui::AssetSource as _;
        use gpui::component::IconNamed as _;

        let mod_src = include_str!("mod.rs");
        let Some(fn_start) = mod_src.find("pub fn render_add_resource_button(") else {
            unreachable!("render_add_resource_button must exist");
        };
        let Some(fn_end) = mod_src[fn_start..].find("pub fn render_action_button(") else {
            unreachable!("render_action_button follows render_add_resource_button");
        };
        let snippet = &mod_src[fn_start..fn_start + fn_end];

        assert!(snippet.contains("Button::new(id)"));
        assert!(snippet.contains(".primary()"));
        assert!(snippet.contains(".small()"));
        assert!(snippet.contains(".icon(IconName::Plus)"));
        assert!(snippet.contains(".label(\"Add\")"));
        assert!(snippet.contains(".disabled(disabled)"));

        let assets = gpui::assets::Assets;
        let path = IconName::Plus.path();
        let Ok(Some(bytes)) = assets.load(path.as_ref()) else {
            unreachable!("IconName::Plus SVG asset must exist in gpui::assets::Assets");
        };
        assert!(!bytes.is_empty());
    }

    #[test]
    fn test_render_add_resource_menu_button_uses_gpui_kit_button_variant_and_icon() {
        let mod_src = include_str!("mod.rs");
        let prod_src = mod_src.split("#[cfg(test)]").next().unwrap_or(mod_src);
        let Some(fn_start) = prod_src.find("pub fn render_add_resource_menu_button(") else {
            unreachable!("render_add_resource_menu_button must exist");
        };
        let Some(fn_end) = prod_src[fn_start..].find("pub fn render_action_button(") else {
            unreachable!("render_action_button follows render_add_resource_menu_button");
        };
        let snippet = &prod_src[fn_start..fn_start + fn_end];

        assert!(snippet.contains("Button::new(id)"));
        assert!(snippet.contains(".primary()"));
        assert!(snippet.contains(".small()"));
        assert!(snippet.contains(".icon(IconName::Plus)"));
        assert!(snippet.contains(".label(\"Add\")"));
        assert!(snippet.contains(".disabled(disabled)"));
    }

    #[test]
    fn test_render_action_button_uses_gpui_kit_button() {
        let mod_src = include_str!("mod.rs");
        let prod_src = mod_src.split("#[cfg(test)]").next().unwrap_or(mod_src);
        let Some(fn_start) = prod_src.find("pub fn render_action_button(") else {
            unreachable!("render_action_button must exist");
        };
        let Some(fn_end) = prod_src[fn_start..].find("pub fn render_detail_row(") else {
            unreachable!("render_detail_row follows render_action_button");
        };
        let snippet = &prod_src[fn_start..fn_start + fn_end];

        assert!(snippet.contains("Button::new(id)"));
        assert!(snippet.contains(".outline()"));
        assert!(snippet.contains(".small()"));
        assert!(snippet.contains(".disabled(disabled)"));

        let theme = OrbitTheme::from_config(
            &orbit_core::config::OrbitConfig::default(),
            gpui::WindowAppearance::Dark,
        );
        let _enabled = render_action_button(
            "test-action-btn-enabled",
            Icon::RotateCcw,
            "Retry",
            false,
            &theme,
            Rc::new(|_, _| {}),
        );
        let _disabled = render_action_button(
            "test-action-btn-disabled",
            Icon::RotateCcw,
            "Retry",
            true,
            &theme,
            Rc::new(|_, _| {}),
        );
    }

    #[test]
    fn test_render_resource_error_state_uses_gpui_kit_empty() {
        let mod_src = include_str!("mod.rs");
        let prod_src = mod_src.split("#[cfg(test)]").next().unwrap_or(mod_src);
        let Some(fn_start) = prod_src.find("pub fn render_resource_error_state(") else {
            unreachable!("render_resource_error_state must exist");
        };
        let Some(fn_end) = prod_src[fn_start..].find("pub fn numeric_metric_text_color(") else {
            unreachable!("numeric_metric_text_color follows render_resource_error_state");
        };
        let snippet = &prod_src[fn_start..fn_start + fn_end];

        assert!(snippet.contains("Empty::new()"));
        assert!(snippet.contains("EmptyHeader::new()"));
        assert!(snippet.contains("EmptyContent::new()"));

        let theme = OrbitTheme::from_config(
            &orbit_core::config::OrbitConfig::default(),
            gpui::WindowAppearance::Dark,
        );
        let _el = render_resource_error_state(
            "test-retry-btn",
            "Failed to load pods",
            "connection refused",
            false,
            &theme,
            Rc::new(|_, _| {}),
        );
    }

    #[test]
    fn test_all_seven_workloads_views_pass_add_resource_button_to_header() {
        let workloads_views: [(&str, &str); 7] = [
            ("pods.rs", include_str!("pods.rs")),
            ("deployments.rs", include_str!("deployments.rs")),
            ("statefulsets.rs", include_str!("statefulsets.rs")),
            ("daemonsets.rs", include_str!("daemonsets.rs")),
            ("replicasets.rs", include_str!("replicasets.rs")),
            ("jobs.rs", include_str!("jobs.rs")),
            ("cronjobs.rs", include_str!("cronjobs.rs")),
        ];

        for (file, src) in workloads_views {
            assert!(
                src.contains("render_add_resource_button("),
                "{file} must build the Add button using render_add_resource_button"
            );
            let Some(call_idx) = src.find("render_resource_view_header(") else {
                unreachable!("{file} must call render_resource_view_header");
            };
            let call_end = src[call_idx..]
                .find(");")
                .map(|offset| call_idx + offset)
                .unwrap_or(src.len());
            let call_snippet = &src[call_idx..call_end];
            assert!(
                call_snippet.contains("Some(add_button)"),
                "{file} must pass Some(add_button) into render_resource_view_header"
            );
        }
    }

    #[test]
    fn test_networking_and_scaling_views_pass_add_resource_button_to_header() {
        let views: [(&str, &str); 4] = [
            ("services.rs", include_str!("services.rs")),
            ("ingresses.rs", include_str!("ingresses.rs")),
            ("network_policies.rs", include_str!("network_policies.rs")),
            ("hpas.rs", include_str!("hpas.rs")),
        ];

        for (file, src) in views {
            assert!(
                src.contains("render_add_resource_button("),
                "{file} must build the Add button using render_add_resource_button"
            );
            let Some(call_idx) = src.find("render_resource_view_header(") else {
                unreachable!("{file} must call render_resource_view_header");
            };
            let call_end = src[call_idx..]
                .find(");")
                .map(|offset| call_idx + offset)
                .unwrap_or(src.len());
            let call_snippet = &src[call_idx..call_end];
            assert!(
                call_snippet.contains("add_button"),
                "{file} must pass add_button into render_resource_view_header"
            );
        }
    }

    #[test]
    fn test_config_storage_and_cluster_single_kind_views_pass_add_resource_button_to_header() {
        let views: [(&str, &str); 6] = [
            ("configmaps.rs", include_str!("configmaps.rs")),
            ("secrets.rs", include_str!("secrets.rs")),
            (
                "persistent_volume_claims.rs",
                include_str!("persistent_volume_claims.rs"),
            ),
            (
                "persistent_volumes.rs",
                include_str!("persistent_volumes.rs"),
            ),
            ("storage_classes.rs", include_str!("storage_classes.rs")),
            ("namespaces.rs", include_str!("namespaces.rs")),
        ];

        for (file, src) in views {
            assert!(
                src.contains("render_add_resource_button("),
                "{file} must build the Add button using render_add_resource_button"
            );
            let Some(call_idx) = src.find("render_resource_view_header(") else {
                unreachable!("{file} must call render_resource_view_header");
            };
            let call_end = src[call_idx..]
                .find(");")
                .map(|offset| call_idx + offset)
                .unwrap_or(src.len());
            let call_snippet = &src[call_idx..call_end];
            assert!(
                call_snippet.contains("Some(add_button)"),
                "{file} must pass Some(add_button) into render_resource_view_header"
            );
        }
    }

    #[test]
    fn test_multi_kind_views_pass_add_resource_menu_button_to_header() {
        let views: [(&str, &str); 2] = [
            ("resource_quotas.rs", include_str!("resource_quotas.rs")),
            (
                "admission_webhooks.rs",
                include_str!("admission_webhooks.rs"),
            ),
        ];

        for (file, src) in views {
            assert!(
                src.contains("render_add_resource_menu_button("),
                "{file} must build the Add button using render_add_resource_menu_button"
            );
            let Some(call_idx) = src.find("render_resource_view_header(") else {
                unreachable!("{file} must call render_resource_view_header");
            };
            let call_end = src[call_idx..]
                .find(");")
                .map(|offset| call_idx + offset)
                .unwrap_or(src.len());
            let call_snippet = &src[call_idx..call_end];
            assert!(
                call_snippet.contains("add_button"),
                "{file} must wire add_button into render_resource_view_header"
            );
        }
    }

    #[test]
    fn test_clone_context_menu_entry_has_expected_id_label_and_icon() {
        let entry = clone_context_menu_entry(|_, _| {});
        match entry {
            ContextMenuEntry::Item(item) => {
                assert_eq!(item.id.as_ref(), "clone");
                assert_eq!(item.label.as_ref(), "Clone");
                assert!(matches!(item.icon, Some(Icon::CopyPlus)));
                assert!(!item.disabled);
                assert!(item.on_select.is_some());
            }
            ContextMenuEntry::Separator => {
                unreachable!("expected clone menu item, got separator")
            }
        }
    }

    #[test]
    fn test_render_resource_error_banner_uses_gpui_kit_alert() {
        let theme = OrbitTheme::from_config(
            &orbit_core::config::OrbitConfig::default(),
            gpui::WindowAppearance::Dark,
        );
        let _banner = render_resource_error_banner(
            "pods-retry-btn",
            "Failed to list pods",
            false,
            &theme,
            Rc::new(|_, _| {}),
        );
        let mod_src = include_str!("mod.rs");
        let Some(start) = mod_src.find("pub fn render_resource_error_banner(") else {
            unreachable!("render_resource_error_banner must exist");
        };
        let Some(end) = mod_src[start..].find("pub fn render_resource_table_layout(") else {
            unreachable!("render_resource_table_layout must follow render_resource_error_banner");
        };
        let body = &mod_src[start..start + end];
        assert!(body.contains("Alert::error("));
        assert!(!body.contains("theme.semantic.danger.soft"));
    }

    #[gpui::test]
    fn test_drawer_helpers_render_description_list_tags_accordion_spinner_and_empty(
        cx: &mut gpui::TestAppContext,
    ) {
        use gpui::test::TestWindowExt as _;

        struct DrawerHelpersHarness;

        impl gpui::Render for DrawerHelpersHarness {
            fn render(
                &mut self,
                _window: &mut Window,
                cx: &mut gpui::Context<Self>,
            ) -> impl IntoElement {
                let theme = OrbitTheme::get(cx).clone();
                let mut labels = BTreeMap::new();
                labels.insert("app".to_string(), "orbit".to_string());
                let containers = vec![ContainerImageInfo {
                    name: "api".to_string(),
                    image: "nginx:1.27".to_string(),
                }];
                div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(render_drawer_key_values(
                        vec![("Name", "api-0".to_string(), true)],
                        &theme,
                    ))
                    .child(render_drawer_kv_badges("LABELS", &labels, "None", &theme))
                    .child(render_drawer_kv_badges(
                        "ANNOTATIONS",
                        &BTreeMap::new(),
                        "None",
                        &theme,
                    ))
                    .child(render_drawer_containers_section(&containers, &[], &theme))
                    .child(render_drawer_containers_section(&[], &[], &theme))
                    .child(render_drawer_events_list(
                        &[],
                        crate::components::DrawerEventsLoadStatus::Loading,
                        None,
                        "No events",
                        None,
                        &theme,
                    ))
                    .child(render_drawer_events_list(
                        &[],
                        crate::components::DrawerEventsLoadStatus::Loaded,
                        None,
                        "No events",
                        Some(Rc::new(|_, _| {})),
                        &theme,
                    ))
                    .child(render_drawer_events_list(
                        &[],
                        crate::components::DrawerEventsLoadStatus::Error,
                        Some("Forbidden"),
                        "No events",
                        Some(Rc::new(|_, _| {})),
                        &theme,
                    ))
                    .child(render_drawer_events_list(
                        &[&EventInfo {
                            uid: "ev-1".to_string(),
                            name: "ev-1".to_string(),
                            time: "2m".to_string(),
                            r#type: "Warning".to_string(),
                            reason: "BackOff".to_string(),
                            object_name: "api-0".to_string(),
                            object_kind: "Pod".to_string(),
                            message: "Back-off restarting failed container".to_string(),
                            namespace: "default".to_string(),
                            source: "kubelet".to_string(),
                            first_seen: String::new(),
                            last_seen: String::new(),
                            count: 4,
                            labels: BTreeMap::new(),
                            annotations: BTreeMap::new(),
                        }],
                        crate::components::DrawerEventsLoadStatus::Loaded,
                        None,
                        "No events",
                        Some(Rc::new(|_, _| {})),
                        &theme,
                    ))
            }
        }

        let opened = cx.update(|cx| {
            gpui::component::init(cx);
            let theme = OrbitTheme::from_config(
                &orbit_core::config::OrbitConfig::default(),
                gpui::WindowAppearance::Dark,
            );
            cx.set_global(theme.clone());
            crate::theme::kit_bridge::sync_kit_theme(&theme, cx);
            gpui::open_window(gpui::WindowOptions::default(), cx, |_window, cx| {
                cx.new(|_| DrawerHelpersHarness)
            })
        });
        assert!(opened.is_ok(), "failed to open DrawerHelpersHarness window");
        if let Ok((window, _view)) = opened {
            cx.update(|cx| {
                let res = window.update(cx, |_, window, cx| {
                    window.render_frame(cx);
                });
                assert!(res.is_ok(), "render drawer helpers");
            });
        }
    }
}
