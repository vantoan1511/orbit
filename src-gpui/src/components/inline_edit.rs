use std::rc::Rc;

use gpui::component::input::InputState;
use gpui::{
    AnyElement, App, ClickEvent, ElementId, Entity, MouseButton, SharedString, Window, div,
    prelude::*, px,
};
use lucide_icons::Icon;
use orbit_core::kubernetes::models::ContainerImageInfo;

use crate::components::{
    MAX_SCALE_REPLICAS, TextInputProps, TextTooltip, render_text_input,
};
use crate::icons::render_icon;
use crate::theme::OrbitTheme;
use crate::views::{render_images_cell, render_ratio_metric_cell};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InlineEditColumn {
    Replicas,
    Images,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InlineEditTarget {
    pub kind: String,
    pub namespace: String,
    pub name: String,
    pub column: InlineEditColumn,
}

impl InlineEditTarget {
    fn matches(&self, kind: &str, namespace: &str, name: &str, column: InlineEditColumn) -> bool {
        self.kind == kind
            && self.namespace == namespace
            && self.name == name
            && self.column == column
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InlineEditField {
    Replicas {
        current_desired: i32,
    },
    Image {
        container_name: String,
        original_image: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveInlineEdit {
    pub target: InlineEditTarget,
    pub field: InlineEditField,
    pub draft: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InlineEditCommit {
    NoChange,
    Scale {
        target: InlineEditTarget,
        replicas: i32,
    },
    UpdateImage {
        target: InlineEditTarget,
        container_name: String,
        image: String,
    },
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InlineEditState {
    pub active: Option<ActiveInlineEdit>,
}

impl InlineEditState {
    pub fn is_active(&self) -> bool {
        self.active.is_some()
    }

    pub fn is_editing_cell(
        &self,
        kind: &str,
        namespace: &str,
        name: &str,
        column: InlineEditColumn,
    ) -> bool {
        self.active
            .as_ref()
            .is_some_and(|edit| edit.target.matches(kind, namespace, name, column))
    }

    pub fn active_error(&self) -> Option<&str> {
        self.active.as_ref().and_then(|edit| edit.error.as_deref())
    }

    pub fn begin_replicas(
        &mut self,
        kind: impl Into<String>,
        namespace: impl Into<String>,
        name: impl Into<String>,
        current_desired: i32,
    ) -> &str {
        let draft = current_desired.to_string();
        self.active = Some(ActiveInlineEdit {
            target: InlineEditTarget {
                kind: kind.into(),
                namespace: namespace.into(),
                name: name.into(),
                column: InlineEditColumn::Replicas,
            },
            field: InlineEditField::Replicas { current_desired },
            draft,
            error: None,
        });
        self.active
            .as_ref()
            .map(|edit| edit.draft.as_str())
            .unwrap_or("")
    }

    pub fn begin_image(
        &mut self,
        kind: impl Into<String>,
        namespace: impl Into<String>,
        name: impl Into<String>,
        containers: &[ContainerImageInfo],
        images: &[String],
    ) -> Option<&str> {
        let primary = containers.first()?;
        let initial_image = if !primary.image.is_empty() {
            primary.image.clone()
        } else {
            images.first().cloned().unwrap_or_default()
        };
        let container_name = primary.name.clone();
        self.active = Some(ActiveInlineEdit {
            target: InlineEditTarget {
                kind: kind.into(),
                namespace: namespace.into(),
                name: name.into(),
                column: InlineEditColumn::Images,
            },
            field: InlineEditField::Image {
                container_name,
                original_image: initial_image.clone(),
            },
            draft: initial_image,
            error: None,
        });
        self.active.as_ref().map(|edit| edit.draft.as_str())
    }

    pub fn update_draft(&mut self, draft: impl Into<String>) {
        if let Some(active) = self.active.as_mut() {
            active.draft = draft.into();
            active.error = None;
        }
    }

    pub fn cancel(&mut self) {
        self.active = None;
    }

    pub fn validate_and_commit(&mut self) -> Result<InlineEditCommit, String> {
        let Some(active) = self.active.as_mut() else {
            return Ok(InlineEditCommit::NoChange);
        };

        let result = match &active.field {
            InlineEditField::Replicas { current_desired } => {
                match validate_inline_replicas(&active.draft) {
                    Ok(replicas) if replicas == *current_desired => Ok(InlineEditCommit::NoChange),
                    Ok(replicas) => Ok(InlineEditCommit::Scale {
                        target: active.target.clone(),
                        replicas,
                    }),
                    Err(err) => Err(err),
                }
            }
            InlineEditField::Image {
                container_name,
                original_image,
            } => match validate_inline_image(&active.draft) {
                Ok(image) if &image == original_image => Ok(InlineEditCommit::NoChange),
                Ok(image) => Ok(InlineEditCommit::UpdateImage {
                    target: active.target.clone(),
                    container_name: container_name.clone(),
                    image,
                }),
                Err(err) => Err(err),
            },
        };

        match result {
            Ok(commit) => {
                self.active = None;
                Ok(commit)
            }
            Err(err) => {
                active.error = Some(err.clone());
                Err(err)
            }
        }
    }
}

pub fn validate_inline_replicas(raw: &str) -> Result<i32, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(format!(
            "Enter an integer between 0 and {MAX_SCALE_REPLICAS}."
        ));
    }
    let parsed = trimmed.parse::<i32>().map_err(|_| {
        format!("Enter an integer between 0 and {MAX_SCALE_REPLICAS}.")
    })?;
    if !(0..=MAX_SCALE_REPLICAS).contains(&parsed) {
        return Err(format!(
            "Enter an integer between 0 and {MAX_SCALE_REPLICAS}."
        ));
    }
    Ok(parsed)
}

pub fn validate_inline_image(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Container image cannot be empty.".to_string());
    }
    if trimmed.chars().any(char::is_whitespace) {
        return Err("Container image cannot contain whitespace.".to_string());
    }
    Ok(trimmed.to_string())
}

pub type BeginReplicasEditCallback = Rc<dyn Fn(String, String, String, i32, &mut Window, &mut App)>;
pub type BeginImageEditCallback =
    Rc<dyn Fn(String, String, String, Vec<ContainerImageInfo>, Vec<String>, &mut Window, &mut App)>;

#[derive(Clone)]
pub struct InlineEditViewProps {
    pub state: InlineEditState,
    pub input: Entity<InputState>,
    pub on_begin_replicas: BeginReplicasEditCallback,
    pub on_begin_image: BeginImageEditCallback,
}

fn render_inline_editor(
    id: ElementId,
    input: &Entity<InputState>,
    error: Option<&str>,
    compact_numeric: bool,
    theme: &OrbitTheme,
) -> AnyElement {
    let error_msg = error.map(SharedString::from);
    let mut wrapper = div()
        .id(id.clone())
        .flex()
        .items_center()
        .rounded(theme.style.radius_control)
        .on_mouse_down(MouseButton::Left, |_, _, cx| {
            cx.stop_propagation();
        })
        .on_click(|_, _, cx| {
            cx.stop_propagation();
        });

    if compact_numeric {
        wrapper = wrapper.w(px(72.0)).ml_auto();
    } else {
        wrapper = wrapper.w_full().min_w(px(0.0));
    }

    if let Some(tip) = error_msg {
        wrapper = wrapper
            .border_1()
            .border_color(theme.semantic.danger.solid)
            .tooltip(move |_window, cx| cx.new(|_| TextTooltip::new(tip.clone())).into());
    }

    wrapper
        .child(
            div()
                .w_full()
                .min_w(px(0.0))
                .child(render_text_input(
                    TextInputProps::new(
                        ElementId::Name(SharedString::from(format!("{id:?}-input"))),
                        input,
                    )
                    .small(true)
                    .bordered(error.is_none()),
                    theme,
                )),
        )
        .into_any_element()
}

fn render_pencil_trigger(
    id: ElementId,
    group_name: SharedString,
    tooltip_label: &'static str,
    theme: &OrbitTheme,
    on_trigger: impl 'static + Fn(&mut Window, &mut App),
) -> AnyElement {
    let hover_bg = theme.surface.control_hover;
    div()
        .id(id)
        .flex_shrink_0()
        .size(px(18.0))
        .rounded(theme.style.radius_control)
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .opacity(0.0)
        .group_hover(group_name, |s| s.opacity(1.0))
        .hover(move |s| s.bg(hover_bg))
        .tooltip(move |_window, cx| cx.new(|_| TextTooltip::new(tooltip_label)).into())
        .on_mouse_down(MouseButton::Left, |_, _, cx| {
            cx.stop_propagation();
        })
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            on_trigger(window, cx);
        })
        .child(render_icon(Icon::Pencil, px(11.0), theme.text.muted))
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
pub fn render_editable_replicas_cell(
    id: ElementId,
    kind: &'static str,
    namespace: &str,
    name: &str,
    current: i32,
    desired: i32,
    inline_edit: Option<&InlineEditViewProps>,
    theme: &OrbitTheme,
) -> AnyElement {
    if let Some(props) = inline_edit
        && props
            .state
            .is_editing_cell(kind, namespace, name, InlineEditColumn::Replicas)
    {
        return render_inline_editor(
            id,
            &props.input,
            props.state.active_error(),
            true,
            theme,
        );
    }

    let base = render_ratio_metric_cell(current.to_string(), desired.to_string(), theme);
    let Some(props) = inline_edit else {
        return base;
    };

    let group_name: SharedString = format!("inline-rep-{kind}-{namespace}-{name}").into();
    let kind_s = kind.to_string();
    let ns_s = namespace.to_string();
    let name_s = name.to_string();
    let on_begin_dbl = props.on_begin_replicas.clone();
    let on_begin_btn = props.on_begin_replicas.clone();
    let kind_btn = kind_s.clone();
    let ns_btn = ns_s.clone();
    let name_btn = name_s.clone();

    div()
        .id(id.clone())
        .group(group_name.clone())
        .w_full()
        .flex()
        .items_center()
        .justify_end()
        .gap_1()
        .on_click(move |event: &ClickEvent, window, cx| {
            if event.click_count() >= 2 {
                cx.stop_propagation();
                on_begin_dbl(kind_s.clone(), ns_s.clone(), name_s.clone(), desired, window, cx);
            }
        })
        .child(render_pencil_trigger(
            ElementId::Name(SharedString::from(format!("{id:?}-edit"))),
            group_name,
            "Edit replicas",
            theme,
            move |window, cx| {
                on_begin_btn(
                    kind_btn.clone(),
                    ns_btn.clone(),
                    name_btn.clone(),
                    desired,
                    window,
                    cx,
                );
            },
        ))
        .child(div().flex_shrink_0().child(base))
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
pub fn render_editable_images_cell(
    id: ElementId,
    kind: &'static str,
    namespace: &str,
    name: &str,
    containers: &[ContainerImageInfo],
    images: &[String],
    inline_edit: Option<&InlineEditViewProps>,
    theme: &OrbitTheme,
) -> AnyElement {
    if let Some(props) = inline_edit
        && props
            .state
            .is_editing_cell(kind, namespace, name, InlineEditColumn::Images)
    {
        return render_inline_editor(
            id,
            &props.input,
            props.state.active_error(),
            false,
            theme,
        );
    }

    let base = render_images_cell(
        ElementId::Name(SharedString::from(format!("{id:?}-display"))),
        images,
        theme,
    );
    let Some(props) = inline_edit else {
        return base;
    };
    if containers.is_empty() {
        return base;
    }

    let group_name: SharedString = format!("inline-img-{kind}-{namespace}-{name}").into();
    let kind_s = kind.to_string();
    let ns_s = namespace.to_string();
    let name_s = name.to_string();
    let containers_dbl = containers.to_vec();
    let images_dbl = images.to_vec();
    let on_begin_dbl = props.on_begin_image.clone();
    let on_begin_btn = props.on_begin_image.clone();
    let kind_btn = kind_s.clone();
    let ns_btn = ns_s.clone();
    let name_btn = name_s.clone();
    let containers_btn = containers_dbl.clone();
    let images_btn = images_dbl.clone();

    div()
        .id(id.clone())
        .group(group_name.clone())
        .min_w(px(0.0))
        .flex_1()
        .flex()
        .items_center()
        .gap_1()
        .overflow_hidden()
        .on_click(move |event: &ClickEvent, window, cx| {
            if event.click_count() >= 2 {
                cx.stop_propagation();
                on_begin_dbl(
                    kind_s.clone(),
                    ns_s.clone(),
                    name_s.clone(),
                    containers_dbl.clone(),
                    images_dbl.clone(),
                    window,
                    cx,
                );
            }
        })
        .child(base)
        .child(render_pencil_trigger(
            ElementId::Name(SharedString::from(format!("{id:?}-edit"))),
            group_name,
            "Edit primary container image",
            theme,
            move |window, cx| {
                on_begin_btn(
                    kind_btn.clone(),
                    ns_btn.clone(),
                    name_btn.clone(),
                    containers_btn.clone(),
                    images_btn.clone(),
                    window,
                    cx,
                );
            },
        ))
        .into_any_element()
}

#[cfg(test)]
#[path = "../tests/inline_edit.rs"]
mod tests;
