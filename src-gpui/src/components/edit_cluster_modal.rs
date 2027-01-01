use std::rc::Rc;

use gpui::{
    AnyElement, App, Entity, FontWeight, MouseButton, SharedString, Window, div, prelude::*, px,
};
use lucide_icons::Icon;
use orbit_core::kubernetes::kubeconfig_import::ManualAuthType;
use orbit_ui::{
    Alert, AlertSize, Badge, BadgeSize, Button, ButtonSize, ButtonVariant, DialogFooter,
    DialogHeader, DialogTitle, InputState, Radio, RadioGroup, StatusTone, Switch, TabItem,
    TabVariant, Tabs, Textarea, TextareaState,
};

use crate::add_cluster_state::CLUSTER_COLOR_PRESETS;
use crate::components::add_cluster_modal::{
    ModalActionCallback, ModalAuthTypeCallback, ModalOptStringCallback, ModalStringCallback,
    parse_hex_color,
};
use crate::components::checkbox::{CheckboxProps, render_checkbox as render_stock_checkbox};
use crate::components::text_input::{
    TextInputProps, clear_text_input, create_text_input_state, render_text_input,
};
use crate::components::tooltip::TextTooltip;
use crate::edit_cluster_state::{EditClusterFieldId, EditClusterModalState, EditClusterTab};
use crate::icons::render_icon;
use crate::theme::{OrbitTheme, rgb_hex, rgba_hex};

pub type EditClusterTabCallback = Rc<dyn Fn(EditClusterTab, &mut Window, &mut App)>;

#[derive(Clone)]
pub struct EditClusterModalCallbacks {
    pub on_close: ModalActionCallback,
    pub on_select_tab: EditClusterTabCallback,
    pub on_select_color: ModalOptStringCallback,
    pub on_add_tag: ModalActionCallback,
    pub on_remove_tag: ModalStringCallback,
    pub on_toggle_safe_mode: ModalActionCallback,
    pub on_select_auth_type: ModalAuthTypeCallback,
    pub on_toggle_insecure_tls: ModalActionCallback,
    pub on_toggle_clear_ca_cert: ModalActionCallback,
    pub on_submit: ModalActionCallback,
}

pub struct EditClusterInputs {
    pub alias: Entity<InputState>,
    pub description: Entity<TextareaState>,
    pub tag_input: Entity<InputState>,
    pub server_url: Entity<InputState>,
    pub token: Entity<TextareaState>,
    pub client_cert: Entity<TextareaState>,
    pub client_key: Entity<TextareaState>,
    pub username: Entity<InputState>,
    pub password: Entity<InputState>,
    pub ca_cert: Entity<TextareaState>,
}

fn create_textarea(
    placeholder: &'static str,
    window: &mut Window,
    cx: &mut App,
) -> Entity<TextareaState> {
    cx.new(|cx| TextareaState::new_textarea(window, cx).placeholder(placeholder))
}

fn set_input_if_changed(
    input: &Entity<InputState>,
    value: &str,
    window: &mut Window,
    cx: &mut App,
) {
    input.update(cx, |state, cx| {
        if state.value().as_ref() != value {
            state.set_value(value.to_string(), window, cx);
        }
    });
}

fn set_textarea_placeholder(
    textarea: &Entity<TextareaState>,
    placeholder: &'static str,
    window: &mut Window,
    cx: &mut App,
) {
    textarea.update(cx, |state, cx| {
        state.set_placeholder(placeholder, window, cx);
    });
}

impl EditClusterInputs {
    pub fn new(state: &EditClusterModalState, window: &mut Window, cx: &mut App) -> Self {
        let alias = create_text_input_state("e.g. Production US-East", window, cx);
        let description =
            create_textarea("Optional notes about this cluster", window, cx);
        let tag_input = create_text_input_state("Add tag and press Enter", window, cx);
        let server_url =
            create_text_input_state("https://api.cluster.example.com:6443", window, cx);
        let token = create_textarea("Paste bearer token", window, cx);
        let client_cert = create_textarea("-----BEGIN CERTIFICATE-----", window, cx);
        let client_key = create_textarea("Paste PEM or base64 client key", window, cx);
        let username = create_text_input_state("admin", window, cx);
        let password = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("••••••••")
                .masked(true)
        });
        let ca_cert = create_textarea("-----BEGIN CERTIFICATE-----", window, cx);

        set_input_if_changed(&alias, &state.alias, window, cx);
        description.update(cx, |s, cx| {
            s.set_value(state.description.clone(), window, cx);
        });
        set_input_if_changed(&server_url, &state.server_url, window, cx);

        Self {
            alias,
            description,
            tag_input,
            server_url,
            token,
            client_cert,
            client_key,
            username,
            password,
            ca_cert,
        }
    }

    pub fn sync_from_details(
        &self,
        state: &EditClusterModalState,
        window: &mut Window,
        cx: &mut App,
    ) {
        set_input_if_changed(&self.server_url, &state.server_url, window, cx);
        set_input_if_changed(&self.username, &state.username, window, cx);

        set_textarea_placeholder(
            &self.token,
            if state.has_token {
                "Configured — paste a new token to replace"
            } else {
                "Paste bearer token"
            },
            window,
            cx,
        );
        set_textarea_placeholder(
            &self.client_cert,
            if state.has_client_cert {
                "Configured — paste a new client certificate to replace"
            } else {
                "-----BEGIN CERTIFICATE-----"
            },
            window,
            cx,
        );
        set_textarea_placeholder(
            &self.client_key,
            if state.has_client_key {
                "Configured — paste a new client key to replace"
            } else {
                "Paste PEM or base64 client key"
            },
            window,
            cx,
        );
        set_textarea_placeholder(
            &self.ca_cert,
            if state.has_ca_cert {
                "Configured — paste a new CA certificate to replace"
            } else {
                "-----BEGIN CERTIFICATE-----"
            },
            window,
            cx,
        );
        self.password.update(cx, |input, cx| {
            input.set_placeholder(
                if state.has_password {
                    "Configured — enter new password to replace"
                } else {
                    "••••••••"
                },
                cx,
            );
        });
    }

    pub fn multi_line_fields(&self) -> [(EditClusterFieldId, &Entity<TextareaState>); 5] {
        [
            (EditClusterFieldId::Description, &self.description),
            (EditClusterFieldId::Token, &self.token),
            (EditClusterFieldId::ClientCert, &self.client_cert),
            (EditClusterFieldId::ClientKey, &self.client_key),
            (EditClusterFieldId::CaCert, &self.ca_cert),
        ]
    }

    pub fn single_line_fields(&self) -> [(EditClusterFieldId, &Entity<InputState>); 5] {
        [
            (EditClusterFieldId::Alias, &self.alias),
            (EditClusterFieldId::TagInput, &self.tag_input),
            (EditClusterFieldId::ServerUrl, &self.server_url),
            (EditClusterFieldId::Username, &self.username),
            (EditClusterFieldId::Password, &self.password),
        ]
    }

    pub fn clear_tag_input(&self, window: &mut Window, cx: &mut App) {
        clear_text_input(&self.tag_input, window, cx);
    }
}

pub fn render_edit_cluster_modal(
    state: &EditClusterModalState,
    inputs: &EditClusterInputs,
    theme: &OrbitTheme,
    callbacks: &EditClusterModalCallbacks,
) -> AnyElement {
    let on_close_btn = callbacks.on_close.clone();
    let title = format!("Edit Cluster: {}", state.display_name());

    div()
        .id("edit-cluster-modal-card")
        .w_full()
        .max_h(px(760.0))
        .flex()
        .flex_col()
        .overflow_hidden()
        .child(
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
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .min_w_0()
                                .child(render_icon(Icon::Server, px(16.0), theme.accent.accent))
                                .child(
                                    DialogTitle::new()
                                        .text_sm()
                                        .child(SharedString::from(title)),
                                ),
                        )
                        .child(
                            Button::icon(
                                "edit-cluster-close-btn",
                                render_icon(Icon::X, px(13.0), theme.text.secondary),
                            )
                            .variant(ButtonVariant::Ghost)
                            .size(ButtonSize::Xs)
                            .disabled(state.is_submitting)
                            .on_click(move |_, window, cx| {
                                cx.stop_propagation();
                                on_close_btn(window, cx);
                            }),
                        ),
                ),
        )
        .child(render_tab_switcher(state, theme, callbacks))
        .child(
            div()
                .id("edit-cluster-modal-body")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .px_5()
                .py_4()
                .flex()
                .flex_col()
                .gap_4()
                .child(match state.active_tab {
                    EditClusterTab::General => render_general_tab(state, inputs, theme, callbacks),
                    EditClusterTab::Connection => {
                        render_connection_tab(state, inputs, theme, callbacks)
                    }
                }),
        )
        .child(render_modal_footer(state, theme, callbacks))
        .into_any_element()
}

fn render_tab_switcher(
    state: &EditClusterModalState,
    theme: &OrbitTheme,
    callbacks: &EditClusterModalCallbacks,
) -> AnyElement {
    let tabs = [
        (EditClusterTab::General, "General", Icon::SlidersHorizontal),
        (
            EditClusterTab::Connection,
            "Connection & Auth",
            Icon::ShieldCheck,
        ),
    ];
    let selected_idx = tabs
        .iter()
        .position(|(tab, _, _)| *tab == state.active_tab)
        .unwrap_or(0);
    let on_select = callbacks.on_select_tab.clone();

    let mut bar = Tabs::new("edit-cluster-tabs")
        .variant(TabVariant::Underline)
        .active_id(SharedString::from(selected_idx.to_string()))
        .on_select(move |id, window, cx| {
            if let Ok(ix) = id.parse::<usize>()
                && let Some(&(tab, _, _)) = tabs.get(ix)
            {
                on_select(tab, window, cx);
            }
        });

    for (ix, (tab, label, icon)) in tabs.into_iter().enumerate() {
        let active = state.active_tab == tab;
        let icon_color = if active {
            theme.accent.accent
        } else {
            theme.text.muted
        };
        bar = bar.item(
            TabItem::new(SharedString::from(ix.to_string()), label)
                .prefix(move || render_icon(icon, px(13.0), icon_color).into_any_element()),
        );
    }

    div()
        .w_full()
        .px_5()
        .pt_2()
        .border_b_1()
        .border_color(theme.border.default)
        .child(bar)
        .into_any_element()
}

fn render_field_label(label: &'static str, theme: &OrbitTheme) -> AnyElement {
    div()
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme.text.secondary)
        .child(label)
        .into_any_element()
}

fn render_general_tab(
    state: &EditClusterModalState,
    inputs: &EditClusterInputs,
    theme: &OrbitTheme,
    callbacks: &EditClusterModalCallbacks,
) -> AnyElement {
    let source_tag = if state.is_loading_details {
        Badge::new("Loading source...")
            .tone(StatusTone::Neutral)
            .size(BadgeSize::Xs)
    } else if state.is_orbit_managed() {
        Badge::new("Orbit-managed")
            .tone(StatusTone::Info)
            .size(BadgeSize::Xs)
    } else {
        Badge::new("External")
            .tone(StatusTone::Neutral)
            .size(BadgeSize::Xs)
    };

    let on_add_tag = callbacks.on_add_tag.clone();
    let on_clear_color = callbacks.on_select_color.clone();
    let on_toggle_safe = callbacks.on_toggle_safe_mode.clone();

    div()
        .w_full()
        .flex()
        .flex_col()
        .gap_3p5()
        // Context ID & Source
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .px_3()
                .py_2()
                .rounded(theme.style.radius_control)
                .bg(theme.surface.bg_panel)
                .border_1()
                .border_color(theme.border.default)
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_0p5()
                        .min_w_0()
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.text.muted)
                                .child("Context ID"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .font(theme.typography.mono_font(FontWeight::MEDIUM))
                                .text_color(theme.text.primary)
                                .truncate()
                                .child(state.cluster_id.clone()),
                        ),
                )
                .child(source_tag),
        )
        // Display Name
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(render_field_label("Display Name", theme))
                .child(render_text_input(
                    TextInputProps::new("edit-cluster-alias-input", &inputs.alias).small(true),
                    theme,
                )),
        )
        // Description
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(render_field_label("Description", theme))
                .child(Textarea::new(&inputs.description).small()),
        )
        // Color swatches
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1p5()
                .child(render_field_label("Color", theme))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .flex_wrap()
                        .gap_2()
                        .children(CLUSTER_COLOR_PRESETS.iter().enumerate().map(
                            |(idx, (label, hex))| {
                                let selected = state.color.as_deref() == Some(*hex);
                                let swatch_color =
                                    parse_hex_color(hex).unwrap_or_else(|| rgb_hex(0x3b82f6));
                                let hex_owned = (*hex).to_string();
                                let on_select = callbacks.on_select_color.clone();

                                div()
                                    .id(("edit-cluster-color", idx))
                                    .size_6()
                                    .rounded_full()
                                    .bg(swatch_color)
                                    .cursor_pointer()
                                    .border_2()
                                    .border_color(if selected {
                                        theme.text.primary
                                    } else {
                                        rgba_hex(0x000000, 0.0)
                                    })
                                    .tooltip(move |window, cx| {
                                        TextTooltip::new(*label).build(window, cx)
                                    })
                                    .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                                        cx.stop_propagation();
                                        on_select(Some(hex_owned.clone()), window, cx);
                                    })
                            },
                        ))
                        .when(state.color.is_some(), |el| {
                            el.child(
                                Button::new("edit-cluster-clear-color-btn", "Clear")
                                    .variant(ButtonVariant::Ghost)
                                    .size(ButtonSize::Xs)
                                    .on_click(move |_, window, cx| {
                                        on_clear_color(None, window, cx);
                                    }),
                            )
                        }),
                ),
        )
        // Tags
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1p5()
                .child(render_field_label("Tags", theme))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div().flex_1().min_w_0().child(render_text_input(
                                TextInputProps::new("edit-cluster-tag-input", &inputs.tag_input)
                                    .small(true),
                                theme,
                            )),
                        )
                        .child(
                            Button::new("edit-cluster-add-tag-btn", "Add")
                                .variant(ButtonVariant::Outline)
                                .size(ButtonSize::Sm)
                                .on_click(move |_, window, cx| {
                                    on_add_tag(window, cx);
                                }),
                        ),
                )
                .when(!state.tags.is_empty(), |el| {
                    el.child(
                        div()
                            .flex()
                            .items_center()
                            .flex_wrap()
                            .gap_1p5()
                            .children(state.tags.iter().enumerate().map(|(idx, tag)| {
                                let tag_owned = tag.clone();
                                let on_remove = callbacks.on_remove_tag.clone();
                                div()
                                    .id(("edit-cluster-tag", idx))
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .child(
                                        Badge::new(tag.clone())
                                            .tone(StatusTone::Neutral)
                                            .size(BadgeSize::Sm),
                                    )
                                    .child(
                                        Button::icon(
                                            ("edit-cluster-remove-tag", idx),
                                            render_icon(Icon::X, px(11.0), theme.text.muted),
                                        )
                                        .variant(ButtonVariant::Ghost)
                                        .size(ButtonSize::Xs)
                                        .on_click(move |_, window, cx| {
                                            on_remove(tag_owned.clone(), window, cx);
                                        }),
                                    )
                            })),
                    )
                }),
        )
        // Safe mode
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_3()
                .px_3()
                .py_2p5()
                .rounded(theme.style.radius_control)
                .bg(theme.surface.bg_panel)
                .border_1()
                .border_color(theme.border.default)
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_0p5()
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme.text.primary)
                                .child("Production Safe Mode"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.text.muted)
                                .child("Require unlock before destructive actions on this cluster."),
                        ),
                )
                .child(
                    Switch::new("edit-cluster-safe-mode-switch", state.safe_mode).on_toggle(
                        move |_, window, cx| {
                            on_toggle_safe(window, cx);
                        },
                    ),
                ),
        )
        .into_any_element()
}

fn render_connection_tab(
    state: &EditClusterModalState,
    inputs: &EditClusterInputs,
    theme: &OrbitTheme,
    callbacks: &EditClusterModalCallbacks,
) -> AnyElement {
    if state.is_loading_details {
        return div()
            .py_6()
            .text_xs()
            .text_color(theme.text.muted)
            .child("Loading cluster connection details...")
            .into_any_element();
    }

    if let Some(ref err) = state.details_error {
        return Alert::danger("edit-cluster-details-error", err.clone())
            .size(AlertSize::Sm)
            .into_any_element();
    }

    if !state.is_orbit_managed() {
        return render_external_connection_summary(state, theme);
    }

    let auth_types = [
        (ManualAuthType::Token, "Token"),
        (ManualAuthType::Certificate, "Certificate"),
        (ManualAuthType::Basic, "Basic"),
        (ManualAuthType::None, "None"),
    ];
    let selected_auth_idx = state
        .auth_type
        .and_then(|current| auth_types.iter().position(|(t, _)| *t == current));
    let on_select_auth = callbacks.on_select_auth_type.clone();
    let on_toggle_tls = callbacks.on_toggle_insecure_tls.clone();
    let on_toggle_clear_ca = callbacks.on_toggle_clear_ca_cert.clone();

    div()
        .w_full()
        .flex()
        .flex_col()
        .gap_3p5()
        .when(state.will_reconnect_on_save(), |el| {
            el.child(Alert::info(
                "edit-cluster-reconnect-notice",
                "Saving connection or credential changes will reconnect the active cluster and close active watchers, logs, terminals, and port forwards.",
            ))
        })
        // API Server URL
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(render_field_label("API Server URL", theme))
                .child(render_text_input(
                    TextInputProps::new("edit-cluster-server-url-input", &inputs.server_url)
                        .small(true),
                    theme,
                )),
        )
        // Auth Type
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1p5()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(render_field_label("Authentication", theme))
                        .child(
                            Badge::new(state.auth_type_label.clone())
                                .tone(StatusTone::Neutral)
                                .size(BadgeSize::Xs),
                        ),
                )
                .child(
                    RadioGroup::horizontal("edit-cluster-auth-group")
                        .selected_index(selected_auth_idx)
                        .on_change(move |ix, window, cx| {
                            if let Some(&(auth, _)) = auth_types.get(*ix) {
                                on_select_auth(auth, window, cx);
                            }
                        })
                        .children(auth_types.iter().enumerate().map(|(ix, (_, label))| {
                            Radio::new(("edit-cluster-auth-radio", ix)).label(*label)
                        })),
                ),
        )
        // Conditional auth fields
        .child(match state.auth_type {
            Some(ManualAuthType::Token) => div()
                .flex()
                .flex_col()
                .gap_1()
                .child(render_field_label("Bearer Token", theme))
                .child(Textarea::new(&inputs.token).small())
                .into_any_element(),
            Some(ManualAuthType::Certificate) => div()
                .flex()
                .flex_col()
                .gap_2p5()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(render_field_label("Client Certificate (PEM or base64)", theme))
                        .child(Textarea::new(&inputs.client_cert).small()),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(render_field_label("Client Key (PEM or base64)", theme))
                        .child(Textarea::new(&inputs.client_key).small()),
                )
                .into_any_element(),
            Some(ManualAuthType::Basic) => div()
                .flex()
                .flex_col()
                .gap_2p5()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(render_field_label("Username", theme))
                        .child(render_text_input(
                            TextInputProps::new("edit-cluster-username-input", &inputs.username)
                                .small(true),
                            theme,
                        )),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(render_field_label("Password", theme))
                        .child(render_text_input(
                            TextInputProps::new("edit-cluster-password-input", &inputs.password)
                                .small(true)
                                .mask_toggle(true),
                            theme,
                        )),
                )
                .into_any_element(),
            Some(ManualAuthType::None) => div()
                .text_xs()
                .text_color(theme.text.muted)
                .child("No client authentication credentials will be stored for this context.")
                .into_any_element(),
            None => Alert::info(
                "edit-cluster-unmanaged-auth",
                format!(
                    "This context uses {} authentication, which is preserved automatically unless you choose a different auth mode above.",
                    state.auth_type_label
                ),
            )
            .into_any_element(),
        })
        // TLS Verification
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(render_stock_checkbox(
                    CheckboxProps::new("edit-cluster-insecure-tls")
                        .checked(state.insecure_skip_tls_verify)
                        .label("Skip TLS Verification (insecure)")
                        .on_change(move |_, window, cx| {
                            on_toggle_tls(window, cx);
                        }),
                )),
        )
        // CA Cert
        .when(!state.insecure_skip_tls_verify, |el| {
            el.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(render_field_label(
                                "CA Certificate (optional, PEM or base64)",
                                theme,
                            ))
                            .when(state.has_ca_cert, |row| {
                                row.child(
                                    Button::new(
                                        "edit-cluster-clear-ca-btn",
                                        if state.clear_ca_cert {
                                            "Undo Clear CA"
                                        } else {
                                            "Clear CA"
                                        },
                                    )
                                    .variant(ButtonVariant::Ghost)
                                    .size(ButtonSize::Xs)
                                    .on_click(move |_, window, cx| {
                                        on_toggle_clear_ca(window, cx);
                                    }),
                                )
                            }),
                    )
                    .child(Textarea::new(&inputs.ca_cert).small()),
            )
        })
        .into_any_element()
}

fn render_external_connection_summary(
    state: &EditClusterModalState,
    theme: &OrbitTheme,
) -> AnyElement {
    let row = |label: &'static str, value: String| {
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap_3()
            .px_3()
            .py_2()
            .rounded(theme.style.radius_control)
            .bg(theme.surface.bg_panel)
            .border_1()
            .border_color(theme.border.default)
            .child(div().text_xs().text_color(theme.text.muted).child(label))
            .child(
                div()
                    .text_xs()
                    .font(theme.typography.mono_font(FontWeight::NORMAL))
                    .text_color(theme.text.primary)
                    .truncate()
                    .child(value),
            )
    };

    div()
        .w_full()
        .flex()
        .flex_col()
        .gap_3()
        .child(Alert::info(
            "edit-cluster-external-alert",
            "This cluster is loaded from an external kubeconfig file. Connection settings and credentials are read-only in Orbit to prevent unintended edits to your external file.",
        ))
        .child(row(
            "Source File",
            state
                .source_file_path()
                .unwrap_or("Unknown")
                .to_string(),
        ))
        .child(row(
            "Server URL",
            if state.server_url.is_empty() {
                "—".to_string()
            } else {
                state.server_url.clone()
            },
        ))
        .child(row("Auth Type", state.auth_type_label.clone()))
        .into_any_element()
}

fn render_modal_footer(
    state: &EditClusterModalState,
    theme: &OrbitTheme,
    callbacks: &EditClusterModalCallbacks,
) -> AnyElement {
    let on_cancel = callbacks.on_close.clone();
    let on_submit = callbacks.on_submit.clone();

    div()
        .w_full()
        .flex()
        .flex_col()
        .when_some(state.submit_error.clone(), |el, err| {
            el.child(
                div()
                    .px_5()
                    .pb_2()
                    .child(Alert::danger("edit-cluster-submit-error", err).size(AlertSize::Sm)),
            )
        })
        .child(
            DialogFooter::new()
                .px_5()
                .py_3()
                .border_t_1()
                .border_color(theme.border.default)
                .flex()
                .items_center()
                .justify_end()
                .gap_2()
                .child(
                    Button::new("edit-cluster-cancel-btn", "Cancel")
                        .variant(ButtonVariant::Outline)
                        .size(ButtonSize::Sm)
                        .disabled(state.is_submitting)
                        .on_click(move |_, window, cx| {
                            on_cancel(window, cx);
                        }),
                )
                .child(
                    Button::new("edit-cluster-save-btn", state.submit_label())
                        .variant(ButtonVariant::Primary)
                        .size(ButtonSize::Sm)
                        .disabled(!state.can_submit())
                        .on_click(move |_, window, cx| {
                            on_submit(window, cx);
                        }),
                ),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use orbit_core::kubernetes::kubeconfig_import::{ClusterConfigSource, ClusterEditDetails};
    use orbit_core::kubernetes::models::ClusterInfo;

    struct EditClusterPreviewView {
        state: EditClusterModalState,
        inputs: EditClusterInputs,
        callbacks: EditClusterModalCallbacks,
    }

    impl Render for EditClusterPreviewView {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let theme = OrbitTheme::get(cx).clone();
            render_edit_cluster_modal(&self.state, &self.inputs, &theme, &self.callbacks)
        }
    }

    fn noop_callbacks() -> EditClusterModalCallbacks {
        EditClusterModalCallbacks {
            on_close: Rc::new(|_, _| {}),
            on_select_tab: Rc::new(|_, _, _| {}),
            on_select_color: Rc::new(|_, _, _| {}),
            on_add_tag: Rc::new(|_, _| {}),
            on_remove_tag: Rc::new(|_, _, _| {}),
            on_toggle_safe_mode: Rc::new(|_, _| {}),
            on_select_auth_type: Rc::new(|_, _, _| {}),
            on_toggle_insecure_tls: Rc::new(|_, _| {}),
            on_toggle_clear_ca_cert: Rc::new(|_, _| {}),
            on_submit: Rc::new(|_, _| {}),
        }
    }

    #[gpui::test]
    fn test_edit_cluster_modal_renders_general_tab_and_connection_tabs_for_managed_and_external(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(|cx| {
            orbit_ui::init(cx);
            let theme = OrbitTheme::resolve(
                crate::theme::ThemeMode::Dark,
                crate::theme::UiStyle::Flat,
                crate::theme::AccentColor::Blue,
                crate::theme::SemanticColorsPreference::default(),
                gpui::WindowAppearance::Dark,
            );
            crate::theme::ui_bridge::sync_ui_theme(&theme, cx);
            cx.set_global(theme);
        });

        let mut state = EditClusterModalState::default();
        state.open(
            &ClusterInfo {
                id: "prod-ctx".to_string(),
                name: "prod-ctx".to_string(),
                status: "healthy".to_string(),
                alias: Some("Prod Primary".to_string()),
                tags: vec!["prod".to_string()],
                color: Some("#3b82f6".to_string()),
                description: Some("Main".to_string()),
                server_url: Some("https://prod.example.com:6443".to_string()),
                safe_mode: true,
            },
            true,
        );
        state.apply_details(&ClusterEditDetails {
            cluster_id: "prod-ctx".to_string(),
            source: ClusterConfigSource::OrbitManaged {
                file_path: "/tmp/orbit.yaml".to_string(),
            },
            server_url: Some("https://prod.example.com:6443".to_string()),
            auth_type_label: "Token".to_string(),
            editable_auth_type: Some(ManualAuthType::Token),
            username: None,
            insecure_skip_tls_verify: false,
            has_token: true,
            has_client_cert: false,
            has_client_key: false,
            has_password: false,
            has_ca_cert: true,
        });

        let window = cx.add_window(|window, cx| {
            let inputs = EditClusterInputs::new(&state, window, cx);
            inputs.sync_from_details(&state, window, cx);
            EditClusterPreviewView {
                state: state.clone(),
                inputs,
                callbacks: noop_callbacks(),
            }
        });

        // General tab renders
        window
            .update(cx, |view, window, cx| {
                let _ = view.render(window, cx);
                // Switch to Connection tab (Orbit-managed)
                view.state.set_tab(EditClusterTab::Connection);
                let _ = view.render(window, cx);
                // Switch to External source
                view.state.source = Some(ClusterConfigSource::External {
                    file_path: Some("/home/user/.kube/config".to_string()),
                });
                let _ = view.render(window, cx);
            })
            .expect("render edit cluster modal variants");
    }
}
