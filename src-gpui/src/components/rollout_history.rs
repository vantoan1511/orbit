use std::rc::Rc;

use gpui::component::{
    Sizable as _,
    button::{Button, ButtonVariants as _},
};
use gpui::{AnyElement, App, FontWeight, SharedString, Window, div, prelude::*, px};
use lucide_icons::Icon;
use orbit_core::kubernetes::rollouts::{RolloutHistorySnapshot, RolloutRevisionInfo};

use crate::components::resource_drawer::RolloutHistoryLoadStatus;
use crate::components::status_badge::{
    SemanticStatus, StatusBadgeVariant, render_status_badge,
};
use crate::icons::render_icon;
use crate::theme::OrbitTheme;

pub type RolloutVoidCallback = Rc<dyn Fn(&mut Window, &mut App)>;
pub type RolloutRevisionCallback = Rc<dyn Fn(&RolloutRevisionInfo, &mut Window, &mut App)>;

pub struct RolloutHistoryCallbacks {
    pub on_refresh: RolloutVoidCallback,
    pub on_toggle_pause: Option<RolloutVoidCallback>,
    pub on_rollback: RolloutRevisionCallback,
}

pub fn can_rollback_revision(revision: &RolloutRevisionInfo) -> bool {
    !revision.is_current
}

pub fn format_revision_images(images: &[String]) -> String {
    if images.is_empty() {
        "—".to_string()
    } else {
        images.join(", ")
    }
}

pub fn render_rollout_history_tab(
    status: RolloutHistoryLoadStatus,
    snapshot: Option<&RolloutHistorySnapshot>,
    error: Option<&str>,
    theme: &OrbitTheme,
    callbacks: RolloutHistoryCallbacks,
) -> AnyElement {
    let content = match status {
        RolloutHistoryLoadStatus::Idle | RolloutHistoryLoadStatus::Loading => div()
            .flex_1()
            .min_h_0()
            .flex()
            .items_center()
            .justify_center()
            .gap_2()
            .p_6()
            .text_xs()
            .text_color(theme.text.muted)
            .child(render_icon(
                Icon::LoaderCircle,
                px(14.0),
                theme.text.muted,
            ))
            .child("Loading rollout history...")
            .into_any_element(),
        RolloutHistoryLoadStatus::Error => {
            let on_retry = callbacks.on_refresh.clone();
            div()
                .flex_1()
                .min_h_0()
                .p_4()
                .flex()
                .flex_col()
                .gap_3()
                .child(
                    div()
                        .p_3()
                        .rounded_md()
                        .border_1()
                        .border_color(theme.semantic.danger.solid)
                        .bg(theme.semantic.danger.soft)
                        .text_xs()
                        .text_color(theme.semantic.danger.solid)
                        .child(
                            error
                                .unwrap_or("Failed to load rollout history.")
                                .to_string(),
                        ),
                )
                .child(
                    div().child(
                        Button::new("rollout-history-retry-btn")
                            .label("Retry")
                            .small()
                            .on_click(move |_, window, cx| {
                                on_retry(window, cx);
                            }),
                    ),
                )
                .into_any_element()
        }
        RolloutHistoryLoadStatus::Loaded => {
            let Some(snap) = snapshot else {
                return render_empty_state(theme, callbacks.on_refresh);
            };
            render_loaded_snapshot(snap, theme, callbacks)
        }
    };

    div()
        .w_full()
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .child(content)
        .into_any_element()
}

fn render_empty_state(theme: &OrbitTheme, on_refresh: RolloutVoidCallback) -> AnyElement {
    div()
        .p_6()
        .flex()
        .flex_col()
        .items_start()
        .gap_3()
        .text_xs()
        .text_color(theme.text.muted)
        .child("No rollout revisions found for this workload.")
        .child(
            Button::new("rollout-history-empty-refresh")
                .label("Refresh")
                .small()
                .on_click(move |_, window, cx| {
                    on_refresh(window, cx);
                }),
        )
        .into_any_element()
}

fn render_loaded_snapshot(
    snapshot: &RolloutHistorySnapshot,
    theme: &OrbitTheme,
    callbacks: RolloutHistoryCallbacks,
) -> AnyElement {
    let header_title = if snapshot.supports_pause {
        if snapshot.paused {
            "Rollout Status: Paused"
        } else {
            "Rollout Status: Active"
        }
    } else {
        "ControllerRevisions"
    };

    let mut controls = div().flex().flex_row().items_center().gap_2();
    if snapshot.supports_pause
        && let Some(on_toggle_pause) = callbacks.on_toggle_pause.clone()
    {
        let label = if snapshot.paused {
            "Resume Rollout"
        } else {
            "Pause Rollout"
        };
        let btn = Button::new("rollout-pause-resume-btn")
            .label(label)
            .xsmall()
            .on_click(move |_, window, cx| {
                on_toggle_pause(window, cx);
            });
        controls = controls.child(btn);
    }

    let on_refresh = callbacks.on_refresh.clone();
    controls = controls.child(
        Button::new("rollout-history-refresh-btn")
            .label("Refresh")
            .xsmall()
            .ghost()
            .on_click(move |_, window, cx| {
                on_refresh(window, cx);
            }),
    );

    let mut toolbar = div()
        .w_full()
        .px_4()
        .py_2p5()
        .border_b_1()
        .border_color(theme.border.subtle)
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text.primary)
                        .child(header_title),
                )
                .child(controls),
        );

    if snapshot.supports_pause && snapshot.paused {
        toolbar = toolbar.child(
            div()
                .text_xs()
                .text_color(theme.semantic.warning.solid)
                .child("New pod template changes will not roll out until resumed."),
        );
    }

    let body = if snapshot.revisions.is_empty() {
        render_empty_state(theme, callbacks.on_refresh)
    } else {
        let mut list = div()
            .id("rollout-revisions-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col();

        for (idx, rev) in snapshot.revisions.iter().enumerate() {
            let rev_clone = rev.clone();
            let on_rollback = callbacks.on_rollback.clone();

            let mut title_row = div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text.primary)
                                .child(format!("Rev #{}", rev.revision)),
                        )
                        .when(rev.is_current, |d| {
                            d.child(render_status_badge(
                                "Current",
                                SemanticStatus::Success,
                                StatusBadgeVariant::Pill,
                                theme,
                            ))
                        }),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .text_xs()
                        .text_color(theme.text.muted)
                        .child(rev.source_name.clone())
                        .child(rev.age.clone()),
                );

            if let Some(replicas) = rev.replicas {
                title_row = title_row.child(
                    div()
                        .text_xs()
                        .text_color(theme.text.muted)
                        .child(format!("{replicas} pod(s)")),
                );
            }

            let mut meta_col = div().flex_1().min_w_0().flex().flex_col().gap_0p5().child(
                div()
                    .text_xs()
                    .font_family(theme.typography.mono_family.clone())
                    .text_color(theme.text.secondary)
                    .child(format!("Images: {}", format_revision_images(&rev.images))),
            );
            if let Some(cause) = &rev.change_cause {
                meta_col = meta_col.child(
                    div()
                        .text_xs()
                        .text_color(theme.text.muted)
                        .child(format!("Cause: {cause}")),
                );
            }

            let mut footer_row = div()
                .flex()
                .flex_row()
                .items_end()
                .justify_between()
                .gap_2()
                .child(meta_col);

            if can_rollback_revision(rev) {
                footer_row = footer_row.child(
                    Button::new(SharedString::from(format!("rollback-rev-{}", rev.revision)))
                        .label("Rollback...")
                        .xsmall()
                        .on_click(move |_, window, cx| {
                            on_rollback(&rev_clone, window, cx);
                        }),
                );
            }

            list = list.child(
                div()
                    .id(("rollout-revision-row", idx))
                    .w_full()
                    .px_4()
                    .py_2p5()
                    .border_b_1()
                    .border_color(theme.border.subtle)
                    .flex()
                    .flex_col()
                    .gap_1p5()
                    .child(title_row)
                    .child(footer_row),
            );
        }

        list.into_any_element()
    };

    div()
        .w_full()
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .child(toolbar)
        .child(body)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use orbit_core::kubernetes::rollouts::RolloutRevisionSourceKind;

    fn sample_revision(revision: i64, is_current: bool, images: Vec<&str>) -> RolloutRevisionInfo {
        RolloutRevisionInfo {
            revision,
            source_kind: RolloutRevisionSourceKind::ReplicaSet,
            source_name: format!("api-rev{revision}"),
            age: "2h".to_string(),
            is_current,
            replicas: Some(if is_current { 2 } else { 0 }),
            images: images.into_iter().map(ToString::to_string).collect(),
            containers: Vec::new(),
            change_cause: None,
            template_yaml: String::new(),
            rollback_patch: serde_json::json!({}),
        }
    }

    #[test]
    fn test_rollout_history_rollback_eligibility_and_image_summary() {
        let current = sample_revision(3, true, vec!["api:v1.4.2"]);
        let previous = sample_revision(2, false, vec!["api:v1.4.1", "sidecar:v2"]);
        let empty_img = sample_revision(1, false, Vec::new());

        assert!(!can_rollback_revision(&current));
        assert!(can_rollback_revision(&previous));
        assert_eq!(format_revision_images(&current.images), "api:v1.4.2");
        assert_eq!(
            format_revision_images(&previous.images),
            "api:v1.4.1, sidecar:v2"
        );
        assert_eq!(format_revision_images(&empty_img.images), "—");
    }
}
