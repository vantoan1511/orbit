use gpui::{Pixels, px};

/// 4pt / 8pt layout spacing scale.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpacingTokens {
    pub none: Pixels,
    pub xs: Pixels,
    pub sm: Pixels,
    pub md: Pixels,
    pub lg: Pixels,
    pub xl: Pixels,
    pub xxl: Pixels,
}

impl Default for SpacingTokens {
    fn default() -> Self {
        Self {
            none: px(0.0),
            xs: px(4.0),
            sm: px(8.0),
            md: px(12.0),
            lg: px(16.0),
            xl: px(24.0),
            xxl: px(32.0),
        }
    }
}

/// Corner radius tokens for controls, cards, and pill badges.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RadiusTokens {
    pub none: Pixels,
    pub control: Pixels,
    pub card: Pixels,
    pub pill: Pixels,
}

impl Default for RadiusTokens {
    fn default() -> Self {
        Self {
            none: px(0.0),
            control: px(6.0),
            card: px(8.0),
            pill: px(9999.0),
        }
    }
}

/// Structural hairline and focus ring border widths.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BorderWidthTokens {
    pub hairline: Pixels,
    pub focus: Pixels,
}

impl Default for BorderWidthTokens {
    fn default() -> Self {
        Self {
            hairline: px(1.0),
            focus: px(2.0),
        }
    }
}

#[cfg(test)]
#[path = "../tests/spacing.rs"]
mod tests;
