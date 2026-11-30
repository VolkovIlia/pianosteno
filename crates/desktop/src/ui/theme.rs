//! Design tokens from `PianoSteno.html`'s `:root` block, applied as egui style.
//! One theme type; every page reads colors from here and nowhere else.

use eframe::egui::{self, Color32, CornerRadius, Stroke, Visuals};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Theme {
    pub bg: Color32,
    pub side: Color32,
    pub panel: Color32,
    pub raised: Color32,
    pub line: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub accent: Color32,
    pub accent_ink: Color32,
    pub lh: Color32,
    pub rh: Color32,
    pub warn: Color32,
    pub err: Color32,
    pub nav_active: Color32,
    pub high_contrast: bool,
}

impl Theme {
    pub fn dark() -> Self {
        Self {
            bg: Color32::from_rgb(0x13, 0x16, 0x19),
            side: Color32::from_rgb(0x19, 0x1d, 0x20),
            panel: Color32::from_rgb(0x1e, 0x23, 0x27),
            raised: Color32::from_rgb(0x26, 0x2d, 0x32),
            line: Color32::from_rgb(0x34, 0x3d, 0x43),
            text: Color32::from_rgb(0xe9, 0xee, 0xed),
            muted: Color32::from_rgb(0x9f, 0xae, 0xb2),
            accent: Color32::from_rgb(0x96, 0xde, 0xc1),
            accent_ink: Color32::from_rgb(0x14, 0x2c, 0x25),
            lh: Color32::from_rgb(0xa4, 0xd7, 0xb9),
            rh: Color32::from_rgb(0xb4, 0xc9, 0xf2),
            warn: Color32::from_rgb(0xed, 0xc6, 0x8a),
            err: Color32::from_rgb(0xf1, 0xa5, 0xa0),
            nav_active: Color32::from_rgb(0x2a, 0x39, 0x34),
            high_contrast: false,
        }
    }

    /// Same layout, raised contrast: darker surfaces, brighter text and lines,
    /// focus strokes at full accent. Never a second color convention.
    pub fn high_contrast() -> Self {
        let mut t = Self::dark();
        t.bg = Color32::from_rgb(0x08, 0x0a, 0x0b);
        t.side = Color32::from_rgb(0x0e, 0x11, 0x12);
        t.panel = Color32::from_rgb(0x13, 0x17, 0x19);
        t.raised = Color32::from_rgb(0x22, 0x2a, 0x2e);
        t.line = Color32::from_rgb(0x6a, 0x7a, 0x80);
        t.text = Color32::from_rgb(0xff, 0xff, 0xff);
        t.muted = Color32::from_rgb(0xc3, 0xd0, 0xd3);
        t.high_contrast = true;
        t
    }

    pub fn for_setting(high_contrast: bool) -> Self {
        if high_contrast {
            Self::high_contrast()
        } else {
            Self::dark()
        }
    }

    pub fn apply(&self, ctx: &egui::Context) {
        let visuals = self.visuals();
        ctx.all_styles_mut(|style| apply_style(style, &visuals));
        ctx.set_visuals(visuals);
    }

    fn visuals(&self) -> Visuals {
        let mut visuals = Visuals::dark();
        visuals.panel_fill = self.bg;
        visuals.window_fill = self.panel;
        visuals.extreme_bg_color = self.bg;
        visuals.faint_bg_color = self.side;
        visuals.override_text_color = Some(self.text);
        visuals.hyperlink_color = self.accent;
        visuals.warn_fg_color = self.warn;
        visuals.error_fg_color = self.err;
        visuals.window_corner_radius = CornerRadius::same(12);
        visuals.window_stroke = Stroke::new(1.0, self.line);
        visuals.selection.bg_fill = self.accent.gamma_multiply(0.28);
        visuals.selection.stroke = Stroke::new(3.0, self.rh);
        visuals.widgets.noninteractive.bg_fill = self.panel;
        visuals.widgets.noninteractive.weak_bg_fill = self.panel;
        visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, self.line);
        visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, self.text);
        visuals.widgets.noninteractive.corner_radius = CornerRadius::same(8);
        visuals.widgets.inactive.bg_fill = self.raised;
        visuals.widgets.inactive.weak_bg_fill = self.raised;
        visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, self.line);
        visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, self.text);
        visuals.widgets.inactive.corner_radius = CornerRadius::same(8);
        visuals.widgets.hovered.bg_fill = self.raised;
        visuals.widgets.hovered.weak_bg_fill = self.raised;
        visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, self.accent);
        visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, self.text);
        visuals.widgets.hovered.corner_radius = CornerRadius::same(8);
        visuals.widgets.active.bg_fill = self.accent.gamma_multiply(0.35);
        visuals.widgets.active.weak_bg_fill = self.accent.gamma_multiply(0.35);
        visuals.widgets.active.bg_stroke = Stroke::new(1.0, self.accent);
        visuals.widgets.active.fg_stroke = Stroke::new(1.0, self.text);
        visuals.widgets.active.corner_radius = CornerRadius::same(8);
        visuals.widgets.open = visuals.widgets.active;
        visuals
    }
}

/// Spacing and text sizes shared by every widget; visuals come from `Theme`.
fn apply_style(style: &mut egui::Style, visuals: &Visuals) {
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(13.0, 9.0);
    style.spacing.interact_size = egui::vec2(28.0, 24.0);
    style.spacing.slider_width = 180.0;
    style.visuals = visuals.clone();
    style
        .text_styles
        .insert(egui::TextStyle::Body, egui::FontId::proportional(14.0));
    style
        .text_styles
        .insert(egui::TextStyle::Button, egui::FontId::proportional(14.0));
    style
        .text_styles
        .insert(egui::TextStyle::Small, egui::FontId::proportional(12.0));
    style
        .text_styles
        .insert(egui::TextStyle::Heading, egui::FontId::proportional(22.0));
}

impl Theme {
    const ID: &'static str = "pianosteno.theme";

    /// Publish the active theme for widgets that receive no theme argument.
    pub fn publish(&self, ctx: &egui::Context) {
        ctx.data_mut(|d| d.insert_temp(egui::Id::unique(Self::ID), *self));
    }

    pub fn current(ctx: &egui::Context) -> Theme {
        ctx.data(|d| d.get_temp(egui::Id::unique(Self::ID)))
            .unwrap_or_else(Theme::dark)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_match_the_prototype_css() {
        let t = Theme::dark();
        assert_eq!(t.bg, Color32::from_rgb(0x13, 0x16, 0x19));
        assert_eq!(t.side, Color32::from_rgb(0x19, 0x1d, 0x20));
        assert_eq!(t.panel, Color32::from_rgb(0x1e, 0x23, 0x27));
        assert_eq!(t.raised, Color32::from_rgb(0x26, 0x2d, 0x32));
        assert_eq!(t.line, Color32::from_rgb(0x34, 0x3d, 0x43));
        assert_eq!(t.text, Color32::from_rgb(0xe9, 0xee, 0xed));
        assert_eq!(t.muted, Color32::from_rgb(0x9f, 0xae, 0xb2));
        assert_eq!(t.accent, Color32::from_rgb(0x96, 0xde, 0xc1));
        assert_eq!(t.accent_ink, Color32::from_rgb(0x14, 0x2c, 0x25));
        assert_eq!(t.lh, Color32::from_rgb(0xa4, 0xd7, 0xb9));
        assert_eq!(t.rh, Color32::from_rgb(0xb4, 0xc9, 0xf2));
        assert_eq!(t.warn, Color32::from_rgb(0xed, 0xc6, 0x8a));
        assert_eq!(t.err, Color32::from_rgb(0xf1, 0xa5, 0xa0));
        assert_eq!(t.nav_active, Color32::from_rgb(0x2a, 0x39, 0x34));
        assert_eq!(t.visuals().selection.stroke.width, 3.0);
        assert_eq!(t.visuals().selection.stroke.color, t.rh);
    }

    #[test]
    fn high_contrast_is_a_variant_not_a_second_scheme() {
        let t = Theme::high_contrast();
        assert!(t.high_contrast);
        assert_eq!(t.accent, Theme::dark().accent);
        assert!(t.text.r() > Theme::dark().text.r());
    }
}
