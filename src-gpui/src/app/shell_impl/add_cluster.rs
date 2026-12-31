use gpui::{AnyElement, Context, PathPromptOptions, Window};

use super::super::*;
use crate::components::{AddClusterInputs, AddClusterModalCallbacks, render_add_cluster_modal};
use crate::state::{AddClusterFieldId, ClusterBridgeCommand};
use crate::theme::OrbitTheme;

impl OrbitShell {
    pub(crate) fn open_add_cluster_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.state.close_dropdown();
        self.resources.namespaces.close_all_dropdowns();
        self.context_menu.close();
        self.add_cluster.open(&self.state.clusters);
        self.init_add_cluster_inputs(window, cx);
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    pub(crate) fn init_add_cluster_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use gpui::component::input::InputEvent as KitInputEvent;
        use orbit_ui::InputEvent;

        let inputs = AddClusterInputs::new(window, cx);
        let mut subscriptions = Vec::with_capacity(12);

        for (field, entity) in inputs.multi_line_fields() {
            let sub = cx.subscribe_in(
                entity,
                window,
                move |shell, input, event: &KitInputEvent, _window, cx| match event {
                    KitInputEvent::Change => {
                        let value = input.read(cx).value().to_string();
                        shell.add_cluster.set_field_text(field, value);
                        cx.notify();
                    }
                    KitInputEvent::Focus => {
                        shell.add_cluster.focused_field = Some(field);
                    }
                    KitInputEvent::PressEnter { .. } | KitInputEvent::Blur => {}
                },
            );
            subscriptions.push(sub);
        }

        for (field, entity) in inputs.single_line_fields() {
            let sub = cx.subscribe_in(
                entity,
                window,
                move |shell, input, event: &InputEvent, window, cx| match event {
                    InputEvent::Change => {
                        let value = input.read(cx).value().to_string();
                        shell.add_cluster.set_field_text(field, value);
                        cx.notify();
                    }
                    InputEvent::Focus => {
                        shell.add_cluster.focused_field = Some(field);
                    }
                    InputEvent::PressEnter { .. } => {
                        if field == AddClusterFieldId::TagInput {
                            shell.add_cluster.commit_tag_input();
                            if let Some(inputs) = &shell.add_cluster_inputs {
                                inputs.clear_tag_input(window, cx);
                            }
                            cx.notify();
                        } else if shell.add_cluster.can_submit() {
                            shell.submit_add_cluster(cx);
                        }
                    }
                    InputEvent::Blur => {}
                },
            );
            subscriptions.push(sub);
        }

        self.add_cluster_inputs = Some(inputs);
        self.add_cluster_subscriptions = subscriptions;
    }

    pub(crate) fn close_add_cluster_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.add_cluster.close();
        self.add_cluster_inputs = None;
        self.add_cluster_subscriptions.clear();
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    pub(crate) fn browse_kubeconfig_file(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let paths_rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Select Kubeconfig File".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths_rx.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let path_str = path.to_string_lossy().to_string();
            let read_result = cx
                .background_executor()
                .spawn(async move {
                    std::fs::read_to_string(&path)
                        .map_err(|e| format!("Failed to read kubeconfig file: {e}"))
                })
                .await;
            let _ = this.update(cx, |shell, cx| {
                shell.add_cluster.set_file_loaded(path_str, read_result);
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn paste_into_add_cluster(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else {
            return;
        };
        self.add_cluster.set_yaml_content(text.clone());
        if let Some(inputs) = &self.add_cluster_inputs {
            inputs.sync_yaml_content(&text, window, cx);
        }
        cx.notify();
    }

    pub(crate) fn submit_add_cluster(&mut self, cx: &mut Context<Self>) {
        if self.add_cluster.is_submitting {
            return;
        }
        match self.add_cluster.build_request() {
            Ok(req) => {
                self.add_cluster.is_submitting = true;
                self.add_cluster.submit_error = None;
                self.dispatch_command(ClusterBridgeCommand::AddCluster(req));
                cx.notify();
            }
            Err(err) => {
                self.add_cluster.submit_error = Some(err);
                cx.notify();
            }
        }
    }

    pub(crate) fn render_add_cluster_modal_overlay(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.add_cluster.is_open {
            return None;
        }
        let inputs = self.add_cluster_inputs.as_ref()?;
        let theme = OrbitTheme::get(cx).clone();
        let entity = cx.entity().clone();

        let callbacks = AddClusterModalCallbacks {
            on_close: {
                let e = entity.clone();
                std::rc::Rc::new(move |window, cx| {
                    e.update(cx, |shell, cx| {
                        shell.close_add_cluster_modal(window, cx);
                    });
                })
            },
            on_select_tab: {
                let e = entity.clone();
                std::rc::Rc::new(move |tab, window, cx| {
                    e.update(cx, |shell, cx| {
                        shell.add_cluster.set_tab(tab);
                        if let Some(field) = shell.add_cluster.focused_field {
                            if let Some(inputs) = &shell.add_cluster_inputs {
                                inputs.focus_field(field, window, cx);
                            }
                        } else {
                            shell.focus_handle.focus(window, cx);
                        }
                        cx.notify();
                    });
                })
            },
            on_browse_file: {
                let e = entity.clone();
                std::rc::Rc::new(move |window, cx| {
                    e.update(cx, |shell, cx| {
                        shell.browse_kubeconfig_file(window, cx);
                    });
                })
            },
            on_paste_yaml: {
                let e = entity.clone();
                std::rc::Rc::new(move |window, cx| {
                    e.update(cx, |shell, cx| {
                        shell.paste_into_add_cluster(window, cx);
                    });
                })
            },
            on_clear_yaml: {
                let e = entity.clone();
                std::rc::Rc::new(move |window, cx| {
                    e.update(cx, |shell, cx| {
                        shell.add_cluster.set_yaml_content(String::new());
                        if let Some(inputs) = &shell.add_cluster_inputs {
                            inputs.sync_yaml_content("", window, cx);
                        }
                        cx.notify();
                    });
                })
            },
            on_select_auth_type: {
                let e = entity.clone();
                std::rc::Rc::new(move |auth, _, cx| {
                    e.update(cx, |shell, cx| {
                        shell.add_cluster.set_manual_auth_type(auth);
                        cx.notify();
                    });
                })
            },
            on_toggle_insecure_tls: {
                let e = entity.clone();
                std::rc::Rc::new(move |_, cx| {
                    e.update(cx, |shell, cx| {
                        shell.add_cluster.toggle_insecure_skip_tls();
                        cx.notify();
                    });
                })
            },
            on_toggle_context: {
                let e = entity.clone();
                std::rc::Rc::new(move |name, _, cx| {
                    e.update(cx, |shell, cx| {
                        shell.add_cluster.toggle_context(&name);
                        cx.notify();
                    });
                })
            },
            on_select_all_contexts: {
                let e = entity.clone();
                std::rc::Rc::new(move |_, cx| {
                    e.update(cx, |shell, cx| {
                        shell.add_cluster.select_all_contexts();
                        cx.notify();
                    });
                })
            },
            on_deselect_all_contexts: {
                let e = entity.clone();
                std::rc::Rc::new(move |_, cx| {
                    e.update(cx, |shell, cx| {
                        shell.add_cluster.deselect_all_contexts();
                        cx.notify();
                    });
                })
            },
            on_toggle_customization: {
                let e = entity.clone();
                std::rc::Rc::new(move |_, cx| {
                    e.update(cx, |shell, cx| {
                        shell.add_cluster.customization_expanded =
                            !shell.add_cluster.customization_expanded;
                        cx.notify();
                    });
                })
            },
            on_select_color: {
                let e = entity.clone();
                std::rc::Rc::new(move |color, _, cx| {
                    e.update(cx, |shell, cx| {
                        shell.add_cluster.color = color;
                        cx.notify();
                    });
                })
            },
            on_add_tag: {
                let e = entity.clone();
                std::rc::Rc::new(move |window, cx| {
                    e.update(cx, |shell, cx| {
                        shell.add_cluster.commit_tag_input();
                        if let Some(inputs) = &shell.add_cluster_inputs {
                            inputs.clear_tag_input(window, cx);
                        }
                        cx.notify();
                    });
                })
            },
            on_remove_tag: {
                let e = entity.clone();
                std::rc::Rc::new(move |tag, _, cx| {
                    e.update(cx, |shell, cx| {
                        shell.add_cluster.remove_tag(&tag);
                        cx.notify();
                    });
                })
            },
            on_toggle_switch_context: {
                let e = entity.clone();
                std::rc::Rc::new(move |_, cx| {
                    e.update(cx, |shell, cx| {
                        shell.add_cluster.switch_context = !shell.add_cluster.switch_context;
                        cx.notify();
                    });
                })
            },
            on_submit: {
                let e = entity.clone();
                std::rc::Rc::new(move |_, cx| {
                    e.update(cx, |shell, cx| {
                        shell.submit_add_cluster(cx);
                    });
                })
            },
        };

        Some(render_add_cluster_modal(
            &self.add_cluster,
            inputs,
            &theme,
            &callbacks,
        ))
    }
}
