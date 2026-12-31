use gpui::component::dialog::DialogFooter;
use gpui::{AnyElement, FontWeight, div, prelude::*, px};
use lucide_icons::Icon;
use orbit_core::kubernetes::yaml_diff::YamlDiff;
use orbit_ui::{Button, ButtonSize, ButtonVariant};
use serde_json::Value;

use crate::components::confirm_dialog::{
    ConfirmDialogCallback, format_dialog_target, render_dialog_error_box, render_dialog_header,
};
use crate::components::dry_run_diff_modal::{
    DryRunDiffViewMode, render_mode_toggle, render_side_by_side_diff, render_unified_diff,
};
use crate::theme::OrbitTheme;

#[derive(Debug, Clone)]
pub struct RollbackDiffModalState {
    pub cluster_id: String,
    pub kind: String,
    pub namespace: String,
    pub name: String,
    pub current_revision: Option<i64>,
    pub target_revision: i64,
    pub source_name: String,
    pub change_cause: Option<String>,
    pub rollback_patch: Value,
    pub diff: YamlDiff,
    pub view_mode: DryRunDiffViewMode,
    pub submitting: bool,
    pub error: Option<String>,
}

impl RollbackDiffModalState {
    pub fn title(&self) -> String {
        format!(
            "Rollback {} {} to Revision #{}",
            self.kind,
            format_dialog_target(&self.namespace, &self.name),
            self.target_revision
        )
    }

    pub fn subtitle(&self) -> String {
        match self.current_revision {
            Some(cur) => format!(
                "Comparing current pod template (Rev #{cur}) -> target template (Rev #{})",
                self.target_revision
            ),
            None => format!(
                "Comparing current pod template -> target template (Rev #{})",
                self.target_revision
            ),
        }
    }

    pub fn confirm_label(&self) -> String {
        if self.submitting {
            "Rolling back...".to_string()
        } else {
            format!("Rollback to Rev #{}", self.target_revision)
        }
    }

    pub fn set_view_mode(&mut self, mode: DryRunDiffViewMode) {
        self.view_mode = mode;
    }

    pub fn matches_target(&self, kind: &str, namespace: &str, name: &str) -> bool {
        self.kind == kind && self.namespace == namespace && self.name == name
    }
}

pub struct RollbackDiffModalCallbacks {
    pub on_close: ConfirmDialogCallback,
    pub on_confirm: ConfirmDialogCallback,
    pub on_set_unified: ConfirmDialogCallback,
    pub on_set_side_by_side: ConfirmDialogCallback,
}

pub fn render_rollback_diff_modal(
    state: &RollbackDiffModalState,
    theme: &OrbitTheme,
    callbacks: &RollbackDiffModalCallbacks,
) -> AnyElement {
    let header = render_dialog_header(
        Icon::History,
        theme.accent.accent,
        state.title(),
        theme,
        (!state.submitting).then(|| callbacks.on_close.clone()),
    );

    let summary = div()
        .flex()
        .flex_row()
        .items_center()
        .gap_3()
        .text_xs()
        .child(
            div()
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.semantic.success.solid)
                .child(format!("+{} added", state.diff.added_count)),
        )
        .child(
            div()
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.semantic.danger.solid)
                .child(format!("-{} removed", state.diff.removed_count)),
        );

    let diff_view = if state.diff.added_count == 0 && state.diff.removed_count == 0 {
        div()
            .px_4()
            .py_6()
            .text_xs()
            .text_color(theme.text.muted)
            .child("Target revision matches the current pod template.")
            .into_any_element()
    } else {
        match state.view_mode {
            DryRunDiffViewMode::Unified => render_unified_diff(&state.diff, theme),
            DryRunDiffViewMode::SideBySide => render_side_by_side_diff(&state.diff, theme),
        }
    };

    let mut body = div()
        .w_full()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .px_5()
                .pt_2()
                .text_xs()
                .text_color(theme.text.muted)
                .child(state.subtitle()),
        );

    if let Some(error) = &state.error {
        body = body.child(div().px_5().child(render_dialog_error_box(error)));
    }

    body = body
        .child(
            div()
                .px_5()
                .py_1p5()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .border_y_1()
                .border_color(theme.border.subtle)
                .child(summary)
                .child(render_mode_toggle(
                    state.view_mode,
                    callbacks.on_set_unified.clone(),
                    callbacks.on_set_side_by_side.clone(),
                )),
        )
        .child(
            div()
                .id("rollback-diff-scroll")
                .w_full()
                .max_h(px(420.0))
                .overflow_y_scroll()
                .bg(theme.surface.bg_panel)
                .child(diff_view),
        );

    let on_close = callbacks.on_close.clone();
    let on_confirm = callbacks.on_confirm.clone();
    let cancel_btn = Button::new("rollback-diff-cancel-btn", "Cancel")
        .variant(ButtonVariant::Secondary)
        .size(ButtonSize::Sm)
        .disabled(state.submitting)
        .on_click(move |_, window, cx| {
            on_close(window, cx);
        });
    let confirm_btn = Button::new("rollback-diff-confirm-btn", state.confirm_label())
        .variant(ButtonVariant::Primary)
        .size(ButtonSize::Sm)
        .disabled(state.submitting)
        .on_click(move |_, window, cx| {
            on_confirm(window, cx);
        });

    let footer = DialogFooter::new()
        .px_5()
        .py_3()
        .border_t_1()
        .border_color(theme.border.default)
        .child(cancel_btn)
        .child(confirm_btn);

    div()
        .w_full()
        .flex()
        .flex_col()
        .bg(theme.surface.bg_panel)
        .child(header)
        .child(body)
        .child(footer)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_state(submitting: bool) -> RollbackDiffModalState {
        RollbackDiffModalState {
            cluster_id: "prod-ctx".to_string(),
            kind: "Deployment".to_string(),
            namespace: "prod".to_string(),
            name: "api-gateway".to_string(),
            current_revision: Some(3),
            target_revision: 2,
            source_name: "api-gateway-5b2c1a9f1".to_string(),
            change_cause: Some("Enable logging".to_string()),
            rollback_patch: serde_json::json!({}),
            diff: YamlDiff {
                lines: Vec::new(),
                added_count: 1,
                removed_count: 1,
                is_create: false,
            },
            view_mode: DryRunDiffViewMode::Unified,
            submitting,
            error: None,
        }
    }

    #[test]
    fn test_rollback_diff_modal_state_mode_toggle_and_submitting_guard() {
        let mut state = sample_state(false);
        assert_eq!(state.view_mode, DryRunDiffViewMode::Unified);
        state.set_view_mode(DryRunDiffViewMode::SideBySide);
        assert_eq!(state.view_mode, DryRunDiffViewMode::SideBySide);
        assert!(state.matches_target("Deployment", "prod", "api-gateway"));
        assert!(!state.matches_target("Deployment", "staging", "api-gateway"));
        assert_eq!(state.confirm_label(), "Rollback to Rev #2");

        state.submitting = true;
        assert_eq!(state.confirm_label(), "Rolling back...");
    }

    #[test]
    fn test_rollback_diff_modal_title_and_cta() {
        let state = sample_state(false);
        assert_eq!(
            state.title(),
            "Rollback Deployment prod/api-gateway to Revision #2"
        );
        assert_eq!(
            state.subtitle(),
            "Comparing current pod template (Rev #3) -> target template (Rev #2)"
        );
    }
}
