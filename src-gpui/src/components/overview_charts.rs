use gpui::{
    AnyElement, FontWeight, PathBuilder, Rgba, SharedString, canvas, div, point, prelude::*, px,
    relative,
};

use crate::theme::{OrbitTheme, apply_text_step};

#[derive(Debug, Clone, PartialEq)]
pub struct ChartSliceDatum {
    pub label: SharedString,
    pub value: f32,
    pub display_value: SharedString,
    pub color: Rgba,
}

impl ChartSliceDatum {
    pub fn new(
        label: impl Into<SharedString>,
        value: f32,
        display_value: impl Into<SharedString>,
        color: Rgba,
    ) -> Self {
        Self {
            label: label.into(),
            value,
            display_value: display_value.into(),
            color,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ChartBarDatum {
    pub label: SharedString,
    pub value: f64,
    pub display_value: SharedString,
    pub color: Rgba,
}

impl ChartBarDatum {
    pub fn new(
        label: impl Into<SharedString>,
        value: f64,
        display_value: impl Into<SharedString>,
        color: Rgba,
    ) -> Self {
        Self {
            label: label.into(),
            value,
            display_value: display_value.into(),
            color,
        }
    }
}

pub fn filter_positive_slices(slices: &[ChartSliceDatum]) -> Vec<ChartSliceDatum> {
    slices
        .iter()
        .filter(|slice| slice.value.is_finite() && slice.value > 0.0)
        .cloned()
        .collect()
}

pub fn sanitize_bar_data(bars: &[ChartBarDatum]) -> Vec<ChartBarDatum> {
    bars.iter()
        .map(|bar| {
            let value = if bar.value.is_finite() && bar.value > 0.0 {
                bar.value
            } else {
                0.0
            };
            ChartBarDatum {
                label: bar.label.clone(),
                value,
                display_value: bar.display_value.clone(),
                color: bar.color,
            }
        })
        .collect()
}

pub fn has_plottable_bar_values(bars: &[ChartBarDatum]) -> bool {
    bars.iter().any(|bar| bar.value.is_finite() && bar.value > 0.0)
}

fn render_chart_card_shell(
    title: &str,
    subtitle: Option<&str>,
    theme: &OrbitTheme,
) -> gpui::Div {
    let mut header = div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .child(
            apply_text_step(div(), theme.typography.size_sm)
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text.primary)
                .child(title.to_string()),
        );

    if let Some(sub) = subtitle {
        header = header.child(
            apply_text_step(div(), theme.typography.size_xs)
                .text_color(theme.text.muted)
                .child(sub.to_string()),
        );
    }

    theme
        .style_card(div())
        .flex()
        .flex_col()
        .flex_1()
        .min_w(px(280.0))
        .gap(px(12.0))
        .p_4()
        .child(header)
}

fn render_chart_empty_state(message: &str, height: f32, theme: &OrbitTheme) -> AnyElement {
    div()
        .w_full()
        .h(px(height))
        .flex()
        .items_center()
        .justify_center()
        .child(
            apply_text_step(div(), theme.typography.size_xs)
                .text_color(theme.text.muted)
                .child(message.to_string()),
        )
        .into_any_element()
}

fn render_donut_legend(slices: &[ChartSliceDatum], theme: &OrbitTheme) -> gpui::Div {
    let mut legend = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .gap(px(6.0))
        .justify_center();

    for slice in slices {
        legend = legend.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .min_w_0()
                        .child(
                            div()
                                .w(px(8.0))
                                .h(px(8.0))
                                .rounded(px(2.0))
                                .flex_shrink_0()
                                .bg(slice.color),
                        )
                        .child(
                            apply_text_step(div(), theme.typography.size_xs)
                                .text_color(theme.text.secondary)
                                .truncate()
                                .child(slice.label.clone()),
                        ),
                )
                .child(
                    apply_text_step(div(), theme.typography.size_xs)
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.text.primary)
                        .flex_shrink_0()
                        .child(slice.display_value.clone()),
                ),
        );
    }

    legend
}

pub fn render_donut_chart_card(
    chart_id: impl Into<SharedString>,
    title: &str,
    subtitle: Option<&str>,
    slices: &[ChartSliceDatum],
    footer_error: Option<&str>,
    empty_message: &str,
    theme: &OrbitTheme,
) -> AnyElement {
    let positive_slices = filter_positive_slices(slices);
    let chart_id = chart_id.into();

    let body: AnyElement = if positive_slices.is_empty() {
        render_chart_empty_state(empty_message, 150.0, theme)
    } else {
        let total: f32 = positive_slices.iter().map(|s| s.value).sum();
        let ring_slices = positive_slices;
        let donut = canvas(
            |_bounds, _window, _cx| {},
            move |bounds, _, window, _cx| {
                let cx_pt = f32::from(bounds.center().x);
                let cy_pt = f32::from(bounds.center().y);
                let outer_r = (f32::from(bounds.size.width).min(f32::from(bounds.size.height)) * 0.5)
                    .max(1.0);
                let inner_r = outer_r * 0.6;
                let pad = if ring_slices.len() > 1 { 0.03 } else { 0.0 };
                let mut angle = -std::f32::consts::FRAC_PI_2;

                for slice in &ring_slices {
                    let sweep = (slice.value / total) * std::f32::consts::TAU;
                    let start = angle + pad * 0.5;
                    let end = (angle + sweep - pad * 0.5).max(start + 0.01);
                    let steps = ((sweep / 0.08).ceil() as usize).clamp(8, 64);

                    let mut builder = PathBuilder::fill();
                    for i in 0..=steps {
                        let t = i as f32 / steps as f32;
                        let a = start + (end - start) * t;
                        let p = point(px(cx_pt + outer_r * a.cos()), px(cy_pt + outer_r * a.sin()));
                        if i == 0 {
                            builder.move_to(p);
                        } else {
                            builder.line_to(p);
                        }
                    }
                    for i in (0..=steps).rev() {
                        let t = i as f32 / steps as f32;
                        let a = start + (end - start) * t;
                        builder.line_to(point(
                            px(cx_pt + inner_r * a.cos()),
                            px(cy_pt + inner_r * a.sin()),
                        ));
                    }
                    builder.close();

                    if let Ok(path) = builder.build() {
                        window.paint_path(path, slice.color);
                    }
                    angle += sweep;
                }
            },
        )
        .w(px(150.0))
        .h(px(150.0));

        div()
            .id(chart_id)
            .flex()
            .items_center()
            .gap(px(16.0))
            .w_full()
            .child(div().w(px(150.0)).h(px(150.0)).flex_shrink_0().child(donut))
            .child(render_donut_legend(slices, theme))
            .into_any_element()
    };

    let mut card = render_chart_card_shell(title, subtitle, theme).child(body);

    if let Some(err) = footer_error {
        card = card.child(
            apply_text_step(div(), theme.typography.size_xs)
                .text_color(theme.semantic.warning.solid)
                .child(err.to_string()),
        );
    }

    card.into_any_element()
}

pub fn render_bar_chart_card(
    chart_id: impl Into<SharedString>,
    title: &str,
    subtitle: Option<&str>,
    bars: &[ChartBarDatum],
    horizontal: bool,
    empty_message: &str,
    theme: &OrbitTheme,
) -> AnyElement {
    let sanitized = sanitize_bar_data(bars);
    let chart_id = chart_id.into();

    let body: AnyElement = if !has_plottable_bar_values(&sanitized) {
        render_chart_empty_state(empty_message, 180.0, theme)
    } else {
        let max_val = sanitized
            .iter()
            .map(|b| b.value)
            .fold(0.0_f64, f64::max)
            .max(1e-9);

        if horizontal {
            let mut list = div()
                .id(chart_id)
                .w_full()
                .min_h(px(180.0))
                .flex()
                .flex_col()
                .justify_center()
                .gap(px(10.0));
            for bar in &sanitized {
                let pct = ((bar.value / max_val) as f32).clamp(0.0, 1.0);
                list = list.child(
                    div()
                        .w_full()
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(8.0))
                                .child(
                                    apply_text_step(div(), theme.typography.size_xs)
                                        .text_color(theme.text.secondary)
                                        .truncate()
                                        .child(bar.label.clone()),
                                )
                                .child(
                                    apply_text_step(div(), theme.typography.size_xs)
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(theme.text.primary)
                                        .flex_shrink_0()
                                        .child(bar.display_value.clone()),
                                ),
                        )
                        .child(
                            div()
                                .w_full()
                                .h(px(8.0))
                                .rounded(px(3.0))
                                .bg(theme.surface.control_bg)
                                .overflow_hidden()
                                .child(div().h_full().w(relative(pct)).rounded(px(3.0)).bg(bar.color)),
                        ),
                );
            }
            list.into_any_element()
        } else {
            let mut columns = div()
                .id(chart_id)
                .w_full()
                .h(px(180.0))
                .pt(px(8.0))
                .flex()
                .flex_row()
                .items_end()
                .gap(px(12.0));
            for bar in &sanitized {
                let pct = ((bar.value / max_val) as f32).clamp(0.0, 1.0);
                let bar_px = (pct * 124.0).max(if bar.value > 0.0 { 4.0 } else { 0.0 });
                columns = columns.child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_end()
                        .gap(px(4.0))
                        .child(
                            apply_text_step(div(), theme.typography.size_2xs)
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme.text.secondary)
                                .child(bar.display_value.clone()),
                        )
                        .child(
                            div()
                                .w_full()
                                .max_w(px(36.0))
                                .h(px(bar_px))
                                .rounded_t(px(3.0))
                                .bg(bar.color),
                        )
                        .child(
                            apply_text_step(div(), theme.typography.size_2xs)
                                .text_color(theme.text.muted)
                                .truncate()
                                .child(bar.label.clone()),
                        ),
                );
            }
            columns.into_any_element()
        }
    };

    render_chart_card_shell(title, subtitle, theme)
        .child(body)
        .into_any_element()
}

#[cfg(test)]
#[path = "../tests/overview_charts.rs"]
mod tests;
