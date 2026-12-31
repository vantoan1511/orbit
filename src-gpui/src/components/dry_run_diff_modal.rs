use gpui::component::dialog::DialogFooter;
use gpui::{AnyElement, FontWeight, Rgba, div, prelude::*, px};
use lucide_icons::Icon;
use orbit_core::kubernetes::yaml_diff::{
    DiffLine, DiffLineKind, YamlDiff, build_side_by_side_rows,
};
use orbit_ui::{Button, ButtonSize, ButtonVariant};
use serde_json::Value;

use crate::components::confirm_dialog::{
    ConfirmDialogCallback, format_dialog_target, render_dialog_error_box, render_dialog_footer,
    render_dialog_header,
};
use crate::icons::render_icon;
use crate::navigation::EditTabTarget;
use crate::theme::OrbitTheme;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DryRunDiffViewMode {
    #[default]
    Unified,
    SideBySide,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DryRunDiffStatus {
    Validating,
    Ready(YamlDiff),
    Error { message: String, is_conflict: bool },
}

#[derive(Debug, Clone)]
pub struct DryRunDiffModalState {
    pub request_id: u64,
    pub target: EditTabTarget,
    pub payload: Value,
    pub resolved_create_namespace: Option<String>,
    pub view_mode: DryRunDiffViewMode,
    pub status: DryRunDiffStatus,
}

impl DryRunDiffModalState {
    pub fn new(
        request_id: u64,
        target: EditTabTarget,
        payload: Value,
        resolved_create_namespace: Option<String>,
    ) -> Self {
        Self {
            request_id,
            target,
            payload,
            resolved_create_namespace,
            view_mode: DryRunDiffViewMode::Unified,
            status: DryRunDiffStatus::Validating,
        }
    }

    pub fn apply_ready(&mut self, request_id: u64, diff: YamlDiff) -> bool {
        if self.request_id != request_id {
            return false;
        }
        self.status = DryRunDiffStatus::Ready(diff);
        true
    }

    pub fn apply_failed(&mut self, request_id: u64, message: String, is_conflict: bool) -> bool {
        if self.request_id != request_id {
            return false;
        }
        self.status = DryRunDiffStatus::Error {
            message,
            is_conflict,
        };
        true
    }

    pub fn set_view_mode(&mut self, mode: DryRunDiffViewMode) {
        self.view_mode = mode;
    }

    pub fn begin_retry(&mut self, next_request_id: u64) {
        self.request_id = next_request_id;
        self.status = DryRunDiffStatus::Validating;
    }

    pub fn can_apply(&self) -> bool {
        matches!(self.status, DryRunDiffStatus::Ready(_))
    }

    pub fn is_validating(&self) -> bool {
        matches!(self.status, DryRunDiffStatus::Validating)
    }

    pub fn title(&self) -> String {
        let action = if self.target.is_create() {
            "Preview Create"
        } else {
            "Preview Changes"
        };
        let ns = self
            .resolved_create_namespace
            .as_deref()
            .or(self.target.namespace.as_deref())
            .unwrap_or_default();
        let target_label = if self.target.name.trim().is_empty() {
            self.payload
                .get("metadata")
                .and_then(|m| m.get("name"))
                .and_then(Value::as_str)
                .unwrap_or(&self.target.name)
        } else {
            &self.target.name
        };
        format!(
            "{action} — {} {}",
            self.target.kind,
            format_dialog_target(ns, target_label)
        )
    }

    pub fn submit_label(&self) -> &'static str {
        match &self.status {
            DryRunDiffStatus::Validating => "Apply ...",
            DryRunDiffStatus::Ready(_) if self.target.is_create() => "Create Resource",
            DryRunDiffStatus::Ready(_) => "Apply Changes",
            DryRunDiffStatus::Error { .. } => "Retry",
        }
    }
}

#[derive(Clone)]
pub struct DryRunDiffModalCallbacks {
    pub on_close: ConfirmDialogCallback,
    pub on_apply: ConfirmDialogCallback,
    pub on_retry: ConfirmDialogCallback,
    pub on_set_mode_unified: ConfirmDialogCallback,
    pub on_set_mode_side_by_side: ConfirmDialogCallback,
}

fn line_colors(kind: DiffLineKind, theme: &OrbitTheme) -> (Rgba, Rgba, &'static str) {
    match kind {
        DiffLineKind::Added => (
            theme.semantic.success.soft,
            theme.semantic.success.solid,
            "+",
        ),
        DiffLineKind::Removed => (theme.semantic.danger.soft, theme.semantic.danger.solid, "-"),
        DiffLineKind::Context => (Rgba { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }, theme.text.primary, " "),
    }
}

pub(crate) fn render_unified_diff(diff: &YamlDiff, theme: &OrbitTheme) -> AnyElement {
    let mono = theme.typography.mono_family.clone();
    let mut container = div()
        .w_full()
        .flex()
        .flex_col()
        .font_family(mono)
        .text_xs();

    for (idx, line) in diff.lines.iter().enumerate() {
        let (bg, fg, marker) = line_colors(line.kind, theme);
        let line_no = line
            .new_line
            .or(line.old_line)
            .map(|n| format!("{n:>4}"))
            .unwrap_or_else(|| "    ".to_string());
        container = container.child(
            div()
                .id(("dry-run-diff-line", idx))
                .w_full()
                .px_2()
                .py_px()
                .bg(bg)
                .flex()
                .flex_row()
                .items_start()
                .gap_2()
                .whitespace_nowrap()
                .child(
                    div()
                        .w(px(36.0))
                        .flex_shrink_0()
                        .text_color(theme.text.muted)
                        .child(line_no),
                )
                .child(
                    div()
                        .w(px(12.0))
                        .flex_shrink_0()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(fg)
                        .child(marker),
                )
                .child(div().flex_1().text_color(fg).child(line.content.clone())),
        );
    }

    container.into_any_element()
}

fn render_side_by_side_cell(
    cell_id: (&'static str, usize),
    line: Option<&DiffLine>,
    is_left: bool,
    theme: &OrbitTheme,
) -> AnyElement {
    let Some(line) = line else {
        return div()
            .id(cell_id)
            .flex_1()
            .min_w_0()
            .px_2()
            .py_px()
            .bg(theme.surface.bg_panel)
            .child(" ")
            .into_any_element();
    };
    let (bg, fg, marker) = line_colors(line.kind, theme);
    let line_no = if is_left {
        line.old_line
    } else {
        line.new_line
    }
    .map(|n| format!("{n:>4}"))
    .unwrap_or_else(|| "    ".to_string());
    div()
        .id(cell_id)
        .flex_1()
        .min_w_0()
        .px_2()
        .py_px()
        .bg(bg)
        .flex()
        .flex_row()
        .gap_1p5()
        .whitespace_nowrap()
        .overflow_x_hidden()
        .child(
            div()
                .w(px(34.0))
                .flex_shrink_0()
                .text_color(theme.text.muted)
                .child(line_no),
        )
        .child(
            div()
                .w(px(10.0))
                .flex_shrink_0()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(fg)
                .child(marker),
        )
        .child(div().flex_1().text_color(fg).child(line.content.clone()))
        .into_any_element()
}

pub(crate) fn render_side_by_side_diff(diff: &YamlDiff, theme: &OrbitTheme) -> AnyElement {
    let rows = build_side_by_side_rows(diff);
    let mono = theme.typography.mono_family.clone();
    let mut container = div()
        .w_full()
        .flex()
        .flex_col()
        .font_family(mono)
        .text_xs();

    for (idx, row) in rows.iter().enumerate() {
        container = container.child(
            div()
                .w_full()
                .flex()
                .flex_row()
                .border_b_1()
                .border_color(theme.border.subtle)
                .child(render_side_by_side_cell(
                    ("dry-run-diff-left", idx),
                    row.left.as_ref(),
                    true,
                    theme,
                ))
                .child(
                    div()
                        .w(px(1.0))
                        .flex_shrink_0()
                        .bg(theme.border.default),
                )
                .child(render_side_by_side_cell(
                    ("dry-run-diff-right", idx),
                    row.right.as_ref(),
                    false,
                    theme,
                )),
        );
    }

    container.into_any_element()
}

pub(crate) fn render_mode_toggle(
    mode: DryRunDiffViewMode,
    on_unified: ConfirmDialogCallback,
    on_side_by_side: ConfirmDialogCallback,
) -> AnyElement {
    let unified_btn = Button::new("dry-run-diff-mode-unified", "Unified")
        .variant(if mode == DryRunDiffViewMode::Unified {
            ButtonVariant::Primary
        } else {
            ButtonVariant::Ghost
        })
        .size(ButtonSize::Xs)
        .on_click(move |_, window, cx| {
            on_unified(window, cx);
        });
    let sbs_btn = Button::new("dry-run-diff-mode-side-by-side", "Side-by-Side")
        .variant(if mode == DryRunDiffViewMode::SideBySide {
            ButtonVariant::Primary
        } else {
            ButtonVariant::Ghost
        })
        .size(ButtonSize::Xs)
        .on_click(move |_, window, cx| {
            on_side_by_side(window, cx);
        });

    div()
        .flex()
        .flex_row()
        .items_center()
        .gap_1()
        .child(unified_btn)
        .child(sbs_btn)
        .into_any_element()
}

fn render_error_footer(
    theme: &OrbitTheme,
    on_back: ConfirmDialogCallback,
    on_retry: ConfirmDialogCallback,
) -> AnyElement {
    let back_btn = Button::new("dry-run-back-to-editor-btn", "Back to Editor")
        .size(ButtonSize::Sm)
        .on_click(move |_, window, cx| {
            on_back(window, cx);
        });
    let retry_btn = Button::new("dry-run-retry-btn", "Retry")
        .variant(ButtonVariant::Primary)
        .size(ButtonSize::Sm)
        .on_click(move |_, window, cx| {
            on_retry(window, cx);
        });

    DialogFooter::new()
        .px_5()
        .py_3()
        .border_t_1()
        .border_color(theme.border.default)
        .child(back_btn)
        .child(retry_btn)
        .into_any_element()
}

pub fn render_dry_run_diff_modal(
    state: &DryRunDiffModalState,
    theme: &OrbitTheme,
    callbacks: &DryRunDiffModalCallbacks,
) -> AnyElement {
    let header = render_dialog_header(
        Icon::FileDiff,
        theme.accent.accent,
        state.title(),
        theme,
        Some(callbacks.on_close.clone()),
    );

    let body = match &state.status {
        DryRunDiffStatus::Validating => div()
            .px_5()
            .py_10()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_2()
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .text_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.text.primary)
                    .child(render_icon(
                        Icon::LoaderCircle,
                        px(15.0),
                        theme.text.muted,
                    ))
                    .child("Running server-side dry-run..."),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(theme.text.muted)
                    .child("Validating manifest against the cluster API server"),
            )
            .into_any_element(),
        DryRunDiffStatus::Ready(diff) => {
            let summary = if diff.is_create {
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .text_xs()
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.text.primary)
                            .child("New resource"),
                    )
                    .child(
                        div()
                            .text_color(theme.semantic.success.solid)
                            .child(format!("+{} lines", diff.added_count)),
                    )
            } else {
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_3()
                    .text_xs()
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.semantic.success.solid)
                            .child(format!("+{} added", diff.added_count)),
                    )
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.semantic.danger.solid)
                            .child(format!("-{} removed", diff.removed_count)),
                    )
            };

            let diff_view = if !diff.is_create && diff.added_count == 0 && diff.removed_count == 0 {
                div()
                    .px_4()
                    .py_8()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .text_color(theme.text.muted)
                    .child("No changes detected")
                    .into_any_element()
            } else {
                match state.view_mode {
                    DryRunDiffViewMode::Unified => render_unified_diff(diff, theme),
                    DryRunDiffViewMode::SideBySide => render_side_by_side_diff(diff, theme),
                }
            };

            div()
                .px_5()
                .py_4()
                .flex()
                .flex_col()
                .gap_3()
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .child(summary)
                        .child(render_mode_toggle(
                            state.view_mode,
                            callbacks.on_set_mode_unified.clone(),
                            callbacks.on_set_mode_side_by_side.clone(),
                        )),
                )
                .child(
                    div()
                        .id("dry-run-diff-scroll-container")
                        .w_full()
                        .max_h(px(420.0))
                        .min_h(px(160.0))
                        .overflow_y_scroll()
                        .overflow_x_scroll()
                        .rounded(theme.style.radius_control)
                        .border_1()
                        .border_color(theme.border.default)
                        .bg(theme.surface.bg_panel)
                        .child(diff_view),
                )
                .into_any_element()
        }
        DryRunDiffStatus::Error {
            message,
            is_conflict,
        } => {
            let formatted = if *is_conflict {
                format!("Resource version conflict (HTTP 409): {message}")
            } else {
                message.clone()
            };
            div()
                .px_5()
                .py_4()
                .flex()
                .flex_col()
                .gap_3()
                .when(*is_conflict, |el| {
                    el.child(
                        div()
                            .px_2p5()
                            .py_1()
                            .rounded(theme.style.radius_control)
                            .bg(theme.semantic.warning.soft)
                            .text_color(theme.semantic.warning.solid)
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .child("Conflict detected — resource changed on the cluster"),
                    )
                })
                .child(render_dialog_error_box(&formatted))
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.text.muted)
                        .child("No changes were applied to the cluster."),
                )
                .into_any_element()
        }
    };

    let footer = match &state.status {
        DryRunDiffStatus::Error { .. } => render_error_footer(
            theme,
            callbacks.on_close.clone(),
            callbacks.on_retry.clone(),
        ),
        _ => render_dialog_footer(
            state.submit_label(),
            state.can_apply(),
            state.is_validating(),
            false,
            theme,
            callbacks.on_close.clone(),
            callbacks.on_apply.clone(),
        ),
    };

    div()
        .id("dry-run-diff-modal-card")
        .w_full()
        .flex()
        .flex_col()
        .overflow_hidden()
        .child(header)
        .child(body)
        .child(footer)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use orbit_core::kubernetes::yaml_diff::compute_yaml_diff;
    use serde_json::json;

    fn sample_target() -> EditTabTarget {
        EditTabTarget::new_edit("Deployment", Some("default".to_string()), "nginx")
    }

    #[test]
    fn test_dry_run_modal_transitions_and_stale_request_guard() {
        let mut state = DryRunDiffModalState::new(10, sample_target(), json!({}), None);
        assert!(state.is_validating());
        assert!(!state.can_apply());
        assert_eq!(state.view_mode, DryRunDiffViewMode::Unified);

        let diff = compute_yaml_diff("replicas: 2\n", "replicas: 4\n", false);
        assert!(!state.apply_ready(9, diff.clone()));
        assert!(state.is_validating());

        assert!(state.apply_ready(10, diff));
        assert!(state.can_apply());
        assert!(!state.is_validating());
        assert_eq!(state.submit_label(), "Apply Changes");

        state.set_view_mode(DryRunDiffViewMode::SideBySide);
        assert_eq!(state.view_mode, DryRunDiffViewMode::SideBySide);

        state.begin_retry(11);
        assert_eq!(state.request_id, 11);
        assert!(state.is_validating());
        assert!(!state.can_apply());

        assert!(!state.apply_failed(10, "stale".to_string(), false));
        assert!(state.is_validating());

        assert!(state.apply_failed(11, "HTTP 422 Invalid".to_string(), false));
        assert!(!state.can_apply());
        assert_eq!(state.submit_label(), "Retry");
    }

    #[test]
    fn test_dry_run_modal_create_title_and_label() {
        let target = EditTabTarget::new_create("ConfigMap", Some("default".to_string()));
        let mut state = DryRunDiffModalState::new(
            1,
            target,
            json!({ "metadata": { "name": "app-config" } }),
            Some("default".to_string()),
        );
        assert_eq!(state.title(), "Preview Create — ConfigMap default/app-config");
        let diff = compute_yaml_diff("", "apiVersion: v1\nkind: ConfigMap\n", true);
        assert!(state.apply_ready(1, diff));
        assert!(state.can_apply());
        assert_eq!(state.submit_label(), "Create Resource");
    }
}
