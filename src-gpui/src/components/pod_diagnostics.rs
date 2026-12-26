use std::rc::Rc;

use gpui::component::{
    Sizable as _,
    alert::Alert,
    button::{Button, ButtonVariants as _},
    spinner::Spinner,
};
use gpui::{AnyElement, App, FontWeight, SharedString, Window, div, prelude::*, px};
use orbit_core::kubernetes::diagnostics::{
    ContainerDiagnostic, DiagnosticSeverity, PodDiagnostics, RelatedResourceRef,
    RelationshipGroup, ResourceContextSnapshot,
};

use crate::components::resource_drawer::{
    DrawerContextLoadStatus, ResourceDrawerTarget, resource_drawer_target_for_related_ref,
};
use crate::components::resource_kind::resource_kind_meta_from_str;
use crate::components::status_badge::{SemanticStatus, StatusBadgeVariant, render_status_badge};
use crate::icons::render_icon;
use crate::theme::{OrbitTheme, apply_text_step};

pub type RelatedTargetCallback = Rc<dyn Fn(ResourceDrawerTarget, &mut Window, &mut App)>;
pub type PodDiagnosticsActionCallback = Rc<dyn Fn(&mut Window, &mut App)>;
pub type PodPreviousLogsCallback = Rc<dyn Fn(String, &mut Window, &mut App)>;

pub struct PodDiagnosticsCardCallbacks {
    pub on_open_previous_logs: PodPreviousLogsCallback,
    pub on_open_events_tab: PodDiagnosticsActionCallback,
    pub on_refresh: PodDiagnosticsActionCallback,
}

pub fn should_show_diagnostics_card(diagnostics: &PodDiagnostics) -> bool {
    diagnostics.is_unhealthy_or_restarted
}

pub fn format_container_termination_summary(c: &ContainerDiagnostic) -> Option<String> {
    let reason = c
        .last_termination_reason
        .as_deref()
        .or_else(|| c.last_exit_code.map(|_| "Terminated"))?;
    let mut parts = vec![reason.to_string()];
    if let Some(code) = c.last_exit_code {
        parts.push(format!("Exit {code}"));
    }
    if let Some(age) = c.last_finished_age.as_deref()
        && !age.is_empty()
    {
        parts.push(format!("{age} ago"));
    }
    Some(parts.join(" · "))
}

pub fn group_relationships(
    relationships: &[RelatedResourceRef],
) -> Vec<(RelationshipGroup, Vec<&RelatedResourceRef>)> {
    let order = [
        RelationshipGroup::Upstream,
        RelationshipGroup::Ownership,
        RelationshipGroup::Targets,
        RelationshipGroup::ConfigAndStorage,
    ];
    let mut grouped = Vec::new();
    for group in order {
        let items: Vec<&RelatedResourceRef> = relationships
            .iter()
            .filter(|r| r.group == group)
            .collect();
        if !items.is_empty() {
            grouped.push((group, items));
        }
    }
    grouped
}

fn relationship_group_label(group: RelationshipGroup) -> &'static str {
    match group {
        RelationshipGroup::Upstream => "Upstream",
        RelationshipGroup::Ownership => "Ownership",
        RelationshipGroup::Targets => "Targets",
        RelationshipGroup::ConfigAndStorage => "Config / Storage",
    }
}

pub fn render_pod_diagnostics_card(
    diagnostics: &PodDiagnostics,
    callbacks: PodDiagnosticsCardCallbacks,
    theme: &OrbitTheme,
) -> Option<AnyElement> {
    if !should_show_diagnostics_card(diagnostics) {
        return None;
    }

    let (accent, badge_status, badge_label) = match diagnostics.severity {
        DiagnosticSeverity::Critical => {
            (theme.semantic.danger.solid, SemanticStatus::Danger, "Critical")
        }
        DiagnosticSeverity::Warning => {
            (theme.semantic.warning.solid, SemanticStatus::Warning, "Warning")
        }
        DiagnosticSeverity::Info => (theme.semantic.info.solid, SemanticStatus::Info, "Info"),
    };

    let mut container_rows: Vec<AnyElement> = Vec::new();
    for c in &diagnostics.containers {
        let is_interesting = c.restart_count > 0
            || !c.ready
            || c.waiting_reason.is_some()
            || c.last_termination_reason.is_some()
            || c.current_termination_reason.is_some();
        if !is_interesting {
            continue;
        }
        let kind_tag = if c.is_init { "Init container" } else { "Container" };
        let mut details: Vec<AnyElement> = Vec::new();
        if let Some(term) = format_container_termination_summary(c) {
            details.push(
                apply_text_step(div(), theme.typography.size_xs)
                    .text_color(theme.text.secondary)
                    .child(format!("• Last termination: {term}"))
                    .into_any_element(),
            );
        }
        if let Some(reason) = c.waiting_reason.as_deref() {
            let line = match c.waiting_message.as_deref() {
                Some(msg) => format!("• Waiting: {reason} — {msg}"),
                None => format!("• Waiting: {reason}"),
            };
            details.push(
                apply_text_step(div(), theme.typography.size_xs)
                    .text_color(theme.text.secondary)
                    .child(line)
                    .into_any_element(),
            );
        } else if let Some(reason) = c.current_termination_reason.as_deref()
            && let Some(code) = c.current_exit_code
            && code != 0
        {
            details.push(
                apply_text_step(div(), theme.typography.size_xs)
                    .text_color(theme.text.secondary)
                    .child(format!("• Terminated: {reason} (Exit {code})"))
                    .into_any_element(),
            );
        }

        container_rows.push(
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap_0p5()
                .child(
                    apply_text_step(div(), theme.typography.size_xs)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text.primary)
                        .child(format!(
                            "{kind_tag}: {} (restarts: {})",
                            c.name, c.restart_count
                        )),
                )
                .children(details)
                .into_any_element(),
        );
    }

    let prev_container = diagnostics.primary_previous_logs_container.clone();
    let total_warnings = diagnostics.total_warning_count;
    let inline_warnings_len = diagnostics.recent_warnings.len().min(3);
    let extra_warnings = total_warnings.saturating_sub(inline_warnings_len);

    let on_prev = callbacks.on_open_previous_logs;
    let on_events = callbacks.on_open_events_tab;
    let on_refresh = callbacks.on_refresh;

    Some(
        div()
            .w_full()
            .p_3()
            .rounded_md()
            .bg(theme.surface.bg_card)
            .border_1()
            .border_color(accent)
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        apply_text_step(div(), theme.typography.size_3xs)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(accent)
                            .child("DIAGNOSTICS"),
                    )
                    .child(render_status_badge(
                        badge_label,
                        badge_status,
                        StatusBadgeVariant::Pill,
                        theme,
                    )),
            )
            .child(
                apply_text_step(div(), theme.typography.size_xs)
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.text.primary)
                    .child(diagnostics.headline.clone()),
            )
            .when(!container_rows.is_empty(), |el| {
                el.child(div().flex().flex_col().gap_1p5().children(container_rows))
            })
            .when(!diagnostics.failing_probes.is_empty(), |el| {
                el.child(
                    div().flex().flex_col().gap_0p5().children(
                        diagnostics.failing_probes.iter().take(3).map(|probe| {
                            apply_text_step(div(), theme.typography.size_xs)
                                .text_color(theme.text.secondary)
                                .child(format!(
                                    "• {} probe (×{} · {}): {}",
                                    probe.probe_type,
                                    probe.count,
                                    probe.last_seen_age,
                                    probe.message
                                ))
                        }),
                    ),
                )
            })
            .when(!diagnostics.condition_issues.is_empty(), |el| {
                el.child(
                    div().flex().flex_col().gap_0p5().children(
                        diagnostics.condition_issues.iter().map(|cond| {
                            let msg = cond
                                .message
                                .as_deref()
                                .or(cond.reason.as_deref())
                                .unwrap_or("Condition is not ready");
                            apply_text_step(div(), theme.typography.size_xs)
                                .text_color(theme.text.secondary)
                                .child(format!("• {}={}: {msg}", cond.condition_type, cond.status))
                        }),
                    ),
                )
            })
            .when(!diagnostics.recent_warnings.is_empty(), |el| {
                el.child(
                    div()
                        .w_full()
                        .pt_1()
                        .border_t_1()
                        .border_color(theme.border.subtle)
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            apply_text_step(div(), theme.typography.size_3xs)
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text.muted)
                                .child(format!("Recent Warning Events ({total_warnings})")),
                        )
                        .children(
                            diagnostics
                                .recent_warnings
                                .iter()
                                .take(3)
                                .map(|ev| {
                                    apply_text_step(div(), theme.typography.size_xs)
                                        .text_color(theme.text.secondary)
                                        .truncate()
                                        .child(format!(
                                            "[Warning] {} (×{} · {}) {}",
                                            ev.reason, ev.count, ev.time, ev.message
                                        ))
                                }),
                        )
                        .when(extra_warnings > 0, |el| {
                            el.child(
                                apply_text_step(div(), theme.typography.size_3xs)
                                    .text_color(theme.text.muted)
                                    .child(format!("+{extra_warnings} more warning event(s)")),
                            )
                        }),
                )
            })
            .child(
                div()
                    .w_full()
                    .pt_1()
                    .flex()
                    .items_center()
                    .flex_wrap()
                    .gap_2()
                    .when_some(prev_container, |el, container| {
                        let label = format!("Previous Logs ({container})");
                        let container_for_cb = container.clone();
                        el.child(
                            Button::new("diag-prev-logs")
                                .outline()
                                .xsmall()
                                .label(label)
                                .on_click(move |_, window, cx| {
                                    on_prev(container_for_cb.clone(), window, cx);
                                }),
                        )
                    })
                    .child(
                        Button::new("diag-all-events")
                            .ghost()
                            .xsmall()
                            .label(if total_warnings > 0 {
                                format!("All Events ({total_warnings} warnings)")
                            } else {
                                "All Events".to_string()
                            })
                            .on_click(move |_, window, cx| on_events(window, cx)),
                    )
                    .child(
                        Button::new("diag-refresh")
                            .ghost()
                            .xsmall()
                            .label("Refresh")
                            .on_click(move |_, window, cx| on_refresh(window, cx)),
                    ),
            )
            .into_any_element(),
    )
}

pub fn render_relationships_section(
    status: DrawerContextLoadStatus,
    snapshot: Option<&ResourceContextSnapshot>,
    error: Option<&str>,
    on_navigate: RelatedTargetCallback,
    on_retry: PodDiagnosticsActionCallback,
    theme: &OrbitTheme,
) -> AnyElement {
    let body = match status {
        DrawerContextLoadStatus::Idle | DrawerContextLoadStatus::Loading => div()
            .w_full()
            .flex()
            .items_center()
            .gap_2()
            .py_1()
            .child(Spinner::new().xsmall())
            .child(
                apply_text_step(div(), theme.typography.size_xs)
                    .text_color(theme.text.muted)
                    .child("Resolving connected resources..."),
            )
            .into_any_element(),
        DrawerContextLoadStatus::Error => {
            let msg = error.unwrap_or("Failed to load connected resources");
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap_2()
                .child(Alert::error("relationships-error", msg.to_string()).xsmall())
                .child(
                    div().flex().items_center().child(
                        Button::new("relationships-retry")
                            .outline()
                            .xsmall()
                            .label("Retry")
                            .on_click(move |_, window, cx| on_retry(window, cx)),
                    ),
                )
                .into_any_element()
        }
        DrawerContextLoadStatus::Loaded => {
            let Some(snap) = snapshot else {
                return div().into_any_element();
            };
            let grouped = group_relationships(&snap.relationships);
            if grouped.is_empty() && snap.partial_warnings.is_empty() {
                apply_text_step(div(), theme.typography.size_xs)
                    .text_color(theme.text.muted)
                    .child("No connected resources found.")
                    .into_any_element()
            } else {
                let is_chain = |g: RelationshipGroup| {
                    matches!(g, RelationshipGroup::Upstream | RelationshipGroup::Ownership)
                };
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap_1p5()
                    .children(grouped.into_iter().map(|(group, items)| {
                        let show_arrow = is_chain(group);
                        let mut chips: Vec<AnyElement> = Vec::new();
                        for (idx, rel) in items.iter().enumerate() {
                            if show_arrow && idx > 0 {
                                chips.push(
                                    apply_text_step(div(), theme.typography.size_3xs)
                                        .text_color(theme.text.muted)
                                        .child("▸")
                                        .into_any_element(),
                                );
                            }
                            let meta = resource_kind_meta_from_str(&rel.kind, theme);
                            let label = SharedString::from(format!("{}: {}", meta.label, rel.name));
                            let target = resource_drawer_target_for_related_ref(rel);
                            let chip_id = SharedString::from(format!(
                                "rel-{}-{}-{}-{}",
                                relationship_group_label(group),
                                meta.label,
                                rel.name,
                                idx
                            ));
                            let on_nav = on_navigate.clone();
                            let chip = Button::new(chip_id)
                                .ghost()
                                .xsmall()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_1()
                                        .child(render_icon(meta.icon, px(12.0), meta.color))
                                        .child(label),
                                )
                                .when_some(target, |btn, t| {
                                    btn.on_click(move |_, window, cx| {
                                        on_nav(t.clone(), window, cx);
                                    })
                                });
                            chips.push(chip.into_any_element());
                        }
                        if group == RelationshipGroup::Targets && snap.truncated_pod_count > 0 {
                            chips.push(
                                apply_text_step(div(), theme.typography.size_3xs)
                                    .px_1p5()
                                    .py_0p5()
                                    .rounded_sm()
                                    .bg(theme.surface.bg_card)
                                    .text_color(theme.text.muted)
                                    .child(format!("+{} more pod(s)", snap.truncated_pod_count))
                                    .into_any_element(),
                            );
                        }

                        div()
                            .w_full()
                            .flex()
                            .items_start()
                            .gap_2()
                            .child(
                                apply_text_step(div(), theme.typography.size_3xs)
                                    .w(px(96.0))
                                    .flex_shrink_0()
                                    .pt_1()
                                    .text_color(theme.text.muted)
                                    .child(relationship_group_label(group)),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .items_center()
                                    .flex_wrap()
                                    .gap_1()
                                    .children(chips),
                            )
                    }))
                    .when(!snap.partial_warnings.is_empty(), |el| {
                        el.child(
                            apply_text_step(div(), theme.typography.size_3xs)
                                .text_color(theme.text.muted)
                                .child(format!(
                                    "Some links unavailable: {}",
                                    snap.partial_warnings.join(", ")
                                )),
                        )
                    })
                    .into_any_element()
            }
        }
    };

    div()
        .w_full()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            apply_text_step(div(), theme.typography.size_3xs)
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text.muted)
                .child("RELATIONSHIPS"),
        )
        .child(body)
        .into_any_element()
}

#[cfg(test)]
#[path = "../tests/pod_diagnostics.rs"]
mod tests;
