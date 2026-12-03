use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui::{
    App, Bounds, Context, Entity, FontWeight, Rgba, SharedString, Window, WindowBounds,
    WindowOptions, div, prelude::*, px, size,
};
use orbit_ui::{
    Badge, BadgeVariant, Button, ButtonSize, ButtonVariant, Input, InputSize, InputState,
    OrbitTheme, SearchInput, SemanticShade, StatusDot, StatusTone, TabItem, TabVariant, Tabs,
    Tooltip, TypographyScaleStep, apply_text_step, create_input_state, tooltip_view,
};

struct GalleryView {
    click_count: usize,
    is_loading: bool,
    input_state: Entity<InputState>,
    search_state: Entity<InputState>,
    disabled_input_state: Entity<InputState>,
    underline_tab: SharedString,
    segmented_tab: SharedString,
}

impl GalleryView {
    fn new(window: &mut Window, cx: &mut App) -> Self {
        Self {
            click_count: 0,
            is_loading: false,
            input_state: create_input_state("Filter by namespace or label...", window, cx),
            search_state: create_input_state("Search pods, deployments, services...", window, cx),
            disabled_input_state: create_input_state("Read-only cluster context", window, cx),
            underline_tab: SharedString::from("overview"),
            segmented_tab: SharedString::from("all"),
        }
    }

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

    fn render_buttons_section(
        &self,
        theme: &OrbitTheme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let on_toggle_loading = cx.listener(|this, _event, _window, cx| {
            this.is_loading = !this.is_loading;
            cx.notify();
        });

        theme
            .style_card(div())
            .p(theme.spacing.lg)
            .flex()
            .flex_col()
            .gap(theme.spacing.md)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(self.render_section_header("BUTTONS (VARIANTS, SIZES & STATES)", theme))
                    .child(
                        Badge::new(format!("Clicks: {}", self.click_count))
                            .tone(StatusTone::Info)
                            .variant(BadgeVariant::Soft)
                            .tabular(true),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap(theme.spacing.sm)
                    .child(
                        Button::new("btn-primary-md", "Apply Manifest")
                            .variant(ButtonVariant::Primary)
                            .shortcut_hint("⌘S")
                            .tooltip(Tooltip::new("Apply changes to cluster").shortcut("⌘S"))
                            .on_click(cx.listener(|this, _event, _window, cx| {
                                this.click_count += 1;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("btn-secondary-md", "Refresh")
                            .variant(ButtonVariant::Secondary)
                            .shortcut_hint("R")
                            .on_click(cx.listener(|this, _event, _window, cx| {
                                this.click_count += 1;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("btn-ghost-md", "Cancel")
                            .variant(ButtonVariant::Ghost)
                            .on_click(cx.listener(|this, _event, _window, cx| {
                                this.click_count += 1;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("btn-danger-md", "Delete Pod")
                            .variant(ButtonVariant::Danger)
                            .tooltip(Tooltip::new("Evict and delete pod"))
                            .on_click(cx.listener(|this, _event, _window, cx| {
                                this.click_count += 1;
                                cx.notify();
                            })),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap(theme.spacing.sm)
                    .child(
                        Button::new("btn-primary-sm", "Scale Up")
                            .variant(ButtonVariant::Primary)
                            .size(ButtonSize::Sm),
                    )
                    .child(
                        Button::new("btn-secondary-sm", "Logs")
                            .variant(ButtonVariant::Secondary)
                            .size(ButtonSize::Sm)
                            .shortcut_hint("L"),
                    )
                    .child(
                        Button::new("btn-disabled-sm", "Disabled")
                            .variant(ButtonVariant::Secondary)
                            .size(ButtonSize::Sm)
                            .disabled(true),
                    )
                    .child(
                        Button::new("btn-loading-toggle", "Syncing...")
                            .variant(ButtonVariant::Secondary)
                            .size(ButtonSize::Sm)
                            .loading(self.is_loading),
                    )
                    .child(
                        Button::new(
                            "btn-toggle-loading-state",
                            if self.is_loading {
                                "Stop Loading"
                            } else {
                                "Simulate Loading"
                            },
                        )
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::Sm)
                        .on_click(on_toggle_loading),
                    ),
            )
    }

    fn render_inputs_section(
        &self,
        theme: &OrbitTheme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let input_preview = self.input_state.read(cx).value().clone();
        let search_preview = self.search_state.read(cx).value().clone();

        theme
            .style_card(div())
            .p(theme.spacing.lg)
            .flex()
            .flex_col()
            .gap(theme.spacing.md)
            .child(self.render_section_header("INPUTS & SEARCH INPUT", theme))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(theme.spacing.sm)
                    .child(
                        SearchInput::new("gallery-search", &self.search_state).shortcut_hint("/"),
                    )
                    .child(
                        Input::new("gallery-filter-input", &self.input_state)
                            .size(InputSize::Sm)
                            .prefix_text("ns:")
                            .clearable(true),
                    )
                    .child(
                        Input::new("gallery-disabled-input", &self.disabled_input_state)
                            .size(InputSize::Sm)
                            .disabled(true),
                    ),
            )
            .child(
                apply_text_step(
                    div()
                        .font(theme.typography.mono_font(FontWeight::NORMAL))
                        .text_color(theme.text.muted),
                    theme.typography.size_xs,
                )
                .child(format!(
                    "Live values — search: \"{search_preview}\" | filter: \"{input_preview}\""
                )),
            )
    }

    fn render_badges_section(&self, theme: &OrbitTheme) -> impl IntoElement {
        let tones = [
            ("Neutral", StatusTone::Neutral),
            ("Running", StatusTone::Success),
            ("Pending", StatusTone::Warning),
            ("CrashLoop", StatusTone::Danger),
            ("ClusterIP", StatusTone::Info),
        ];

        let mut dots_row = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(theme.spacing.md);
        let mut soft_row = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(theme.spacing.sm);
        let mut outline_row = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(theme.spacing.sm);
        let mut inline_row = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(theme.spacing.md);

        for (label, tone) in tones {
            dots_row = dots_row.child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(theme.spacing.xs)
                    .child(StatusDot::new(tone))
                    .child(StatusDot::new(tone).size(px(8.0)).pulse_ring(true))
                    .child(
                        apply_text_step(
                            div()
                                .font(theme.typography.ui_font(FontWeight::MEDIUM))
                                .text_color(theme.text.secondary),
                            theme.typography.size_xs,
                        )
                        .child(label),
                    ),
            );
            soft_row = soft_row.child(
                Badge::new(label)
                    .tone(tone)
                    .variant(BadgeVariant::Soft)
                    .with_dot(true),
            );
            outline_row = outline_row.child(
                Badge::new(label)
                    .tone(tone)
                    .variant(BadgeVariant::Outline)
                    .with_dot(true),
            );
            inline_row = inline_row.child(
                Badge::new(label)
                    .tone(tone)
                    .variant(BadgeVariant::Inline)
                    .with_dot(true),
            );
        }

        theme
            .style_card(div())
            .p(theme.spacing.lg)
            .flex()
            .flex_col()
            .gap(theme.spacing.sm)
            .child(self.render_section_header("BADGES & STATUS DOTS", theme))
            .child(dots_row)
            .child(soft_row)
            .child(outline_row)
            .child(inline_row)
    }

    fn render_tabs_and_tooltips_section(
        &self,
        theme: &OrbitTheme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let on_underline_select = cx.listener(|this, id: &SharedString, _window, cx| {
            this.underline_tab = id.clone();
            cx.notify();
        });
        let on_segmented_select = cx.listener(|this, id: &SharedString, _window, cx| {
            this.segmented_tab = id.clone();
            cx.notify();
        });

        let underline_items = vec![
            TabItem::new("overview", "Overview"),
            TabItem::new("events", "Events").badge("12"),
            TabItem::new("yaml", "YAML").tooltip("View live Kubernetes manifest"),
            TabItem::new("exec", "Shell").disabled(true),
        ];

        let segmented_items = vec![
            TabItem::new("all", "All Pods").badge("248"),
            TabItem::new("warnings", "Warnings").badge("3"),
            TabItem::new("failed", "Failed").badge("1"),
        ];

        let panel_copy = match self.underline_tab.as_ref() {
            "events" => "Active Underline Tab: Events — displaying 12 recent cluster events.",
            "yaml" => "Active Underline Tab: YAML — displaying read-only manifest view.",
            _ => "Active Underline Tab: Overview — displaying workload health & replicas.",
        };

        theme
            .style_card(div())
            .p(theme.spacing.lg)
            .flex()
            .flex_col()
            .gap(theme.spacing.md)
            .child(self.render_section_header("TABS & TOOLTIPS", theme))
            .child(
                Tabs::new("gallery-underline-tabs")
                    .variant(TabVariant::Underline)
                    .items(underline_items)
                    .active_id(self.underline_tab.clone())
                    .on_select(on_underline_select),
            )
            .child(
                apply_text_step(
                    div()
                        .font(theme.typography.ui_font(FontWeight::NORMAL))
                        .text_color(theme.text.secondary),
                    theme.typography.size_xs,
                )
                .child(panel_copy),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(theme.spacing.md)
                    .child(
                        Tabs::new("gallery-segmented-tabs")
                            .variant(TabVariant::Segmented)
                            .items(segmented_items)
                            .active_id(self.segmented_tab.clone())
                            .on_select(on_segmented_select),
                    )
                    .child(
                        apply_text_step(
                            div()
                                .font(theme.typography.mono_font(FontWeight::NORMAL))
                                .text_color(theme.text.muted),
                            theme.typography.size_xs,
                        )
                        .child(format!("Segmented filter: {}", self.segmented_tab)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap(theme.spacing.sm)
                    .child(
                        theme
                            .style_control(div())
                            .id("tooltip-demo-plain")
                            .px(theme.spacing.sm)
                            .py(theme.spacing.xs)
                            .cursor_pointer()
                            .tooltip(tooltip_view(Tooltip::new("Standard UI tooltip")))
                            .child(
                                apply_text_step(div(), theme.typography.size_xs)
                                    .child("Hover: Plain Tooltip"),
                            ),
                    )
                    .child(
                        theme
                            .style_control(div())
                            .id("tooltip-demo-shortcut")
                            .px(theme.spacing.sm)
                            .py(theme.spacing.xs)
                            .cursor_pointer()
                            .tooltip(tooltip_view(
                                Tooltip::new("Open Command Palette").shortcut("⌘K"),
                            ))
                            .child(
                                apply_text_step(div(), theme.typography.size_xs)
                                    .child("Hover: Shortcut Tooltip"),
                            ),
                    )
                    .child(
                        theme
                            .style_control(div())
                            .id("tooltip-demo-truncated")
                            .px(theme.spacing.sm)
                            .py(theme.spacing.xs)
                            .cursor_pointer()
                            .tooltip(tooltip_view(
                                Tooltip::truncated(
                                    "registry.k8s.io/ingress-nginx/controller:v1.15.1@sha256:d94ceea78b0123456789abcdef",
                                )
                                .monospace(true),
                            ))
                            .child(
                                apply_text_step(div(), theme.typography.size_xs)
                                    .child("Hover: Truncated Mono String"),
                            ),
                    ),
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
                                .child("Orbit UI — Core Atoms & Token Gallery"),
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
                        Button::new("toggle-theme-btn", toggle_label)
                            .variant(ButtonVariant::Secondary)
                            .shortcut_hint("T")
                            .tooltip(
                                Tooltip::new("Toggle Noir Light / Dark polarity").shortcut("T"),
                            )
                            .on_click(|_event, _window, cx| {
                                let next = OrbitTheme::get(cx).toggle_polarity();
                                orbit_ui::set_theme(next, cx);
                            }),
                    ),
            )
            .child(self.render_buttons_section(&theme, cx))
            .child(self.render_inputs_section(&theme, cx))
            .child(self.render_badges_section(&theme))
            .child(self.render_tabs_and_tooltips_section(&theme, cx))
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

        if let Err(err) = gpui::open_window(options, cx, |window, cx| {
            cx.new(|cx| GalleryView::new(window, cx))
        }) {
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
