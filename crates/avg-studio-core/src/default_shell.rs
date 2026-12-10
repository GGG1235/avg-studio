//! 内置默认游戏壳扩展（`builtin-default-shell`）：为全部 11 个标准系统槽位生成 4 套主题化 Visual UI 声明式文档。

use avg_schema::{
    ButtonFiveStates, GradientStop, SystemSlot, TextDropShadow, TextFillStyle, TextOuterStroke,
    VisualTextAppearance, VisualUiDocument, VisualUiNode, VisualUiThemeId,
};

struct ThemeSpec {
    panel_hex: &'static str,
    accent_hex: &'static str,
    text_hex: &'static str,
    stroke_hex: &'static str,
}

/// 为给定主题一次性生成全部 11 个 `SystemSlot` 的完整声明式界面文档（导出时一并封入 `game.avgpak`）。
pub fn build_default_shell_documents(theme: VisualUiThemeId) -> Vec<VisualUiDocument> {
    let spec = theme_spec(theme);
    SystemSlot::ALL
        .into_iter()
        .map(|slot| build_single_slot_doc(slot, theme, &spec))
        .collect()
}

fn theme_spec(theme: VisualUiThemeId) -> ThemeSpec {
    match theme {
        VisualUiThemeId::ModernMinimal => ThemeSpec {
            panel_hex: "#0A0D14",
            accent_hex: "#61AFEF",
            text_hex: "#F2F5FA",
            stroke_hex: "#05070A",
        },
        VisualUiThemeId::CampusNotes => ThemeSpec {
            panel_hex: "#F5EFE0",
            accent_hex: "#E06C75",
            text_hex: "#2C323C",
            stroke_hex: "#FFFFFF",
        },
        VisualUiThemeId::ComicInk => ThemeSpec {
            panel_hex: "#141417",
            accent_hex: "#FFE64D",
            text_hex: "#FFFFFF",
            stroke_hex: "#000000",
        },
        VisualUiThemeId::ClassicalFolio => ThemeSpec {
            panel_hex: "#291C14",
            accent_hex: "#D4AF37",
            text_hex: "#F0DEC0",
            stroke_hex: "#120B07",
        },
    }
}

fn build_single_slot_doc(
    slot: SystemSlot,
    theme: VisualUiThemeId,
    spec: &ThemeSpec,
) -> VisualUiDocument {
    let slot_slug = format!("{slot:?}").to_lowercase();
    let header_appearance = VisualTextAppearance {
        font_size_px: 34.0,
        line_height_px: 44.0,
        fill: TextFillStyle::LinearGradient {
            angle_deg: 90.0,
            stops: vec![
                GradientStop {
                    color_hex: spec.text_hex.to_owned(),
                    position_percent: 0.0,
                },
                GradientStop {
                    color_hex: spec.accent_hex.to_owned(),
                    position_percent: 100.0,
                },
            ],
            fallback_hex: spec.text_hex.to_owned(),
        },
        outer_stroke: Some(TextOuterStroke {
            width_px: 2.0,
            color_hex: spec.stroke_hex.to_owned(),
        }),
        shadows: vec![TextDropShadow {
            offset_x_px: 0.0,
            offset_y_px: 2.0,
            blur_px: 6.0,
            color_hex: "#00000088".to_owned(),
        }],
    };

    let states = ButtonFiveStates {
        normal_style: spec.panel_hex.to_owned(),
        hover_style: spec.accent_hex.to_owned(),
        pressed_style: spec.stroke_hex.to_owned(),
        disabled_style: "#555860".to_owned(),
        focus_style: spec.accent_hex.to_owned(),
    };

    let children = vec![
        VisualUiNode::TextLabel {
            id: format!("{slot_slug}-header"),
            rect_percent: [8.0, 8.0, 84.0, 12.0],
            binding_or_i18n_key: slot.title_i18n_key().to_owned(),
            appearance: header_appearance,
        },
        VisualUiNode::InteractiveButton {
            id: format!("{slot_slug}-primary-btn"),
            rect_percent: [38.0, 76.0, 24.0, 10.0],
            label_i18n_key: slot.title_i18n_key().to_owned(),
            action_target: "internal.input.advance".to_owned(),
            states,
        },
    ];

    VisualUiDocument {
        id: format!("builtin-default-shell/{slot_slug}"),
        slot,
        theme,
        root: VisualUiNode::NineSlicePanel {
            id: format!("{slot_slug}-root"),
            rect_percent: [0.0, 0.0, 100.0, 100.0],
            background_hex: spec.panel_hex.to_owned(),
            slice_insets_px: [16, 16, 16, 16],
            children,
        },
    }
}
