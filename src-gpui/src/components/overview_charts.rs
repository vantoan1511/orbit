use gpui::component::{
    chart::{BarChart, PieChart},
    plot::shape::BarAlignment,
};
use gpui::{AnyElement, Corners, FontWeight, Hsla, Rgba, SharedString, div, prelude::*, px};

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
        let pie = PieChart::new(positive_slices)
            .id(chart_id)
            .inner_radius_ratio(0.6)
            .pad_angle(0.03)
            .value(|d: &ChartSliceDatum| d.value)
            .color(|d: &ChartSliceDatum| Hsla::from(d.color))
            .tooltip_name(|d: &ChartSliceDatum| d.label.clone())
            .tooltip_value(|d: &ChartSliceDatum, _, pct| {
                SharedString::from(format!("{} ({pct:.1}%)", d.display_value))
            })
            .appear(false);

        div()
            .flex()
            .items_center()
            .gap(px(16.0))
            .w_full()
            .child(div().w(px(150.0)).h(px(150.0)).flex_shrink_0().child(pie))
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
        let mut chart = BarChart::new(sanitized)
            .id(chart_id)
            .band(|d: &ChartBarDatum| d.label.clone())
            .value(|d: &ChartBarDatum| d.value)
            .fill(|d: &ChartBarDatum, _, _, _| Hsla::from(d.color))
            .tooltip_value(|d: &ChartBarDatum, _| d.display_value.clone())
            .value_axis(true)
            .grid(true)
            .corner_radii(Corners::all(px(3.0)))
            .appear(false);

        if horizontal {
            chart = chart.alignment(BarAlignment::Left);
        }

        div().w_full().h(px(180.0)).child(chart).into_any_element()
    };

    render_chart_card_shell(title, subtitle, theme)
        .child(body)
        .into_any_element()
}

#[cfg(test)]
#[path = "../tests/overview_charts.rs"]
mod tests;
