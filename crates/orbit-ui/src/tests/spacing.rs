use gpui::px;

use super::{BorderWidthTokens, RadiusTokens, SpacingTokens};

#[test]
fn test_spacing_scale_follows_4pt_8pt_rhythm() {
    let spacing = SpacingTokens::default();
    assert_eq!(spacing.none, px(0.0));

    let steps = [
        spacing.xs,
        spacing.sm,
        spacing.md,
        spacing.lg,
        spacing.xl,
        spacing.xxl,
    ];
    let expected = [4.0, 8.0, 12.0, 16.0, 24.0, 32.0];

    for (actual, exp) in steps.iter().zip(expected.iter()) {
        assert_eq!(*actual, px(*exp));
        assert_eq!(f32::from(*actual) % 4.0, 0.0);
    }

    for pair in steps.windows(2) {
        assert!(
            pair[0] < pair[1],
            "spacing scale must be strictly monotonic"
        );
    }
}

#[test]
fn test_border_width_hairline_and_radii() {
    let borders = BorderWidthTokens::default();
    assert_eq!(borders.hairline, px(1.0));
    assert_eq!(borders.focus, px(2.0));

    let radii = RadiusTokens::default();
    assert_eq!(radii.none, px(0.0));
    assert_eq!(radii.control, px(6.0));
    assert_eq!(radii.card, px(8.0));
    assert_eq!(radii.pill, px(9999.0));
}
