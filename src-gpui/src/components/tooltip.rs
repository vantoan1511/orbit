use gpui::component::{ActiveTheme as _, tooltip::Tooltip};
use gpui::{
    AnyView, App, Context, FontWeight, IntoElement, Render, SharedString, Styled, Window, div,
    prelude::*, px,
};

use crate::theme::{OrbitTheme, apply_text_step};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextTooltip {
    pub text: SharedString,
    pub monospace: bool,
}

impl TextTooltip {
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self {
            text: text.into(),
            monospace: false,
        }
    }

    pub fn monospace(mut self, monospace: bool) -> Self {
        self.monospace = monospace;
        self
    }

    pub fn build(self, window: &mut Window, cx: &mut App) -> AnyView {
        if !self.monospace && !self.text.contains('\n') {
            return Tooltip::new(self.text).build(window, cx);
        }

        let text = self.text;
        let monospace = self.monospace;
        Tooltip::element(move |_window, cx| {
            let theme = OrbitTheme::get(cx);
            apply_text_step(div(), theme.typography.size_2xs)
                .max_w(px(480.0))
                .text_color(cx.theme().tokens.popover_foreground)
                .when(monospace, |el| {
                    el.font(theme.typography.mono_font(FontWeight::NORMAL))
                })
                .child(text.clone())
        })
        .build(window, cx)
    }
}

impl Render for TextTooltip {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = OrbitTheme::get(cx);
        let content = apply_text_step(div(), theme.typography.size_2xs)
            .text_color(cx.theme().tokens.popover_foreground)
            .when(self.monospace, |el| {
                el.font(theme.typography.mono_font(FontWeight::NORMAL))
            })
            .child(self.text.clone());

        div()
            .bg(cx.theme().tokens.popover)
            .border_1()
            .border_color(cx.theme().border)
            .rounded(theme.style.radius_control)
            .shadow_md()
            .px_2()
            .py_1()
            .max_w(px(480.0))
            .child(content)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_text_tooltip_builder_sets_text_and_monospace_flag() {
        let plain = TextTooltip::new("View YAML");
        assert_eq!(plain.text.as_ref(), "View YAML");
        assert!(!plain.monospace);

        let full_refs = "registry.k8s.io/ingress-nginx/controller:v1.15.1@sha256:d94ceea78b0123456789abcdef\nregistry.k8s.io/pause@sha256:abcdef0123456789";
        let mono = TextTooltip::new(full_refs).monospace(true);
        assert_eq!(mono.text.as_ref(), full_refs);
        assert!(mono.monospace);
    }

    #[gpui::test]
    fn test_text_tooltip_builds_stock_gpui_kit_tooltip(cx: &mut gpui::TestAppContext) {
        let window = cx.add_empty_window();
        window.update(|window, cx| {
            let _plain = TextTooltip::new("View YAML").build(window, cx);
            let _mono = TextTooltip::new("img:v1\nimg:v2")
                .monospace(true)
                .build(window, cx);
        });
    }
}
