use gpui::component::input::InputState;
use gpui::{AnyElement, App, Context, Entity, Window};

use crate::navigation::{WorkspaceTab, WorkspaceView};
use crate::theme::OrbitTheme;
use crate::{OrbitShell, views};

mod cluster;
mod config;
mod crds;
mod helm;
mod network_policies;
mod network_services;
mod rbac;
mod security;
mod storage;
mod workloads_apps;
mod workloads_batch;
mod workloads_pods;
mod workloads_sets;

pub(super) fn make_copy_image_callback(
    entity: gpui::Entity<OrbitShell>,
    images: Vec<String>,
) -> impl 'static + Fn(&mut Window, &mut App) {
    move |_w: &mut Window, cx: &mut App| {
        entity.update(cx, |shell, cx| {
            shell.copy_images_to_clipboard(&images, cx);
        });
    }
}

pub(super) fn make_clone_callback(
    entity: gpui::Entity<OrbitShell>,
    kind: impl Into<String>,
    namespace: Option<String>,
    name: String,
) -> impl 'static + Fn(&mut Window, &mut App) {
    let kind = kind.into();
    move |_w: &mut Window, cx: &mut App| {
        entity.update(cx, |shell, cx| {
            shell.open_clone_tab(&kind, namespace.as_deref(), &name, cx);
        });
    }
}

impl OrbitShell {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn render_workspace_tab_body(
        &mut self,
        tab: &WorkspaceTab,
        panel_search_input: Option<Entity<InputState>>,
        cluster_id: &str,
        display_name: &str,
        k8s_version: Option<&str>,
        theme: &OrbitTheme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match tab {
            WorkspaceTab::Logs(target) => {
                self.render_logs_tab_content(target, panel_search_input, theme, cx)
            }
            WorkspaceTab::Edit(target) => {
                self.render_edit_tab_content(target, theme, window, cx)
            }
            WorkspaceTab::CustomResource(target) => {
                self.render_custom_resource_tab_content(target, theme, cx)
            }
            WorkspaceTab::MigrationWelcome => {
                if let Some(marker) = self.migration_welcome.marker().cloned() {
                    let get_started_entity = cx.entity().clone();
                    let on_get_started = move |_window: &mut Window, cx: &mut App| {
                        get_started_entity.update(cx, |shell, cx| {
                            shell.dismiss_migration_welcome(cx);
                        });
                    };
                    let settings_entity = cx.entity().clone();
                    let on_open_settings = move |window: &mut Window, cx: &mut App| {
                        settings_entity.update(cx, |shell, cx| {
                            shell.open_settings_dialog(window, cx);
                        });
                    };
                    views::migration_welcome::render_migration_welcome_view(
                        &marker,
                        theme,
                        on_get_started,
                        on_open_settings,
                    )
                } else {
                    gpui::IntoElement::into_any_element(gpui::div())
                }
            }
            WorkspaceTab::WhatsNew(_) => {
                let dismiss_entity = cx.entity().clone();
                let on_dismiss = move |_window: &mut Window, cx: &mut App| {
                    dismiss_entity.update(cx, |shell, cx| {
                        shell.dismiss_whats_new(cx);
                    });
                };
                let retry_entity = cx.entity().clone();
                let on_retry = move |_window: &mut Window, cx: &mut App| {
                    retry_entity.update(cx, |shell, cx| {
                        shell.retry_whats_new_load(cx);
                    });
                };
                views::whats_new::render_whats_new_view(&self.whats_new, theme, on_dismiss, on_retry)
            }
            WorkspaceTab::View(view) => match *view {
                WorkspaceView::Overview
                | WorkspaceView::WorkloadsOverview
                | WorkspaceView::StorageOverview => self.render_overview_workspace(
                    *view,
                    cluster_id,
                    display_name,
                    k8s_version,
                    theme,
                    cx,
                ),
                WorkspaceView::Deployments | WorkspaceView::StatefulSets => {
                    self.render_workloads_apps_workspace(*view, panel_search_input, theme, cx)
                }
                WorkspaceView::ReplicaSets | WorkspaceView::DaemonSets => {
                    self.render_workloads_sets_workspace(*view, panel_search_input, theme, cx)
                }
                WorkspaceView::Jobs | WorkspaceView::CronJobs => {
                    self.render_workloads_batch_workspace(*view, panel_search_input, theme, cx)
                }
                WorkspaceView::Pods | WorkspaceView::Hpas => {
                    self.render_workloads_pods_workspace(*view, panel_search_input, theme, cx)
                }
                WorkspaceView::Services | WorkspaceView::Ingresses => {
                    self.render_network_services_workspace(*view, panel_search_input, theme, cx)
                }
                WorkspaceView::PortForward | WorkspaceView::NetworkPolicies => {
                    self.render_network_policies_workspace(*view, panel_search_input, theme, cx)
                }
                WorkspaceView::ConfigMaps | WorkspaceView::Secrets => {
                    self.render_config_workspace(*view, panel_search_input, theme, cx)
                }
                WorkspaceView::PersistentVolumes
                | WorkspaceView::PersistentVolumeClaims
                | WorkspaceView::StorageClasses => {
                    self.render_storage_workspace(*view, panel_search_input, theme, cx)
                }
                WorkspaceView::PodSecurity
                | WorkspaceView::ResourceQuotas
                | WorkspaceView::AdmissionWebhooks
                | WorkspaceView::SecurityOverview => {
                    self.render_security_workspace(*view, panel_search_input, theme, cx)
                }
                WorkspaceView::ServiceAccounts
                | WorkspaceView::Roles
                | WorkspaceView::RoleBindings
                | WorkspaceView::ClusterRoles
                | WorkspaceView::ClusterRoleBindings => {
                    self.render_rbac_workspace(*view, panel_search_input, theme, cx)
                }
                WorkspaceView::CustomResourceDefinitions => {
                    self.render_crds_workspace(panel_search_input, theme, cx)
                }
                WorkspaceView::HelmReleases => {
                    self.render_helm_releases_workspace(panel_search_input, theme, cx)
                }
                _ => self.render_cluster_workspace(
                    *view,
                    panel_search_input,
                    cluster_id,
                    display_name,
                    k8s_version,
                    theme,
                    cx,
                ),
            },
        }
    }

    fn render_overview_workspace(
        &mut self,
        view: WorkspaceView,
        cluster_id: &str,
        display_name: &str,
        k8s_version: Option<&str>,
        theme: &OrbitTheme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match view {
            WorkspaceView::WorkloadsOverview => {
                let nav_entity = cx.entity().clone();
                let on_navigate = std::rc::Rc::new(
                    move |view: WorkspaceView, _window: &mut Window, cx: &mut App| {
                        nav_entity.update(cx, |shell, cx| {
                            shell.select_workspace_view(view, cx);
                        });
                    },
                );
                let refresh_entity = cx.entity().clone();
                let on_refresh = move |_window: &mut Window, cx: &mut App| {
                    refresh_entity.update(cx, |shell, cx| {
                        shell.refresh_workspace(cx);
                    });
                };
                views::workloads_overview::render_workloads_overview_view(
                    &self.resources.workloads_overview,
                    &self.resources.namespaces,
                    theme,
                    on_navigate,
                    on_refresh,
                )
            }
            WorkspaceView::StorageOverview => {
                let nav_entity = cx.entity().clone();
                let on_navigate = std::rc::Rc::new(
                    move |view: WorkspaceView, _window: &mut Window, cx: &mut App| {
                        nav_entity.update(cx, |shell, cx| {
                            shell.select_workspace_view(view, cx);
                        });
                    },
                );
                let refresh_entity = cx.entity().clone();
                let on_refresh = move |_window: &mut Window, cx: &mut App| {
                    refresh_entity.update(cx, |shell, cx| {
                        shell.refresh_workspace(cx);
                    });
                };
                views::storage_overview::render_storage_overview_view(
                    &self.resources.storage_overview,
                    &self.resources.namespaces,
                    theme,
                    on_navigate,
                    on_refresh,
                )
            }
            _ => {
                let nav_entity = cx.entity().clone();
                let on_navigate = std::rc::Rc::new(
                    move |view: WorkspaceView, _window: &mut Window, cx: &mut App| {
                        nav_entity.update(cx, |shell, cx| {
                            shell.select_workspace_view(view, cx);
                        });
                    },
                );
                let refresh_entity = cx.entity().clone();
                let on_refresh = move |_window: &mut Window, cx: &mut App| {
                    refresh_entity.update(cx, |shell, cx| {
                        shell.refresh_workspace(cx);
                    });
                };
                let metric_entity = cx.entity().clone();
                let on_set_consumer_metric = std::rc::Rc::new(
                    move |metric: crate::state::TopConsumerMetric,
                          _window: &mut Window,
                          cx: &mut App| {
                        metric_entity.update(cx, |shell, cx| {
                            shell.resources.overview.set_telemetry_metric(metric);
                            cx.notify();
                        });
                    },
                );
                let scope_entity = cx.entity().clone();
                let on_set_consumer_scope = std::rc::Rc::new(
                    move |scope: crate::state::TopConsumerScope,
                          _window: &mut Window,
                          cx: &mut App| {
                        scope_entity.update(cx, |shell, cx| {
                            shell.resources.overview.set_telemetry_scope(scope);
                            cx.notify();
                        });
                    },
                );

                views::overview::render_overview_view(
                    cluster_id,
                    display_name,
                    k8s_version,
                    self.state.active_profile.as_ref(),
                    self.state.active_cluster(),
                    &self.resources.overview,
                    theme,
                    on_navigate,
                    on_refresh,
                    on_set_consumer_metric,
                    on_set_consumer_scope,
                )
            }
        }
    }
}
