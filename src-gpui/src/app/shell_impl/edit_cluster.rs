use gpui::{AnyElement, Context, Window};

use super::super::*;
use crate::components::{EditClusterInputs, EditClusterModalCallbacks, render_edit_cluster_modal};
use crate::shell::dialog::ActiveShellDialog;
use crate::state::{ClusterBridgeCommand, EditClusterFieldId, EditClusterKeyResult};
use crate::theme::OrbitTheme;

impl OrbitShell {
    pub(crate) fn open_edit_cluster_modal(
        &mut self,
        cluster_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(cluster) = self
            .state
            .clusters
            .iter()
            .find(|c| c.id == cluster_id)
            .cloned()
        else {
            return;
        };

        self.state.close_dropdown();
        self.resources.namespaces.close_all_dropdowns();
        self.context_menu.close();

        let is_active = self.state.active_cluster_id.as_deref() == Some(cluster.id.as_str());
        self.edit_cluster.open(&cluster, is_active);
        self.init_edit_cluster_inputs(window, cx);
        self.dispatch_command(ClusterBridgeCommand::LoadClusterEditDetails {
            cluster_id: cluster.id,
        });
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    pub(crate) fn init_edit_cluster_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use gpui::component::input::InputEvent as KitInputEvent;
        use orbit_ui::InputEvent;

        let inputs = EditClusterInputs::new(&self.edit_cluster, window, cx);
        let mut subscriptions = Vec::with_capacity(10);

        for (field, entity) in inputs.multi_line_fields() {
            let sub = cx.subscribe_in(
                entity,
                window,
                move |shell, input, event: &KitInputEvent, _window, cx| match event {
                    KitInputEvent::Change => {
                        let value = input.read(cx).value().to_string();
                        shell.edit_cluster.set_field_text(field, value);
                        cx.notify();
                    }
                    KitInputEvent::Focus => {
                        shell.edit_cluster.focused_field = Some(field);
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
                        shell.edit_cluster.set_field_text(field, value);
                        cx.notify();
                    }
                    InputEvent::Focus => {
                        shell.edit_cluster.focused_field = Some(field);
                    }
                    InputEvent::PressEnter { .. } => {
                        if field == EditClusterFieldId::TagInput {
                            shell.edit_cluster.commit_tag_input();
                            if let Some(inputs) = &shell.edit_cluster_inputs {
                                inputs.clear_tag_input(window, cx);
                            }
                            cx.notify();
                        } else if shell.edit_cluster.can_submit() {
                            shell.submit_edit_cluster(cx);
                        }
                    }
                    InputEvent::Blur => {}
                },
            );
            subscriptions.push(sub);
        }

        self.edit_cluster_inputs = Some(inputs);
        self.edit_cluster_subscriptions = subscriptions;
    }

    pub(crate) fn close_edit_cluster_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.edit_cluster.close();
        self.edit_cluster_inputs = None;
        self.edit_cluster_subscriptions.clear();
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    pub(crate) fn handle_edit_cluster_dialog_key(
        &mut self,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.edit_cluster.handle_key_input(key) {
            EditClusterKeyResult::CloseModal => {
                self.dismiss_dialog_state(ActiveShellDialog::EditCluster, window, cx);
            }
            EditClusterKeyResult::Submit => self.submit_edit_cluster(cx),
            EditClusterKeyResult::Consumed | EditClusterKeyResult::Ignored => {}
        }
    }

    pub(crate) fn submit_edit_cluster(&mut self, cx: &mut Context<Self>) {
        if self.edit_cluster.is_submitting {
            return;
        }
        match self.edit_cluster.build_request() {
            Ok(req) => {
                self.edit_cluster.is_submitting = true;
                self.edit_cluster.submit_error = None;
                self.dispatch_command(ClusterBridgeCommand::UpdateCluster(req));
                cx.notify();
            }
            Err(err) => {
                self.edit_cluster.submit_error = Some(err);
                cx.notify();
            }
        }
    }

    pub(crate) fn render_edit_cluster_modal_overlay(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.edit_cluster.is_open {
            return None;
        }
        let inputs = self.edit_cluster_inputs.as_ref()?;
        let theme = OrbitTheme::get(cx).clone();
        let entity = cx.entity().clone();

        let callbacks = EditClusterModalCallbacks {
            on_close: {
                let e = entity.clone();
                std::rc::Rc::new(move |window, cx| {
                    e.update(cx, |shell, cx| {
                        shell.close_edit_cluster_modal(window, cx);
                    });
                })
            },
            on_select_tab: {
                let e = entity.clone();
                std::rc::Rc::new(move |tab, _window, cx| {
                    e.update(cx, |shell, cx| {
                        shell.edit_cluster.set_tab(tab);
                        cx.notify();
                    });
                })
            },
            on_select_color: {
                let e = entity.clone();
                std::rc::Rc::new(move |color, _, cx| {
                    e.update(cx, |shell, cx| {
                        shell.edit_cluster.color = color;
                        cx.notify();
                    });
                })
            },
            on_add_tag: {
                let e = entity.clone();
                std::rc::Rc::new(move |window, cx| {
                    e.update(cx, |shell, cx| {
                        shell.edit_cluster.commit_tag_input();
                        if let Some(inputs) = &shell.edit_cluster_inputs {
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
                        shell.edit_cluster.remove_tag(&tag);
                        cx.notify();
                    });
                })
            },
            on_toggle_safe_mode: {
                let e = entity.clone();
                std::rc::Rc::new(move |_, cx| {
                    e.update(cx, |shell, cx| {
                        shell.edit_cluster.safe_mode = !shell.edit_cluster.safe_mode;
                        cx.notify();
                    });
                })
            },
            on_select_auth_type: {
                let e = entity.clone();
                std::rc::Rc::new(move |auth, _, cx| {
                    e.update(cx, |shell, cx| {
                        shell.edit_cluster.auth_type = Some(auth);
                        shell.edit_cluster.submit_error = None;
                        cx.notify();
                    });
                })
            },
            on_toggle_insecure_tls: {
                let e = entity.clone();
                std::rc::Rc::new(move |_, cx| {
                    e.update(cx, |shell, cx| {
                        shell.edit_cluster.insecure_skip_tls_verify =
                            !shell.edit_cluster.insecure_skip_tls_verify;
                        cx.notify();
                    });
                })
            },
            on_toggle_clear_ca_cert: {
                let e = entity.clone();
                std::rc::Rc::new(move |_, cx| {
                    e.update(cx, |shell, cx| {
                        shell.edit_cluster.clear_ca_cert = !shell.edit_cluster.clear_ca_cert;
                        cx.notify();
                    });
                })
            },
            on_submit: {
                let e = entity.clone();
                std::rc::Rc::new(move |_, cx| {
                    e.update(cx, |shell, cx| {
                        shell.submit_edit_cluster(cx);
                    });
                })
            },
        };

        Some(render_edit_cluster_modal(
            &self.edit_cluster,
            inputs,
            &theme,
            &callbacks,
        ))
    }
}
