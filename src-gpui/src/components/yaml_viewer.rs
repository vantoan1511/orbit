use std::rc::Rc;

use gpui::component::{
    Disableable as _, Sizable as _, Size,
    alert::Alert,
    button::{Button, ButtonVariants as _},
    clipboard::Clipboard,
    empty::{Empty, EmptyDescription, EmptyHeader},
    input::{Editor, EditorState, TabSize},
    spinner::Spinner,
};
use gpui::{AnyElement, App, Entity, FontWeight, SharedString, Window, div, prelude::*, px};

use crate::theme::{OrbitTheme, apply_text_step};

pub type YamlViewerVoidCallback = Rc<dyn Fn(&mut Window, &mut App)>;
pub type YamlViewerCopiedCallback = Rc<dyn Fn(SharedString, &mut Window, &mut App)>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum YamlLoadStatus {
    #[default]
    Idle,
    Loading,
    Loaded,
    Error,
}

pub struct YamlViewerProps<'a> {
    pub status: YamlLoadStatus,
    pub yaml_content: Option<&'a str>,
    pub editor_state: Option<&'a Entity<EditorState>>,
    pub error_message: Option<&'a str>,
    pub subtitle: SharedString,
    pub on_copied: Option<YamlViewerCopiedCallback>,
    pub on_retry: Option<YamlViewerVoidCallback>,
}

pub fn resolve_yaml_copy_text(status: YamlLoadStatus, yaml_content: Option<&str>) -> Option<String> {
    if status != YamlLoadStatus::Loaded {
        return None;
    }
    let content = yaml_content?;
    if content.is_empty() {
        return None;
    }
    Some(content.to_string())
}

pub fn new_yaml_viewer_editor(
    initial_yaml: &str,
    window: &mut Window,
    cx: &mut App,
) -> Entity<EditorState> {
    crate::views::edit::ensure_yaml_language_config_registered(cx);
    cx.new(|cx| {
        EditorState::new(window, cx)
            .language("yaml")
            .tab_size(TabSize {
                tab_size: 2,
                hard_tabs: false,
            })
            .line_number(true)
            .folding(true)
            .searchable(true)
            .default_value(initial_yaml)
    })
}

pub fn render_yaml_viewer(props: YamlViewerProps<'_>, theme: &OrbitTheme) -> AnyElement {
    let copy_text = resolve_yaml_copy_text(props.status, props.yaml_content);

    let copy_control: AnyElement = if let Some(text) = copy_text {
        Clipboard::new("yaml-viewer-copy-btn")
            .value(text)
            .tooltip("Copy YAML")
            .with_size(Size::XSmall)
            .when_some(props.on_copied, |el, cb| {
                el.on_copied(move |copied, window, cx| cb(copied, window, cx))
            })
            .into_any_element()
    } else {
        Button::new("yaml-viewer-copy-disabled")
            .ghost()
            .xsmall()
            .label("Copy")
            .disabled(true)
            .into_any_element()
    };

    let toolbar = div()
        .w_full()
        .px_3()
        .py_2()
        .border_b_1()
        .border_color(theme.border.default)
        .bg(theme.surface.bg_panel)
        .flex()
        .items_center()
        .justify_between()
        .gap_2()
        .child(
            apply_text_step(div(), theme.typography.size_xs)
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.text.secondary)
                .truncate()
                .child(props.subtitle),
        )
        .child(copy_control);

    let body: AnyElement = match props.status {
        YamlLoadStatus::Loading => div()
            .id("yaml-viewer-loading")
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .items_center()
            .justify_center()
            .gap_2()
            .p_6()
            .child(Spinner::new().small())
            .child(
                apply_text_step(div(), theme.typography.size_xs)
                    .text_color(theme.text.secondary)
                    .child("Loading live YAML manifest..."),
            )
            .into_any_element(),
        YamlLoadStatus::Error => {
            let message = props
                .error_message
                .filter(|m| !m.trim().is_empty())
                .unwrap_or("Failed to load YAML manifest.")
                .to_string();
            div()
                .id("yaml-viewer-error-container")
                .flex_1()
                .min_h_0()
                .w_full()
                .p_4()
                .flex()
                .flex_col()
                .gap_3()
                .child(Alert::error("yaml-viewer-error", message).small())
                .when_some(props.on_retry, |el, on_retry| {
                    el.child(
                        div().child(
                            Button::new("yaml-viewer-retry-btn")
                                .outline()
                                .small()
                                .label("Retry")
                                .on_click(move |_, window, cx| {
                                    on_retry(window, cx);
                                }),
                        ),
                    )
                })
                .into_any_element()
        }
        YamlLoadStatus::Idle => div()
            .id("yaml-viewer-idle")
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .items_center()
            .justify_center()
            .p_6()
            .child(
                Empty::new().header(
                    EmptyHeader::new()
                        .description(EmptyDescription::new().child("No YAML manifest loaded.")),
                ),
            )
            .into_any_element(),
        YamlLoadStatus::Loaded => match props.editor_state {
            Some(editor_state) => div()
                .id("yaml-viewer-editor-host")
                .flex_1()
                .min_h_0()
                .w_full()
                .child(Editor::new(editor_state).readonly(true).bordered(false).size_full())
                .into_any_element(),
            None => div()
                .id("yaml-viewer-empty-loaded")
                .flex_1()
                .min_h_0()
                .w_full()
                .flex()
                .items_center()
                .justify_center()
                .p_6()
                .child(
                    Empty::new().header(
                        EmptyHeader::new()
                            .description(EmptyDescription::new().child("No YAML manifest loaded.")),
                    ),
                )
                .into_any_element(),
        },
    };

    div()
        .id("yaml-viewer-root")
        .flex_1()
        .min_h(px(0.0))
        .w_full()
        .flex()
        .flex_col()
        .child(toolbar)
        .child(body)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::test::TestWindowExt as _;

    #[gpui::test]
    fn test_yaml_viewer_renders_large_manifest_5000_lines_and_switches_aurora_theme(
        cx: &mut gpui::TestAppContext,
    ) {
        let mut manifest = String::from("apiVersion: v1\nkind: ConfigMap\nmetadata:\n  name: huge\ndata:\n");
        for i in 0..5050 {
            manifest.push_str(&format!("  key-{i:04}: \"value-{i:04}\"\n"));
        }
        let line_count = manifest.lines().count();
        assert!(line_count > 5000);

        struct LargeYamlHarness {
            editor: Entity<EditorState>,
            yaml: String,
        }

        impl gpui::Render for LargeYamlHarness {
            fn render(
                &mut self,
                _window: &mut Window,
                cx: &mut gpui::Context<Self>,
            ) -> impl IntoElement {
                let theme = OrbitTheme::get(cx).clone();
                render_yaml_viewer(
                    YamlViewerProps {
                        status: YamlLoadStatus::Loaded,
                        yaml_content: Some(&self.yaml),
                        editor_state: Some(&self.editor),
                        error_message: None,
                        subtitle: "ConfigMap/huge".into(),
                        on_copied: None,
                        on_retry: None,
                    },
                    &theme,
                )
            }
        }

        let yaml_for_window = manifest.clone();
        let opened = cx.update(|cx| {
            gpui::component::init(cx);
            let dark_theme = OrbitTheme::from_config(
                &orbit_core::config::OrbitConfig::default(),
                gpui::WindowAppearance::Dark,
            );
            cx.set_global(dark_theme.clone());
            crate::theme::kit_bridge::sync_kit_theme(&dark_theme, cx);
            gpui::open_window(gpui::WindowOptions::default(), cx, |window, cx| {
                let editor = new_yaml_viewer_editor(&yaml_for_window, window, cx);
                cx.new(|_| LargeYamlHarness {
                    editor,
                    yaml: yaml_for_window,
                })
            })
        });
        assert!(opened.is_ok(), "failed to open LargeYamlHarness window");
        if let Ok((window, view)) = opened {
            cx.update(|cx| {
                let res = window.update(cx, |_, window, cx| {
                    window.render_frame(cx);
                    let editor_text = view.read(cx).editor.read(cx).value().to_string();
                    assert_eq!(editor_text.lines().count(), line_count);

                    let light_theme = OrbitTheme::from_config(
                        &orbit_core::config::OrbitConfig::default(),
                        gpui::WindowAppearance::Light,
                    );
                    cx.set_global(light_theme.clone());
                    crate::theme::kit_bridge::sync_kit_theme(&light_theme, cx);
                    window.render_frame(cx);
                });
                assert!(res.is_ok(), "render large yaml across dark/light themes");
            });
        }
    }

    #[gpui::test]
    fn test_yaml_viewer_loading_error_idle_and_copy_states(cx: &mut gpui::TestAppContext) {
        assert_eq!(resolve_yaml_copy_text(YamlLoadStatus::Idle, Some("a: 1")), None);
        assert_eq!(resolve_yaml_copy_text(YamlLoadStatus::Loading, Some("a: 1")), None);
        assert_eq!(resolve_yaml_copy_text(YamlLoadStatus::Error, Some("a: 1")), None);
        assert_eq!(resolve_yaml_copy_text(YamlLoadStatus::Loaded, Some("")), None);
        assert_eq!(
            resolve_yaml_copy_text(YamlLoadStatus::Loaded, Some("kind: Pod\n")),
            Some("kind: Pod\n".to_string())
        );

        struct StatesHarness;
        impl gpui::Render for StatesHarness {
            fn render(
                &mut self,
                _window: &mut Window,
                cx: &mut gpui::Context<Self>,
            ) -> impl IntoElement {
                let theme = OrbitTheme::get(cx).clone();
                div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .child(render_yaml_viewer(
                        YamlViewerProps {
                            status: YamlLoadStatus::Loading,
                            yaml_content: None,
                            editor_state: None,
                            error_message: None,
                            subtitle: "Pod/api".into(),
                            on_copied: None,
                            on_retry: None,
                        },
                        &theme,
                    ))
                    .child(render_yaml_viewer(
                        YamlViewerProps {
                            status: YamlLoadStatus::Error,
                            yaml_content: None,
                            editor_state: None,
                            error_message: Some("403 Forbidden"),
                            subtitle: "Pod/api".into(),
                            on_copied: None,
                            on_retry: Some(Rc::new(|_, _| {})),
                        },
                        &theme,
                    ))
                    .child(render_yaml_viewer(
                        YamlViewerProps {
                            status: YamlLoadStatus::Idle,
                            yaml_content: None,
                            editor_state: None,
                            error_message: None,
                            subtitle: "Pod/api".into(),
                            on_copied: None,
                            on_retry: None,
                        },
                        &theme,
                    ))
            }
        }

        let opened = cx.update(|cx| {
            gpui::component::init(cx);
            let theme = OrbitTheme::from_config(
                &orbit_core::config::OrbitConfig::default(),
                gpui::WindowAppearance::Dark,
            );
            cx.set_global(theme.clone());
            crate::theme::kit_bridge::sync_kit_theme(&theme, cx);
            gpui::open_window(gpui::WindowOptions::default(), cx, |_window, cx| {
                cx.new(|_| StatesHarness)
            })
        });
        assert!(opened.is_ok(), "failed to open StatesHarness window");
        if let Ok((window, _view)) = opened {
            cx.update(|cx| {
                let res = window.update(cx, |_, window, cx| {
                    window.render_frame(cx);
                });
                assert!(res.is_ok(), "render yaml viewer states");
            });
        }
    }
}
