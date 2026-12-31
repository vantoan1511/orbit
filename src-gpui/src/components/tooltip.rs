use gpui::{
    AnyView, App, Context, FontWeight, IntoElement, Render, SharedString, Window, div, prelude::*,
    px,
};
use orbit_ui::{GlassSurface, GlassTier, OrbitTheme as UiTheme, Tooltip, apply_text_step, tooltip_view};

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
        let mut tooltip = Tooltip::new(self.text).monospace(self.monospace);
        if self.monospace || tooltip.text.contains('\n') {
            tooltip = tooltip.max_width(px(480.0));
        }
        tooltip_view(tooltip)(window, cx)
    }
}

impl Render for TextTooltip {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = UiTheme::get(cx);
        let body_font = if self.monospace {
            theme.typography.mono_font(FontWeight::NORMAL)
        } else {
            theme.typography.ui_font(FontWeight::NORMAL)
        };

        GlassSurface::with_tier(GlassTier::Elevated)
            .px(theme.spacing.sm)
            .py(theme.spacing.xs)
            .max_w(px(480.0))
            .child(
                apply_text_step(div(), theme.typography.size_2xs)
                    .font(body_font)
                    .text_color(theme.text.primary)
                    .min_w_0()
                    .child(self.text.clone()),
            )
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
    fn test_text_tooltip_builds_orbit_ui_tooltip(cx: &mut gpui::TestAppContext) {
        cx.update(orbit_ui::init);
        let window = cx.add_empty_window();
        window.update(|window, cx| {
            let _plain = TextTooltip::new("View YAML").build(window, cx);
            let _mono = TextTooltip::new("img:v1\nimg:v2")
                .monospace(true)
                .build(window, cx);
        });
    }
}
