use gpui::{AnyElement, FontWeight, SharedString, div, prelude::*, px};
use orbit_core::kubernetes::models::{
    ClusterRoleBindingInfo, ClusterRoleInfo, EventInfo, RbacPolicyRule, RbacRoleRef, RbacSubject,
    RoleBindingInfo, RoleInfo, ServiceAccountInfo,
};
use orbit_ui::{Badge, BadgeSize, BadgeVariant, Button, ButtonSize, ButtonVariant, StatusTone};

use crate::theme::{OrbitTheme, apply_text_step};
use crate::views::rbac::{
    DrawerNavigateCallback, RbacVerbRisk, classify_rbac_verb, resolve_role_ref_drawer_target,
    resolve_subject_drawer_target,
};
use crate::views::{
    render_drawer_events_list, render_drawer_key_values, render_drawer_kv_badges,
    render_drawer_section,
};

fn render_badge_list(
    items: &[String],
    empty_label: &str,
    highlight_wildcard: bool,
    theme: &OrbitTheme,
) -> AnyElement {
    if items.is_empty() {
        return apply_text_step(div(), theme.typography.size_xs)
            .text_color(theme.text.muted)
            .child(empty_label.to_string())
            .into_any_element();
    }

    div()
        .flex_1()
        .min_w(px(0.0))
        .flex()
        .flex_wrap()
        .gap(px(6.0))
        .children(items.iter().map(|item| {
            let badge = if highlight_wildcard && item == "*" {
                Badge::new(item.clone()).tone(StatusTone::Warning)
            } else {
                Badge::new(item.clone())
                    .tone(StatusTone::Neutral)
                    .variant(BadgeVariant::Outline)
            };
            badge.size(BadgeSize::Sm).into_any_element()
        }))
        .into_any_element()
}

fn render_rule_row(label: &'static str, content: AnyElement, theme: &OrbitTheme) -> AnyElement {
    div()
        .w_full()
        .flex()
        .items_start()
        .gap(px(8.0))
        .child(
            apply_text_step(div(), theme.typography.size_xs)
                .w(px(88.0))
                .flex_shrink_0()
                .text_color(theme.text.muted)
                .child(label),
        )
        .child(content)
        .into_any_element()
}

fn render_policy_rules_section(rules: &[RbacPolicyRule], theme: &OrbitTheme) -> AnyElement {
    if rules.is_empty() {
        return render_drawer_section(
            "PERMISSION RULES",
            apply_text_step(div(), theme.typography.size_xs)
                .text_color(theme.text.muted)
                .child("No policy rules defined.")
                .into_any_element(),
            theme,
        );
    }

    let cards = rules.iter().enumerate().map(|(idx, rule)| {
        let is_non_resource_only =
            rule.api_groups.is_empty() && !rule.non_resource_urls.is_empty();
        let groups: Vec<String> = rule
            .api_groups
            .iter()
            .map(|g| {
                if g.is_empty() {
                    "core (\"\")".to_string()
                } else {
                    g.clone()
                }
            })
            .collect();

        let verbs: AnyElement = if rule.verbs.is_empty() {
            apply_text_step(div(), theme.typography.size_xs)
                .text_color(theme.text.muted)
                .child("-")
                .into_any_element()
        } else {
            div()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .flex_wrap()
                .gap(px(4.0))
                .children(rule.verbs.iter().map(|verb| {
                    let badge = match classify_rbac_verb(verb) {
                        RbacVerbRisk::Danger => Badge::new(verb.clone()).tone(StatusTone::Danger),
                        RbacVerbRisk::Warning => Badge::new(verb.clone()).tone(StatusTone::Warning),
                        RbacVerbRisk::ReadOnly => Badge::new(verb.clone())
                            .tone(StatusTone::Neutral)
                            .variant(BadgeVariant::Outline),
                    };
                    badge.size(BadgeSize::Sm).into_any_element()
                }))
                .into_any_element()
        };

        let mut card = div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .p(px(10.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(theme.border.subtle)
            .bg(theme.surface.bg_card)
            .child(
                apply_text_step(div(), theme.typography.size_xs)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text.muted)
                    .child(format!("Rule #{}", idx + 1)),
            );

        if !is_non_resource_only {
            card = card.child(render_rule_row(
                "API Groups",
                render_badge_list(&groups, "-", true, theme),
                theme,
            ));
        }

        if !rule.resources.is_empty() {
            card = card.child(render_rule_row(
                "Resources",
                render_badge_list(&rule.resources, "-", true, theme),
                theme,
            ));
        }

        if !rule.resource_names.is_empty() {
            card = card.child(render_rule_row(
                "Names",
                render_badge_list(&rule.resource_names, "-", false, theme),
                theme,
            ));
        }

        if !rule.non_resource_urls.is_empty() {
            card = card.child(render_rule_row(
                "URLs",
                render_badge_list(&rule.non_resource_urls, "-", false, theme),
                theme,
            ));
        }

        card.child(render_rule_row("Verbs", verbs, theme))
            .into_any_element()
    });

    render_drawer_section(
        "PERMISSION RULES",
        div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .children(cards)
            .into_any_element(),
        theme,
    )
}

fn render_role_ref_section(
    role_ref: &RbacRoleRef,
    binding_namespace: Option<&str>,
    on_navigate: &DrawerNavigateCallback,
    theme: &OrbitTheme,
) -> AnyElement {
    let target = resolve_role_ref_drawer_target(role_ref, binding_namespace);
    let name_el: AnyElement = if let Some(target) = target {
        let cb = on_navigate.clone();
        Button::new(
            SharedString::from(format!("rbac-roleref-{}", role_ref.name)),
            format!("{} ->", role_ref.name),
        )
        .variant(ButtonVariant::Ghost)
        .size(ButtonSize::Xs)
        .on_click(move |_, window, cx| cb(target.clone(), window, cx))
        .into_any_element()
    } else {
        apply_text_step(div(), theme.typography.size_xs)
            .text_color(theme.text.primary)
            .child(role_ref.name.clone())
            .into_any_element()
    };

    render_drawer_section(
        "ROLE REFERENCE",
        div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        apply_text_step(div(), theme.typography.size_xs)
                            .w(px(96.0))
                            .flex_shrink_0()
                            .text_color(theme.text.muted)
                            .child("Kind"),
                    )
                    .child(
                        Badge::new(role_ref.kind.clone())
                            .tone(StatusTone::Neutral)
                            .variant(BadgeVariant::Outline)
                            .size(BadgeSize::Sm),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        apply_text_step(div(), theme.typography.size_xs)
                            .w(px(96.0))
                            .flex_shrink_0()
                            .text_color(theme.text.muted)
                            .child("Name"),
                    )
                    .child(name_el),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        apply_text_step(div(), theme.typography.size_xs)
                            .w(px(96.0))
                            .flex_shrink_0()
                            .text_color(theme.text.muted)
                            .child("API Group"),
                    )
                    .child(
                        apply_text_step(div(), theme.typography.size_xs)
                            .text_color(theme.text.secondary)
                            .child(if role_ref.api_group.is_empty() {
                                "rbac.authorization.k8s.io".to_string()
                            } else {
                                role_ref.api_group.clone()
                            }),
                    ),
            )
            .into_any_element(),
        theme,
    )
}

fn render_subjects_section(
    subjects: &[RbacSubject],
    binding_namespace: Option<&str>,
    on_navigate: &DrawerNavigateCallback,
    theme: &OrbitTheme,
) -> AnyElement {
    if subjects.is_empty() {
        return render_drawer_section(
            "BOUND SUBJECTS",
            apply_text_step(div(), theme.typography.size_xs)
                .text_color(theme.text.muted)
                .child("No subjects bound.")
                .into_any_element(),
            theme,
        );
    }

    let rows = subjects.iter().enumerate().map(|(idx, subject)| {
        let target = resolve_subject_drawer_target(subject, binding_namespace);
        let ns_label = subject
            .namespace
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|ns| format!("ns: {ns}"))
            .or_else(|| {
                (subject.kind == "ServiceAccount")
                    .then_some(binding_namespace)
                    .flatten()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(|ns| format!("ns: {ns} (inherited)"))
            })
            .unwrap_or_else(|| "-".to_string());

        let name_el: AnyElement = if let Some(target) = target {
            let cb = on_navigate.clone();
            Button::new(
                SharedString::from(format!("rbac-subject-{idx}-{}", subject.name)),
                format!("{} ->", subject.name),
            )
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::Xs)
            .on_click(move |_, window, cx| cb(target.clone(), window, cx))
            .into_any_element()
        } else {
            apply_text_step(div(), theme.typography.size_xs)
                .min_w(px(0.0))
                .flex_1()
                .truncate()
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.text.primary)
                .child(subject.name.clone())
                .into_any_element()
        };

        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .px(px(10.0))
            .py(px(6.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(theme.border.subtle)
            .bg(theme.surface.bg_card)
            .child(
                div()
                    .min_w(px(0.0))
                    .flex_1()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        Badge::new(subject.kind.clone())
                            .tone(StatusTone::Neutral)
                            .variant(BadgeVariant::Outline)
                            .size(BadgeSize::Sm),
                    )
                    .child(name_el),
            )
            .child(
                apply_text_step(div(), theme.typography.size_xs)
                    .flex_shrink_0()
                    .text_color(theme.text.muted)
                    .child(ns_label),
            )
            .into_any_element()
    });

    render_drawer_section(
        "BOUND SUBJECTS",
        div().flex().flex_col().gap(px(6.0)).children(rows).into_any_element(),
        theme,
    )
}

pub fn render_service_account_drawer_overview(
    sa: &ServiceAccountInfo,
    theme: &OrbitTheme,
) -> AnyElement {
    let automount = match sa.automount_service_account_token {
        Some(true) => "Enabled (true)",
        Some(false) => "Disabled (false)",
        None => "Default (enabled)",
    };

    let info_rows = vec![
        ("Name", sa.name.clone(), true),
        ("Namespace", sa.namespace.clone(), true),
        ("Automount Token", automount.to_string(), false),
        ("UID", sa.uid.clone(), true),
        ("Age", sa.age.clone(), false),
    ];

    div()
        .flex()
        .flex_col()
        .gap(px(16.0))
        .child(render_drawer_section(
            "SERVICE ACCOUNT INFORMATION",
            render_drawer_key_values(info_rows, theme),
            theme,
        ))
        .child(render_drawer_section(
            "SECRETS",
            render_badge_list(&sa.secrets, "No secrets referenced.", false, theme),
            theme,
        ))
        .child(render_drawer_section(
            "IMAGE PULL SECRETS",
            render_badge_list(
                &sa.image_pull_secrets,
                "No image pull secrets configured.",
                false,
                theme,
            ),
            theme,
        ))
        .child(render_drawer_kv_badges("LABELS", &sa.labels, "No labels.", theme))
        .child(render_drawer_kv_badges(
            "ANNOTATIONS",
            &sa.annotations,
            "No annotations.",
            theme,
        ))
        .into_any_element()
}

pub fn render_role_drawer_overview(role: &RoleInfo, theme: &OrbitTheme) -> AnyElement {
    let info_rows = vec![
        ("Name", role.name.clone(), true),
        ("Namespace", role.namespace.clone(), true),
        ("Rules", role.rules.len().to_string(), false),
        ("UID", role.uid.clone(), true),
        ("Age", role.age.clone(), false),
    ];

    div()
        .flex()
        .flex_col()
        .gap(px(16.0))
        .child(render_drawer_section(
            "ROLE INFORMATION",
            render_drawer_key_values(info_rows, theme),
            theme,
        ))
        .child(render_policy_rules_section(&role.rules, theme))
        .child(render_drawer_kv_badges("LABELS", &role.labels, "No labels.", theme))
        .child(render_drawer_kv_badges(
            "ANNOTATIONS",
            &role.annotations,
            "No annotations.",
            theme,
        ))
        .into_any_element()
}

pub fn render_cluster_role_drawer_overview(
    role: &ClusterRoleInfo,
    theme: &OrbitTheme,
) -> AnyElement {
    let mut info_rows = vec![
        ("Name", role.name.clone(), true),
        ("Rules", role.rules.len().to_string(), false),
    ];
    if role.aggregation_selector_count > 0 {
        info_rows.push((
            "Aggregation Selectors",
            role.aggregation_selector_count.to_string(),
            false,
        ));
    }
    info_rows.push(("UID", role.uid.clone(), true));
    info_rows.push(("Age", role.age.clone(), false));

    div()
        .flex()
        .flex_col()
        .gap(px(16.0))
        .child(render_drawer_section(
            "CLUSTER ROLE INFORMATION",
            render_drawer_key_values(info_rows, theme),
            theme,
        ))
        .child(render_policy_rules_section(&role.rules, theme))
        .child(render_drawer_kv_badges("LABELS", &role.labels, "No labels.", theme))
        .child(render_drawer_kv_badges(
            "ANNOTATIONS",
            &role.annotations,
            "No annotations.",
            theme,
        ))
        .into_any_element()
}

pub fn render_role_binding_drawer_overview(
    rb: &RoleBindingInfo,
    on_navigate: DrawerNavigateCallback,
    theme: &OrbitTheme,
) -> AnyElement {
    let info_rows = vec![
        ("Name", rb.name.clone(), true),
        ("Namespace", rb.namespace.clone(), true),
        ("UID", rb.uid.clone(), true),
        ("Age", rb.age.clone(), false),
    ];

    div()
        .flex()
        .flex_col()
        .gap(px(16.0))
        .child(render_drawer_section(
            "ROLE BINDING INFORMATION",
            render_drawer_key_values(info_rows, theme),
            theme,
        ))
        .child(render_role_ref_section(
            &rb.role_ref,
            Some(&rb.namespace),
            &on_navigate,
            theme,
        ))
        .child(render_subjects_section(
            &rb.subjects,
            Some(&rb.namespace),
            &on_navigate,
            theme,
        ))
        .child(render_drawer_kv_badges("LABELS", &rb.labels, "No labels.", theme))
        .child(render_drawer_kv_badges(
            "ANNOTATIONS",
            &rb.annotations,
            "No annotations.",
            theme,
        ))
        .into_any_element()
}

pub fn render_cluster_role_binding_drawer_overview(
    crb: &ClusterRoleBindingInfo,
    on_navigate: DrawerNavigateCallback,
    theme: &OrbitTheme,
) -> AnyElement {
    let info_rows = vec![
        ("Name", crb.name.clone(), true),
        ("UID", crb.uid.clone(), true),
        ("Age", crb.age.clone(), false),
    ];

    div()
        .flex()
        .flex_col()
        .gap(px(16.0))
        .child(render_drawer_section(
            "CLUSTER ROLE BINDING INFORMATION",
            render_drawer_key_values(info_rows, theme),
            theme,
        ))
        .child(render_role_ref_section(
            &crb.role_ref,
            None,
            &on_navigate,
            theme,
        ))
        .child(render_subjects_section(
            &crb.subjects,
            None,
            &on_navigate,
            theme,
        ))
        .child(render_drawer_kv_badges("LABELS", &crb.labels, "No labels.", theme))
        .child(render_drawer_kv_badges(
            "ANNOTATIONS",
            &crb.annotations,
            "No annotations.",
            theme,
        ))
        .into_any_element()
}

pub fn render_rbac_drawer_events(
    events: &[&EventInfo],
    status: crate::components::DrawerEventsLoadStatus,
    error: Option<&str>,
    on_refresh: Option<crate::views::DrawerVoidCallback>,
    theme: &OrbitTheme,
) -> AnyElement {
    render_drawer_events_list(
        events,
        status,
        error,
        "No recent events for this RBAC resource.",
        on_refresh,
        theme,
    )
}
