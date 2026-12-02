use gpui::Rgba;

/// Converts an opaque `0xRRGGBB` hex literal into a GPUI `Rgba` color.
pub const fn rgb_hex(hex: u32) -> Rgba {
    rgba_hex(hex, 1.0)
}

/// Converts a `0xRRGGBB` hex literal and normalized alpha (`0.0..=1.0`) into a GPUI `Rgba`.
pub const fn rgba_hex(hex: u32, alpha: f32) -> Rgba {
    Rgba {
        r: ((hex >> 16) & 0xff) as f32 / 255.0,
        g: ((hex >> 8) & 0xff) as f32 / 255.0,
        b: (hex & 0xff) as f32 / 255.0,
        a: alpha,
    }
}

/// Converts `0..=255` RGB channels and normalized alpha (`0.0..=1.0`) into a GPUI `Rgba`.
pub const fn rgba_u8(r: u8, g: u8, b: u8, a: f32) -> Rgba {
    Rgba {
        r: r as f32 / 255.0,
        g: g as f32 / 255.0,
        b: b as f32 / 255.0,
        a,
    }
}

/// 60-30-10 Noir surface hierarchy tokens.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SurfaceTokens {
    pub bg_app: Rgba,
    pub bg_panel: Rgba,
    pub bg_sidebar: Rgba,
    pub bg_card: Rgba,
    pub bg_elevated: Rgba,
    pub bg_hover: Rgba,
    pub bg_active: Rgba,
    pub bg_input: Rgba,
    pub bg_overlay: Rgba,
    pub bg_mask: Rgba,
}

/// Hairline structural border color tokens.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BorderTokens {
    pub default: Rgba,
    pub strong: Rgba,
    pub subtle: Rgba,
    pub input: Rgba,
    pub card: Rgba,
}

/// Foreground typography color tokens.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextTokens {
    pub primary: Rgba,
    pub secondary: Rgba,
    pub muted: Rgba,
    pub disabled: Rgba,
    pub on_accent: Rgba,
}

/// Intentional 10% accent color tokens.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AccentTokens {
    pub accent: Rgba,
    pub hover: Rgba,
    pub active: Rgba,
    pub soft: Rgba,
    pub selection: Rgba,
}

/// Paired solid, soft-fill, and hairline-border shades for a semantic status role.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SemanticShade {
    pub solid: Rgba,
    pub soft: Rgba,
    pub border: Rgba,
}

impl SemanticShade {
    const fn from_hex(hex: u32, is_dark: bool) -> Self {
        Self {
            solid: rgb_hex(hex),
            soft: rgba_hex(hex, if is_dark { 0.14 } else { 0.12 }),
            border: rgba_hex(hex, if is_dark { 0.28 } else { 0.24 }),
        }
    }
}

/// Semantic status color palette for indicators, badges, and alerts.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SemanticTokens {
    pub neutral: SemanticShade,
    pub success: SemanticShade,
    pub warning: SemanticShade,
    pub danger: SemanticShade,
    pub info: SemanticShade,
}

/// Resolves Orbit's canonical Noir surface, border, and text tokens for the given polarity.
pub const fn resolve_noir_palette(is_dark: bool) -> (SurfaceTokens, BorderTokens, TextTokens) {
    if is_dark {
        (
            SurfaceTokens {
                bg_app: rgb_hex(0x0b0d0f),
                bg_panel: rgb_hex(0x111419),
                bg_sidebar: rgb_hex(0x0f1216),
                bg_card: rgb_hex(0x13171d),
                bg_elevated: rgb_hex(0x1a1d21),
                bg_hover: rgb_hex(0x1e2228),
                bg_active: rgb_hex(0x15181c),
                bg_input: rgb_hex(0x1a1d21),
                bg_overlay: rgb_hex(0x0e1012),
                bg_mask: rgba_u8(0, 0, 0, 0.6),
            },
            BorderTokens {
                default: rgb_hex(0x1f2226),
                strong: rgb_hex(0x2a2d31),
                subtle: rgb_hex(0x16181b),
                input: rgb_hex(0x23272e),
                card: rgb_hex(0x1f2226),
            },
            TextTokens {
                primary: rgb_hex(0xeceef2),
                secondary: rgb_hex(0xb5bbc7),
                muted: rgb_hex(0x878d98),
                disabled: rgb_hex(0x626975),
                on_accent: rgb_hex(0x0b0d0f),
            },
        )
    } else {
        (
            SurfaceTokens {
                bg_app: rgb_hex(0xffffff),
                bg_panel: rgb_hex(0xf8f9fa),
                bg_sidebar: rgb_hex(0xf3f4f6),
                bg_card: rgb_hex(0xffffff),
                bg_elevated: rgb_hex(0xffffff),
                bg_hover: rgb_hex(0xe9ecef),
                bg_active: rgb_hex(0xe2e6ec),
                bg_input: rgb_hex(0xffffff),
                bg_overlay: rgb_hex(0xffffff),
                bg_mask: rgba_u8(0, 0, 0, 0.4),
            },
            BorderTokens {
                default: rgb_hex(0xe2e5ea),
                strong: rgb_hex(0xcfd5de),
                subtle: rgb_hex(0xeceef2),
                input: rgb_hex(0xd6dbe2),
                card: rgb_hex(0xe2e5ea),
            },
            TextTokens {
                primary: rgb_hex(0x181a1f),
                secondary: rgb_hex(0x525866),
                muted: rgb_hex(0x7b8191),
                disabled: rgb_hex(0xa6abb8),
                on_accent: rgb_hex(0xffffff),
            },
        )
    }
}

/// Resolves Orbit's primary accent tokens for the given polarity.
pub const fn resolve_accent_tokens(is_dark: bool) -> AccentTokens {
    let (accent_hex, hover_hex, active_hex) = if is_dark {
        (0x6aa8ff, 0x84b8ff, 0x4e95ff)
    } else {
        (0x4f8cff, 0x6ca2ff, 0x3c78e8)
    };

    AccentTokens {
        accent: rgb_hex(accent_hex),
        hover: rgb_hex(hover_hex),
        active: rgb_hex(active_hex),
        soft: rgba_hex(accent_hex, if is_dark { 0.14 } else { 0.12 }),
        selection: rgba_hex(accent_hex, if is_dark { 0.18 } else { 0.15 }),
    }
}

/// Resolves the five semantic status palettes for the given polarity.
pub const fn resolve_semantic_tokens(is_dark: bool) -> SemanticTokens {
    if is_dark {
        SemanticTokens {
            neutral: SemanticShade::from_hex(0x878d98, true),
            success: SemanticShade::from_hex(0x46d16e, true),
            warning: SemanticShade::from_hex(0xffc54d, true),
            danger: SemanticShade::from_hex(0xff6b6b, true),
            info: SemanticShade::from_hex(0x6aa8ff, true),
        }
    } else {
        SemanticTokens {
            neutral: SemanticShade::from_hex(0x6b7280, false),
            success: SemanticShade::from_hex(0x28a745, false),
            warning: SemanticShade::from_hex(0xf4a100, false),
            danger: SemanticShade::from_hex(0xd64545, false),
            info: SemanticShade::from_hex(0x3d8bff, false),
        }
    }
}

#[cfg(test)]
#[path = "../tests/color.rs"]
mod tests;
