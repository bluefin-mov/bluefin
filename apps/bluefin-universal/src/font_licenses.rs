//! Offline copyright and license notices for the unchanged bundled UI fonts.

use eframe::egui;

/// Original font notices, embedded so they remain readable without a connection.
pub(super) const NOTICES: &str = include_str!("../assets/legal/font-notices.txt");

const GAME_NOTICES: &str = include_str!("../assets/legal/game-runtime-notices.txt");

/// Show the font notices within the Account settings, including before sign-in.
pub(super) fn show(ui: &mut egui::Ui) {
    ui.collapsing("Game runtime licenses", |ui| {
        egui::ScrollArea::vertical()
            .id_salt("game-runtime-licenses")
            .max_height(360.0)
            .show(ui, |ui| {
                ui.add(egui::Label::new(GAME_NOTICES).wrap().selectable(true));
            });
    });
    ui.collapsing("Font licenses", |ui| {
        egui::ScrollArea::vertical()
            .id_salt("font-license-notices")
            .max_height(360.0)
            .show(ui, |ui| {
                ui.add(egui::Label::new(NOTICES).wrap().selectable(true));
            });
    });
}
