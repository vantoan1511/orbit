use std::rc::Rc;

use gpui::{AnyElement, App, Entity, FontWeight, Window, div, prelude::*, px};
use lucide_icons::Icon;
use orbit_ui::{
    Alert, AlertSize, Button, ButtonSize, ButtonVariant, InputState, NumberInput, ProgressBar,
    ProgressSize, Switch,
};
use orbit_core::kubernetes::nodes::{
    DEFAULT_DRAIN_TIMEOUT_SECS, DrainPhase, DrainProgressUpdate, DrainReport,
    MAX_DRAIN_TIMEOUT_SECS, MAX_GRACE_PERIOD_SECS, MIN_DRAIN_TIMEOUT_SECS, NodeDrainOptions,
    PodEvictionStatus,
};

use crate::components::confirm_dialog::{
    ConfirmDialogCallback, render_dialog_error_box, render_dialog_footer, render_dialog_header,
};
use crate::theme::OrbitTheme;

pub const DEFAULT_GRACE_STEP_SECS: i64 = 5;
pub const DEFAULT_TIMEOUT_STEP_SECS: i64 = 30;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NodeDrainModalPhase {
    Configuring,
    Running,
    Finished(DrainReport),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeDrainModalState {
    pub cluster_id: String,
    pub cluster_name: String,
    pub node_name: String,
    pub node_status: String,
    pub pods_count: i32,
    pub drain_id: Option<u64>,
    pub phase: NodeDrainModalPhase,
    pub options: NodeDrainOptions,
    pub grace_period_input: String,
    pub timeout_input: String,
    pub progress: Option<DrainProgressUpdate>,
    pub cancelling: bool,
    pub error: Option<String>,
}

impl NodeDrainModalState {
    pub fn new(
        cluster_id: impl Into<String>,
        cluster_name: impl Into<String>,
        node_name: impl Into<String>,
        node_status: impl Into<String>,
        pods_count: i32,
    ) -> Self {
        Self {
            cluster_id: cluster_id.into(),
            cluster_name: cluster_name.into(),
            node_name: node_name.into(),
            node_status: node_status.into(),
            pods_count,
            drain_id: None,
            phase: NodeDrainModalPhase::Configuring,
            options: NodeDrainOptions::default(),
            grace_period_input: String::new(),
            timeout_input: DEFAULT_DRAIN_TIMEOUT_SECS.to_string(),
            progress: None,
            cancelling: false,
            error: None,
        }
    }

    pub fn is_running(&self) -> bool {
        matches!(self.phase, NodeDrainModalPhase::Running)
    }

    pub fn is_finished(&self) -> bool {
        matches!(self.phase, NodeDrainModalPhase::Finished(_))
    }

    pub fn can_dismiss(&self) -> bool {
        !self.is_running()
    }

    pub fn parsed_grace_period(&self) -> Result<Option<i64>, String> {
        let trimmed = self.grace_period_input.trim();
        if trimmed.is_empty() {
            return Ok(None);
        }
        let val = trimmed
            .parse::<i64>()
            .map_err(|_| "Grace period must be a whole number of seconds.".to_string())?;
        if !(0..=MAX_GRACE_PERIOD_SECS).contains(&val) {
            return Err(format!(
                "Grace period must be between 0 and {MAX_GRACE_PERIOD_SECS} seconds."
            ));
        }
        Ok(Some(val))
    }

    pub fn parsed_timeout(&self) -> Result<u64, String> {
        let trimmed = self.timeout_input.trim();
        let val = trimmed
            .parse::<u64>()
            .map_err(|_| "Drain timeout must be a whole number of seconds.".to_string())?;
        if !(MIN_DRAIN_TIMEOUT_SECS..=MAX_DRAIN_TIMEOUT_SECS).contains(&val) {
            return Err(format!(
                "Drain timeout must be between {MIN_DRAIN_TIMEOUT_SECS} and {MAX_DRAIN_TIMEOUT_SECS} seconds."
            ));
        }
        Ok(val)
    }

    pub fn build_options(&self) -> Result<NodeDrainOptions, String> {
        let grace_period_seconds = self.parsed_grace_period()?;
        let timeout_seconds = self.parsed_timeout()?;
        Ok(NodeDrainOptions {
            grace_period_seconds,
            ignore_daemonsets: self.options.ignore_daemonsets,
            delete_empty_dir_data: self.options.delete_empty_dir_data,
            force: self.options.force,
            timeout_seconds,
        })
    }

    pub fn can_submit(&self) -> bool {
        matches!(self.phase, NodeDrainModalPhase::Configuring) && self.build_options().is_ok()
    }

    pub fn step_grace_period(&mut self, delta: i64) {
        let base = if self.grace_period_input.trim().is_empty() {
            30
        } else {
            self.grace_period_input.trim().parse::<i64>().unwrap_or(30)
        };
        let next = (base + delta).clamp(0, MAX_GRACE_PERIOD_SECS);
        self.grace_period_input = next.to_string();
        self.error = None;
    }

    pub fn step_timeout(&mut self, delta: i64) {
        let base = self
            .timeout_input
            .trim()
            .parse::<i64>()
            .unwrap_or(DEFAULT_DRAIN_TIMEOUT_SECS as i64);
        let next = (base + delta).clamp(MIN_DRAIN_TIMEOUT_SECS as i64, MAX_DRAIN_TIMEOUT_SECS as i64);
        self.timeout_input = next.to_string();
        self.error = None;
    }

    pub fn begin_drain(&mut self, drain_id: u64, options: NodeDrainOptions) {
        self.drain_id = Some(drain_id);
        self.options = options;
        self.phase = NodeDrainModalPhase::Running;
        self.cancelling = false;
        self.error = None;
        self.progress = Some(DrainProgressUpdate {
            phase: DrainPhase::Validating,
            cordoned: false,
            total_evictable: 0,
            evicted_count: 0,
            skipped_count: 0,
            failed_count: 0,
            retrying_count: 0,
            pods: Vec::new(),
            message: Some("Preparing node drain...".to_string()),
        });
    }

    pub fn apply_progress(&mut self, update: DrainProgressUpdate) {
        if self.is_running() {
            self.progress = Some(update);
        }
    }

    pub fn finish(&mut self, report: DrainReport) {
        self.cancelling = false;
        if !report.cordoned && !report.cancelled {
            if let Some(err) = report.error.clone() {
                self.error = Some(err);
                self.drain_id = None;
                self.phase = NodeDrainModalPhase::Configuring;
                self.progress = None;
                return;
            }
        }
        self.phase = NodeDrainModalPhase::Finished(report);
    }

    pub fn progress_pct(&self) -> f32 {
        match &self.phase {
            NodeDrainModalPhase::Configuring => 0.0,
            NodeDrainModalPhase::Finished(report) => {
                if report.cancelled {
                    let done = report.evicted + report.failed;
                    let total = report
                        .pods
                        .iter()
                        .filter(|p| !matches!(p.status, PodEvictionStatus::Skipped { .. }))
                        .count();
                    if total == 0 {
                        0.0
                    } else {
                        ((done as f32 / total as f32) * 100.0).clamp(0.0, 100.0)
                    }
                } else {
                    100.0
                }
            }
            NodeDrainModalPhase::Running => {
                let Some(update) = &self.progress else {
                    return 0.0;
                };
                if update.total_evictable == 0 {
                    if update.cordoned { 100.0 } else { 0.0 }
                } else {
                    let done = update.evicted_count + update.failed_count;
                    ((done as f32 / update.total_evictable as f32) * 100.0).clamp(0.0, 100.0)
                }
            }
        }
    }
}

pub type DrainToggleCallback = Rc<dyn Fn(bool, &mut Window, &mut App)>;

pub struct NodeDrainModalCallbacks {
    pub on_close: ConfirmDialogCallback,
    pub on_submit: ConfirmDialogCallback,
    pub on_cancel_drain: ConfirmDialogCallback,
    pub on_toggle_ignore_daemonsets: DrainToggleCallback,
    pub on_toggle_delete_empty_dir: DrainToggleCallback,
    pub on_toggle_force: DrainToggleCallback,
}

pub fn render_node_drain_modal(
    state: &NodeDrainModalState,
    grace_input: &Entity<InputState>,
    timeout_input: &Entity<InputState>,
    theme: &OrbitTheme,
    callbacks: NodeDrainModalCallbacks,
) -> AnyElement {
    let title = match state.phase {
        NodeDrainModalPhase::Configuring => "Drain Node".to_string(),
        NodeDrainModalPhase::Running => format!("Draining {}", state.node_name),
        NodeDrainModalPhase::Finished(_) => format!("Drain Complete: {}", state.node_name),
    };
    let on_close_header = if state.can_dismiss() {
        Some(callbacks.on_close.clone())
    } else {
        None
    };

    let mut content = div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(render_dialog_header(
            Icon::ArrowDownToLine,
            theme.semantic.warning.solid,
            title,
            theme,
            on_close_header,
        ));

    match &state.phase {
        NodeDrainModalPhase::Configuring => {
            content = content.child(render_configuring_body(
                state,
                grace_input,
                timeout_input,
                theme,
                &callbacks,
            ));
        }
        NodeDrainModalPhase::Running => {
            content = content.child(render_running_body(state, theme, &callbacks));
        }
        NodeDrainModalPhase::Finished(report) => {
            content = content.child(render_finished_body(state, report, theme, &callbacks));
        }
    }

    content.into_any_element()
}

fn render_configuring_body(
    state: &NodeDrainModalState,
    grace_input: &Entity<InputState>,
    timeout_input: &Entity<InputState>,
    theme: &OrbitTheme,
    callbacks: &NodeDrainModalCallbacks,
) -> AnyElement {
    let target_box = div()
        .w_full()
        .p(px(10.0))
        .rounded(px(6.0))
        .bg(theme.surface.bg_panel)
        .border_1()
        .border_color(theme.border.default)
        .flex()
        .flex_col()
        .gap(px(4.0))
        .text_size(px(12.0))
        .child(
            div()
                .flex()
                .gap(px(8.0))
                .child(div().w(px(64.0)).text_color(theme.text.muted).child("Cluster"))
                .child(div().text_color(theme.text.primary).font_weight(FontWeight::MEDIUM).child(state.cluster_name.clone())),
        )
        .child(
            div()
                .flex()
                .gap(px(8.0))
                .child(div().w(px(64.0)).text_color(theme.text.muted).child("Node"))
                .child(div().text_color(theme.text.primary).font_weight(FontWeight::MEDIUM).child(format!(
                    "{} ({} · {} pods)",
                    state.node_name, state.node_status, state.pods_count
                ))),
        );

    let on_ds = callbacks.on_toggle_ignore_daemonsets.clone();
    let on_ed = callbacks.on_toggle_delete_empty_dir.clone();
    let on_force = callbacks.on_toggle_force.clone();

    let options_section = div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(
            div()
                .text_size(px(12.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text.primary)
                .child("Options"),
        )
        .child(render_option_switch_row(
            "drain-ignore-daemonsets",
            state.options.ignore_daemonsets,
            "Ignore DaemonSets",
            "Skip DaemonSet pods",
            theme,
            on_ds,
        ))
        .child(render_option_switch_row(
            "drain-delete-emptydir",
            state.options.delete_empty_dir_data,
            "Delete emptyDir data",
            "Evict pods using emptyDir volumes",
            theme,
            on_ed,
        ))
        .child(render_option_switch_row(
            "drain-force-standalone",
            state.options.force,
            "Force standalone pods",
            "Evict pods not managed by a controller",
            theme,
            on_force,
        ));

    let numeric_section = div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(theme.text.primary)
                        .child("Grace Period (seconds)"),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(div().w(px(120.0)).child(NumberInput::new(grace_input).small()))
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(theme.text.muted)
                                .child("(blank = pod)"),
                        ),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(theme.text.primary)
                        .child("Drain Timeout (seconds)"),
                )
                .child(div().w(px(120.0)).child(NumberInput::new(timeout_input).small())),
        );

    let mut body = div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(target_box)
        .child(
            div()
                .text_size(px(12.0))
                .text_color(theme.text.muted)
                .child("Cordons the node and safely evicts pods via the Kubernetes Eviction API (respecting PodDisruptionBudgets)."),
        )
        .child(options_section)
        .child(numeric_section)
        .child(
            Alert::warning(
                "node-drain-warning",
                "Evicting pods causes workload rescheduling and may temporarily disrupt single-replica apps.",
            )
            .size(AlertSize::Sm),
        );

    let inline_err = state.error.clone().or_else(|| state.build_options().err());
    if let Some(err) = inline_err {
        body = body.child(render_dialog_error_box(&err));
    }

    body.child(render_dialog_footer(
        "Drain Node",
        state.can_submit(),
        false,
        false,
        theme,
        callbacks.on_close.clone(),
        callbacks.on_submit.clone(),
    ))
    .into_any_element()
}

fn render_option_switch_row(
    id: &'static str,
    checked: bool,
    label: &'static str,
    hint: &'static str,
    theme: &OrbitTheme,
    on_toggle: DrainToggleCallback,
) -> AnyElement {
    div()
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    Switch::new(id, checked).on_toggle(move |next, window, cx| {
                        on_toggle(*next, window, cx);
                    }),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.text.primary)
                        .child(label),
                ),
        )
        .child(
            div()
                .text_size(px(11.0))
                .text_color(theme.text.muted)
                .child(hint),
        )
        .into_any_element()
}

fn render_running_body(
    state: &NodeDrainModalState,
    theme: &OrbitTheme,
    callbacks: &NodeDrainModalCallbacks,
) -> AnyElement {
    let pct = state.progress_pct();
    let update = state.progress.as_ref();
    let cordoned = update.is_some_and(|u| u.cordoned);
    let evicted = update.map_or(0, |u| u.evicted_count);
    let skipped = update.map_or(0, |u| u.skipped_count);
    let retrying = update.map_or(0, |u| u.retrying_count);
    let failed = update.map_or(0, |u| u.failed_count);
    let total = update.map_or(0, |u| u.total_evictable);
    let pods = update.map(|u| u.pods.as_slice()).unwrap_or(&[]);

    let on_cancel = callbacks.on_cancel_drain.clone();
    let cancel_label = if state.cancelling {
        "Cancelling..."
    } else {
        "Cancel Drain"
    };

    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(
            div()
                .text_size(px(12.0))
                .text_color(if cordoned { theme.semantic.success.solid } else { theme.text.muted })
                .child(if cordoned {
                    "✓ Step 1: Node cordoned (unschedulable)"
                } else {
                    "⋯ Step 1: Cordoning node..."
                }),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .text_size(px(12.0))
                .text_color(theme.text.primary)
                .child(format!("Step 2: Evicting pods ({evicted} / {total})"))
                .child(format!("{pct:.0}%")),
        )
        .child(
            ProgressBar::new("node-drain-progress-bar")
                .size(ProgressSize::Sm)
                .value(pct),
        )
        .child(render_counters_row(evicted, skipped, retrying, failed, theme))
        .child(render_pod_status_list(pods, theme))
        .child(
            div()
                .w_full()
                .pt(px(6.0))
                .flex()
                .justify_end()
                .child(
                    Button::new("node-drain-cancel-btn", cancel_label)
                        .variant(ButtonVariant::Outline)
                        .size(ButtonSize::Sm)
                        .disabled(state.cancelling)
                        .on_click(move |_, window, cx| {
                            on_cancel(window, cx);
                        }),
                ),
        )
        .into_any_element()
}

fn render_finished_body(
    state: &NodeDrainModalState,
    report: &DrainReport,
    theme: &OrbitTheme,
    callbacks: &NodeDrainModalCallbacks,
) -> AnyElement {
    let summary_alert = if report.cancelled {
        Alert::info(
            "node-drain-summary",
            format!(
                "Drain cancelled. Evicted: {}, Skipped: {}, Failed: {}. Node '{}' remains cordoned.",
                report.evicted, report.skipped, report.failed, state.node_name
            ),
        )
        .size(AlertSize::Sm)
    } else if report.failed > 0 || report.error.is_some() {
        Alert::warning(
            "node-drain-summary",
            report.error.clone().unwrap_or_else(|| {
                format!(
                    "Drain completed with {} failed eviction(s). Node '{}' remains cordoned.",
                    report.failed, state.node_name
                )
            }),
        )
        .size(AlertSize::Sm)
    } else {
        Alert::success(
            "node-drain-summary",
            format!(
                "Node '{}' drained successfully ({} evicted, {} skipped). Node remains cordoned.",
                state.node_name, report.evicted, report.skipped
            ),
        )
        .size(AlertSize::Sm)
    };

    let on_close = callbacks.on_close.clone();

    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(
            ProgressBar::new("node-drain-progress-bar")
                .size(ProgressSize::Sm)
                .value(state.progress_pct()),
        )
        .child(summary_alert)
        .child(render_counters_row(
            report.evicted,
            report.skipped,
            0,
            report.failed,
            theme,
        ))
        .child(render_pod_status_list(&report.pods, theme))
        .child(
            div()
                .w_full()
                .pt(px(6.0))
                .flex()
                .justify_end()
                .child(
                    Button::new("node-drain-close-btn", "Close")
                        .variant(ButtonVariant::Primary)
                        .size(ButtonSize::Sm)
                        .on_click(move |_, window, cx| {
                            on_close(window, cx);
                        }),
                ),
        )
        .into_any_element()
}

fn render_counters_row(
    evicted: usize,
    skipped: usize,
    retrying: usize,
    failed: usize,
    theme: &OrbitTheme,
) -> AnyElement {
    div()
        .w_full()
        .flex()
        .items_center()
        .gap(px(12.0))
        .text_size(px(11.0))
        .text_color(theme.text.muted)
        .child(format!("Evicted: {evicted}"))
        .child(format!("Skipped: {skipped}"))
        .child(format!("Retrying (PDB): {retrying}"))
        .child(format!("Failed: {failed}"))
        .into_any_element()
}

fn render_pod_status_list(
    pods: &[orbit_core::kubernetes::nodes::DrainPodProgress],
    theme: &OrbitTheme,
) -> AnyElement {
    let mut list = div()
        .id("node-drain-pod-list")
        .w_full()
        .max_h(px(220.0))
        .overflow_y_scroll()
        .rounded(px(6.0))
        .border_1()
        .border_color(theme.border.default)
        .bg(theme.surface.bg_panel)
        .p(px(6.0))
        .flex()
        .flex_col()
        .gap(px(4.0));

    if pods.is_empty() {
        list = list.child(
            div()
                .text_size(px(11.0))
                .text_color(theme.text.muted)
                .p(px(4.0))
                .child("No pods reported yet."),
        );
    } else {
        for pod in pods {
            let (status_label, status_color) = match &pod.status {
                PodEvictionStatus::Pending => ("Pending".to_string(), theme.text.muted),
                PodEvictionStatus::Evicting => ("Evicting...".to_string(), theme.text.primary),
                PodEvictionStatus::WaitingPdb { attempts, .. } => (
                    format!("Waiting (PDB #{attempts})"),
                    theme.semantic.warning.solid,
                ),
                PodEvictionStatus::Evicted => ("Evicted".to_string(), theme.semantic.success.solid),
                PodEvictionStatus::Skipped { reason } => {
                    (format!("Skipped ({reason})"), theme.text.muted)
                }
                PodEvictionStatus::Failed { message } => {
                    (format!("Failed: {message}"), theme.semantic.danger.solid)
                }
            };
            list = list.child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .text_size(px(11.0))
                    .px(px(4.0))
                    .py(px(2.0))
                    .child(
                        div()
                            .truncate()
                            .text_color(theme.text.primary)
                            .child(format!("{}/{}", pod.namespace, pod.name)),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_color(status_color)
                            .child(status_label),
                    ),
            );
        }
    }

    list.into_any_element()
}

#[cfg(test)]
#[path = "../tests/node_drain_modal.rs"]
mod tests;
