//! Device-local shelf layout, shared by media pages, sports and live previews.
//! A layout entry contains only a stable numeric key and a display mode.
//! Never put titles, source names, account IDs or URLs in preferences.
use super::*;
use gpui::Pixels;
#[cfg(not(target_os = "tvos"))]
use gpui::{DispatchPhase, MouseButton, Point, TouchPhase};
use std::{cell::Cell, rc::Rc};

type Key = u64;
fn key(label: &str) -> Key {
    label.bytes().fold(0xcbf29ce484222325u64, |v, c| {
        (v ^ u64::from(c)).wrapping_mul(0x100000001b3)
    })
}
#[derive(Default)]
pub(super) struct Layout {
    saved: Vec<(Key, Key, u8)>,
    drag: Option<Drag>,
    #[cfg(any(target_os = "tvos", test))]
    moving: Option<Move>,
}
// Keep the preview separate from saved layout until the viewer drops the row.
#[cfg(any(target_os = "tvos", test))]
struct Move {
    page: Key,
    row: Key,
    order: Vec<Key>,
}

#[cfg(any(target_os = "tvos", test))]
impl Move {
    fn step(&mut self, down: bool) {
        if let Some(i) = self.order.iter().position(|k| *k == self.row) {
            let next = if down {
                (i + 1).min(self.order.len() - 1)
            } else {
                i.saturating_sub(1)
            };
            self.order.swap(i, next);
        }
    }
}

struct Drag {
    #[cfg(not(target_os = "tvos"))]
    id: Option<u64>,
    from: Key,
    to: Key,
    y: Pixels,
    time: f64,
}
pub(super) struct Deck {
    lines: Rc<Vec<(Key, Cell<Pixels>)>>,
    scroll: ScrollHandle,
}
impl Deck {
    pub fn estimate(&self, i: usize, position: Pixels) {
        self.lines[i].1.set(position);
    }
    pub fn new<'a>(names: impl Iterator<Item = &'a str>, scroll: &ScrollHandle) -> Self {
        Self {
            lines: Rc::new(names.map(|s| (key(s), Cell::default())).collect()),
            scroll: scroll.clone(),
        }
    }
}
impl Layout {
    pub fn load() -> Self {
        Self::from_values(host::shelf_layout())
    }
    fn from_values(values: Vec<String>) -> Self {
        let mut saved = Vec::new();
        for value in values.into_iter().take(300) {
            let Some((page, item, mode)) = value.split_once('.').and_then(|(page, rest)| {
                let (item, mode) = rest.split_once('.')?;
                Some((
                    u64::from_str_radix(page, 16).ok()?,
                    u64::from_str_radix(item, 16).ok()?,
                    mode.parse::<u8>().ok()?,
                ))
            }) else {
                continue;
            };
            if mode <= 3 && !saved.iter().any(|&(p, i, _)| p == page && i == item) {
                saved.push((page, item, mode));
            }
        }
        Self {
            saved,
            ..Self::default()
        }
    }
    fn values(&self) -> Vec<String> {
        self.saved
            .iter()
            .map(|(p, i, m)| format!("{p:x}.{i:x}.{m}"))
            .collect()
    }
    pub fn dragging(&self, name: &str) -> bool {
        #[cfg(target_os = "tvos")]
        if self.moving.as_ref().is_some_and(|m| m.row == key(name)) {
            return true;
        }
        self.drag.as_ref().is_some_and(|d| d.from == key(name))
    }
    pub fn reset(&mut self) {
        self.drag = None;
        #[cfg(any(target_os = "tvos", test))]
        {
            self.moving = None;
        }
    }
    fn get(&self, page: Key, item: Key) -> u8 {
        let mode = self
            .saved
            .iter()
            .find(|&&(p, i, _)| p == page && i == item)
            .map_or(1, |e| e.2);
        // A previously collapsed shelf must remain reachable after the upgrade.
        if cfg!(target_os = "tvos") {
            mode.max(1)
        } else {
            mode
        }
    }
    pub fn mode(&self, shelf: Shelf, name: &str) -> u8 {
        self.get(key(shelf.title()), key(name))
    }
    pub fn sort<T>(&self, shelf: Shelf, groups: &mut [T], name: impl Fn(&T) -> &str) {
        #[cfg(any(target_os = "tvos", test))]
        if let Some(m) = self
            .moving
            .as_ref()
            .filter(|m| m.page == key(shelf.title()))
        {
            groups.sort_by_cached_key(|g| {
                let item = key(name(g));
                m.order
                    .iter()
                    .position(|&k| k == item)
                    .unwrap_or(usize::MAX)
            });
            return;
        }
        if self.saved.is_empty() {
            return;
        }
        let page = key(shelf.title());
        groups.sort_by_cached_key(|g| {
            let item = key(name(g));
            self.saved
                .iter()
                .position(|&(p, i, _)| p == page && i == item)
                .unwrap_or(usize::MAX)
        });
    }
    fn change(&mut self, page: Key, mut order: Vec<Key>, from: Key, to: Key, mode: Option<u8>) {
        let (Some(a), Some(b)) = (
            order.iter().position(|i| *i == from),
            order.iter().position(|i| *i == to),
        ) else {
            return;
        };
        order.remove(a);
        order.insert(b, from);
        let mut next: Vec<_> = order
            .iter()
            .map(|&i| {
                (
                    page,
                    i,
                    mode.filter(|_| i == from)
                        .unwrap_or_else(|| self.get(page, i)),
                )
            })
            .collect();
        next.extend(
            self.saved
                .iter()
                .copied()
                .filter(|(p, i, _)| *p != page || !order.contains(i)),
        );
        next.truncate(300);
        self.saved = next;
    }
}

#[cfg(target_os = "tvos")]
impl Layout {
    pub(super) fn moving(&self) -> bool {
        self.moving.is_some()
    }
}

impl Bluefin {
    #[cfg(target_os = "tvos")]
    pub(super) fn move_shelf_key(&mut self, input: &str, cx: &mut Context<Self>) -> bool {
        let Some(m) = self.shelves.moving.as_mut() else {
            return false;
        };
        match input {
            "up" | "down" => m.step(input == "down"),
            "enter" | "i" => {
                let m = self.shelves.moving.take().unwrap();
                self.edit_shelf(m.order, m.row, m.row, None, cx);
            }
            "escape" => self.shelves.reset(),
            _ => return true,
        }
        self.rails.invalidate();
        cx.notify();
        true
    }

    #[cfg(target_os = "tvos")]
    pub(super) fn home_heading(
        &self,
        deck: &Deck,
        index: usize,
        title: String,
        compact: bool,
        destination: Option<Shelf>,
        personal: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let lines = deck.lines.clone();
        let id = lines[index].0;
        div()
            .id(("shelf-heading", id as usize))
            .flex()
            .items_center()
            .gap_4()
            .text_size(px(if compact { 22. } else { 26. }))
            .line_height(px(32.))
            .font_weight(FontWeight::BOLD)
            .child(div().min_w_0().truncate().child(title))
            .when(
                self.shelves.moving.as_ref().is_some_and(|m| m.row == id),
                |d| {
                    d.child(
                        div()
                            .text_sm()
                            .child("Up or Down to move · Select to drop · Back to cancel"),
                    )
                },
            )
            .on_click(cx.listener(move |ui, _, _, cx| {
                if !ui.tv_focus.holding_heading()
                    && let Some(shelf) = destination
                {
                    ui.browse(shelf);
                    ui.all_titles = personal && shelf.has_library();
                    ui.changed(cx);
                } else if lines.len() > 1 {
                    ui.shelves.moving = Some(Move {
                        page: key(Shelf::Home.title()),
                        row: id,
                        order: lines.iter().map(|entry| entry.0).collect(),
                    });
                    cx.notify();
                }
            }))
    }

    fn edit_shelf(
        &mut self,
        order: Vec<Key>,
        from: Key,
        to: Key,
        mode: Option<u8>,
        cx: &mut Context<Self>,
    ) {
        self.shelves
            .change(key(self.shelf.title()), order, from, to, mode);
        if let Err(e) = host::save_shelves(&self.shelves.values()) {
            self.error = e;
        }
        self.rails.invalidate();
        self.rail_focus = None;
        cx.notify();
    }

    pub(crate) fn shelf_header(
        &self,
        deck: &Deck,
        index: usize,
        title: String,
        ink: u32,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let lines = deck.lines.clone();
        let id = lines[index].0;
        let page = self.shelf;
        let mode = self.shelves.get(key(page.title()), id);
        let scroll = deck.scroll.clone();
        let active = self.shelves.drag.as_ref().is_some_and(|d| d.from == id);
        let target = self.shelves.drag.as_ref().is_some_and(|d| d.to == id);
        #[cfg(not(target_os = "tvos"))]
        let owner = cx.weak_entity();
        #[cfg(not(target_os = "tvos"))]
        let positions = lines.clone();
        #[cfg(not(target_os = "tvos"))]
        let grip=div().size(px(44.)).flex_none().cursor_grab().flex().items_center().justify_center()
            .child(gpui::svg().size(px(21.)).text_color(rgba((ink<<8)|180)).data(br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M9 5h.1M15 5h.1M9 12h.1M15 12h.1M9 19h.1M15 19h.1" stroke="black" stroke-width="3.6" stroke-linecap="round"/></svg>"#))
            .relative().child(gpui::canvas(move|bounds,w,_|{
                    positions[index].1.set(bounds.center().y);
                    w.insert_hitbox(bounds, gpui::HitboxBehavior::Normal)
                },
                move|bounds,grip,w,_|{
                    let clip=w.content_mask().bounds;
                    if !active && !bounds.intersects(&clip){return}
                    let pointer=move |contact:Option<u64>,phase:TouchPhase,point:Point<Pixels>,w:&mut Window,cx:&mut App|{
                        if phase==TouchPhase::Started {
                            // A shelf can scroll beneath a floating bar. Its
                            // grip must only acquire a visible contact. Once
                            // acquired, a drag may continue outside the grip.
                            if !bounds.contains(&point)||!grip.is_hovered_at(point,w){return}
                        }
                        let handled=owner.update(cx,|ui,cx|{
                            if ui.shelf!=page{return false}
                            if phase==TouchPhase::Started {
                                if ui.shelves.drag.is_some(){return false}
                                ui.shelves.drag=Some(Drag{id:contact,from:id,to:id,y:point.y,time:motion::now()});
                            }else{
                                let Some(drag)=ui.shelves.drag.as_mut().filter(|d|d.from==id && d.id==contact) else{return false};
                                drag.y=point.y;
                                drag.to=destination(&lines,point.y);
                                if phase!=TouchPhase::Moved {
                                    let to=drag.to;
                                    ui.shelves.reset();
                                    if phase==TouchPhase::Ended && id!=to{
                                        ui.edit_shelf(lines.iter().map(|l|l.0).collect(),id,to,None,cx);
                                    }
                                }
                            }
                            cx.notify();
                            true
                        }).unwrap_or(false);
                        if handled {w.prevent_default();cx.stop_propagation();}
                    };
                    #[cfg(not(target_os = "tvos"))]
                    let touch=pointer.clone();
                    #[cfg(not(target_os = "tvos"))]
                    w.on_mouse_event(move|e:&gpui::TouchEvent,p,w,cx|if p==DispatchPhase::Capture {touch(Some(e.id.0),e.phase,e.position,w,cx)});
                    let down=pointer.clone();
                    w.on_mouse_event(move|e:&gpui::MouseDownEvent,p,w,cx|if p==DispatchPhase::Capture && e.button==MouseButton::Left {down(None,TouchPhase::Started,e.position,w,cx)});
                    let up=pointer.clone();
                    w.on_mouse_event(move|e:&gpui::MouseUpEvent,p,w,cx|if p==DispatchPhase::Capture && e.button==MouseButton::Left {up(None,TouchPhase::Ended,e.position,w,cx)});
                    w.on_mouse_event(move|e:&gpui::MouseMoveEvent,p,w,cx|if p==DispatchPhase::Capture && e.pressed_button==Some(MouseButton::Left){pointer(None,TouchPhase::Moved,e.position,w,cx)});
            }).absolute().inset_0());
        let items = deck.lines.clone();
        let mut row = div()
            .id(format!("shelf-{id}"))
            .flex()
            .items_center()
            .flex_none()
            .min_w_0()
            .w_full()
            .h(px(46.))
            .rounded(px(17.))
            .when(active || target, |d| {
                d.bg(rgba((PERIWINKLE << 8) | if target { 118 } else { 48 }))
            });
        #[cfg(target_os = "tvos")]
        {
            let moving = self.shelves.moving.as_ref().is_some_and(|m| m.row == id);
            row = row.child(
                div()
                    .id(("shelf-heading", id as usize))
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .items_center()
                    .gap_4()
                    .child(
                        div()
                            .truncate()
                            .text_size(px(20.))
                            .font_weight(FontWeight::BOLD)
                            .child(title),
                    )
                    .when(moving, |d| {
                        d.child(
                            div()
                                .text_sm()
                                .child("Move with Up or Down · Select to drop · Back to cancel"),
                        )
                    })
                    .on_click(cx.listener(move |ui, _, _, cx| {
                        if items.len() > 1 {
                            ui.shelves.moving = Some(Move {
                                page: key(page.title()),
                                row: id,
                                order: items.iter().map(|entry| entry.0).collect(),
                            });
                            cx.notify();
                        }
                    })),
            );
        }
        #[cfg(not(target_os = "tvos"))]
        {
            row = row.child(grip).child(
                div()
                    .id("collapse")
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .gap_1()
                    .child(
                        div()
                            .truncate()
                            .text_size(px(20.))
                            .font_weight(FontWeight::BOLD)
                            .child(title),
                    )
                    .child(div().text_sm().child(if mode == 0 { "›" } else { "⌄" }))
                    .on_click(cx.listener(move |ui, _, _, cx| {
                        ui.edit_shelf(
                            items.iter().map(|l| l.0).collect(),
                            id,
                            id,
                            Some(u8::from(mode == 0)),
                            cx,
                        );
                    })),
            );
        }
        let mut toggle = div()
            .flex()
            .flex_none()
            .rounded_full()
            .relative()
            .when(self.preferences.glass, |d| {
                d.child(material::rim(1000., ink, false))
            })
            .when(!self.preferences.glass, |d| d.bg(rgba((ink << 8) | 15)))
            .p(px(2.));
        for (m, s) in [(1, "1"), (2, "2"), (3, "All")] {
            let items = deck.lines.clone();
            let name = if m == 1 {
                "one"
            } else if m == 2 {
                "two"
            } else {
                "all"
            };
            toggle = toggle.child(
                div()
                    .id(name)
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .rounded_full()
                    .w(px(if m == 3 { 46. } else { 40. }))
                    .h(px(40.))
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .relative()
                    .when(mode == m && self.preferences.glass, |d| {
                        d.child(material::rim(1000., ink, true))
                    })
                    .when(mode == m && !self.preferences.glass, |d| {
                        d.bg(rgb(PERIWINKLE)).text_color(rgb(NAVY))
                    })
                    .child(s)
                    .on_click(cx.listener(move |ui, _, _, cx| {
                        if m == 3 && page == Shelf::Live {
                            if let Some(topic) = ui
                                .guide
                                .directory
                                .topics
                                .iter()
                                .find(|t| key(&t.name) == id)
                            {
                                ui.open_guide(Some(topic.name.clone()));
                                ui.changed(cx);
                            }
                        } else {
                            ui.edit_shelf(items.iter().map(|l| l.0).collect(), id, id, Some(m), cx);
                        }
                    })),
            );
        }
        if active {
            let entity = cx.weak_entity();
            let positions = deck.lines.clone();
            row = row.child(
                gpui::canvas(
                    |_, _, _| (),
                    move |_, _, _, cx| {
                        cx.defer(move |cx| {
                            let _ = entity.update(cx, |ui, cx| {
                                let Some(drag) = ui.shelves.drag.as_mut().filter(|d| d.from == id)
                                else {
                                    return;
                                };
                                let area = scroll.bounds();
                                let now = motion::now();
                                let delta = (now - drag.time).clamp(0., 32.) as f32;
                                drag.time = now;
                                let speed = ((f32::from(drag.y - area.bottom()) + 116.) / 85.)
                                    .max(0.)
                                    - ((f32::from(area.top() - drag.y) + 100.) / 85.).max(0.);
                                if speed == 0. {
                                    return;
                                }
                                let mut offset = scroll.offset();
                                offset.y = (offset.y - px(delta * speed.clamp(-1., 1.) * 0.72))
                                    .max(-scroll.max_offset().y)
                                    .min(px(0.));
                                if offset != scroll.offset() {
                                    scroll.set_offset(offset);
                                    drag.to = destination(&positions, drag.y);
                                    cx.notify();
                                }
                            });
                        });
                    },
                )
                .absolute()
                .inset_0(),
            );
        }
        div()
            .flex_none()
            .w_full()
            .min_w_0()
            .relative()
            .child(row.child(toggle))
    }
}

fn destination(lines: &[(Key, Cell<Pixels>)], y: Pixels) -> Key {
    lines
        .iter()
        .min_by(|a, b| (a.1.get() - y).abs().cmp(&(b.1.get() - y).abs()))
        .unwrap()
        .0
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn remote_reordering_previews_then_drops_or_cancels() {
        let mut layout = Layout::default();
        let page = key(Shelf::Movies.title());
        let names = ["Drama", "Comedy", "Family"];
        let row = key(names[0]);
        let begin = || Move {
            page,
            row,
            order: names.map(key).to_vec(),
        };
        let mut preview = begin();
        for down in [false, true, true, true, false] {
            preview.step(down);
        }
        layout.moving = Some(preview);
        let mut items = names;
        layout.sort(Shelf::Movies, &mut items, |s| s);
        assert_eq!(items, ["Comedy", "Drama", "Family"]);
        assert!(layout.values().is_empty());
        layout.reset();
        let mut restored = names;
        layout.sort(Shelf::Movies, &mut restored, |s| s);
        assert_eq!(restored, names);
        let mut movement = begin();
        movement.step(true);
        layout.change(page, movement.order, row, row, None);
        let saved = Layout::from_values(layout.values());
        saved.sort(Shelf::Movies, &mut restored, |s| s);
        assert_eq!(restored, items);
    }

    #[test]
    fn moves_and_sizes_are_stable_and_isolated() {
        let mut l = Layout::default();
        let mut names = vec!["Drama", "Comedy", "Private shelf"];
        let page = key(Shelf::Movies.title());
        l.change(
            page,
            names.iter().map(|s| key(s)).collect(),
            key("Private shelf"),
            key("Drama"),
            Some(2),
        );
        assert!(!l.values().join("").contains("Private"));
        let l = Layout::from_values(l.values());
        l.sort(Shelf::Movies, &mut names, |s| s);
        assert_eq!(names, ["Private shelf", "Drama", "Comedy"]);
        assert_eq!(l.mode(Shelf::Movies, names[0]), 2);
        assert_eq!(l.mode(Shelf::Series, names[0]), 1);
        let mut next = vec!["Added", "Drama", "Private shelf"];
        l.sort(Shelf::Movies, &mut next, |s| s);
        assert_eq!(next, ["Private shelf", "Drama", "Added"]);
    }
}
