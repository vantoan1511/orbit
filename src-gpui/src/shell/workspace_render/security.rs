use gpui::component::input::InputState;
use gpui::{
    AnyElement, App, ClipboardItem, Context, Entity, MouseDownEvent, SharedString, Window, div,
    prelude::*,
};

use crate::components::{ResourceDrawerTabId, ResourceDrawerTarget};
use crate::navigation::{WorkspaceTab, WorkspaceView};
use crate::state::ResourceQuotaKindFilter;
use crate::theme::OrbitTheme;
use crate::{OrbitShell, views};

use super::make_clone_callback;

impl OrbitShell {
    pub(super) fn render_security_workspace(
        &mut self,
        view: WorkspaceView,
        panel_search_input: Option<Entity<InputState>>,
        theme: &OrbitTheme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match view {
            WorkspaceView::PodSecurity => {
                let sort_entity = cx.entity().clone();
                let on_sort = move |col_id: SharedString,
                                    _event: &gpui::ClickEvent,
                                    _window: &mut Window,
                                    cx: &mut App| {
                    sort_entity.update(cx, |shell, cx| {
                        shell
                            .resources
                            .pod_security
                            .table
                            .toggle_sort(col_id.as_ref());
                        cx.notify();
                    });
                };

                let row_entity = cx.entity().clone();
                let on_row_click = move |_row_idx: usize,
                                         row_key: SharedString,
                                         _event: &gpui::ClickEvent,
                                         _window: &mut Window,
                                         cx: &mut App| {
                    row_entity.update(cx, |shell, cx| {
                        shell.resources.pod_security.table.selected_row_key =
                            Some(row_key.to_string());
                        if let Some((ns, name)) = row_key.as_ref().split_once('/') {
                            let target = ResourceDrawerTarget::PodSecurity {
                                name: name.to_string(),
                                namespace: ns.to_string(),
                            };
                            shell.open_resource_drawer(target, ResourceDrawerTabId::Overview, cx);
                        } else {
                            cx.notify();
                        }
                    });
                };

                let ctx_entity = cx.entity().clone();
                let on_row_context_menu =
                    move |row_key: SharedString,
                          policy: &orbit_core::kubernetes::models::PolicyInfo,
                          event: &MouseDownEvent,
                          window: &mut Window,
                          cx: &mut App| {
                        let name = policy.name.clone();
                        let namespace = policy.namespace.clone();
                        let drawer_target = ResourceDrawerTarget::PodSecurity {
                            name: policy.name.clone(),
                            namespace: policy.namespace.clone(),
                        };
                        let anchor = event.position;
                        let copy_name = move |_w: &mut Window, cx: &mut App| {
                            cx.write_to_clipboard(ClipboardItem::new_string(name.clone()));
                        };
                        let filter_entity = ctx_entity.clone();
                        let filter_ns = move |_w: &mut Window, cx: &mut App| {
                            filter_entity.update(cx, |shell, cx| {
                                shell.filter_by_namespace_for_view(WorkspaceView::PodSecurity, &namespace, cx);
                            });
                        };
                        let refresh_ctx_entity = ctx_entity.clone();
                        let refresh_cb = move |_w: &mut Window, cx: &mut App| {
                            refresh_ctx_entity.update(cx, |shell, cx| {
                                shell.refresh_workspace(cx);
                            });
                        };
                        let details_entity = ctx_entity.clone();
                        let details_target = drawer_target.clone();
                        let view_details = move |_w: &mut Window, cx: &mut App| {
                            details_entity.update(cx, |shell, cx| {
                                shell.open_resource_drawer(
                                    details_target.clone(),
                                    ResourceDrawerTabId::Overview,
                                    cx,
                                );
                            });
                        };
                        let yaml_entity = ctx_entity.clone();
                        let yaml_target = drawer_target.clone();
                        let view_yaml = move |_w: &mut Window, cx: &mut App| {
                            yaml_entity.update(cx, |shell, cx| {
                                shell.open_resource_drawer(
                                    yaml_target.clone(),
                                    ResourceDrawerTabId::Yaml,
                                    cx,
                                );
                            });
                        };
                        let edit_entity = ctx_entity.clone();
                        let edit_target = drawer_target.clone();
                        let edit_resource = move |_w: &mut Window, cx: &mut App| {
                            edit_entity.update(cx, |shell, cx| {
                                shell.open_edit_tab(
                                    edit_target.kind(),
                                    edit_target.namespace(),
                                    edit_target.name(),
                                    cx,
                                );
                            });
                        };
                        let clone_resource = make_clone_callback(
                            ctx_entity.clone(),
                            drawer_target.kind(),
                            drawer_target.namespace().map(str::to_string),
                            drawer_target.name().to_string(),
                        );
                        let entries = views::pod_security::build_pod_security_context_menu_entries(
                            policy,
                            copy_name,
                            filter_ns,
                            refresh_cb,
                            view_details,
                            view_yaml,
                            edit_resource,
                            clone_resource,
                        );
                        ctx_entity.update(cx, |shell, cx| {
                            shell.resources.pod_security.table.selected_row_key =
                                Some(row_key.to_string());
                            shell.open_context_menu(anchor, entries, window, cx);
                        });
                    };

                let refresh_entity = cx.entity().clone();
                let on_refresh = move |_window: &mut Window, cx: &mut App| {
                    refresh_entity.update(cx, |shell, cx| {
                        shell.refresh_workspace(cx);
                    });
                };

                let yaml_entity = cx.entity().clone();
                let on_row_quick_yaml =
                    move |_row_idx: usize,
                          row_key: SharedString,
                          _event: &gpui::ClickEvent,
                          _window: &mut Window,
                          cx: &mut App| {
                        yaml_entity.update(cx, |shell, cx| {
                            shell.resources.pod_security.table.selected_row_key =
                                Some(row_key.to_string());
                            if let Some((ns, name)) = row_key.as_ref().split_once('/') {
                                let target = ResourceDrawerTarget::PodSecurity {
                                    name: name.to_string(),
                                    namespace: ns.to_string(),
                                };
                                shell.open_resource_drawer(target, ResourceDrawerTabId::Yaml, cx);
                            } else {
                                cx.notify();
                            }
                        });
                    };

                views::pod_security::render_pod_security_view(
                    &self.resources.pod_security,
                    &self.resources.namespaces,
                    Some(self.render_namespace_trigger_control_for(
                        &WorkspaceTab::View(WorkspaceView::PodSecurity).tab_id(),
                        WorkspaceView::PodSecurity,
                        gpui::Anchor::TopLeft,
                        theme,
                        cx,
                    )),
                    theme,
                    on_sort,
                    on_row_click,
                    on_row_quick_yaml,
                    on_row_context_menu,
                    on_refresh,
                    Some(self.table_enhancement_callbacks(
                        WorkspaceView::PodSecurity,
                        panel_search_input,
                        cx,
                    )),
                )
            }
            WorkspaceView::ResourceQuotas => {
                let kind_entity = cx.entity().clone();
                let on_kind_filter =
                    move |filter: ResourceQuotaKindFilter, _window: &mut Window, cx: &mut App| {
                        kind_entity.update(cx, |shell, cx| {
                            shell.resources.resource_quotas.set_kind_filter(filter);
                            cx.notify();
                        });
                    };

                let sort_entity = cx.entity().clone();
                let on_sort = move |col_id: SharedString,
                                    _event: &gpui::ClickEvent,
                                    _window: &mut Window,
                                    cx: &mut App| {
                    sort_entity.update(cx, |shell, cx| {
                        shell
                            .resources
                            .resource_quotas
                            .table
                            .toggle_sort(col_id.as_ref());
                        cx.notify();
                    });
                };

                let row_entity = cx.entity().clone();
                let on_row_click = move |_row_idx: usize,
                                         row_key: SharedString,
                                         _event: &gpui::ClickEvent,
                                         _window: &mut Window,
                                         cx: &mut App| {
                    row_entity.update(cx, |shell, cx| {
                        shell.resources.resource_quotas.table.selected_row_key =
                            Some(row_key.to_string());
                        let mut parts = row_key.as_ref().splitn(3, '/');
                        if let (Some(kind), Some(ns), Some(name)) =
                            (parts.next(), parts.next(), parts.next())
                        {
                            let target = if kind.eq_ignore_ascii_case("LimitRange") {
                                ResourceDrawerTarget::LimitRange {
                                    name: name.to_string(),
                                    namespace: ns.to_string(),
                                }
                            } else {
                                ResourceDrawerTarget::ResourceQuota {
                                    name: name.to_string(),
                                    namespace: ns.to_string(),
                                }
                            };
                            shell.open_resource_drawer(target, ResourceDrawerTabId::Overview, cx);
                        } else {
                            cx.notify();
                        }
                    });
                };

                let ctx_entity = cx.entity().clone();
                let on_row_context_menu =
                    move |row_key: SharedString,
                          policy: &orbit_core::kubernetes::models::PolicyInfo,
                          event: &MouseDownEvent,
                          window: &mut Window,
                          cx: &mut App| {
                        let name = policy.name.clone();
                        let namespace = policy.namespace.clone();
                        let drawer_target = if policy.kind.eq_ignore_ascii_case("LimitRange") {
                            ResourceDrawerTarget::LimitRange {
                                name: policy.name.clone(),
                                namespace: policy.namespace.clone(),
                            }
                        } else {
                            ResourceDrawerTarget::ResourceQuota {
                                name: policy.name.clone(),
                                namespace: policy.namespace.clone(),
                            }
                        };
                        let anchor = event.position;
                        let copy_name = move |_w: &mut Window, cx: &mut App| {
                            cx.write_to_clipboard(ClipboardItem::new_string(name.clone()));
                        };
                        let filter_entity = ctx_entity.clone();
                        let filter_ns = move |_w: &mut Window, cx: &mut App| {
                            filter_entity.update(cx, |shell, cx| {
                                shell.filter_by_namespace_for_view(WorkspaceView::ResourceQuotas, &namespace, cx);
                            });
                        };
                        let refresh_ctx_entity = ctx_entity.clone();
                        let refresh_cb = move |_w: &mut Window, cx: &mut App| {
                            refresh_ctx_entity.update(cx, |shell, cx| {
                                shell.refresh_workspace(cx);
                            });
                        };
                        let details_entity = ctx_entity.clone();
                        let details_target = drawer_target.clone();
                        let view_details = move |_w: &mut Window, cx: &mut App| {
                            details_entity.update(cx, |shell, cx| {
                                shell.open_resource_drawer(
                                    details_target.clone(),
                                    ResourceDrawerTabId::Overview,
                                    cx,
                                );
                            });
                        };
                        let yaml_entity = ctx_entity.clone();
                        let yaml_target = drawer_target.clone();
                        let view_yaml = move |_w: &mut Window, cx: &mut App| {
                            yaml_entity.update(cx, |shell, cx| {
                                shell.open_resource_drawer(
                                    yaml_target.clone(),
                                    ResourceDrawerTabId::Yaml,
                                    cx,
                                );
                            });
                        };
                        let delete_action = {
                            let e = ctx_entity.clone();
                            let kind = policy.kind.clone();
                            let ns = policy.namespace.clone();
                            let name = policy.name.clone();
                            move |window: &mut Window, cx: &mut App| {
                                e.update(cx, |shell, cx| {
                                    shell.open_delete_confirm_modal(
                                        &kind,
                                        Some(&ns),
                                        &name,
                                        window,
                                        cx,
                                    );
                                });
                            }
                        };
                        let edit_entity = ctx_entity.clone();
                        let edit_target = drawer_target.clone();
                        let edit_resource = move |_w: &mut Window, cx: &mut App| {
                            edit_entity.update(cx, |shell, cx| {
                                shell.open_edit_tab(
                                    edit_target.kind(),
                                    edit_target.namespace(),
                                    edit_target.name(),
                                    cx,
                                );
                            });
                        };
                        let clone_resource = make_clone_callback(
                            ctx_entity.clone(),
                            drawer_target.kind(),
                            drawer_target.namespace().map(str::to_string),
                            drawer_target.name().to_string(),
                        );
                        let entries =
                            views::resource_quotas::build_resource_policy_context_menu_entries(
                                policy,
                                copy_name,
                                filter_ns,
                                refresh_cb,
                                view_details,
                                view_yaml,
                                edit_resource,
                                clone_resource,
                                delete_action,
                            );
                        ctx_entity.update(cx, |shell, cx| {
                            shell.resources.resource_quotas.table.selected_row_key =
                                Some(row_key.to_string());
                            shell.open_context_menu(anchor, entries, window, cx);
                        });
                    };

                let refresh_entity = cx.entity().clone();
                let on_refresh = move |_window: &mut Window, cx: &mut App| {
                    refresh_entity.update(cx, |shell, cx| {
                        shell.refresh_workspace(cx);
                    });
                };

                let yaml_entity = cx.entity().clone();
                let on_row_quick_yaml =
                    move |_row_idx: usize,
                          row_key: SharedString,
                          _event: &gpui::ClickEvent,
                          _window: &mut Window,
                          cx: &mut App| {
                        yaml_entity.update(cx, |shell, cx| {
                            shell.resources.resource_quotas.table.selected_row_key =
                                Some(row_key.to_string());
                            let mut parts = row_key.as_ref().splitn(3, '/');
                            if let (Some(kind), Some(ns), Some(name)) =
                                (parts.next(), parts.next(), parts.next())
                            {
                                let target = if kind.eq_ignore_ascii_case("LimitRange") {
                                    ResourceDrawerTarget::LimitRange {
                                        name: name.to_string(),
                                        namespace: ns.to_string(),
                                    }
                                } else {
                                    ResourceDrawerTarget::ResourceQuota {
                                        name: name.to_string(),
                                        namespace: ns.to_string(),
                                    }
                                };
                                shell.open_resource_drawer(target, ResourceDrawerTabId::Yaml, cx);
                            } else {
                                cx.notify();
                            }
                        });
                    };

                views::resource_quotas::render_resource_quotas_view(
                    &self.resources.resource_quotas,
                    &self.resources.namespaces,
                    Some(self.render_namespace_trigger_control_for(
                        &WorkspaceTab::View(WorkspaceView::ResourceQuotas).tab_id(),
                        WorkspaceView::ResourceQuotas,
                        gpui::Anchor::TopLeft,
                        theme,
                        cx,
                    )),
                    theme,
                    on_kind_filter,
                    on_sort,
                    on_row_click,
                    on_row_quick_yaml,
                    on_row_context_menu,
                    on_refresh,
                    self.multi_kind_add_callback(
                        Some(WorkspaceView::ResourceQuotas),
                        views::resource_quotas::resolve_resource_quota_create_kind(
                            self.resources.resource_quotas.kind_filter,
                        ),
                        &views::resource_quotas::RESOURCE_QUOTA_CREATE_KINDS,
                        cx,
                    ),
                    Some(self.table_enhancement_callbacks(
                        WorkspaceView::ResourceQuotas,
                        panel_search_input,
                        cx,
                    )),
                )
            }
            WorkspaceView::AdmissionWebhooks => {
                let sort_entity = cx.entity().clone();
                let on_sort = move |col_id: SharedString,
                                    _event: &gpui::ClickEvent,
                                    _window: &mut Window,
                                    cx: &mut App| {
                    sort_entity.update(cx, |shell, cx| {
                        shell
                            .resources
                            .list_views
                            .admission_webhooks
                            .table
                            .toggle_sort(col_id.as_ref());
                        cx.notify();
                    });
                };

                let row_entity = cx.entity().clone();
                let on_row_click = move |_row_idx: usize,
                                         row_key: SharedString,
                                         _event: &gpui::ClickEvent,
                                         _window: &mut Window,
                                         cx: &mut App| {
                    row_entity.update(cx, |shell, cx| {
                        shell
                            .resources
                            .list_views
                            .admission_webhooks
                            .table
                            .selected_row_key = Some(row_key.to_string());
                        if let Some((kind, name)) = row_key.as_ref().split_once('/') {
                            let target = ResourceDrawerTarget::AdmissionWebhook {
                                is_mutating: kind
                                    .eq_ignore_ascii_case("MutatingWebhookConfiguration"),
                                name: name.to_string(),
                            };
                            shell.open_resource_drawer(target, ResourceDrawerTabId::Overview, cx);
                        } else {
                            cx.notify();
                        }
                    });
                };

                let yaml_entity = cx.entity().clone();
                let on_row_quick_yaml =
                    move |_row_idx: usize,
                          row_key: SharedString,
                          _event: &gpui::ClickEvent,
                          _window: &mut Window,
                          cx: &mut App| {
                        yaml_entity.update(cx, |shell, cx| {
                            shell
                                .resources
                                .list_views
                                .admission_webhooks
                                .table
                                .selected_row_key = Some(row_key.to_string());
                            if let Some((kind, name)) = row_key.as_ref().split_once('/') {
                                let target = ResourceDrawerTarget::AdmissionWebhook {
                                    is_mutating: kind
                                        .eq_ignore_ascii_case("MutatingWebhookConfiguration"),
                                    name: name.to_string(),
                                };
                                shell.open_resource_drawer(target, ResourceDrawerTabId::Yaml, cx);
                            } else {
                                cx.notify();
                            }
                        });
                    };

                let ctx_entity = cx.entity().clone();
                let on_row_context_menu =
                    move |row_key: SharedString,
                          policy: &orbit_core::kubernetes::models::PolicyInfo,
                          event: &MouseDownEvent,
                          window: &mut Window,
                          cx: &mut App| {
                        let name = policy.name.clone();
                        let drawer_target = ResourceDrawerTarget::AdmissionWebhook {
                            is_mutating: policy
                                .kind
                                .eq_ignore_ascii_case("MutatingWebhookConfiguration"),
                            name: policy.name.clone(),
                        };
                        let anchor = event.position;
                        let copy_name = move |_w: &mut Window, cx: &mut App| {
                            cx.write_to_clipboard(ClipboardItem::new_string(name.clone()));
                        };
                        let refresh_ctx_entity = ctx_entity.clone();
                        let refresh_cb = move |_w: &mut Window, cx: &mut App| {
                            refresh_ctx_entity.update(cx, |shell, cx| {
                                shell.refresh_workspace(cx);
                            });
                        };
                        let details_entity = ctx_entity.clone();
                        let details_target = drawer_target.clone();
                        let view_details = move |_w: &mut Window, cx: &mut App| {
                            details_entity.update(cx, |shell, cx| {
                                shell.open_resource_drawer(
                                    details_target.clone(),
                                    ResourceDrawerTabId::Overview,
                                    cx,
                                );
                            });
                        };
                        let yaml_ctx_entity = ctx_entity.clone();
                        let yaml_target = drawer_target.clone();
                        let view_yaml = move |_w: &mut Window, cx: &mut App| {
                            yaml_ctx_entity.update(cx, |shell, cx| {
                                shell.open_resource_drawer(
                                    yaml_target.clone(),
                                    ResourceDrawerTabId::Yaml,
                                    cx,
                                );
                            });
                        };
                        let edit_entity = ctx_entity.clone();
                        let edit_target = drawer_target.clone();
                        let edit_resource = move |_w: &mut Window, cx: &mut App| {
                            edit_entity.update(cx, |shell, cx| {
                                shell.open_edit_tab(
                                    edit_target.kind(),
                                    edit_target.namespace(),
                                    edit_target.name(),
                                    cx,
                                );
                            });
                        };
                        let clone_resource = make_clone_callback(
                            ctx_entity.clone(),
                            drawer_target.kind(),
                            drawer_target.namespace().map(str::to_string),
                            drawer_target.name().to_string(),
                        );
                        let entries =
                            views::admission_webhooks::build_admission_webhook_context_menu_entries(
                                copy_name,
                                refresh_cb,
                                view_details,
                                view_yaml,
                                edit_resource,
                                clone_resource,
                            );
                        ctx_entity.update(cx, |shell, cx| {
                            shell
                                .resources
                                .list_views
                                .admission_webhooks
                                .table
                                .selected_row_key = Some(row_key.to_string());
                            shell.open_context_menu(anchor, entries, window, cx);
                        });
                    };

                let refresh_entity = cx.entity().clone();
                let on_refresh = move |_window: &mut Window, cx: &mut App| {
                    refresh_entity.update(cx, |shell, cx| {
                        shell.refresh_workspace(cx);
                    });
                };

                views::admission_webhooks::render_admission_webhooks_view(
                    &self.resources.list_views.admission_webhooks,
                    theme,
                    on_sort,
                    on_row_click,
                    on_row_quick_yaml,
                    on_row_context_menu,
                    on_refresh,
                    self.multi_kind_add_callback(
                        None,
                        None,
                        &views::admission_webhooks::ADMISSION_WEBHOOK_CREATE_KINDS,
                        cx,
                    ),
                    Some(self.table_enhancement_callbacks(
                        WorkspaceView::AdmissionWebhooks,
                        panel_search_input,
                        cx,
                    )),
                )
            }
            WorkspaceView::SecurityOverview => {
                let sort_entity = cx.entity().clone();
                let on_sort = move |col_id: SharedString,
                                    _event: &gpui::ClickEvent,
                                    _window: &mut Window,
                                    cx: &mut App| {
                    sort_entity.update(cx, |shell, cx| {
                        shell
                            .resources
                            .list_views
                            .security_overview
                            .table
                            .toggle_sort(col_id.as_ref());
                        cx.notify();
                    });
                };

                let row_entity = cx.entity().clone();
                let on_row_click = move |_row_idx: usize,
                                         row_key: SharedString,
                                         _event: &gpui::ClickEvent,
                                         _window: &mut Window,
                                         cx: &mut App| {
                    row_entity.update(cx, |shell, cx| {
                        shell
                            .resources
                            .list_views
                            .security_overview
                            .table
                            .selected_row_key = Some(row_key.to_string());
                        let mut parts = row_key.as_ref().splitn(3, '/');
                        if let (Some(kind), Some(ns), Some(name)) =
                            (parts.next(), parts.next(), parts.next())
                        {
                            let target = ResourceDrawerTarget::SecurityPolicy {
                                kind: kind.to_string(),
                                name: name.to_string(),
                                namespace: ns.to_string(),
                            };
                            shell.open_resource_drawer(target, ResourceDrawerTabId::Overview, cx);
                        } else {
                            cx.notify();
                        }
                    });
                };

                let yaml_entity = cx.entity().clone();
                let on_row_quick_yaml =
                    move |_row_idx: usize,
                          row_key: SharedString,
                          _event: &gpui::ClickEvent,
                          _window: &mut Window,
                          cx: &mut App| {
                        yaml_entity.update(cx, |shell, cx| {
                            shell
                                .resources
                                .list_views
                                .security_overview
                                .table
                                .selected_row_key = Some(row_key.to_string());
                            let mut parts = row_key.as_ref().splitn(3, '/');
                            if let (Some(kind), Some(ns), Some(name)) =
                                (parts.next(), parts.next(), parts.next())
                            {
                                let target = ResourceDrawerTarget::SecurityPolicy {
                                    kind: kind.to_string(),
                                    name: name.to_string(),
                                    namespace: ns.to_string(),
                                };
                                shell.open_resource_drawer(target, ResourceDrawerTabId::Yaml, cx);
                            } else {
                                cx.notify();
                            }
                        });
                    };

                let ctx_entity = cx.entity().clone();
                let on_row_context_menu =
                    move |row_key: SharedString,
                          policy: &orbit_core::kubernetes::models::PolicyInfo,
                          event: &MouseDownEvent,
                          window: &mut Window,
                          cx: &mut App| {
                        let name = policy.name.clone();
                        let namespace = policy.namespace.clone();
                        let drawer_target = ResourceDrawerTarget::SecurityPolicy {
                            kind: policy.kind.clone(),
                            name: policy.name.clone(),
                            namespace: policy.namespace.clone(),
                        };
                        let anchor = event.position;
                        let copy_name = move |_w: &mut Window, cx: &mut App| {
                            cx.write_to_clipboard(ClipboardItem::new_string(name.clone()));
                        };
                        let filter_entity = ctx_entity.clone();
                        let filter_ns =
                            (!namespace.is_empty() && namespace != "-").then(move || {
                                let ns_clone = namespace.clone();
                                move |_w: &mut Window, cx: &mut App| {
                                    filter_entity.update(cx, |shell, cx| {
                                        shell.filter_by_namespace_for_view(WorkspaceView::SecurityOverview, &ns_clone, cx);
                                    });
                                }
                            });
                        let refresh_ctx_entity = ctx_entity.clone();
                        let refresh_cb = move |_w: &mut Window, cx: &mut App| {
                            refresh_ctx_entity.update(cx, |shell, cx| {
                                shell.refresh_workspace(cx);
                            });
                        };
                        let details_entity = ctx_entity.clone();
                        let details_target = drawer_target.clone();
                        let view_details = move |_w: &mut Window, cx: &mut App| {
                            details_entity.update(cx, |shell, cx| {
                                shell.open_resource_drawer(
                                    details_target.clone(),
                                    ResourceDrawerTabId::Overview,
                                    cx,
                                );
                            });
                        };
                        let yaml_ctx_entity = ctx_entity.clone();
                        let yaml_target = drawer_target.clone();
                        let view_yaml = move |_w: &mut Window, cx: &mut App| {
                            yaml_ctx_entity.update(cx, |shell, cx| {
                                shell.open_resource_drawer(
                                    yaml_target.clone(),
                                    ResourceDrawerTabId::Yaml,
                                    cx,
                                );
                            });
                        };
                        let edit_entity = ctx_entity.clone();
                        let edit_target = drawer_target.clone();
                        let edit_resource = move |_w: &mut Window, cx: &mut App| {
                            edit_entity.update(cx, |shell, cx| {
                                shell.open_edit_tab(
                                    edit_target.kind(),
                                    edit_target.namespace(),
                                    edit_target.name(),
                                    cx,
                                );
                            });
                        };
                        let clone_resource = make_clone_callback(
                            ctx_entity.clone(),
                            drawer_target.kind(),
                            drawer_target.namespace().map(str::to_string),
                            drawer_target.name().to_string(),
                        );
                        let entries =
                            views::security_overview::build_security_policy_context_menu_entries(
                                policy,
                                copy_name,
                                filter_ns,
                                refresh_cb,
                                view_details,
                                view_yaml,
                                edit_resource,
                                clone_resource,
                            );
                        ctx_entity.update(cx, |shell, cx| {
                            shell
                                .resources
                                .list_views
                                .security_overview
                                .table
                                .selected_row_key = Some(row_key.to_string());
                            shell.open_context_menu(anchor, entries, window, cx);
                        });
                    };

                let refresh_entity = cx.entity().clone();
                let on_refresh = move |_window: &mut Window, cx: &mut App| {
                    refresh_entity.update(cx, |shell, cx| {
                        shell.refresh_workspace(cx);
                    });
                };

                views::security_overview::render_security_overview_view(
                    &self.resources.list_views.security_overview,
                    &self.resources.namespaces,
                    Some(self.render_namespace_trigger_control_for(
                        &WorkspaceTab::View(WorkspaceView::SecurityOverview).tab_id(),
                        WorkspaceView::SecurityOverview,
                        gpui::Anchor::TopLeft,
                        theme,
                        cx,
                    )),
                    theme,
                    on_sort,
                    on_row_click,
                    on_row_quick_yaml,
                    on_row_context_menu,
                    on_refresh,
                    Some(self.table_enhancement_callbacks(
                        WorkspaceView::SecurityOverview,
                        panel_search_input,
                        cx,
                    )),
                )
            }
            _ => div().into_any_element(),
        }
    }
}
