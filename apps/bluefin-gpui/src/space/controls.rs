//! Per-room fixture selections and controls for the virtual TV.
use super::*;
use geometry::fixtures::{Bulb, COUNTS, names};

#[derive(Default, Clone)]
pub(super) struct Groups([Vec<(String, u32)>; 6]);
const GROUP_KEY: &str = "bluefin.gpui.light-groups.v1";
const DIM_KEY: &str = "bluefin.gpui.auto-dim.v1";

// A presentation (or a new episode) may create another Scene. Save only
// deliberate local changes, never a transient fade or a party command.
pub(super) fn auto_dim() -> bool {
    host::store().ok().and_then(|s| s.get_item(DIM_KEY).ok().flatten()).as_deref() != Some("off")
}

fn fixture_key(room: usize) -> String {
    format!("bluefin.gpui.fixtures.v1.{room}")
}

type FixtureRow = [(Option<u32>, u16, u8); 30];

pub(super) fn fixtures() -> [geometry::fixtures::Settings; 6] {
    let Ok(store) = host::store() else { return Default::default() };
    std::array::from_fn(|i| {
        store.get_item(&fixture_key(i)).ok().flatten()
            .filter(|raw| raw.len() <= 4096)
            .and_then(|s| serde_json::from_str::<FixtureRow>(&s).ok())
            .map(|row| row.map(|(color, kelvin, dimmed)| Bulb { color, kelvin, dimmed }))
            .filter(|row| row.iter().all(|b| {
                b.dimmed <= 100 && (b.kelvin == 0 || (1800..=9000).contains(&b.kelvin))
                    && b.color.is_none_or(|rgb| rgb <= 0xffffff && b.kelvin == 0)
            }))
            .unwrap_or_default()
    })
}

impl Groups {
    pub(super) fn load() -> Self {
        host::store()
            .ok()
            .and_then(|s| s.get_item(GROUP_KEY).ok().flatten())
            .and_then(|s| serde_json::from_str(&s).ok().map(Groups))
            .unwrap_or_default()
    }
}
impl Scene {
    pub(super) fn save_auto_dim(&self) {
        if self.party.borrow().is_none() && let Ok(s) = host::store() {
            let _ = s.set_item(DIM_KEY, if self.auto_dim.get() { "on" } else { "off" });
        }
    }

    fn lamp_mask(&self) -> u32 {
        let n = COUNTS[self.room_id()];
        match self.selected_bulb.get() {
            0 => (1 << n) - 1,
            i if i <= n => 1 << (i - 1),
            i => self.groups.borrow().0[self.room_id()]
                .get(i - n - 1)
                .map_or(0, |g| g.1),
        }
    }
    fn member(&self, id: &str) -> Option<web_sys::HtmlInputElement> {
        self.root.query_selector(id).ok()??.dyn_into().ok()
    }
    fn group_editor(&self, edit: bool) -> Option<()> {
        let room = self.room_id();
        let groups = self.groups.borrow();
        let entry = self
            .selected_bulb
            .get()
            .checked_sub(COUNTS[room] + 1)
            .and_then(|i| groups.0[room].get(i))
            .filter(|_| edit);
        self.member("#bulb-title")?
            .set_value(entry.map_or("", |g| &g.0));
        let list = self.root.query_selector("#bulb-members").ok()??;
        list.set_inner_html(&names(room).iter().enumerate().map(|(i,name)|format!(r#"<label data-key="bulb-member"><input data-key="bulb-member" type="checkbox" id="member-{i}">{name}</label>"#)).collect::<String>());
        for i in 0..COUNTS[room] {
            self.member(&format!("#member-{i}"))?
                .set_checked(entry.is_some_and(|g| g.1 & (1 << i) != 0));
        }
        flag(&self.button("bulb-delete")?, "hidden", entry.is_none());
        let editor = self.root.query_selector("#bulb-editor").ok()??;
        flag(&editor, "hidden", false);
        flag(&editor, "data-existing", entry.is_some());
        self.root
            .query_selector("#bulb-error")
            .ok()??
            .set_text_content(None);
        self.member("#bulb-title")?.focus().ok()
    }
    fn commit_group(&self, key: &str) -> Option<()> {
        let editor = self.root.query_selector("#bulb-editor").ok()??;
        let room = self.room_id();
        let n = COUNTS[room];
        if key != "bulb-cancel" {
            let error = self.root.query_selector("#bulb-error").ok()??;
            let mut updated = self.groups.borrow().clone();
            let groups = &mut updated.0[room];
            let edit = editor.has_attribute("data-existing");
            let i = if edit {
                self.selected_bulb.get().checked_sub(n + 1)?
            } else {
                groups.len()
            };
            let choice = if key == "bulb-delete" {
                if !edit || i >= groups.len() {
                    return None;
                }
                groups.remove(i);
                0
            } else {
                let name = self.member("#bulb-title")?.value().trim().to_owned();
                let mut mask = 0;
                for j in 0..n {
                    if self.member(&format!("#member-{j}"))?.checked() {
                        mask |= 1 << j;
                    }
                }
                if name.is_empty() || mask == 0 {
                    error.set_text_content(Some("Name the group and select at least one light."));
                    return None;
                }
                if groups
                    .iter()
                    .enumerate()
                    .any(|(j, g)| j != i && g.0.eq_ignore_ascii_case(&name))
                    || names(room)
                        .iter()
                        .chain(["All lights", "Add group…"].iter())
                        .any(|l| l.eq_ignore_ascii_case(&name))
                {
                    error.set_text_content(Some("Choose a unique name."));
                    return None;
                }
                if edit {
                    *groups.get_mut(i)? = (name, mask)
                } else {
                    groups.push((name, mask));
                }
                n + 1 + i
            };
            if !host::store().is_ok_and(|s| {
                s.set_item(GROUP_KEY, &serde_json::to_string(&updated.0).unwrap())
                    .is_ok()
            }) {
                error.set_text_content(Some("Couldn’t save this group on this device."));
                return None;
            }
            *self.groups.borrow_mut() = updated;
            self.selected_bulb.set(choice);
            self.root
                .query_selector("#bf-fixtures")
                .ok()??
                .remove_attribute("data-set")
                .ok()?;
        }
        flag(&editor, "hidden", true);
        self.sync_bulbs();
        Some(())
    }

    pub(super) fn sync_bulbs(&self) {
        let Some(select) = self
            .root
            .query_selector("#bf-fixtures")
            .ok()
            .flatten()
            .and_then(|s| s.dyn_into::<web_sys::HtmlSelectElement>().ok())
        else {
            return;
        };
        let room = self.room_id();
        let list = names(room);
        let tag = room.to_string();
        if select.get_attribute("data-set").as_deref() != Some(&tag) {
            if select.has_attribute("data-set") {
                self.selected_bulb.set(0);
            }
            if let Ok(Some(editor)) = self.root.query_selector("#bulb-editor") {
                flag(&editor, "hidden", true);
            }
            select.set_text_content(None);
            let add = |text: &str| {
                if let Ok(option) = self.root.owner_document().unwrap().create_element("option") {
                    option.set_text_content(Some(text));
                    let _ = select.append_child(&option);
                }
            };
            add("All lights");
            for name in list {
                add(name);
            }
            for (name, _) in &self.groups.borrow().0[room] {
                add(name);
            }
            add("Add group…");
            let _ = select.set_attribute("data-set", &tag);
        }
        let i = self.selected_bulb.get();
        select.set_selected_index(i as i32);
        if let Some(b) = self.button("bulb-edit") {
            flag(&b, "hidden", i <= list.len());
        }
        let mask = self.lamp_mask();
        let bulbs = self.bulbs.borrow();
        let mut lamps = bulbs[room]
            .iter()
            .enumerate()
            .filter(|(j, _)| mask & (1 << j) != 0)
            .map(|(_, b)| *b);
        let Some(bulb) = lamps.next() else {
            return;
        };
        let mixed = lamps.any(|b| b.dimmed != bulb.dimmed);
        let level = 100 - bulb.dimmed;
        let white = if bulb.kelvin == 0 { 2700 } else { bulb.kelvin };
        let rgb = bulb.rgb(self.lamp.get()).map(|v| (255. * v).round() as u8);
        for (name, val, label) in [
            (
                "bulb-level",
                level.to_string(),
                if mixed {
                    "Mixed".into()
                } else {
                    format!("{level}%")
                },
            ),
            (
                "bulb-kelvin",
                white.to_string(),
                if bulb.kelvin > 0 {
                    format!("{white} K")
                } else if bulb.color.is_some() {
                    "Color".into()
                } else {
                    "Room".into()
                },
            ),
            (
                "bulb-rgb",
                format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2]),
                String::new(),
            ),
        ] {
            if let Some(e) = self
                .root
                .query_selector(&format!("#{name}"))
                .ok()
                .flatten()
                .and_then(|e| e.dyn_into::<web_sys::HtmlInputElement>().ok())
            {
                if e.value() != val {
                    e.set_value(&val);
                }
                if let Some(readout) = e.next_element_sibling().filter(|e| e.tag_name() == "SPAN") {
                    readout.set_text_content(Some(&label));
                }
            }
        }
    }

    pub(super) fn fixture_event(&self, event: &web_sys::Event, key: &str, kind: &str) {
        event.stop_propagation();
        self.activity.set(motion::now());
        // This event returns before the normal toolbar invalidation. Opening,
        // closing or validating the editor changes the bounds of its glass.
        if matches!(
            (key, kind),
            ("bulb-select", "change")
                | (
                    "bulb-edit" | "bulb-save" | "bulb-cancel" | "bulb-delete",
                    "click"
                )
        ) {
            self.controls_changed.set(true);
            self.wake();
        }
        let Some(target) = event.target() else { return };
        let room = self.room_id();
        if key == "bulb-select" {
            if kind == "change"
                && let Some(select) = target.dyn_ref::<web_sys::HtmlSelectElement>()
            {
                let i = select.selected_index() as usize;
                if i == 1 + COUNTS[room] + self.groups.borrow().0[room].len() {
                    select.set_selected_index(self.selected_bulb.get() as i32);
                    self.group_editor(false);
                } else {
                    self.selected_bulb.set(i);
                    self.sync_bulbs();
                }
            }
            return;
        }
        match (key, kind) {
            ("bulb-edit", "click") => {
                self.group_editor(true);
                return;
            }
            ("bulb-save" | "bulb-cancel" | "bulb-delete", "click") => {
                self.commit_group(key);
                return;
            }
            ("bulb-reset", "click") => (),
            ("bulb-level" | "bulb-kelvin" | "bulb-rgb", "input" | "change") => (),
            _ => return,
        }
        let mask = self.lamp_mask();
        let input = target.dyn_ref::<web_sys::HtmlInputElement>();
        let mut bulbs = self.bulbs.borrow_mut();
        self.auto_dim.set(false);
        for (i, b) in bulbs[room][..COUNTS[room]].iter_mut().enumerate() {
            if mask & (1 << i) == 0 {
                // A playback fade is not a manual change to the other fixtures.
                continue;
            }
            if key == "bulb-reset" {
                *b = Bulb::default();
            } else if let Some(val) = input {
                match key {
                    "bulb-level" => b.dimmed = 100 - val.value_as_number().clamp(0., 100.) as u8,
                    "bulb-kelvin" => {
                        b.kelvin = val.value_as_number().clamp(1800., 9000.) as u16;
                        b.color = None;
                    }
                    "bulb-rgb" => {
                        b.color = u32::from_str_radix(val.value().trim_start_matches('#'), 16).ok();
                        b.kelvin = 0;
                    }
                    _ => (),
                }
            }
        }
        if kind != "input" && self.party.borrow().is_none() {
            self.save_auto_dim();
            let row: FixtureRow = bulbs[room].map(|b| (b.color, b.kelvin, b.dimmed));
            if let Ok(s) = host::store()
                && let Ok(row) = serde_json::to_string(&row)
            {
                let _ = s.set_item(&fixture_key(room), &row);
            }
        }
        drop(bulbs);
        if self.lamp.get()[3] == 0. {
            let _ = self.tx.unbounded_send(Command::Light(room::Light::Power));
        }
        self.sync_bulbs();
        self.sync();
        self.wake();
    }
}

/// The current GPUI page and the decoder share one physical screen. Neither
/// the room canvas nor a second Bluefin window is a valid picture source.
#[derive(Default)]
pub(super) struct Remote {
    pub(super) browse: Cell<bool>,
    pub(super) off: Cell<bool>,
    resume: Cell<bool>,
    collapse: Cell<f32>,
    switched: Cell<Option<(f64, f32)>>,
    keys: RefCell<std::collections::VecDeque<&'static str>>,
    panel: RefCell<Option<HtmlCanvasElement>>,
    changed: Cell<bool>,
}

impl Remote {
    pub(super) fn advance(&self, now: f64, reduced: bool) -> bool {
        let Some((start, from)) = self.switched.get() else {
            return false;
        };
        let target = f32::from(self.off.get());
        let delta = ((now - start) / 360.).max(0.) as f32;
        let next = if reduced || delta >= (target - from).abs() {
            self.switched.set(None);
            target
        } else {
            from + (target - from).signum() * delta
        };
        self.collapse.set(next);
        true
    }
    pub(super) fn take_panel(&self) -> Option<HtmlCanvasElement> {
        if !self.browse.get() || !self.changed.replace(false) {
            return None;
        }
        self.panel.borrow().clone()
    }
}

impl Scene {
    pub(super) fn shutdown(&self) -> f32 {
        self.remote.collapse.get()
    }
    pub(super) fn sync_remote(&self) {
        let on = !self.remote.off.get();
        if let Some(b) = self.button("tv-power") {
            let _ = b.set_attribute("aria-pressed", if on { "true" } else { "false" });
            let _ = b.set_attribute("aria-label", if on { "Turn TV off" } else { "Turn TV on" });
        }
        if let Some(b) = self.button("tv-home") {
            let _ = b.set_attribute(
                "aria-pressed",
                if self.remote.browse.get() {
                    "true"
                } else {
                    "false"
                },
            );
        }
        flag(&self.root, "data-tv-off", !on);
        flag(&self.root, "data-tv-home", self.remote.browse.get());
    }
    fn suspend_movie(&self) {
        if !self.video.paused() && !self.follower() {
            self.remote.resume.set(true);
            let _ = self.video.pause();
        }
    }
    fn resume_movie(&self) {
        if !self.follower() && self.remote.resume.replace(false) && self.video.paused() {
            let _ = self.video.play();
        }
    }
    fn display_library(&self, active: bool) {
        if active == self.remote.browse.replace(active) {
            return;
        }
        if active {
            self.remote.keys.borrow_mut().push_back("home");
            self.suspend_movie()
        } else {
            self.remote.panel.borrow_mut().take();
            self.remote.keys.borrow_mut().clear();
            if !self.remote.off.get() {
                self.resume_movie();
            }
        }
        if let Some(renderer) = self.renderer.borrow_mut().as_mut() {
            renderer.refresh_picture()
        }
        let _ = self.tx.unbounded_send(Command::Remote);
    }
    pub(super) fn remote_key(&self, key: &str) {
        let r = &self.remote;
        if key == "tv-power" {
            r.off.set(!r.off.get());
            r.switched.set(Some((motion::now(), r.collapse.get())));
            if r.off.get() {
                self.suspend_movie()
            } else if !r.browse.get() && start_on_home() {
                self.display_library(true)
            } else if !r.browse.get() {
                self.resume_movie()
            }
        } else if r.off.get() {
            return;
        } else if key == "tv-home" {
            self.display_library(!r.browse.get());
        } else if key == "tv-play" {
            if r.browse.get() {
                self.display_library(false)
            } else if !self.follower() {
                host::presentation::toggle(&self.video);
            }
        } else if key == "tv-back" && !r.browse.get() {
            self.tray("playback");
        } else {
            let action = match key {
                "tv-up" => "up",
                "tv-down" => "down",
                "tv-left" => "left",
                "tv-right" => "right",
                "tv-select" => "enter",
                "tv-back" => "escape",
                _ => return,
            };
            if !r.browse.get() {
                self.display_library(true)
            }
            r.keys.borrow_mut().push_back(action);
            let _ = self.tx.unbounded_send(Command::Remote);
        }
        self.sync_remote();
        self.wake();
    }
}

// The room is an overlay. Lay out the existing library within a rectangle
// matching the glass, then copy that rectangle only after a GPUI paint.
thread_local! {
    static PANEL: Cell<Option<gpui::Size<gpui::Pixels>>> = const { Cell::new(None) };
}
pub(crate) const START_HOME: &str = "bluefin.gpui.tv-home";
pub(crate) fn start_on_home() -> bool {
    host::store().is_ok_and(|s| s.get_item(START_HOME).ok().flatten().as_deref() == Some("on"))
}
pub(crate) fn panel_size() -> Option<gpui::Size<gpui::Pixels>> {
    PANEL.get()
}

impl Bluefin {
    fn on_panel(&self) -> Option<Rc<Scene>> {
        self.room
            .gallery
            .as_ref()
            .filter(|g| g.scene.remote.browse.get())
            .map(|g| g.scene.clone())
    }
    pub(crate) fn browsing_tv(&self) -> bool {
        self.on_panel().is_some()
    }
    pub(crate) fn tv_page(&mut self, w: &mut Window, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let s = self.on_panel()?;
        let view = s.last_view.take()?;
        let plane = view.1;
        s.last_view.set(Some(view));
        let aspect = if s.tube() {
            4. / 3.
        } else {
            plane[3] / plane[4]
        };
        let viewport = w.viewport_size();
        let width = f32::from(viewport.width).min(f32::from(viewport.height) * aspect);
        let height = width / aspect;
        if !width.is_finite() || width <= 1. || height <= 1. {
            return None;
        }
        let size = gpui::size(px(width), px(height));
        PANEL.set(Some(size));
        let keys = std::mem::take(&mut *s.remote.keys.borrow_mut());
        for key in keys {
            if key == "home" {
                self.browse(Shelf::Home);
                self.in_menu = true;
                self.menu_slot = None;
                continue;
            }
            if key == "escape"
                && self.detail.is_none()
                && self.parent.is_none()
                && !self.searching
                && !self.all_titles
                && !self.in_menu
                && self.shelf == Shelf::Home
            {
                s.display_library(false);
                break;
            }
            if let Ok(keystroke) = gpui::Keystroke::parse(key) {
                self.key(
                    &KeyDownEvent {
                        keystroke,
                        is_held: false,
                        prefer_character_input: false,
                    },
                    w,
                    cx,
                );
            }
            if !self.browsing_tv() {
                break;
            }
        }
        if !self.browsing_tv() {
            PANEL.set(None);
            return None;
        }
        let page = self
            .scene(w, cx, Layer::Resting)
            .w(size.width)
            .h(size.height);
        PANEL.set(None);
        let fraction = [
            width / f32::from(viewport.width),
            height / f32::from(viewport.height),
        ];
        let weak = Rc::downgrade(&s);
        wasm_bindgen_futures::spawn_local(async move {
            if let Some(scene) = weak.upgrade()
                && scene.remote.browse.get()
            {
                scene.capture_panel(fraction);
            }
        });
        Some(page)
    }
}
impl Scene {
    fn capture_panel(&self, fraction: [f32; 2]) -> Option<()> {
        let doc = self.root.owner_document()?;
        let source = doc
            .query_selector("canvas:not(#bf-room canvas)")
            .ok()??
            .dyn_into::<HtmlCanvasElement>()
            .ok()?;
        let width = (source.width() as f32 * fraction[0]).round() as u32;
        let height = (source.height() as f32 * fraction[1]).round() as u32;
        if width < 2 || height < 2 {
            return None;
        }
        let mut slot = self.remote.panel.borrow_mut();
        if slot.is_none() {
            *slot = Some(doc.create_element("canvas").ok()?.dyn_into().ok()?);
        }
        let panel = slot.as_ref()?;
        if panel.width() != width {
            panel.set_width(width);
        }
        if panel.height() != height {
            panel.set_height(height);
        }
        let ctx = panel
            .get_context("2d")
            .ok()??
            .dyn_into::<web_sys::CanvasRenderingContext2d>()
            .ok()?;
        ctx.draw_image_with_html_canvas_element(&source, 0., 0.)
            .ok()?;
        self.remote.changed.set(true);
        self.wake();
        Some(())
    }
}
