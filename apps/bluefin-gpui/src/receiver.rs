//! Original receiver faces, drawn once at high density. All dials, labels
//! and hit targets use the same uniformly scaled coordinates as the cabinet.
use super::*;
use gpui::{DispatchPhase, MouseButton, Pixels, Point, TouchPhase};
use std::fmt::Write;

pub(super) mod instruments;
use instruments::Movement;

// Printed scales and glass are static. Only the two moving needles and
// their shadows need fresh geometry on each animation frame.
fn meter_plate() -> Arc<gpui::Image> {
    static PLATE: std::sync::OnceLock<Arc<gpui::Image>> = std::sync::OnceLock::new();
    PLATE.get_or_init(|| {
        let mut svg = String::from(r##"<svg xmlns="http://www.w3.org/2000/svg" width="1200" height="400" viewBox="0 0 300 100">
        <defs>
        <radialGradient id="lamp" cx=".5" cy=".28" r=".76">
        <stop stop-color="#fff5c3" stop-opacity=".56"/><stop offset=".57" stop-color="#ffefba" stop-opacity=".18"/>
        <stop offset=".87" stop-color="#45240d" stop-opacity=".29"/><stop offset="1" stop-color="#150a03" stop-opacity=".72"/></radialGradient>
        <linearGradient id="edge" x2="0" y2="1">
        <stop stop-color="#311906" stop-opacity=".66"/><stop offset=".08" stop-color="#fffadc" stop-opacity=".45"/>
        <stop offset=".27" stop-color="#ffedba" stop-opacity="0"/><stop offset=".8" stop-color="#7a4104" stop-opacity="0"/>
        <stop offset="1" stop-color="#2f0a01" stop-opacity=".66"/></linearGradient>
        </defs>"##);
        for x in [0,150] {
            write!(svg,r##"<g transform="translate({x} 0)">
            <rect width="150" height="100" fill="url(#lamp)"/><rect width="150" height="100" fill="url(#edge)"/>
            <path d="M27 40 Q68 7 101 28" stroke="#322117" stroke-width="1.8" fill="none"/>
            <path d="M101 28 Q113 32 123 40" stroke="#b32b0a" stroke-width="4.2" fill="none"/>
            <path d="M63 54l5 12 5-12m4 0v8q0 8 10 0v-8" stroke="#493219" stroke-width="2.4" fill="none"/>
            <path d="M5 8h138L5 35Z" fill="#ffffff" opacity=".095"/>"##).unwrap();
            for n in 0..=32 {
                let angle = (n as f32 - 16.)*2.46;
                let length = if n%4 == 0 {14} else {7};
                let ink = if n < 23 { "#291710" } else { "#ba2611" };
                write!(svg,r##"<path d="M75 14v{length}" transform="rotate({angle} 75 98)" stroke="{ink}" stroke-width="1.6"/>"##).unwrap();
            }
            svg.push_str("</g>");
        }
        svg.push_str("</svg>");
        Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Svg,svg.into_bytes()))
    }).clone()
}

fn meters(light: gpui::Rgba, levels: [f32; 2]) -> impl IntoElement {
    gpui::canvas(
        |_, _, _| (),
        move |b, _, w, _| {
            let height = b.size.height;
            let width = b.size.width;
            for (i, level) in levels.into_iter().enumerate() {
                let x = b.left() + width * (0.25 + 0.50 * i as f32);
                let y = b.top() + height * 0.98;
                let at = |angle: f32, length: f32| {
                    gpui::point(
                        x + width * (length / 3. * angle.sin()),
                        y - height * (length * angle.cos()),
                    )
                };
                let angle = (level - 0.5) * 1.38;
                let tip = at(angle, 0.895);
                for (offset, ink) in [(1.7, 0x3a1b1355), (0., 0x741107ff)] {
                    let mut path = gpui::PathBuilder::fill();
                    path.move_to(gpui::point(x + px(offset - 1.4), y));
                    path.line_to(gpui::point(x + px(offset + 1.4), y));
                    path.line_to(gpui::point(tip.x + px(offset + 0.4), tip.y + px(offset)));
                    path.line_to(gpui::point(tip.x + px(offset - 0.4), tip.y + px(offset)));
                    path.close();
                    if let Ok(path) = path.build() {
                        w.paint_path(path, rgba(ink));
                    }
                }
                let pivot = Bounds::new(
                    gpui::point(x - height * 0.10, y - height * 0.10),
                    size(height * 0.20, height * 0.11),
                );
                w.paint_quad(
                    gpui::fill(pivot, rgb(0x261d18)).corner_radii(gpui::Corners::all(px(3.))),
                );
            }
            w.paint_quad(gpui::fill(
                Bounds::new(b.origin, size(width, height * 0.045)),
                light,
            ));
        },
    )
    .absolute()
    .inset_0()
}

#[derive(Clone, Copy)]
struct Face {
    size: (f32, f32),
    grille: (i32, i32, i32, i32),
    dial: (i32, i32, i32),
    knobs: [(f32, f32); 2],
    radius: f32,
    model: &'static str,
}
const FACES: [Face; 4] = [
    Face {
        size: (340., 436.),
        grille: (26, 97, 288, 171),
        dial: (26, 282, 288),
        knobs: [(70., 375.), (270., 375.)],
        radius: 33.,
        model: "Pocket  •  1964",
    },
    Face {
        size: (526., 326.),
        grille: (30, 30, 466, 141),
        dial: (32, 182, 462),
        knobs: [(85., 266.), (441., 266.)],
        radius: 34.,
        model: "Tabletop  •  1948",
    },
    Face {
        size: (704., 232.),
        grille: (33, 26, 196, 180),
        dial: (253, 32, 420),
        knobs: [(322., 148.), (603., 148.)],
        radius: 45.,
        model: "Stereo  •  1982",
    },
    Face {
        size: (760., 250.),
        grille: (183, 82, 394, 146),
        dial: (30, 23, 700),
        knobs: [(101., 148.), (659., 148.)],
        radius: 53.,
        model: "Hi-Fi  •  1978",
    },
];

// The two ray-traced receivers share the physical control locations of
// their vector counterparts, so switching never moves a live touch target.
fn geometry(style: usize) -> usize {
    match style {
        4 => 0,
        5 => 3,
        _ => style,
    }
}
fn interior(style: usize) -> cabinets::Cabinet {
    use cabinets::Cabinet;
    match geometry(style) {
        0 => Cabinet::Den,
        1 => Cabinet::Parlor,
        _ => Cabinet::Loft,
    }
}
fn finish(style: usize) -> Option<cabinets::Cabinet> {
    match style {
        4 => Some(cabinets::Cabinet::Walnut),
        5 => Some(cabinets::Cabinet::Amplifier),
        _ => None,
    }
}
fn art(style: usize) -> Arc<gpui::Image> {
    use std::sync::OnceLock;
    static ART: [OnceLock<Arc<gpui::Image>>; FACES.len()] =
        [const { OnceLock::new() }; FACES.len()];
    ART[style].get_or_init(||{
        let face=FACES[style];
        let (w,h)=face.size;
        let (x,y,gw,gh)=face.grille;
        let (a,b,d)=face.dial;
        let (base,edge,slat)=[("#704331","#271913","#cf9b52"),("#a85f35","#441f14","#deac76"),("#9ea8b1","#434e5b","#475261"),("#3e4345","#101114","#c0ab84")][style];
        let mut svg=format!(r##"<svg xmlns="http://www.w3.org/2000/svg" width="{}" height="{}" viewBox="0 0 {w} {h}">
        <defs>
        <linearGradient id="case" x2=".15" y2="1"><stop stop-color="{base}"/><stop offset="1" stop-color="{edge}"/></linearGradient>
        <linearGradient id="metal" x2=".4" y2="1"><stop stop-color="#fffbe7"/><stop offset=".38" stop-color="#bcbab2"/><stop offset=".55" stop-color="#f6f2df"/><stop offset="1" stop-color="#878782"/></linearGradient>
        <linearGradient id="bezel" x2=".1" y2="1"><stop stop-color="#101921"/><stop offset=".48" stop-color="#120f0e"/><stop offset=".56" stop-color="#1a1411"/><stop offset="1" stop-color="#0f0c0a"/></linearGradient>
        <radialGradient id="knob" cx=".34" cy=".24" r=".77"><stop stop-color="#fff8d8"/><stop offset=".83" stop-color="#b7a68c"/><stop offset="1" stop-color="#635345"/></radialGradient>
        <linearGradient id="flute" x2="0" y2="1"><stop stop-color="#fff1ac"/><stop offset=".38" stop-color="{slat}"/><stop offset="1" stop-color="#2e1b11"/></linearGradient>
        <linearGradient id="chrome" x2=".78" y2=".61"><stop stop-color="#5b5041"/><stop offset=".16" stop-color="#f1dcc4"/><stop offset=".36" stop-color="#53412c"/><stop offset=".61" stop-color="#f7e5c5"/><stop offset="1" stop-color="#675641"/></linearGradient>
        </defs>"##,w*3.,h*3.);
        if style==0{
            svg.push_str(r##"<path d="M58 97V35Q58 14 79 14H261Q282 14 282 35V97" fill="none" stroke="#151c23" stroke-width="23"/><path d="M58 97V35Q58 14 79 14H261Q282 14 282 35V97" fill="none" stroke="url(#metal)" stroke-width="14"/><rect x="86" y="3" width="168" height="24" rx="9" fill="#4b3a2a"/>"##);
        }
        let start=if style==0 {68.}else{3.};
        let r=[24,36,9,7][style];
        write!(svg,r##"<rect x="3" y="{start}" width="{}" height="{}" rx="{r}" fill="url(#case)" stroke="{edge}" stroke-width="5"/><rect x="9" y="{}" width="{}" height="{}" rx="{}" fill="none" stroke="{slat}" stroke-width="2"/>"##,w-6.,h-start-4.,start+6.,w-18.,h-start-17.,r-5).unwrap();
        if style==3 {
            for y in (12..239).step_by(2) {
                write!(svg,r##"<path d="M11 {y}h738" stroke="#ffffff" opacity=".025"/>"##).unwrap();
            }
            for x in [18,742] {
                for y in [17,233] {
                    write!(svg,r##"<circle cx="{x}" cy="{y}" r="4.5" fill="url(#metal)" stroke="#0d0e0f"/><path d="M{} {}l4 4" stroke="#4a4641" stroke-width="1.3"/>"##,x-2,y-2).unwrap();
                }
            }
        }
        if style<=1 {
            for i in 0..(if style==0{50}else{36}) {
                let v=start as i32+10+i*7;
                write!(svg,r##"<path d="M14 {v}q45 -5 98 0t100 0t105 0" opacity=".18" stroke="#200e05" stroke-width="2" fill="none"/>"##).unwrap();
            }
        }
        write!(svg,r##"<rect x="{x}" y="{y}" width="{gw}" height="{gh}" rx="13" fill="#182327" stroke="url(#metal)" stroke-width="5"/>"##).unwrap();
        if style==1{
            for j in (x+7..x+gw-4).step_by(5){
                write!(svg,r##"<path d="M{j} {}v{}" stroke="#b08354" opacity=".67" stroke-width="2"/>"##,y+5,gh-10).unwrap();
            }
        }
        for i in (y+8..y+gh-4).step_by(if style==1{17}else{6}) {
            let thick=if style==1{10}else{3};
            write!(svg,r##"<rect x="{}" y="{i}" width="{}" height="{thick}" rx="1.4" fill="url(#flute)"/>"##,x+8,gw-16).unwrap();

        }
        write!(svg,r##"<rect x="{a}" y="{b}" width="{d}" height="43" rx="6" stroke="url(#metal)" stroke-width="3" fill="url(#bezel)"/>"##).unwrap();
        for n in 0..=60{
            let u=a+16+n*(d-32)/60;
            write!(svg,r##"<path d="M{u} {}v{}m0 3v3" stroke="#ffdc96" stroke-width="{}"/>"##,b+19,if n%6==0{11}else{5},if n%12==0{2}else{1}).unwrap();
        }
        for (x,y) in face.knobs{
            write!(svg,r##"<circle cx="{}" cy="{}" r="{}" fill="#120c08" opacity=".8"/>"##,x+1.,y+4.,face.radius+6.).unwrap();
            for (radius,fill) in [(face.radius+5.,"#152029"),(face.radius+2.,"url(#chrome)"),(face.radius-2.,"#514d42"),(face.radius-6.,"url(#knob)")] {
                write!(svg,r##"<circle cx="{x}" cy="{y}" r="{radius}" fill="{fill}"/>"##).unwrap();
            }
            for i in 0..80 {
                let a = i as f32 * std::f32::consts::TAU / 80.;
                let r = face.radius-5.;
                write!(svg,r##"<path d="M{} {}l{} {}" stroke="#f8e9c9" opacity=".68" stroke-width=".9"/>"##,x+r*a.cos(),y+r*a.sin(),2.8*a.cos(),2.8*a.sin()).unwrap();
            }
            for i in 0..41 {
                let angle=(i as f32*6.75-135.).to_radians();
                let rad=face.radius+8.;
                write!(svg,r##"<circle cx="{}" cy="{}" r="1.2" fill="#f7e8c9"/>"##,x+rad*angle.sin(),y-rad*angle.cos()).unwrap();
            }
        }
        svg.push_str("</svg>");
        Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Svg,svg.into_bytes()))
    }).clone()
}

// Use explicit station branding only. No remote tracking pixels from unreviewed
// directory domains, and no frequency inferred from a station's chart position.
pub(super) fn cover(tile: &Tile, width: f32, height: f32) -> gpui::Div {
    let style = tile.id.bytes().fold(0usize, |k, v| k + v as usize) % 3;
    let name = frequency(&tile.title, &tile.category).unwrap_or_else(|| tile.title.clone());
    div()
        .flex_none()
        .flex()
        .flex_col()
        .justify_between()
        .p_3()
        .w(px(width))
        .h(px(height))
        .bg(linear_gradient(
            160.,
            linear_color_stop(rgb([0x295256, 0x623c30, 0x465463][style]), 0.),
            linear_color_stop(rgb(NAVY), 1.),
        ))
        .text_color(rgb(material::PAPER))
        .child(div().font_weight(FontWeight::BOLD).truncate().child(name))
        .child(
            img(art(style))
                .w_full()
                .h(px((height - 56.).max(1.)))
                .object_fit(ObjectFit::Contain),
        )
}

pub(crate) fn frequency(title: &str, category: &str) -> Option<String> {
    tuning_value(title, category).map(|(n, band)| format!("{n} {band}"))
}
fn tuning_value(title: &str, category: &str) -> Option<(f32, &'static str)> {
    let am = category == "AM radio";
    let text = title.to_ascii_uppercase().replace(',', ".");
    let tokens: Vec<_> = text
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '.')
        .filter(|s| !s.is_empty())
        .collect();
    let band = if am { "AM" } else { "FM" };
    let unit = if am { "KHZ" } else { "MHZ" };
    for (i, token) in tokens.iter().enumerate() {
        let token = token.trim_matches('.');
        let next = tokens.get(i + 1).copied().unwrap_or("");
        let prev = i
            .checked_sub(1)
            .and_then(|i| tokens.get(i))
            .copied()
            .unwrap_or("");
        let raw = token
            .strip_prefix(band)
            .or_else(|| token.strip_suffix(band))
            .or_else(|| token.strip_suffix(unit))
            .or_else(|| (prev == band || next == band || next == unit).then_some(token));
        if let Some(n) = raw.and_then(|s| s.parse::<f32>().ok())
            && if am {
                (520.0..=1710.0).contains(&n)
            } else {
                (65.0..=108.0).contains(&n)
            }
        {
            return Some((n, band));
        }
    }
    None
}

#[derive(Clone, Copy)]
struct Needle {
    from: f32,
    target: f32,
    started: f64,
}
impl Needle {
    fn position(self, now: f64) -> f32 {
        self.from + (self.target - self.from) * motion::ease(((now - self.started) / 158.) as f32)
    }
}

#[derive(Default)]
pub(super) struct Tuner {
    movement: Movement,
    needle: Option<Needle>,
    face: Option<(usize, usize)>,
    #[cfg(target_family = "wasm")]
    base: usize,
    gesture: Option<Gesture>,
    volume: Option<f32>,
    audible: Option<f32>,
    device_volume: bool,
    bank: Vec<Tile>,
    transfer: Option<(usize, f64)>,
}
struct Gesture {
    id: Option<u64>,
    control: usize,
    start: Point<Pixels>,
    angle: f32,
    turn: f32,
    volume: f32,
    linear: bool,
    moved: bool,
}
impl Tuner {
    pub fn adjusting(&self) -> bool {
        self.gesture.as_ref().is_some_and(|g| g.control < 2)
    }
    fn position(&self, id: &str) -> usize {
        let index = self.bank.iter().position(|t| t.id == id).unwrap_or(0);
        let steps = self
            .gesture
            .as_ref()
            .filter(|g| g.control == 1)
            .map_or(0, |g| (g.turn / 0.52).round() as i32);
        (index as i32 + steps).rem_euclid(self.bank.len().max(1) as i32) as usize
    }
}
fn fit(w: f32, h: f32, style: usize) -> (f32, f32) {
    let (width, height) = FACES[geometry(style)].size;
    let scale = (w / width).min(h / height).min(2.);
    (width * scale, height * scale)
}
fn best(w: f32, h: f32) -> usize {
    if w > h * 1.95 {
        return 3;
    }
    (0..FACES.len())
        .max_by_key(|&s| {
            let (x, y) = fit(w, h, s);
            (x * y) as u32
        })
        .unwrap()
}
impl Bluefin {
    #[cfg(target_family = "wasm")]
    pub(super) fn receiver_dials(&self) -> [f32; 2] {
        let position = self.playing.as_ref().map_or(0.5, |tile| {
            let preset = self.tuner.position(&tile.id) as f32
                / self.tuner.bank.len().saturating_sub(1).max(1) as f32;
            match tuning_value(&tile.title, &tile.category) {
                Some((n, "FM")) if n >= 88. => (n - 88.) / 20.,
                Some((n, "AM")) => {
                    let points = [530., 600., 700., 850., 1000., 1200., 1400., 1700.];
                    let i = points.partition_point(|&p| p < n).clamp(1, 7);
                    (165.
                        + 117. * (i - 1) as f32
                        + 117. * ((n - points[i - 1]) / (points[i] - points[i - 1])).clamp(0., 1.)
                        - 36.)
                        / 1080.
                }
                _ => preset,
            }
        });
        [position.clamp(0., 1.), self.tuner.volume.unwrap_or(1.)]
    }
    #[cfg(target_family = "wasm")]
    pub(super) fn step_station(&mut self, step: isize, cx: &mut Context<Self>) {
        let Some(tile) = self.playing.as_ref().filter(|t| t.shelf == Shelf::Radio) else {
            return;
        };
        let mut bank = self.tuner.bank.clone();
        if !bank.iter().any(|t| t.id == tile.id) {
            bank = self.radio_presets(&tile.category);
        }
        let Some(i) = bank.iter().position(|t| t.id == tile.id) else {
            return;
        };
        let next = (i as isize + step).rem_euclid(bank.len() as isize) as usize;
        self.tune(bank[next].clone(), cx);
    }
    #[cfg(target_family = "wasm")]
    pub(super) fn room_volume(&mut self, delta: f32) {
        self.radio_volume(self.tuner.volume.unwrap_or(1.) + delta);
    }
    #[cfg(target_family = "wasm")]
    pub(super) fn set_room_radio(&mut self, style: usize) {
        if self.music.expanded() {
            self.music.receiver = [4, 5, 0, 1, 2, 3]
                .iter()
                .position(|&s| s == style)
                .unwrap_or_default()
                + 1;
        } else {
            self.tuner.face = Some((self.tuner.base, style));
        }
    }
    pub(crate) fn radio_volume(&mut self, amount: f32) {
        let Some(instance::Player::Public(player)) = &self.player else {
            return;
        };
        let amount = amount.clamp(0., 1.);
        #[cfg(target_family = "wasm")]
        {
            let media = &player.0;
            let mixed = player.3.as_ref().is_some_and(|audio| {
                audio.resume();
                audio.mixer(media, amount)
            });
            if !mixed {
                media.set_volume(amount as f64);
            }
            self.tuner.device_volume =
                !mixed && amount > 0. && (media.volume() - f64::from(amount)).abs() > 0.001;
            // Native mute remains available on devices where volume is
            // read-only and the station doesn't permit a Web Audio graph.
            if media.muted() != (amount == 0.) {
                media.set_muted(amount == 0.);
            }
        }
        #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
        player.0.send(bluefin_universal::service::Command::Volume(
            f64::from(amount) * 100.,
        ));
        if amount > 0. {
            self.tuner.audible = Some(amount);
        }
        self.tuner.volume = Some(amount);
    }

    pub(super) fn restore_radio_volume(&mut self) {
        if let Some(level) = self.tuner.volume {
            self.radio_volume(level);
        }
    }

    fn detune(&self) {
        #[cfg(target_family = "wasm")]
        if let Some(instance::Player::Public(p)) = &self.player
            && self.room.hiss
            && !p.0.muted()
            && let Some(audio) = &p.3
        {
            let am = self
                .playing
                .as_ref()
                .is_some_and(|t| t.category == "AM radio");
            let north_america = self
                .playing
                .as_ref()
                .and_then(|t| t.subtitle.split_whitespace().next())
                .is_some_and(|cc| matches!(cc, "US" | "CA" | "MX"));
            let _ = audio.static_burst(self.tuner.volume.unwrap_or(1.), am, north_america);
        }
    }

    fn tune(&mut self, tile: Tile, cx: &mut Context<Self>) {
        if tile.shelf != Shelf::Radio || self.playing.as_ref().is_some_and(|t| t.id == tile.id) {
            return;
        }
        self.activate(tile, cx);
        self.detune();
        self.changed(cx);
    }
    fn set_radio_face(
        &mut self,
        base: usize,
        style: usize,
        direction: isize,
        cx: &mut Context<Self>,
    ) {
        self.tuner.face = Some((
            base,
            (style as isize + direction).rem_euclid((FACES.len() + 2) as isize) as usize,
        ));
        self.tuner.transfer = (!motion::reduced(cx)).then(|| (style, motion::now()));
        cx.notify();
    }
    fn receiver_input(
        &mut self,
        id: Option<u64>,
        phase: TouchPhase,
        p: Point<Pixels>,
        bounds: Bounds<Pixels>,
        base: usize,
        style: usize,
        cx: &mut Context<Self>,
    ) -> bool {
        let album = self.music.expanded();
        let face = FACES[geometry(style)];
        let scale = f32::from(bounds.size.width) / face.size.0;
        let local = p - bounds.origin;
        let x = f32::from(local.x) / scale;
        let y = f32::from(local.y) / scale;
        let angle = |i: usize| {
            let (kx, ky) = face.knobs[i];
            (y - ky).atan2(x - kx)
        };
        if phase == TouchPhase::Started {
            if !bounds.contains(&p) {
                return false;
            }
            let control = face
                .knobs
                .iter()
                .position(|&(a, b)| (x - a).hypot(y - b) < face.radius + 14.)
                .unwrap_or(2);
            if album && control == 2 {
                return false;
            }
            #[cfg(not(target_os = "tvos"))]
            if album {
                self.music.album_drag = None;
            }
            self.tuner.gesture = Some(Gesture {
                id,
                control,
                start: p,
                turn: 0.,
                angle: angle(control.min(1)),
                volume: self.tuner.volume.unwrap_or(1.),
                linear: (x - face.knobs[0].0).hypot(y - face.knobs[0].1) < face.radius * 0.52,
                moved: false,
            });
            return control < 2;
        }
        let Some(g) = self.tuner.gesture.as_mut().filter(|g| g.id == id) else {
            return false;
        };
        let delta = p - g.start;
        let control = g.control;
        if phase == TouchPhase::Moved {
            if control < 2 {
                if !g.moved && delta.x.abs().max(delta.y.abs()) < px(3.) {
                    return true;
                }
                g.moved = true;
                let now = angle(control);
                let diff = now - g.angle;
                g.angle = now;
                let step = (g.turn / 0.52).round();
                g.turn += diff.sin().atan2(diff.cos());
                if control == 0 {
                    // A drag starting close to the shaft has no reliable
                    // polar angle. Use its dominant axis as a linear fader.
                    let amount = if g.linear {
                        let travel = if delta.y.abs() >= delta.x.abs() {
                            -delta.y
                        } else {
                            delta.x
                        };
                        g.volume + f32::from(travel) / 144.
                    } else {
                        g.turn = g.turn.clamp(-4.7 * g.volume, 4.7 * (1. - g.volume));
                        g.volume + g.turn / 4.7
                    };
                    self.radio_volume(amount);
                } else if album {
                    g.turn = g.turn.clamp(-4.7, 4.7);
                } else if (g.turn / 0.52).round() != step {
                    self.detune();
                }
            } else if delta.y.abs() > delta.x.abs() && delta.y.abs() > px(10.) {
                self.tuner.gesture = None;
                return false;
            } else if delta.x.abs() < px(8.) {
                return false;
            }
        } else {
            let seek = g.turn / 4.7;
            let toggle_mute = control == 0 && !g.moved && delta.x.abs().max(delta.y.abs()) < px(5.);
            let index = self
                .tuner
                .position(self.playing.as_ref().map_or("", |t| t.id.as_str()));
            self.tuner.gesture = None;
            if phase == TouchPhase::Ended {
                if toggle_mute {
                    let restore = self.tuner.volume == Some(0.);
                    self.radio_volume(if restore {
                        self.tuner.audible.unwrap_or(1.)
                    } else {
                        0.
                    });
                } else if album && control == 1 {
                    self.turn_record(seek);
                } else if control == 1
                    && let Some(tile) = self.tuner.bank.get(index).cloned()
                {
                    self.tune(tile, cx);
                } else if control == 2 && delta.x.abs() > px(34.) && delta.x.abs() > delta.y.abs() {
                    self.set_radio_face(base, style, if delta.x < px(0.) { 1 } else { -1 }, cx);
                }
            }
        }
        cx.notify();
        true
    }

    // Use frequencies only when published by the station. Unnumbered streams
    // use a separate preset scale instead of implying a broadcast frequency.
    fn scale_values(freq: Option<(f32, &'static str)>, dial: f32) -> (i32, i32, f32) {
        let (first, step) = match freq {
            Some((_, "AM")) => (500, 250),
            Some((n, _)) if n < 88. => (63, 9),
            _ => (88, 4),
        };
        let ratio = freq.map_or(dial, |(n, _)| (n - first as f32) / (5 * step) as f32);
        (first, step, ratio)
    }
    fn illuminated_scale(
        &self,
        face: Face,
        scale: f32,
        index: Option<usize>,
        dial: f32,
    ) -> gpui::Div {
        let (x, y, width) = face.dial;
        let width = width as f32;
        let freq = index
            .and_then(|i| self.tuner.bank.get(i))
            .and_then(|s| tuning_value(&s.title, &s.category));
        let (first, step, ratio) = Self::scale_values(freq, dial);
        let position = index
            .and(self.tuner.needle)
            .map_or(ratio, |n| n.position(motion::now()));
        let offset = 16. + (width - 32.) * position;
        let lamp = |alpha, blur, spread| {
            gpui::BoxShadow::new(px(0.), px(0.), self.room.light(alpha).into())
                .blur_radius(px(blur * scale))
                .spread_radius(px(spread * scale))
        };
        let mut dial = div()
            .absolute()
            .left(px(x as f32 * scale))
            .top(px(y as f32 * scale))
            .w(px(width * scale))
            .h(px(43. * scale))
            .rounded(px(5. * scale))
            .shadow(vec![lamp(52, 21., 1.), lamp(73, 7., 0.)])
            .bg(linear_gradient(
                180.,
                linear_color_stop(self.room.light(22), 0.),
                linear_color_stop(rgba(0x08040874), 0.75),
            ));
        for top in [3., 39.] {
            dial = dial.child(
                div()
                    .absolute()
                    .top(px(top * scale))
                    .left(px(7. * scale))
                    .w(px((width - 14.) * scale))
                    .h(px(scale.max(1.)))
                    .bg(self.room.light(255))
                    .shadow(vec![lamp(236, 5., 1.)]),
            );
        }
        for i in 0..=5 {
            let tick = if freq.is_some() {
                (first + step * i).to_string()
            } else {
                format!("{}%", i * 20)
            };
            dial = dial.child(
                div()
                    .absolute()
                    .top(px(3. * scale))
                    .left(px(((width - 32.) * i as f32 / 5.) * scale))
                    .w(px(32. * scale))
                    .text_center()
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(0xffeba4))
                    .text_size(px(10.5 * scale))
                    .child(tick),
            );
        }
        dial.child(
            div()
                .absolute()
                .left(px((offset - 1.5) * scale))
                .top(px(1. * scale))
                .w(px(3. * scale))
                .h(px(41. * scale))
                .rounded_full()
                .bg(rgb(0xca3317))
                .shadow(vec![lamp(250, 9., 2.), lamp(246, 3., 1.)])
                .child(div().size_full().rounded_full().bg(self.room.light(88)))
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .left(px(scale))
                        .w(px(scale.max(0.8)))
                        .h_full()
                        .bg(self.room.light(255)),
                ),
        )
    }

    fn cabinet(
        &self,
        levels: [f32; 2],
        style: usize,
        base: usize,
        width: f32,
        height: f32,
        station: Option<usize>,
        progress: f32,
        cx: &Context<Self>,
    ) -> gpui::Div {
        let face = FACES[geometry(style)];
        let owner = cx.weak_entity();
        let scale = width / face.size.0;
        let range = self.tuner.bank.len().saturating_sub(1).max(1) as f32;
        let dial = station.map_or_else(
            || {
                (progress
                    + self
                        .tuner
                        .gesture
                        .as_ref()
                        .filter(|g| g.control == 1)
                        .map_or(0., |g| g.turn / 4.7))
                .clamp(0., 1.)
            },
            |index| index as f32 / range,
        );
        let mut body = div()
            .relative()
            .w(px(width))
            .h(px(height))
            .flex_none()
            .child(
                img(finish(style)
                    .and_then(|id| self.cabinets.image(id))
                    .unwrap_or_else(|| art(geometry(style))))
                .size_full()
                .object_fit(ObjectFit::Contain),
            )
            .child(
                self.room
                    .spill()
                    .when(geometry(style) == 0, |d| d.top(px(height * 0.15)))
                    .rounded(px(scale * 14.)),
            )
            .child(self.illuminated_scale(face, scale, station, dial));
        let (x, y, gw, gh) = face.grille;
        let meter_w = if geometry(style) == 3 {
            368.
        } else {
            (gw as f32 * 0.74).min(225.)
        } * scale;
        let meter_h = meter_w * 0.36;
        let meter_x = (x as f32 + gw as f32 * 0.5) * scale - meter_w / 2.;
        let meter_y = (y as f32 + gh as f32 * 0.5) * scale - meter_h / 2.;
        if self.room.meters {
            body = body.child(
                div()
                    .absolute()
                    .top(px(meter_y))
                    .left(px(meter_x))
                    .w(px(meter_w))
                    .h(px(meter_h))
                    .bg(rgb(0x4b463b))
                    .rounded(px(7.))
                    .border_color(rgb(0x25262a))
                    .border(px((scale * 5.).max(1.)))
                    .shadow(vec![
                        gpui::BoxShadow::new(px(0.), px(5. * scale), rgba(0x100802df).into())
                            .blur_radius(px(7. * scale)),
                        gpui::BoxShadow::new(px(0.), px(0.), self.room.light(95).into())
                            .blur_radius(px(17. * scale)),
                    ])
                    .child(
                        div()
                            .relative()
                            .size_full()
                            .bg(self.room.light(255))
                            .child(
                                img(meter_plate())
                                    .absolute()
                                    .inset_0()
                                    .size_full()
                                    .object_fit(ObjectFit::Fill),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .left(gpui::relative(0.5))
                                    .h_full()
                                    .w(px(3.))
                                    .bg(rgb(0x392e28)),
                            )
                            .child(meters(self.room.light(230), levels)),
                    ),
            );
        }
        for (i, (x, y)) in face.knobs.iter().copied().enumerate() {
            let ratio = if i == 0 {
                self.tuner.volume.unwrap_or(1.)
            } else {
                dial
            };
            let angle = if i == 1 && station.is_some() {
                let origin = self
                    .tuner
                    .bank
                    .iter()
                    .position(|t| self.playing.as_ref().is_some_and(|s| t.id == s.id))
                    .unwrap_or(0);
                origin as f32 * 0.52 - 2.35
                    + self
                        .tuner
                        .gesture
                        .as_ref()
                        .filter(|g| g.control == 1)
                        .map_or(0., |g| g.turn)
            } else {
                (ratio - 0.5) * 4.7
            };
            let radius = face.radius * 0.59;
            body = body
                .child(
                    div()
                        .absolute()
                        .rounded_full()
                        .bg(rgb(0x63382e))
                        .size(px(6. * scale))
                        .left(px((x + radius * angle.sin() - 3.) * scale))
                        .top(px((y - radius * angle.cos() - 3.) * scale)),
                )
                .child(
                    div()
                        .absolute()
                        .text_center()
                        .font_weight(FontWeight::BOLD)
                        .text_size(px((11. * scale).clamp(8., 17.)))
                        .text_color(rgb(0xffe9c6))
                        .left(px((x - 49.) * scale))
                        .top(px((y
                            + face.radius
                            + if geometry(style) >= 2 { 6. } else { 0.5 })
                            * scale))
                        .w(px(98. * scale))
                        .child(if i != 0 {
                            if station.is_some() { "TUNE" } else { "SEEK" }.to_owned()
                        } else if scale < 0.45 {
                            "VOL".to_owned()
                        } else if self.tuner.volume == Some(0.) {
                            "MUTED".to_owned()
                        } else if self.tuner.device_volume {
                            "DEVICE VOL".to_owned()
                        } else {
                            format!("VOL {:.0}%", ratio * 100.)
                        }),
                );
        }
        if geometry(style) != 3 || !self.room.meters {
            let center = (face.knobs[0].0 + face.knobs[1].0) / 2.;
            let width = 72. * scale;
            body = body.child(
                div()
                    .absolute()
                    .left(px(center * scale - width * 0.5))
                    .top(px((face.knobs[0].1 - 9.6) * scale))
                    .child(cabinets::badge(width)),
            );
        }
        body.child(
            gpui::canvas(
                |_, _, _| (),
                move |bounds, _, w, _| {
                    let contact = move |id: Option<u64>,
                                        phase: TouchPhase,
                                        p: Point<Pixels>,
                                        w: &mut Window,
                                        cx: &mut App| {
                        if owner
                            .update(cx, |ui, cx| {
                                ui.receiver_input(id, phase, p, bounds, base, style, cx)
                            })
                            .unwrap_or(false)
                        {
                            w.prevent_default();
                            cx.stop_propagation()
                        }
                    };
                    #[cfg(not(target_os = "tvos"))]
                    let finger = contact.clone();
                    #[cfg(not(target_os = "tvos"))]
                    w.on_mouse_event(move |e: &gpui::TouchEvent, phase, w, cx| {
                        if phase == DispatchPhase::Capture {
                            finger(Some(e.id.0), e.phase, e.position, w, cx)
                        }
                    });
                    let down = contact.clone();
                    w.on_mouse_event(move |e: &gpui::MouseDownEvent, phase, w, cx| {
                        if phase == DispatchPhase::Capture && e.button == MouseButton::Left {
                            down(None, TouchPhase::Started, e.position, w, cx)
                        }
                    });
                    let up = contact.clone();
                    w.on_mouse_event(move |e: &gpui::MouseUpEvent, phase, w, cx| {
                        if phase == DispatchPhase::Capture && e.button == MouseButton::Left {
                            up(None, TouchPhase::Ended, e.position, w, cx)
                        }
                    });
                    w.on_mouse_event(move |e: &gpui::MouseMoveEvent, phase, w, cx| {
                        if phase == DispatchPhase::Capture
                            && e.pressed_button == Some(MouseButton::Left)
                        {
                            contact(None, TouchPhase::Moved, e.position, w, cx)
                        }
                    });
                },
            )
            .absolute()
            .inset_0(),
        )
    }

    fn meter_levels(
        &mut self,
        w: &mut Window,
        paused: bool,
        finished: bool,
        cx: &Context<Self>,
    ) -> ([f32; 2], bool, bool) {
        #[cfg(target_family = "wasm")]
        let connecting = matches!(&self.player,Some(instance::Player::Public(p)) if !paused && !finished && p.0.ready_state()<3);
        #[cfg(not(target_family = "wasm"))]
        let connecting = false;
        let running =
            self.room.meters && !paused && !finished && !connecting && !motion::reduced(cx);
        let now = motion::now();
        #[cfg(target_family = "wasm")]
        let (signal, volume) = if let Some(instance::Player::Public(p)) = &self.player {
            let dial = self.tuner.volume.unwrap_or(1.);
            let mixed = (running || self.tuner.volume.is_some())
                && p.3.as_ref().is_some_and(|a| a.mixer(&p.0, dial));
            if mixed {
                self.tuner.device_volume = false;
            }
            let volume = if p.0.muted() {
                0.
            } else if mixed {
                dial
            } else {
                p.0.volume() as f32
            };
            let signal = if mixed && running && volume > 0. {
                p.3.as_ref().and_then(|a| a.levels())
            } else {
                None
            };
            #[cfg(not(feature = "static-site"))]
            let volume = if signal.is_none() {
                volume * p.output_volume()
            } else {
                volume
            };
            (signal, volume)
        } else {
            (None, 0.)
        };
        #[cfg(not(target_family = "wasm"))]
        let (signal, volume): (Option<[f32; 2]>, _) = (None, self.tuner.volume.unwrap_or(1.));
        // A sampled silent channel is a real zero. Animate only when there
        // is no measurement, and label that mode in the station readout.
        let simulated = running && volume > 0. && signal.is_none();
        let target = if running && volume > 0. {
            signal.unwrap_or_else(|| instruments::simulated(now, volume))
        } else {
            [0.; 2]
        };
        let levels = self.tuner.movement.update(now, target);
        if (running && volume > 0.)
            || (self.room.meters && !motion::reduced(cx) && levels.iter().any(|n| *n > 0.008))
        {
            w.request_animation_frame();
        }
        (levels, simulated, connecting)
    }

    pub(super) fn album_receiver(
        &mut self,
        w: &mut Window,
        side: f32,
        paused: bool,
        progress: f32,
        jacket: Arc<RenderImage>,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let style = [4, 5, 0, 1, 2, 3][self.music.receiver - 1];
        #[cfg(target_family = "wasm")]
        {
            self.room.radio_style = style;
        }
        self.room.environment.scene = Some(interior(style));
        if let Some(id) = finish(style) {
            self.cabinets.load(id, cx);
        }
        let (levels, _, _) = self.meter_levels(w, paused, false, cx);
        let stacked = geometry(style) >= 2 && side > 190.;
        let room = (side - 48.).max(1.);
        let (cw, ch) = if stacked {
            fit(side * 0.96, room * 0.39, style)
        } else {
            fit(side * 0.46, room, style)
        };
        let width = if stacked {
            ((room - ch - 4.) / 0.86).min(side)
        } else {
            (side * 0.52).min(room / 0.86)
        };
        let ground = |width: f32, height: f32| {
            div()
                .relative()
                .w(px(width))
                .h(px(height))
                .flex_none()
                .child(
                    div()
                        .absolute()
                        .bottom_0()
                        .left(px(width * 0.05))
                        .w(px(width * 0.9))
                        .h(px(3.))
                        .rounded_full()
                        .shadow(vec![
                            gpui::BoxShadow::new(px(1.), px(1.), rgba(0x030201de).into())
                                .blur_radius(px(7.))
                                .spread_radius(px(1.5)),
                        ]),
                )
        };
        let sleeve = ground(width, width * 0.86)
            .child(img(jacket).size_full().object_fit(ObjectFit::Contain));
        let radio =
            ground(cw, ch).child(self.cabinet(levels, style, style, cw, ch, None, progress, cx));
        let scene = div()
            .w_full()
            .h(px(room))
            .flex()
            .justify_center()
            .when(stacked, |d| d.items_center())
            .when(!stacked, |d| {
                d.items_end()
                    .pb(px(((room - ch.max(width * 0.86)) * 0.22).max(0.)))
            })
            .gap(px(side * 0.012))
            .when(stacked, |d| d.flex_col())
            .child(sleeve)
            .child(radio);
        div()
            .relative()
            .size(px(side))
            .flex_none()
            .flex()
            .flex_col()
            .items_center()
            .justify_between()
            .child(scene)
            .child(self.room.lights(self.preferences.glass, false, false, cx))
    }

    pub(super) fn receiver(&mut self, w: &mut Window, cx: &mut Context<Self>) -> gpui::Div {
        let (paused, finished, _) = self.player.as_ref().unwrap().state();
        let (levels, simulated, connecting) = self.meter_levels(w, paused, finished, cx);
        let tile = self.playing.as_ref().unwrap();
        if !self.tuner.bank.iter().any(|t| t.id == tile.id)
            || (self.shelf == Shelf::Radio
                && self
                    .tuner
                    .bank
                    .first()
                    .is_none_or(|t| t.category != tile.category))
        {
            self.tuner.bank = self.radio_presets(&tile.category);
            if self.tuner.bank.is_empty() {
                self.tuner.bank.push(tile.clone());
            }
        }
        let count = self.tuner.bank.len();
        let index = self.tuner.position(&tile.id).min(count - 1);
        let station = &self.tuner.bank[index];
        let area = visible_area(w);
        let width = f32::from(area.size.width);
        let height = f32::from(area.size.height);
        let landscape = width > height * 1.3;
        let available = (width - 42.).max(10.);
        let h = (height - if landscape { 175. } else { 331. }).max(40.);
        let now = motion::now();
        let frequency = tuning_value(&station.title, &station.category);
        let (_, _, position) = Self::scale_values(
            frequency,
            index as f32 / count.saturating_sub(1).max(1) as f32,
        );
        let needle = self.tuner.needle.get_or_insert(Needle {
            from: position,
            target: position,
            started: now,
        });
        if needle.target != position {
            needle.from = if motion::reduced(cx) {
                position
            } else {
                needle.position(now)
            };
            needle.target = position;
            needle.started = now;
        }
        if needle.from != needle.target && now - needle.started < 158. {
            w.request_animation_frame();
        }
        let base = match best(available, h) {
            0 => 4,
            3 => 5,
            n => n,
        };
        #[cfg(target_family = "wasm")]
        {
            self.tuner.base = base;
        }
        let style = self
            .tuner
            .face
            .filter(|(orientation, _)| *orientation == base)
            .map_or(base, |(_, s)| s);
        #[cfg(target_family = "wasm")]
        {
            self.room.radio_style = style;
        }
        self.room.environment.scene = Some(interior(style));
        if let Some(id) = finish(style) {
            self.cabinets.load(id, cx);
        }
        let (cw, ch) = fit(available, h, style);
        self.room
            .environment
            .desk
            .set(0.5 + ch * 0.46 / height.max(1.));
        let mut tr = 1.;
        if let Some((_, start)) = self.tuner.transfer {
            tr = motion::ease((motion::now() - start) as f32 / 210.);
            if tr < 1. {
                w.request_animation_frame();
            } else {
                self.tuner.transfer = None;
            }
        }
        let button = |id: &'static str, s: &'static str| {
            div()
                .id(id)
                .cursor_pointer()
                .flex_none()
                .flex()
                .justify_center()
                .items_center()
                .h(px(44.))
                .min_w(px(44.))
                .rounded_full()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .bg(rgba((SILVER << 8) | 29))
                .hover(|d| d.bg(rgba((PERIWINKLE << 8) | 90)))
                .child(s)
        };
        let mut buttons = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .gap_1();
        for (i, band) in ["AM radio", "FM radio"].into_iter().enumerate() {
            if self.first_station(band).is_some() {
                buttons = buttons.child(
                    button(band, if i == 0 { "AM" } else { "FM" })
                        .when(tile.category == band, |d| {
                            d.bg(rgb(PERIWINKLE)).text_color(rgb(NAVY))
                        })
                        .on_click(cx.listener(move |ui, _, _, cx| {
                            if let Some(tile) = ui.first_station(band).cloned() {
                                ui.tune(tile, cx);
                            }
                        })),
                );
            }
        }
        let previous = (index + count - 1) % count;
        let next = (index + 1) % count;
        buttons =
            buttons
                .child(button("before", "‹").text_xl().on_click(cx.listener(
                    move |ui, _, _, cx| {
                        if let Some(tile) = ui.tuner.bank.get(previous).cloned() {
                            ui.tune(tile, cx);
                        }
                    },
                )))
                .child(
                    button(
                        "signal",
                        if finished {
                            "Retry"
                        } else if paused {
                            "Play"
                        } else {
                            "Pause"
                        },
                    )
                    .min_w(px(72.))
                    .bg(rgb(material::LILAC))
                    .text_color(rgb(NAVY))
                    .on_click(cx.listener(|ui, _, _, cx| {
                        if let Some(p) = &ui.player {
                            if p.state().1
                                && let Some(t) = ui.playing.clone()
                            {
                                ui.activate(t, cx);
                            } else {
                                p.toggle();
                            }
                        }
                        ui.changed(cx);
                    })),
                )
                .child(button("after", "›").text_xl().on_click(cx.listener(
                    move |ui, _, _, cx| {
                        if let Some(tile) = ui.tuner.bank.get(next).cloned() {
                            ui.tune(tile, cx);
                        }
                    },
                )));
        let sub = if connecting {
            "Connecting to station…".into()
        } else if finished {
            "Signal unavailable · Try another station".into()
        } else if self.tuner.volume == Some(0.) {
            "Muted · Tap VOL to restore".to_owned()
        } else if self.tuner.device_volume {
            if simulated {
                "Simulated VU · Use device volume".to_owned()
            } else {
                "Use device volume · Tap VOL to mute".to_owned()
            }
        } else if self.tuner.adjusting()
            && self.tuner.gesture.as_ref().is_some_and(|g| g.control == 0)
        {
            self.tuner.volume.map_or_else(
                || "Use device volume".to_owned(),
                |v| format!("Volume  {:.0}%", v * 100.),
            )
        } else {
            format!(
                "{}{}   ·   {}",
                if simulated { "Simulated VU  ·  " } else { "" },
                frequency
                    .map(|(n, band)| format!("{n} {band}"))
                    .unwrap_or_else(|| station.category.clone()),
                station.subtitle
            )
        };
        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .items_center()
            .text_color(rgb(material::PAPER))
            .child(
                div()
                    .relative()
                    .w_full()
                    .flex()
                    .items_center()
                    .flex_none()
                    .gap_2()
                    .child(
                        button("station-minimize", "⌄")
                            .text_xl()
                            .on_click(cx.listener(|ui, _, _, cx| {
                                ui.slide.input(dismiss::Drag::Release(true), motion::now());
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_center()
                            .truncate()
                            .font_weight(FontWeight::BOLD)
                            .child(if self.room.output_help {
                                "Use system audio output".into()
                            } else if landscape {
                                station.title.clone()
                            } else {
                                "LIVE RADIO".into()
                            }),
                    )
                    .child(self.player_outputs(true, cx)),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .w_full()
                    .justify_center()
                    .items_center()
                    .gap_1()
                    .child(
                        div()
                            .relative()
                            .flex_none()
                            .left(px((1. - tr) * 18.))
                            .opacity(tr)
                            .child(self.cabinet(levels, style, base, cw, ch, Some(index), 0., cx)),
                    )
                    .when(!landscape, |d| {
                        d.child(
                            div()
                                .flex()
                                .items_center()
                                .gap_3()
                                .child(button("previous-case", "‹").on_click(cx.listener(
                                    move |ui, _, _, cx| ui.set_radio_face(base, style, -1, cx),
                                )))
                                .child(div().text_sm().text_color(rgb(material::LILAC)).child(
                                    match style {
                                        4 => "Walnut  •  1964",
                                        5 => "Reference  •  1978",
                                        _ => FACES[style].model,
                                    },
                                ))
                                .child(button("next-case", "›").on_click(cx.listener(
                                    move |ui, _, _, cx| ui.set_radio_face(base, style, 1, cx),
                                ))),
                        )
                    })
                    .when(!landscape, |d| {
                        d.child(
                            div()
                                .max_w_full()
                                .text_lg()
                                .text_center()
                                .font_weight(FontWeight::BOLD)
                                .line_clamp(2)
                                .child(station.title.clone()),
                        )
                    })
                    .child(
                        div()
                            .max_w_full()
                            .truncate()
                            .text_sm()
                            .text_color(rgb(material::LILAC))
                            .child(sub),
                    ),
            )
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_none()
                    .flex_col()
                    .items_center()
                    .gap_1()
                    .child(self.room.controls(true, self.preferences.glass, cx))
                    .child(buttons),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tuning_indicator_reaches_the_station() {
        let needle = Needle {
            from: 0.1,
            target: 0.9,
            started: 42.,
        };
        assert!(needle.position(100.) > 0.1 && needle.position(100.) < 0.9);
        assert!((needle.position(220.) - 0.9).abs() < 0.001);
    }

    #[test]
    fn uniform_fit_and_real_dial_values() {
        assert_eq!(best(348., 540.), 0);
        assert_eq!(best(800., 248.), 3);
        for (w, h) in [(270., 325.), (320., 126.), (880., 580.), (1920., 920.)] {
            for (style, f) in FACES.iter().enumerate() {
                let (x, y) = fit(w, h, style);
                assert!(x <= w + 0.01 && y <= h + 0.01);
                assert!((x / y - f.size.0 / f.size.1).abs() < 0.001);
            }
        }
        assert_eq!(
            frequency("KQED 88.5 FM", "FM radio").as_deref(),
            Some("88.5 FM")
        );
        assert_eq!(
            frequency("WABC AM 770", "AM radio").as_deref(),
            Some("770 AM")
        );
        assert_eq!(frequency("Station 181.FM", "FM radio"), None);
    }
}
