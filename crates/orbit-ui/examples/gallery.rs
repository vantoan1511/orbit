use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui::{
    App, Bounds, Context, FontWeight, Rgba, Window, WindowBounds, WindowOptions, div, prelude::*,
    px, size,
};
use orbit_ui::{OrbitTheme, SemanticShade, TypographyScaleStep, apply_text_step};

struct GalleryView;

impl GalleryView {
    fn render_section_header(&self, title: &'static str, theme: &OrbitTheme) -> impl IntoElement {
        apply_text_step(
            div()
                .font(theme.typography.ui_font(FontWeight::SEMIBOLD))
                .text_color(theme.text.secondary),
            theme.typography.size_xs,
        )
        .child(title)
    }

    fn render_swatch(
        &self,
        label: &'static str,
        color: Rgba,
        theme: &OrbitTheme,
    ) -> impl IntoElement {
        theme
            .style_control(div())
            .flex()
            .flex_row()
            .items_center()
            .gap(theme.spacing.sm)
            .px(theme.spacing.md)
            .py(theme.spacing.sm)
            .child(
                div()
                    .w(px(20.0))
                    .h(px(20.0))
                    .rounded(theme.radius.control)
                    .bg(color)
                    .border_1()
                    .border_color(theme.border.strong),
            )
            .child(
                apply_text_step(
                    div()
                        .font(theme.typography.mono_font(FontWeight::MEDIUM))
                        .text_color(theme.text.primary),
                    theme.typography.size_xs,
                )
                .child(label),
            )
    }

    fn render_semantic_pill(
        &self,
        label: &'static str,
        shade: SemanticShade,
        theme: &OrbitTheme,
    ) -> impl IntoElement {
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(theme.spacing.sm)
            .px(theme.spacing.md)
            .py(theme.spacing.xs)
            .rounded(theme.radius.pill)
            .bg(shade.soft)
            .border_1()
            .border_color(shade.border)
            .child(
                div()
                    .w(px(8.0))
                    .h(px(8.0))
                    .rounded(theme.radius.pill)
                    .bg(shade.solid),
            )
            .child(
                apply_text_step(
                    div()
                        .font(theme.typography.ui_font(FontWeight::SEMIBOLD))
                        .text_color(theme.text.primary),
                    theme.typography.size_xs,
                )
                .child(label),
            )
    }

    fn render_spacing_ruler(
        &self,
        label: &'static str,
        width: gpui::Pixels,
        theme: &OrbitTheme,
    ) -> impl IntoElement {
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(theme.spacing.md)
            .child(
                apply_text_step(
                    div()
                        .w(px(72.0))
                        .font(theme.typography.mono_font(FontWeight::NORMAL))
                        .text_color(theme.text.muted),
                    theme.typography.size_xs,
                )
                .child(label),
            )
            .child(
                div()
                    .w(width)
                    .h(px(10.0))
                    .rounded(theme.radius.control)
                    .bg(theme.accent.accent),
            )
    }

    fn render_type_step(
        &self,
        label: &'static str,
        step: TypographyScaleStep,
        theme: &OrbitTheme,
    ) -> impl IntoElement {
        div()
            .flex()
            .flex_row()
            .items_baseline()
            .gap(theme.spacing.md)
            .child(
                apply_text_step(
                    div()
                        .w(px(56.0))
                        .font(theme.typography.mono_font(FontWeight::NORMAL))
                        .text_color(theme.text.muted),
                    theme.typography.size_xs,
                )
                .child(label),
            )
            .child(
                apply_text_step(
                    div()
                        .font(theme.typography.ui_font(FontWeight::MEDIUM))
                        .text_color(theme.text.primary),
                    step,
                )
                .child("Orbit Kubernetes Cluster Telemetry"),
            )
    }
}

impl Render for GalleryView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = OrbitTheme::get(cx).clone();
        let toggle_label = if theme.is_dark {
            "Switch to Light"
        } else {
            "Switch to Dark"
        };

        div()
            .id("orbit-ui-gallery-root")
            .size_full()
            .overflow_y_scroll()
            .bg(theme.surface.bg_app)
            .text_color(theme.text.primary)
            .p(theme.spacing.xl)
            .flex()
            .flex_col()
            .gap(theme.spacing.lg)
            .child(
                theme
                    .style_card(div())
                    .p(theme.spacing.lg)
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(theme.spacing.xs)
                            .child(
                                apply_text_step(
                                    div().font(theme.typography.ui_font(FontWeight::BOLD)),
                                    theme.typography.size_xl,
                                )
                                .child("Orbit UI — Theme & Token Gallery"),
                            )
                            .child(
                                apply_text_step(
                                    div()
                                        .font(theme.typography.ui_font(FontWeight::NORMAL))
                                        .text_color(theme.text.muted),
                                    theme.typography.size_xs,
                                )
                                .child(if theme.is_dark {
                                    "Mode: Noir Dark"
                                } else {
                                    "Mode: Noir Light"
                                }),
                            ),
                    )
                    .child(
                        theme
                            .style_control(div())
                            .id("toggle-theme-btn")
                            .cursor_pointer()
                            .px(theme.typography.control_padding_x_md)
                            .h(theme.typography.control_height_md)
                            .flex()
                            .items_center()
                            .on_click(|_event, _window, cx| {
                                let next = OrbitTheme::get(cx).toggle_polarity();
                                orbit_ui::set_theme(next, cx);
                            })
                            .child(
                                apply_text_step(
                                    div()
                                        .font(theme.typography.ui_font(FontWeight::MEDIUM))
                                        .text_color(theme.text.primary),
                                    theme.typography.size_sm,
                                )
                                .child(toggle_label),
                            ),
                    ),
            )
            .child(
                theme
                    .style_card(div())
                    .p(theme.spacing.lg)
                    .flex()
                    .flex_col()
                    .gap(theme.spacing.md)
                    .child(self.render_section_header("60-30-10 NEUTRAL SURFACES & ACCENT", &theme))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .gap(theme.spacing.sm)
                            .child(self.render_swatch("bg_app", theme.surface.bg_app, &theme))
                            .child(self.render_swatch("bg_panel", theme.surface.bg_panel, &theme))
                            .child(self.render_swatch(
                                "bg_sidebar",
                                theme.surface.bg_sidebar,
                                &theme,
                            ))
                            .child(self.render_swatch("bg_card", theme.surface.bg_card, &theme))
                            .child(self.render_swatch(
                                "bg_elevated",
                                theme.surface.bg_elevated,
                                &theme,
                            ))
                            .child(self.render_swatch("bg_hover", theme.surface.bg_hover, &theme))
                            .child(self.render_swatch("bg_active", theme.surface.bg_active, &theme))
                            .child(self.render_swatch("accent", theme.accent.accent, &theme))
                            .child(self.render_swatch("accent.soft", theme.accent.soft, &theme)),
                    ),
            )
            .child(
                theme
                    .style_card(div())
                    .p(theme.spacing.lg)
                    .flex()
                    .flex_col()
                    .gap(theme.spacing.md)
                    .child(self.render_section_header("SEMANTIC STATUS PALETTE", &theme))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .gap(theme.spacing.sm)
                            .child(self.render_semantic_pill(
                                "Neutral",
                                theme.semantic.neutral,
                                &theme,
                            ))
                            .child(self.render_semantic_pill(
                                "Success",
                                theme.semantic.success,
                                &theme,
                            ))
                            .child(self.render_semantic_pill(
                                "Warning",
                                theme.semantic.warning,
                                &theme,
                            ))
                            .child(self.render_semantic_pill(
                                "Danger",
                                theme.semantic.danger,
                                &theme,
                            ))
                            .child(self.render_semantic_pill("Info", theme.semantic.info, &theme)),
                    ),
            )
            .child(
                theme
                    .style_card(div())
                    .p(theme.spacing.lg)
                    .flex()
                    .flex_col()
                    .gap(theme.spacing.sm)
                    .child(self.render_section_header("4PT / 8PT SPACING & 1PX HAIRLINE", &theme))
                    .child(self.render_spacing_ruler("xs  4px", theme.spacing.xs, &theme))
                    .child(self.render_spacing_ruler("sm  8px", theme.spacing.sm, &theme))
                    .child(self.render_spacing_ruler("md 12px", theme.spacing.md, &theme))
                    .child(self.render_spacing_ruler("lg 16px", theme.spacing.lg, &theme))
                    .child(self.render_spacing_ruler("xl 24px", theme.spacing.xl, &theme))
                    .child(self.render_spacing_ruler("xxl 32px", theme.spacing.xxl, &theme)),
            )
            .child(
                theme
                    .style_card(div())
                    .p(theme.spacing.lg)
                    .flex()
                    .flex_col()
                    .gap(theme.spacing.sm)
                    .child(
                        self.render_section_header("TYPOGRAPHY & TABULAR NUMERALS (TNUM)", &theme),
                    )
                    .child(self.render_type_step("xl", theme.typography.size_xl, &theme))
                    .child(self.render_type_step("lg", theme.typography.size_lg, &theme))
                    .child(self.render_type_step("base", theme.typography.size_base, &theme))
                    .child(self.render_type_step("sm", theme.typography.size_sm, &theme))
                    .child(self.render_type_step("xs", theme.typography.size_xs, &theme))
                    .child(self.render_type_step("2xs", theme.typography.size_2xs, &theme))
                    .child(self.render_type_step("3xs", theme.typography.size_3xs, &theme))
                    .child(
                        div()
                            .mt(theme.spacing.sm)
                            .pt(theme.spacing.sm)
                            .border_t_1()
                            .border_color(theme.border.subtle)
                            .flex()
                            .flex_col()
                            .gap(theme.spacing.xs)
                            .child(
                                apply_text_step(
                                    div()
                                        .font(theme.typography.tabular_ui_font(FontWeight::MEDIUM))
                                        .text_color(theme.text.primary),
                                    theme.typography.size_sm,
                                )
                                .child("Tabular UI:   1,248 pods | 99.94% ready | 00:42:18"),
                            )
                            .child(
                                apply_text_step(
                                    div()
                                        .font(theme.typography.mono_font(FontWeight::NORMAL))
                                        .text_color(theme.text.secondary),
                                    theme.typography.size_xs,
                                )
                                .child("Tabular Mono: 1,248 pods | 99.94% ready | 00:42:18"),
                            ),
                    ),
            )
    }
}

fn main() -> ExitCode {
    let open_failed = Arc::new(AtomicBool::new(false));
    let open_failed_for_run = Arc::clone(&open_failed);

    gpui::application().run(move |cx: &mut App| {
        gpui::init(cx);
        orbit_ui::init(cx);

        cx.on_window_closed(|cx, _window_id| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        let bounds = Bounds::centered(None, size(px(960.0), px(760.0)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            ..Default::default()
        };

        if let Err(err) = gpui::open_window(options, cx, |_window, cx| cx.new(|_cx| GalleryView)) {
            eprintln!("Failed to open orbit-ui gallery window: {err}");
            open_failed_for_run.store(true, Ordering::SeqCst);
            cx.quit();
        }
    });

    if open_failed.load(Ordering::SeqCst) {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
