use std::collections::HashMap;
use std::rc::Rc;

use gpui::component::{
    Disableable as _, Sizable as _,
    button::{Button, ButtonVariants as _},
    input::InputState,
};
use gpui::{AnyElement, Entity, SharedString, div, prelude::*};
use orbit_core::kubernetes::edit_forms::{
    EditFormModel, RESOURCE_QUOTA_SCOPES, ResourceQuotaFormValues,
};

use crate::theme::OrbitTheme;
use crate::views::edit::{
    EditFormSubTab, EditViewCallbacks, push_kv_specs, render_kv_editor_section,
    render_metadata_kv_sections, render_multi_sub_tab_bar, render_two_col_section,
};

pub(super) fn collect_resource_quota_input_specs(
    rq: &ResourceQuotaFormValues,
    specs: &mut Vec<(String, String, &'static str)>,
) {
    push_kv_specs(
        specs,
        "hard",
        &rq.hard,
        "e.g. requests.cpu, limits.memory, pods",
        "e.g. 4, 8Gi, 20",
    );
    push_kv_specs(specs, "labels", &rq.labels, "Label key", "Label value");
    push_kv_specs(
        specs,
        "annotations",
        &rq.annotations,
        "Annotation key",
        "Annotation value",
    );
}

pub(super) fn render_resource_quota_form(
    active_sub_tab: EditFormSubTab,
    rq: &ResourceQuotaFormValues,
    inputs: &HashMap<String, Entity<InputState>>,
    disabled: bool,
    theme: &OrbitTheme,
    callbacks: &EditViewCallbacks,
) -> AnyElement {
    let tabs = [
        (EditFormSubTab::General, "General"),
        (EditFormSubTab::Metadata, "Metadata"),
    ];
    let active = if tabs.iter().any(|(t, _)| *t == active_sub_tab) {
        active_sub_tab
    } else {
        EditFormSubTab::General
    };

    let tab_bar = render_multi_sub_tab_bar(
        "rq-subtab",
        active,
        &tabs,
        theme,
        &callbacks.on_select_sub_tab,
    );
    let body = match active {
        EditFormSubTab::General => render_rq_general(rq, inputs, disabled, theme, callbacks),
        EditFormSubTab::Metadata => render_metadata_kv_sections(
            &rq.labels,
            &rq.annotations,
            inputs,
            disabled,
            theme,
            &callbacks.on_mutate_form,
        ),
        _ => div().into_any_element(),
    };

    div()
        .flex()
        .flex_col()
        .gap_6()
        .child(tab_bar)
        .child(body)
        .into_any_element()
}

fn render_rq_general(
    rq: &ResourceQuotaFormValues,
    inputs: &HashMap<String, Entity<InputState>>,
    disabled: bool,
    theme: &OrbitTheme,
    callbacks: &EditViewCallbacks,
) -> AnyElement {
    let scopes_panel = div()
        .w_full()
        .p_4()
        .rounded(theme.style.radius_card)
        .bg(theme.surface.bg_panel)
        .flex()
        .flex_wrap()
        .gap_2()
        .children(RESOURCE_QUOTA_SCOPES.iter().map(|scope| {
            let scope_str = (*scope).to_string();
            let selected = rq.scopes.iter().any(|s| s == scope);
            let mutate = Rc::clone(&callbacks.on_mutate_form);
            let mut btn = Button::new(SharedString::from(format!("rq-scope-{scope}")))
                .small()
                .disabled(disabled)
                .on_click(move |_, window, cx| {
                    let target_scope = scope_str.clone();
                    mutate(
                        Box::new(move |m| {
                            if let EditFormModel::ResourceQuota(v) = m {
                                if let Some(pos) = v.scopes.iter().position(|s| s == &target_scope)
                                {
                                    v.scopes.remove(pos);
                                } else {
                                    v.scopes.push(target_scope);
                                }
                            }
                        }),
                        false,
                        window,
                        cx,
                    );
                })
                .child(*scope);
            if selected {
                btn = btn.primary();
            } else {
                btn = btn.outline();
            }
            btn
        }))
        .into_any_element();

    div()
        .flex()
        .flex_col()
        .gap_8()
        .child(render_two_col_section(
            "Hard Quotas",
            "Resource quantity ceilings enforced in this namespace (e.g. requests.cpu, limits.memory, pods).",
            theme,
            render_kv_editor_section(
                "hard",
                "Hard Resource Limits",
                "Add Resource",
                &rq.hard,
                inputs,
                disabled,
                theme,
                &callbacks.on_mutate_form,
            ),
        ))
        .child(render_two_col_section(
            "Scopes",
            "Optional quota scopes restricting which pods this quota tracks. Any scopeSelector is preserved.",
            theme,
            scopes_panel,
        ))
        .into_any_element()
}
