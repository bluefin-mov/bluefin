//! Shared category controls for the sidebar and portrait tab bar.
use crate::state::Section;
use eframe::egui::{self, Align2, FontId, Rect, Response, Sense, Stroke, StrokeKind, Ui, vec2};

pub const TABS: [Section; 4] = [
    Section::Home,
    Section::Shows,
    Section::Movies,
    Section::Music,
];
#[cfg(test)]
pub const MORE: [Section; 5] = [
    Section::Sports,
    Section::Guide,
    Section::Search,
    Section::Collections,
    Section::Account,
];

pub fn ordered(saved: &[String]) -> Vec<Section> {
    let mut result = Vec::with_capacity(6);
    let existing = saved.iter().filter_map(|label| {
        Section::PRIMARY.into_iter().find(|dest| dest.title() == label)
    });
    for dest in existing.chain(TABS).chain([Section::Sports, Section::Guide]) {
        if !result.contains(&dest) { result.push(dest); }
    }
    result
}

pub fn editor(ui: &mut Ui, draft: &mut Vec<Section>) {
    ui.label("Drag to reorder. The first four sections are pinned.");
    let mut movement = None;
    for (i, dest) in draft.iter().enumerate() {
        if i == 4 {
            ui.separator();
            ui.strong("More");
        }
        ui.horizontal(|ui| {
            let row = ui.add_sized([132.0, 32.0], egui::Button::new(format!("≡  {}", dest.title())).sense(Sense::drag()));
            if row.drag_stopped() {
                let offset = (row.drag_delta().y / 38.0).round() as isize;
                let mut target = i.saturating_add_signed(offset).min(draft.len() - 1);
                if let Some(pointer) = ui.input(|input| input.pointer.latest_pos()) {
                    let delta = ((pointer.y - row.rect.center().y) / 38.0).round() as isize;
                    target = i.saturating_add_signed(delta).min(draft.len() - 1);
                }
                movement = Some((i, target));
            }
            if ui.add_enabled(i > 0, egui::Button::new("↑")).on_hover_text("Move up").clicked() {
                movement = Some((i, i - 1));
            }
            if ui.add_enabled(i + 1 < draft.len(), egui::Button::new("↓")).on_hover_text("Move down").clicked() {
                movement = Some((i, i + 1));
            }
        });
    }
    if let Some((from, to)) = movement {
        let value = draft.remove(from);
        draft.insert(to, value);
    }
}

pub fn entry(ui: &mut Ui, dest: Option<Section>, current: Section, compact: bool, pins: &[Section]) -> Response {
    let label = dest.map_or("More", Section::title);
    let selected = dest.map_or(!pins.contains(&current), |s| s == current);
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(
        vec2(width, if compact { 54.0 } else { 44.0 }),
        Sense::click(),
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Button, ui.is_enabled(), selected, label)
    });
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let painter = ui.painter();
    let ink = ui.visuals().text_color();
    let accent = ui.visuals().selection;
    let color = if selected { accent.stroke.color } else { ink };
    if selected || response.hovered() {
        painter.rect_filled(
            rect,
            22,
            if selected {
                accent.bg_fill
            } else {
                ink.gamma_multiply(0.12)
            },
        );
    }
    if response.has_focus() {
        painter.rect_stroke(rect, 22, Stroke::new(2.0_f32, ink), StrokeKind::Inside);
    }
    let center = if compact {
        rect.center_top() + vec2(0.0, 17.0)
    } else {
        rect.left_center() + vec2(24.0, 0.0)
    };
    let point = |x: f32, y: f32| center + vec2(x, y);
    let stroke = Stroke::new(1.9_f32, color);
    let line = |a, b| {
        painter.line_segment([a, b], stroke);
    };
    let frame = |x, y, w, h| {
        painter.rect_stroke(
            Rect::from_center_size(point(x, y), vec2(w, h)),
            2,
            stroke,
            StrokeKind::Middle,
        );
    };
    match dest {
        Some(Section::Home) => {
            line(point(-10., 0.), point(0., -9.));
            line(point(0., -9.), point(10., 0.));
            for d in [-1., 1.] {
                line(point(d * 7., -2.), point(d * 7., 8.));
                line(point(d * 7., 8.), point(d * 2., 8.));
                line(point(d * 2., 8.), point(d * 2., 2.));
            }
            line(point(-2., 2.), point(2., 2.));
        }
        Some(Section::Sports) => {
            frame(0., 0., 20., 14.);
            line(point(0., -7.), point(0., 7.));
            painter.circle_stroke(center, 3.5, stroke);
            for d in [-1., 1.] {
                line(point(d * 7., -3.), point(d * 7., 3.));
            }
        }
        Some(Section::Shows) => {
            frame(0., -1., 20., 14.);
            line(point(-5., 9.), point(5., 9.));
        }
        Some(Section::Movies) => {
            frame(0., 0., 19., 16.);
            for d in [-1., 1.] {
                line(point(d * 6., -8.), point(d * 6., 8.));
                for y in [-4., 0., 4.] {
                    line(point(d * 6., y), point(d * 9., y));
                }
            }
        }
        Some(Section::Guide) => {
            painter.circle_filled(center, 2.2, color);
            for d in [-1., 1.] {
                for radius in [6., 10.] {
                    painter.add(egui::Shape::line(
                        (0..=12)
                            .map(|i| {
                                let a = (i as f32 - 6.) * 0.125;
                                point(d * radius * a.cos(), radius * a.sin())
                            })
                            .collect(),
                        stroke,
                    ));
                }
            }
        }
        Some(Section::Music) => {
            line(point(-4., -6.), point(7., -9.));
            for (x, y) in [(-4., -6.), (7., -9.)] {
                line(point(x, y), point(x, y + 12.));
                painter.circle_filled(point(x - 2., y + 12.), 3., color);
            }
        }
        Some(Section::Search | Section::Discovery) => {
            painter.circle_stroke(point(-2., -2.), 7., stroke);
            line(point(3., 3.), point(9., 9.));
        }
        Some(Section::Collections | Section::Queue) => {
            frame(0., 3., 20., 12.);
            line(point(-8., -6.), point(8., -6.));
            line(point(-6., -9.), point(6., -9.));
        }
        Some(Section::Account) => {
            painter.circle_stroke(center, 10., stroke);
            painter.circle_filled(point(0., -3.), 3.3, color);
            painter.add(egui::Shape::line(
                vec![point(-6., 6.), point(-3., 3.), point(3., 3.), point(6., 6.)],
                stroke,
            ));
        }
        None => {
            for x in [-6., 0., 6.] {
                painter.circle_filled(point(x, 0.), 2., color);
            }
        }
    }
    if compact {
        painter.text(
            rect.center_bottom() - vec2(0., 5.),
            Align2::CENTER_BOTTOM,
            label,
            FontId::proportional((width / 5.1).clamp(9., 13.)),
            color,
        );
    } else {
        painter.text(
            rect.left_center() + vec2(46., 0.),
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(16.),
            color,
        );
    }
    response
}
