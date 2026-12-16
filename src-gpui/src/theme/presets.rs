use crate::theme::palettes::{
    AccentTokens, BorderTokens, SemanticShade, SemanticTokens, SurfaceTokens, TextTokens,
    resolve_accent_tokens, resolve_noir_tokens, resolve_semantic_tokens,
};
use crate::theme::tokens::{
    AccentColor, SemanticColorsPreference, ThemePreset, rgb_hex, rgba_hex, rgba_u8,
};

#[derive(Debug, Clone)]
pub struct ThemePresetPalette {
    pub surface: SurfaceTokens,
    pub border: BorderTokens,
    pub text: TextTokens,
    pub accent: AccentTokens,
    pub semantic: SemanticTokens,
}

fn shade(solid: u32, soft_alpha: f32) -> SemanticShade {
    SemanticShade {
        solid: rgb_hex(solid),
        soft: rgba_hex(solid, soft_alpha),
    }
}

pub fn resolve_preset_palette(preset: ThemePreset) -> ThemePresetPalette {
    match preset {
        ThemePreset::Midnight => {
            let (mut surface, border, text) = resolve_noir_tokens(true);
            let accent = resolve_accent_tokens(AccentColor::Blue, true);
            surface.selection = accent.selection;
            let semantic = resolve_semantic_tokens(&SemanticColorsPreference::default(), true);
            ThemePresetPalette {
                surface,
                border,
                text,
                accent,
                semantic,
            }
        }
        ThemePreset::Light => {
            let (mut surface, border, text) = resolve_noir_tokens(false);
            let accent = resolve_accent_tokens(AccentColor::Blue, false);
            surface.selection = accent.selection;
            let semantic = resolve_semantic_tokens(&SemanticColorsPreference::default(), false);
            ThemePresetPalette {
                surface,
                border,
                text,
                accent,
                semantic,
            }
        }
        ThemePreset::Violet => ThemePresetPalette {
            surface: SurfaceTokens {
                bg_app: rgb_hex(0x0e0c14),
                bg_sidebar: rgb_hex(0x13101c),
                bg_panel: rgb_hex(0x171322),
                bg_card: rgb_hex(0x1b1628),
                bg_hover: rgb_hex(0x261f38),
                bg_active: rgb_hex(0x211b31),
                control_bg: rgb_hex(0x1e192d),
                control_hover: rgb_hex(0x28213b),
                overlay_bg: rgb_hex(0x14101f),
                dialog_bg: rgb_hex(0x14101f),
                mask_bg: rgba_u8(6, 4, 12, 0.65),
                input_bg: rgb_hex(0x1b1628),
                selection: rgba_hex(0xa78bfa, 0.22),
            },
            border: BorderTokens {
                default: rgb_hex(0x2b243f),
                strong: rgb_hex(0x3b3157),
                subtle: rgb_hex(0x211c32),
                input: rgb_hex(0x312948),
                card: rgb_hex(0x2b243f),
            },
            text: TextTokens {
                primary: rgb_hex(0xf2effa),
                secondary: rgb_hex(0xc1b8d9),
                muted: rgb_hex(0x8e84ab),
                disabled: rgb_hex(0x635b7d),
                on_accent: rgb_hex(0x0e0c14),
            },
            accent: AccentTokens {
                accent: rgb_hex(0xa78bfa),
                hover: rgb_hex(0xb9a2fc),
                active: rgb_hex(0x8b5cf6),
                soft: rgba_hex(0xa78bfa, 0.16),
                selection: rgba_hex(0xa78bfa, 0.22),
            },
            semantic: SemanticTokens {
                success: shade(0x34d399, 0.16),
                warning: shade(0xfbbf24, 0.16),
                danger: shade(0xfb7185, 0.16),
                info: shade(0x818cf8, 0.16),
            },
        },
        ThemePreset::Amber => ThemePresetPalette {
            surface: SurfaceTokens {
                bg_app: rgb_hex(0x12100d),
                bg_sidebar: rgb_hex(0x181410),
                bg_panel: rgb_hex(0x1d1813),
                bg_card: rgb_hex(0x221c16),
                bg_hover: rgb_hex(0x2e261d),
                bg_active: rgb_hex(0x282119),
                control_bg: rgb_hex(0x251f18),
                control_hover: rgb_hex(0x312920),
                overlay_bg: rgb_hex(0x191510),
                dialog_bg: rgb_hex(0x191510),
                mask_bg: rgba_u8(10, 8, 5, 0.65),
                input_bg: rgb_hex(0x221c16),
                selection: rgba_hex(0xf59e0b, 0.22),
            },
            border: BorderTokens {
                default: rgb_hex(0x332b22),
                strong: rgb_hex(0x473b2e),
                subtle: rgb_hex(0x262019),
                input: rgb_hex(0x3b3126),
                card: rgb_hex(0x332b22),
            },
            text: TextTokens {
                primary: rgb_hex(0xf7f2eb),
                secondary: rgb_hex(0xcfc4b4),
                muted: rgb_hex(0x9c8f7d),
                disabled: rgb_hex(0x6e6456),
                on_accent: rgb_hex(0x12100d),
            },
            accent: AccentTokens {
                accent: rgb_hex(0xf59e0b),
                hover: rgb_hex(0xfbbf24),
                active: rgb_hex(0xd97706),
                soft: rgba_hex(0xf59e0b, 0.16),
                selection: rgba_hex(0xf59e0b, 0.22),
            },
            semantic: SemanticTokens {
                success: shade(0x4ade80, 0.16),
                warning: shade(0xfbbf24, 0.18),
                danger: shade(0xf87171, 0.16),
                info: shade(0x38bdf8, 0.16),
            },
        },
        ThemePreset::Nord => ThemePresetPalette {
            surface: SurfaceTokens {
                bg_app: rgb_hex(0x2e3440),
                bg_sidebar: rgb_hex(0x272c36),
                bg_panel: rgb_hex(0x323846),
                bg_card: rgb_hex(0x3b4252),
                bg_hover: rgb_hex(0x434c5e),
                bg_active: rgb_hex(0x404859),
                control_bg: rgb_hex(0x3b4252),
                control_hover: rgb_hex(0x434c5e),
                overlay_bg: rgb_hex(0x2b303b),
                dialog_bg: rgb_hex(0x2b303b),
                mask_bg: rgba_u8(20, 24, 31, 0.6),
                input_bg: rgb_hex(0x363d4c),
                selection: rgba_hex(0x88c0d0, 0.22),
            },
            border: BorderTokens {
                default: rgb_hex(0x434c5e),
                strong: rgb_hex(0x4c566a),
                subtle: rgb_hex(0x373e4d),
                input: rgb_hex(0x4c566a),
                card: rgb_hex(0x434c5e),
            },
            text: TextTokens {
                primary: rgb_hex(0xeceff4),
                secondary: rgb_hex(0xd8dee9),
                muted: rgb_hex(0x9aa5b8),
                disabled: rgb_hex(0x6d778a),
                on_accent: rgb_hex(0x2e3440),
            },
            accent: AccentTokens {
                accent: rgb_hex(0x88c0d0),
                hover: rgb_hex(0x8fbcbb),
                active: rgb_hex(0x81a1c1),
                soft: rgba_hex(0x88c0d0, 0.18),
                selection: rgba_hex(0x88c0d0, 0.24),
            },
            semantic: SemanticTokens {
                success: shade(0xa3be8c, 0.18),
                warning: shade(0xebcb8b, 0.18),
                danger: shade(0xbf616a, 0.2),
                info: shade(0x81a1c1, 0.18),
            },
        },
        ThemePreset::Dracula => ThemePresetPalette {
            surface: SurfaceTokens {
                bg_app: rgb_hex(0x282a36),
                bg_sidebar: rgb_hex(0x21222c),
                bg_panel: rgb_hex(0x2c2f3e),
                bg_card: rgb_hex(0x343746),
                bg_hover: rgb_hex(0x44475a),
                bg_active: rgb_hex(0x3c3f52),
                control_bg: rgb_hex(0x343746),
                control_hover: rgb_hex(0x44475a),
                overlay_bg: rgb_hex(0x242632),
                dialog_bg: rgb_hex(0x242632),
                mask_bg: rgba_u8(16, 17, 23, 0.65),
                input_bg: rgb_hex(0x313444),
                selection: rgba_hex(0xbd93f9, 0.22),
            },
            border: BorderTokens {
                default: rgb_hex(0x44475a),
                strong: rgb_hex(0x6272a4),
                subtle: rgb_hex(0x353848),
                input: rgb_hex(0x4d5168),
                card: rgb_hex(0x44475a),
            },
            text: TextTokens {
                primary: rgb_hex(0xf8f8f2),
                secondary: rgb_hex(0xd6d8e5),
                muted: rgb_hex(0x8e99bf),
                disabled: rgb_hex(0x6272a4),
                on_accent: rgb_hex(0x21222c),
            },
            accent: AccentTokens {
                accent: rgb_hex(0xbd93f9),
                hover: rgb_hex(0xcfaeff),
                active: rgb_hex(0xa474f0),
                soft: rgba_hex(0xbd93f9, 0.18),
                selection: rgba_hex(0xbd93f9, 0.24),
            },
            semantic: SemanticTokens {
                success: shade(0x50fa7b, 0.16),
                warning: shade(0xf1fa8c, 0.16),
                danger: shade(0xff5555, 0.18),
                info: shade(0x8be9fd, 0.16),
            },
        },
        ThemePreset::Kanagawa => ThemePresetPalette {
            surface: SurfaceTokens {
                bg_app: rgb_hex(0x1f1f28),
                bg_sidebar: rgb_hex(0x16161d),
                bg_panel: rgb_hex(0x242430),
                bg_card: rgb_hex(0x2a2a37),
                bg_hover: rgb_hex(0x363646),
                bg_active: rgb_hex(0x2f2f3f),
                control_bg: rgb_hex(0x2a2a37),
                control_hover: rgb_hex(0x363646),
                overlay_bg: rgb_hex(0x1a1a22),
                dialog_bg: rgb_hex(0x1a1a22),
                mask_bg: rgba_u8(12, 12, 17, 0.65),
                input_bg: rgb_hex(0x252532),
                selection: rgba_hex(0x7e9cd8, 0.22),
            },
            border: BorderTokens {
                default: rgb_hex(0x363646),
                strong: rgb_hex(0x54546d),
                subtle: rgb_hex(0x2a2a37),
                input: rgb_hex(0x414155),
                card: rgb_hex(0x363646),
            },
            text: TextTokens {
                primary: rgb_hex(0xdcd7ba),
                secondary: rgb_hex(0xc8c093),
                muted: rgb_hex(0x8a8980),
                disabled: rgb_hex(0x62615c),
                on_accent: rgb_hex(0x16161d),
            },
            accent: AccentTokens {
                accent: rgb_hex(0x7e9cd8),
                hover: rgb_hex(0x95b1e6),
                active: rgb_hex(0x6585c4),
                soft: rgba_hex(0x7e9cd8, 0.18),
                selection: rgba_hex(0x7e9cd8, 0.24),
            },
            semantic: SemanticTokens {
                success: shade(0x98bb6c, 0.18),
                warning: shade(0xe6c384, 0.18),
                danger: shade(0xe46876, 0.18),
                info: shade(0x7fb4ca, 0.18),
            },
        },
        ThemePreset::Solarized => ThemePresetPalette {
            surface: SurfaceTokens {
                bg_app: rgb_hex(0x002b36),
                bg_sidebar: rgb_hex(0x00222b),
                bg_panel: rgb_hex(0x04323f),
                bg_card: rgb_hex(0x073642),
                bg_hover: rgb_hex(0x0d4554),
                bg_active: rgb_hex(0x0a3d4b),
                control_bg: rgb_hex(0x073642),
                control_hover: rgb_hex(0x0d4554),
                overlay_bg: rgb_hex(0x00252f),
                dialog_bg: rgb_hex(0x00252f),
                mask_bg: rgba_u8(0, 20, 26, 0.65),
                input_bg: rgb_hex(0x05303c),
                selection: rgba_hex(0x268bd2, 0.24),
            },
            border: BorderTokens {
                default: rgb_hex(0x134857),
                strong: rgb_hex(0x245d6e),
                subtle: rgb_hex(0x0b3a47),
                input: rgb_hex(0x1a5363),
                card: rgb_hex(0x134857),
            },
            text: TextTokens {
                primary: rgb_hex(0xeee8d5),
                secondary: rgb_hex(0x93a1a1),
                muted: rgb_hex(0x657b83),
                disabled: rgb_hex(0x586e75),
                on_accent: rgb_hex(0x00222b),
            },
            accent: AccentTokens {
                accent: rgb_hex(0x268bd2),
                hover: rgb_hex(0x3ba0e6),
                active: rgb_hex(0x1d73b0),
                soft: rgba_hex(0x268bd2, 0.18),
                selection: rgba_hex(0x268bd2, 0.24),
            },
            semantic: SemanticTokens {
                success: shade(0x859900, 0.2),
                warning: shade(0xb58900, 0.2),
                danger: shade(0xdc322f, 0.2),
                info: shade(0x2aa198, 0.2),
            },
        },
    }
}
