use std::rc::Rc;

use gpui::component::{
    dialog::{DialogDescription, DialogFooter, DialogHeader, DialogTitle},
    input::InputState,
    text::{SelectionFormat, TextView},
};
use gpui::{
    AnyElement, App, Entity, FontWeight, Rgba, SharedString, Window, div, prelude::*, px,
};
use lucide_icons::Icon;
use orbit_ui::{Alert, AlertSize, Button, ButtonSize, ButtonVariant};

use crate::components::text_input::{TextInputProps, render_text_input};
use crate::icons::render_icon;
use crate::theme::OrbitTheme;

pub type ConfirmDialogCallback = Rc<dyn Fn(&mut Window, &mut App)>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfirmDialogKeyResult {
    Ignored,
    Handled,
    Cancel,
    Submit,
}

#[derive(Debug, Clone)]
pub struct ConfirmDialogSpec {
    pub cluster_name: String,
    pub kind: String,
    pub namespace: String,
    pub name: String,
    pub title: String,
    pub description: String,
    pub submit_label: String,
    pub submitting_label: String,
    pub icon: Icon,
    pub destructive: bool,
    pub requires_typed_confirmation: bool,
}

impl PartialEq for ConfirmDialogSpec {
    fn eq(&self, other: &Self) -> bool {
        self.cluster_name == other.cluster_name
            && self.kind == other.kind
            && self.namespace == other.namespace
            && self.name == other.name
            && self.title == other.title
            && self.description == other.description
            && self.submit_label == other.submit_label
            && self.submitting_label == other.submitting_label
            && char::from(self.icon) == char::from(other.icon)
            && self.destructive == other.destructive
            && self.requires_typed_confirmation == other.requires_typed_confirmation
    }
}

impl Eq for ConfirmDialogSpec {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfirmDialogState {
    pub spec: ConfirmDialogSpec,
    pub typed_confirmation: String,
    pub submitting: bool,
    pub error: Option<String>,
}

impl ConfirmDialogState {
    pub fn new(spec: ConfirmDialogSpec) -> Self {
        Self {
            spec,
            typed_confirmation: String::new(),
            submitting: false,
            error: None,
        }
    }

    pub fn is_typed_match(&self) -> bool {
        self.typed_confirmation.trim() == self.spec.name
    }

    pub fn can_submit(&self) -> bool {
        !self.submitting
            && (!self.spec.requires_typed_confirmation || self.is_typed_match())
    }

    pub fn active_submit_label(&self) -> &str {
        if self.submitting {
            &self.spec.submitting_label
        } else {
            &self.spec.submit_label
        }
    }

    pub fn formatted_target(&self) -> String {
        format_dialog_target(&self.spec.namespace, &self.spec.name)
    }

    pub fn set_typed_confirmation(&mut self, value: impl Into<String>) {
        self.typed_confirmation = value.into();
        self.error = None;
    }

    pub fn handle_key_input(
        &mut self,
        key: &str,
        _key_char: Option<&str>,
    ) -> ConfirmDialogKeyResult {
        if key == "escape" {
            return if self.submitting {
                ConfirmDialogKeyResult::Handled
            } else {
                ConfirmDialogKeyResult::Cancel
            };
        }
        if key == "enter" {
            return if self.can_submit() {
                ConfirmDialogKeyResult::Submit
            } else {
                ConfirmDialogKeyResult::Handled
            };
        }
        if self.submitting {
            return ConfirmDialogKeyResult::Handled;
        }
        ConfirmDialogKeyResult::Ignored
    }
}

#[derive(Clone)]
pub struct ConfirmDialogCallbacks {
    pub on_close: ConfirmDialogCallback,
    pub on_submit: ConfirmDialogCallback,
}

pub fn format_dialog_target(namespace: &str, name: &str) -> String {
    let trimmed_ns = namespace.trim();
    if trimmed_ns.is_empty() {
        name.to_string()
    } else {
        format!("{trimmed_ns}/{name}")
    }
}

/// Escapes Markdown inline metacharacters so arbitrary resource names
/// render literally and copy verbatim through `TextView::markdown`.
pub(crate) fn escape_markdown_plain_text(input: &str) -> String {
    let mut escaped = String::with_capacity(input.len());
    for ch in input.chars() {
        if matches!(
            ch,
            '\\' | '`' | '*' | '_' | '[' | ']' | '<' | '>' | '~' | '#' | '!' | '|' | '(' | ')'
        ) {
            escaped.push('\\');
        }
        escaped.push(ch);
    }
    escaped
}

pub fn render_confirm_dialog(
    state: &ConfirmDialogState,
    typed_input: Option<&Entity<InputState>>,
    theme: &OrbitTheme,
    callbacks: &ConfirmDialogCallbacks,
) -> AnyElement {
    let header_icon_color = if state.spec.destructive {
        theme.semantic.danger.solid
    } else {
        theme.accent.accent
    };
    let is_typed_match = state.is_typed_match();
    let has_typed_input = !state.typed_confirmation.is_empty();

    div()
        .id("workload-confirm-modal-card")
        .w_full()
        .flex()
        .flex_col()
        .overflow_hidden()
        .child(render_dialog_header(
            state.spec.icon,
            header_icon_color,
            state.spec.title.clone(),
            theme,
            None,
        ))
        .child(
            div()
                .px_5()
                .py_4()
                .flex()
                .flex_col()
                .gap_3()
                .child(render_dialog_target_summary(
                    &state.spec.cluster_name,
                    &state.spec.kind,
                    &state.spec.namespace,
                    &state.spec.name,
                    state.spec.requires_typed_confirmation,
                    theme,
                ))
                .child(
                    DialogDescription::new()
                        .text_xs()
                        .child(state.spec.description.clone()),
                )
                .when(state.spec.requires_typed_confirmation, |el| {
                    let input_border = if is_typed_match {
                        theme.semantic.success.solid
                    } else if has_typed_input {
                        theme.semantic.danger.solid
                    } else {
                        theme.border.input
                    };
                    el.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1p5()
                            .child({
                                let prompt = div()
                                    .text_xs()
                                    .text_color(theme.text.secondary)
                                    .child(
                                        TextView::markdown(
                                            "confirm-dialog-typed-prompt",
                                            format!(
                                                "Type {} to confirm deletion:",
                                                escape_markdown_plain_text(&state.spec.name)
                                            ),
                                        )
                                        .selectable(true)
                                        .selection_format(SelectionFormat::Plain),
                                    );
                                #[cfg(test)]
                                let prompt =
                                    prompt.debug_selector(|| "confirm-dialog-typed-prompt-wrap".into());
                                prompt
                            })
                            .child(
                                div()
                                    .id("confirm-dialog-typed-input-box")
                                    .h(px(30.0))
                                    .px_2p5()
                                    .rounded(theme.style.radius_control)
                                    .bg(theme.surface.input_bg)
                                    .border_1()
                                    .border_color(input_border)
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .font_family(theme.typography.mono_family.clone())
                                            .when_some(typed_input, |el, input| {
                                                el.child(render_text_input(
                                                    TextInputProps::new(
                                                        "confirm-dialog-typed-input",
                                                        input,
                                                    )
                                                    .appearance(false)
                                                    .bordered(false)
                                                    .disabled(state.submitting),
                                                    theme,
                                                ))
                                            }),
                                    )
                                    .when(is_typed_match, |el| {
                                        el.child(render_icon(
                                            Icon::Check,
                                            px(13.0),
                                            theme.semantic.success.solid,
                                        ))
                                    }),
                            ),
                    )
                })
                .when_some(state.error.as_ref(), |el, err| {
                    el.child(render_dialog_error_box(err))
                }),
        )
        .child(render_dialog_footer(
            state.active_submit_label(),
            state.can_submit(),
            state.submitting,
            state.spec.destructive,
            theme,
            callbacks.on_close.clone(),
            callbacks.on_submit.clone(),
        ))
        .into_any_element()
}

pub(crate) fn render_dialog_header(
    icon: Icon,
    icon_color: Rgba,
    title: impl Into<SharedString>,
    theme: &OrbitTheme,
    on_close: Option<ConfirmDialogCallback>,
) -> AnyElement {
    DialogHeader::new()
        .px_5()
        .py_3()
        .border_b_1()
        .border_color(theme.border.default)
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(render_icon(icon, px(15.0), icon_color))
                        .child(DialogTitle::new().text_sm().child(title.into())),
                )
                .when_some(on_close, |el, on_close| {
                    el.child(
                        Button::icon(
                            "workload-action-modal-close-btn",
                            render_icon(Icon::X, px(13.0), theme.text.secondary),
                        )
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::Xs)
                        .on_click(move |_, window, cx| {
                            cx.stop_propagation();
                            on_close(window, cx);
                        }),
                    )
                }),
        )
        .into_any_element()
}

pub(crate) fn render_dialog_target_summary(
    cluster_name: &str,
    kind: &str,
    namespace: &str,
    name: &str,
    selectable_target: bool,
    theme: &OrbitTheme,
) -> AnyElement {
    let trimmed_ns = namespace.trim();
    let scope_row_label = if trimmed_ns.is_empty() {
        "Scope"
    } else {
        "Namespace"
    };
    let scope_row_value = if trimmed_ns.is_empty() {
        "Cluster-scoped".to_string()
    } else {
        trimmed_ns.to_string()
    };

    div()
        .px_3()
        .py_2p5()
        .rounded(theme.style.radius_control)
        .bg(theme.surface.bg_panel)
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .text_xs()
                .child(div().text_color(theme.text.muted).child("Cluster"))
                .child(
                    div()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.text.primary)
                        .child(cluster_name.to_string()),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .text_xs()
                .child(div().text_color(theme.text.muted).child(scope_row_label))
                .child(
                    div()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.text.primary)
                        .child(scope_row_value),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .text_xs()
                .child(div().text_color(theme.text.muted).child(kind.to_string()))
                .child({
                    let target_text = format_dialog_target(namespace, name);
                    let value_cell = div()
                        .min_w_0()
                        .font_family(theme.typography.mono_family.clone())
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.text.primary);
                    #[cfg(test)]
                    let value_cell =
                        value_cell.debug_selector(|| "confirm-dialog-target-name-wrap".into());
                    if selectable_target {
                        value_cell.child(
                            TextView::markdown(
                                "confirm-dialog-target-name",
                                escape_markdown_plain_text(&target_text),
                            )
                            .selectable(true)
                            .selection_format(SelectionFormat::Plain),
                        )
                    } else {
                        value_cell.child(target_text)
                    }
                }),
        )
        .into_any_element()
}

pub(crate) fn render_dialog_error_box(message: &str) -> AnyElement {
    Alert::danger("confirm-dialog-error", message.to_string())
        .size(AlertSize::Sm)
        .into_any_element()
}

pub(crate) fn render_dialog_footer(
    submit_label: &str,
    can_submit: bool,
    submitting: bool,
    destructive: bool,
    theme: &OrbitTheme,
    on_cancel: ConfirmDialogCallback,
    on_submit: ConfirmDialogCallback,
) -> AnyElement {
    let cancel_btn = Button::new("workload-action-cancel-btn", "Cancel")
        .variant(ButtonVariant::Secondary)
        .size(ButtonSize::Sm)
        .disabled(submitting)
        .on_click(move |_, window, cx| {
            on_cancel(window, cx);
        });

    let submit_btn = Button::new("workload-action-submit-btn", submit_label.to_string())
        .variant(if destructive {
            ButtonVariant::Danger
        } else {
            ButtonVariant::Primary
        })
        .size(ButtonSize::Sm)
        .disabled(!can_submit)
        .loading(submitting)
        .on_click(move |_, window, cx| {
            on_submit(window, cx);
        });

    DialogFooter::new()
        .px_5()
        .py_3()
        .border_t_1()
        .border_color(theme.border.default)
        .child(cancel_btn)
        .child(submit_btn)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_cluster_delete_spec() -> ConfirmDialogSpec {
        ConfirmDialogSpec {
            cluster_name: "prod-ctx".to_string(),
            kind: "Node".to_string(),
            namespace: String::new(),
            name: "worker-1".to_string(),
            title: "Delete Node".to_string(),
            description: "Permanently deletes this cluster-scoped resource.".to_string(),
            submit_label: "Delete Node".to_string(),
            submitting_label: "Deleting...".to_string(),
            icon: Icon::Trash2,
            destructive: true,
            requires_typed_confirmation: true,
        }
    }

    #[test]
    fn test_confirm_dialog_requires_exact_typed_name_for_cluster_scoped_delete() {
        let mut state = ConfirmDialogState::new(sample_cluster_delete_spec());
        assert!(state.spec.requires_typed_confirmation);
        assert!(!state.can_submit());
        assert_eq!(
            state.handle_key_input("enter", None),
            ConfirmDialogKeyResult::Handled
        );

        state.set_typed_confirmation("worker-2");
        assert!(!state.can_submit());
        assert_eq!(
            state.handle_key_input("enter", None),
            ConfirmDialogKeyResult::Handled
        );

        assert_eq!(
            state.handle_key_input("backspace", None),
            ConfirmDialogKeyResult::Ignored
        );
        assert_eq!(
            state.handle_key_input("1", Some("1")),
            ConfirmDialogKeyResult::Ignored
        );
        assert_eq!(state.typed_confirmation, "worker-2");

        state.set_typed_confirmation("worker-1");
        assert!(state.can_submit());
        assert_eq!(
            state.handle_key_input("enter", None),
            ConfirmDialogKeyResult::Submit
        );
    }

    #[test]
    fn test_confirm_dialog_namespaced_delete_allows_single_click_submit() {
        let mut state = ConfirmDialogState::new(ConfirmDialogSpec {
            cluster_name: "prod-ctx".to_string(),
            kind: "Deployment".to_string(),
            namespace: "prod".to_string(),
            name: "api".to_string(),
            title: "Delete Deployment".to_string(),
            description: "Permanently deletes this resource.".to_string(),
            submit_label: "Delete Deployment".to_string(),
            submitting_label: "Deleting...".to_string(),
            icon: Icon::Trash2,
            destructive: true,
            requires_typed_confirmation: false,
        });
        assert!(!state.spec.requires_typed_confirmation);
        assert!(state.can_submit());
        assert!(state.spec.destructive);
        assert_eq!(
            state.handle_key_input("enter", None),
            ConfirmDialogKeyResult::Submit
        );
    }

    #[test]
    fn test_confirm_dialog_escape_blocked_while_submitting_and_typed_match_enforced() {
        let mut destructive = ConfirmDialogState::new(sample_cluster_delete_spec());
        destructive.typed_confirmation = "  worker-1  ".to_string();
        assert!(destructive.is_typed_match());
        assert!(destructive.can_submit());
        assert!(destructive.spec.destructive);

        destructive.submitting = true;
        assert!(!destructive.can_submit());
        assert_eq!(destructive.active_submit_label(), "Deleting...");
        assert_eq!(
            destructive.handle_key_input("escape", None),
            ConfirmDialogKeyResult::Handled
        );
        assert_eq!(
            destructive.handle_key_input("enter", None),
            ConfirmDialogKeyResult::Handled
        );

        destructive.submitting = false;
        assert_eq!(
            destructive.handle_key_input("escape", None),
            ConfirmDialogKeyResult::Cancel
        );

        let mut non_destructive = ConfirmDialogState::new(ConfirmDialogSpec {
            cluster_name: "prod-ctx".to_string(),
            kind: "Deployment".to_string(),
            namespace: "prod".to_string(),
            name: "api".to_string(),
            title: "Restart Deployment".to_string(),
            description: "Triggers a rolling restart.".to_string(),
            submit_label: "Trigger Restart".to_string(),
            submitting_label: "Restarting...".to_string(),
            icon: Icon::RotateCw,
            destructive: false,
            requires_typed_confirmation: false,
        });
        assert!(!non_destructive.spec.destructive);
        assert!(non_destructive.can_submit());
        assert_eq!(
            non_destructive.handle_key_input("enter", None),
            ConfirmDialogKeyResult::Submit
        );
        assert_eq!(
            non_destructive.handle_key_input("escape", None),
            ConfirmDialogKeyResult::Cancel
        );
    }

    #[test]
    fn test_escape_markdown_plain_text_preserves_literal_resource_names() {
        assert_eq!(escape_markdown_plain_text("my-namespace-1"), "my-namespace-1");
        assert_eq!(
            escape_markdown_plain_text("my_cluster_role_name"),
            r"my\_cluster\_role\_name"
        );
        assert_eq!(
            escape_markdown_plain_text("system:controller:node-controller"),
            "system:controller:node-controller"
        );
        assert_eq!(
            escape_markdown_plain_text("a*b_c`d~e\\f[g]<h>#i!j|k(l)"),
            r"a\*b\_c\`d\~e\\f\[g\]\<h\>\#i\!j\|k\(l\)"
        );
    }
}
