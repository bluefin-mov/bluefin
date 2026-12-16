use eframe::egui::{self, Color32, Stroke};

/// Colors shared with the light and dark Bluefin app themes.
struct Palette {
    background: Color32,
    panel: Color32,
    hover: Color32,
    text: Color32,
    muted: Color32,
    accent: Color32,
    control_border: Color32,
    divider: Color32,
    primary: Color32,
    on_primary: Color32,
}

impl Palette {
    fn for_theme(theme: egui::Theme) -> Self {
        let navy = Color32::from_rgb(0x07, 0x18, 0x28);
        let silver = Color32::from_rgb(0xA2, 0xAC, 0xB0);
        let periwinkle = Color32::from_rgb(0x80, 0x88, 0xA5);
        let (background, text, accent, primary, on_primary) = match theme {
            egui::Theme::Light => (silver, navy, periwinkle, periwinkle, navy),
            egui::Theme::Dark => (navy, silver, periwinkle, periwinkle, navy),
        };
        Self {
            background,
            panel: background,
            hover: background,
            text,
            muted: text,
            accent,
            control_border: text,
            divider: periwinkle,
            primary,
            on_primary,
        }
    }
}

pub fn configure(ctx: &egui::Context) {
    // Register both palettes without overriding the system or saved preference.
    for theme in [egui::Theme::Light, egui::Theme::Dark] {
        let palette = Palette::for_theme(theme);
        let mut style = (*ctx.style_of(theme)).clone();
        style.visuals = match theme {
            egui::Theme::Light => egui::Visuals::light(),
            egui::Theme::Dark => egui::Visuals::dark(),
        };
        let visuals = &mut style.visuals;
        visuals.panel_fill = palette.background;
        visuals.window_fill = palette.panel;
        visuals.window_stroke = Stroke::new(1.0_f32, palette.divider);
        visuals.extreme_bg_color = palette.panel;
        visuals.text_edit_bg_color = Some(palette.panel);
        visuals.faint_bg_color = palette.hover;
        visuals.code_bg_color = palette.hover;
        visuals.hyperlink_color = palette.accent;
        visuals.warn_fg_color = palette.accent;
        visuals.error_fg_color = palette.text;
        visuals.window_shadow.color = Color32::TRANSPARENT;
        visuals.popup_shadow.color = Color32::TRANSPARENT;
        visuals.weak_text_color = Some(palette.muted);
        // Let selected controls use their own contrasting foreground.
        visuals.override_text_color = None;
        visuals.selection.bg_fill = palette.primary;
        visuals.selection.stroke = Stroke::new(2.0_f32, palette.on_primary);
        visuals.text_cursor.stroke = Stroke::new(2.0_f32, palette.accent);

        let widgets = &mut visuals.widgets;
        widgets.noninteractive.bg_fill = palette.panel;
        widgets.noninteractive.weak_bg_fill = palette.panel;
        widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, palette.divider);
        widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, palette.text);
        for widget in [
            &mut widgets.inactive,
            &mut widgets.hovered,
            &mut widgets.active,
            &mut widgets.open,
        ] {
            widget.bg_fill = palette.hover;
            widget.weak_bg_fill = palette.hover;
            widget.bg_stroke = Stroke::new(1.0_f32, palette.control_border);
            widget.fg_stroke = Stroke::new(1.0_f32, palette.text);
        }
        widgets.hovered.bg_stroke = Stroke::new(1.5_f32, palette.accent);
        widgets.active.bg_stroke = Stroke::new(2.0_f32, palette.accent);
        widgets.open.bg_stroke = Stroke::new(1.5_f32, palette.accent);

        style.wrap_mode = Some(egui::TextWrapMode::Wrap);
        style.spacing.interact_size.y = 44.0;
        style.spacing.text_edit_width = 320.0;
        style.spacing.item_spacing = egui::vec2(12.0, 10.0);
        style.spacing.button_padding = egui::vec2(12.0, 8.0);
        for (text_style, size) in [
            (egui::TextStyle::Body, 16.0),
            (egui::TextStyle::Button, 17.0),
            (egui::TextStyle::Heading, 30.0),
            (egui::TextStyle::Small, 13.0),
        ] {
            style
                .text_styles
                .insert(text_style, egui::FontId::proportional(size));
        }
        ctx.set_style_of(theme, style);
    }
}

pub(super) fn primary_button(ui: &egui::Ui, label: &str) -> egui::Button<'static> {
    let selection = ui.visuals().selection;
    egui::Button::new(egui::RichText::new(label.to_owned()).color(selection.stroke.color))
        .fill(selection.bg_fill)
}

/// Cache each material in the renderer that owns the atlas. UVs are in
/// physical pixels and remain anchored to the window across panel edges.
pub(super) fn material(painter: &egui::Painter, rect: egui::Rect, selected: bool) {
    let ctx = painter.ctx();
    let (key, bytes): (&str, &[u8]) = if selected {
        (
            "periwinkle",
            include_bytes!("../assets/material/bluefin_periwinkle.png"),
        )
    } else if ctx.style().visuals.dark_mode {
        (
            "navy",
            include_bytes!("../assets/material/bluefin_navy.png"),
        )
    } else {
        (
            "silver",
            include_bytes!("../assets/material/bluefin_silver.png"),
        )
    };
    let id = egui::Id::new(("bluefin-material", key));
    let texture = ctx
        .data(|d| d.get_temp::<egui::TextureHandle>(id))
        .unwrap_or_else(|| {
            let tile = image::load_from_memory(bytes)
                .expect("bundled material")
                .into_rgba8();
            let size = [tile.width() as usize, tile.height() as usize];
            let handle = ctx.load_texture(
                key,
                egui::ColorImage::from_rgba_unmultiplied(size, tile.as_raw()),
                egui::TextureOptions::NEAREST_REPEAT,
            );
            ctx.data_mut(|d| d.insert_temp(id, handle.clone()));
            handle
        });
    let uv = |p: egui::Pos2| (p.to_vec2() * ctx.pixels_per_point() / texture.size_vec2()).to_pos2();
    let area = egui::Rect::from_min_max(uv(rect.min), uv(rect.max));
    let radius = if selected { 22 } else { 0 };
    painter.add(
        egui::epaint::RectShape::filled(rect, radius, Color32::WHITE)
            .with_texture(texture.id(), area),
    );
}
