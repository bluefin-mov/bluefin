//! The still players have a fixed viewpoint, so the footprint of each
//! emitter on each material can be cached independently of the movie.
use super::*;
use gpui::Pixels;

#[cfg(target_family = "wasm")]
mod display;

const LEVELS: usize = 4;
const MIRROR: usize = 4 * LEVELS;
type Energy = [f32; 3];

fn blur(row: &[Energy; N], radius: usize) -> [Energy; N] {
    std::array::from_fn(|i| {
        let mut sum = [0.; 3];
        let mut total = 0.;
        for j in i.saturating_sub(radius)..=(i + radius).min(N - 1) {
            let w = (radius + 1 - i.abs_diff(j)) as f32;
            total += w;
            for (s, c) in sum.iter_mut().zip(row[j]) {
                *s += w * c;
            }
        }
        sum.map(|s| s / total)
    })
}

fn palette(light: &Light) -> Vec<[Energy; N]> {
    let mut rows = Vec::with_capacity(MIRROR + REFLECTION);
    for strip in light.edges {
        let raw = strip.map(radiance);
        for radius in [2, 4, 7, 12] {
            rows.push(blur(&raw, radius));
        }
    }
    for (i, row) in light.mirror.iter().enumerate() {
        rows.push(blur(&row.map(radiance), 1 + i / 4));
    }
    rows
}

#[derive(Clone, Copy, Default)]
struct Tap {
    row: u8,
    blend: u8,
    index: u8,
    next: u8,
    gain: u8,
}
impl Tap {
    fn new(row: f32, u: f32, power: f32) -> Self {
        let t = (u * N as f32 - 0.5).clamp(0., (N - 1) as f32);
        let index = (t as usize).min(N - 2);
        Self {
            row: row as u8,
            blend: (row.fract() * 255.).round() as u8,
            index: index as u8,
            next: ((t - index as f32) * 255.) as u8,
            gain: (power.sqrt() * 255.).round() as u8,
        }
    }
    fn add(&self, rows: &[[Energy; N]], sum: &mut Energy) {
        if self.gain == 0 {
            return;
        }
        let i = self.index as usize;
        let t = self.next as f32 / 255.;
        let g = (self.gain as f32 / 255.).powi(2);
        let blend = self.blend as f32 / 255.;
        let row = self.row as usize;
        let mut apply = |line: &[Energy; N], weight: f32| {
            let (a, b) = (line[i], line[i + 1]);
            for k in 0..3 {
                sum[k] += (a[k] + (b[k] - a[k]) * t) * weight;
            }
        };
        apply(&rows[row], g * (1. - blend));
        if self.blend != 0 {
            apply(&rows[row + 1], g * blend);
        }
    }
}

struct Receiver {
    pixel: u32,
    horizontal: Tap,
    vertical: Tap,
    reflection: Tap,
    tint: Color,
    base: Color,
}

#[derive(PartialEq)]
pub(super) struct Layout {
    scene: Cabinet,
    fixture: Fixture,
    center: [f32; 2],
    bounds: Bounds<Pixels>,
    plate: [f32; 3],
    lamp: [f32; 4],
    textured: bool,
}

fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

impl Layout {
    pub(super) fn new(
        scene: Cabinet,
        fixture: Fixture,
        b: Bounds<Pixels>,
        desk: f32,
        lamp: [f32; 4],
        viewport: gpui::Size<Pixels>,
        textured: bool,
    ) -> Self {
        let center = [f32::from(b.center().x), f32::from(b.center().y)];
        let plate = if scene == Cabinet::Auditorium {
            let stage = fixture.size[0] / 0.756;
            [center[0] - stage * 0.5, center[1] - stage * 1.125, stage]
        } else {
            listening::Environment::plate(
                scene,
                desk,
                viewport.width.into(),
                viewport.height.into(),
            )
        };
        let visible = Bounds::new(Default::default(), viewport);
        Self {
            scene,
            fixture,
            center,
            bounds: b.intersect(&visible),
            plate,
            lamp,
            textured,
        }
    }

    fn receiver(&self, x: f32, y: f32, art: Option<&RenderImage>) -> Option<Receiver> {
        let [w, h] = self.fixture.size;
        let [cx, cy] = self.center;
        let dx = (x - cx).abs() - w * 0.5;
        let dy = (y - cy).abs() - h * 0.5;
        if dx < 0. && dy < 0. {
            return None;
        }
        let [left, top, side] = self.plate;
        let u = (x - left) / side;
        let theater = self.scene == Cabinet::Auditorium;
        let v = (y - top) / (if theater { side * 2.25 } else { side });
        if !(0.0..1.).contains(&u) || !(0.0..1.).contains(&v) {
            return None;
        }
        let s = (x - cx) / w + 0.5;
        let t = (y - cy) / h + 0.5;
        let size = w.min(h);
        let depth = size * if theater { 0.105 } else { 0.14 };
        let distance = dx.max(0.).hypot(dy.max(0.));
        // A line of emitters set back from a diffuse receiver. The cosine
        // term attenuates grazing light and the corners share both strips.
        let q = 1. + (distance / depth).powi(2);
        let broad = 1. / (1. + (distance / (depth * 1.9)).powi(2));
        let falloff = (0.78 / (q * q.sqrt()) + 0.22 * broad * broad)
            * (1. - smooth(0.34, 0.53, distance / size));
        if falloff < 0.002 {
            return None;
        }
        let a = smooth(-depth * 0.65, depth * 0.65, dy - dx);
        let vertical = if x < cx { 2 } else { 3 };
        let horizontal = usize::from(y > cy);
        let level = (distance / depth * 1.55).min((LEVELS - 1) as f32);
        // Back edge and front lip of the console in each uncropped plate.
        // The cinema screen sits inside its proscenium, with no table.
        let (back, lip, polish) = match self.scene {
            Cabinet::Den => (0.602, 0.669, 0.35),
            Cabinet::Parlor => (0.621, 0.724, 0.62),
            Cabinet::Loft => (0.601, 0.714, 0.48),
            Cabinet::Cinema => (0.654, 0.710, 0.75),
            _ => (1., 1., 0.),
        };
        let mut reflect = Tap::default();
        let mut gain = 1.;
        let mut top_weight = a;
        let mut side_weight = 1. - a;
        let mut spread = level;
        let mut along = s;
        let mut vertical_pos = t;
        // Sample the already decoded plate, preserving grain, panel joints,
        // shelving and contact shadows as the light moves over them.
        let rgb = art
            .and_then(|img| {
                let size = img.size(0);
                let (width, height) = (size.width.0 as usize, size.height.0 as usize);
                let i = ((v * height as f32) as usize * width + (u * width as f32) as usize) * 4;
                img.as_bytes(0)?.get(i..i + 3).map(|p| [p[2], p[1], p[0]])
            })
            .unwrap_or([62; 3]);
        let value = (rgb[0] as f32 * 0.30 + rgb[1] as f32 * 0.57 + rgb[2] as f32 * 0.13) / 255.;
        let mut albedo = (value * 4.2).sqrt().clamp(0.18, 1.15);
        if theater {
            // Velvet absorbs most incident light. Rows below the stage
            // catch the screen on their upper edges only.
            gain = 0.43;
            if v > 0.59 {
                gain *= 0.10 + 0.50 * smooth(0.03, 0.21, value);
            }
            albedo = (value * 4.0).sqrt().min(1.2);
        } else if v >= lip {
            // A vertical fascia faces away from the rear LEDs.
            return None;
        } else if v >= back {
            let travel = (v - back) / (lip - back);
            let position = (x - cx) / w;
            let footprint = 1. - smooth(0.46, 0.62, position.abs());
            // Mirrored rays on the horizontal plane meet the lower picture
            // first. Surface roughness spreads the highlight with distance.
            let below = (y - cy - h * 0.5) / h;
            let reflected = (below - 0.025).max(0.) * 3.0;
            along = 0.5 + position / (1. + 0.08 * travel);
            let stand = if self.fixture.panel {
                1. - 0.92
                    * (1. - smooth(0.15, 0.205, position.abs()))
                    * (1. - smooth(0.005, 0.095, below))
            } else {
                1.
            };
            let bevel = smooth(0.89, 0.98, travel) * (1. - smooth(0.98, 1., travel));
            let grain = (value * 4.6).clamp(0.24, 1.35);
            let highlight = polish
                * footprint
                * stand
                * grain
                * (0.74 + bevel * 0.45)
                * smooth(0.008, 0.04, below)
                * (1. - smooth(0.05, 0.99, reflected));
            let row = (reflected * (REFLECTION - 1) as f32).clamp(0., (REFLECTION - 1) as f32);
            reflect = Tap::new(MIRROR as f32 + row, along, highlight);
            top_weight = (0.8 - 0.52 * travel + 0.46 * bevel) * stand * footprint;
            side_weight = (1. - footprint) * (1. - 0.72 * travel);
            gain = 0.93;
            spread = level.min(1.);
            vertical_pos = 1.;
            albedo = (value * 5.0).sqrt().clamp(0.4, 1.3);
        } else {
            let edge = u.min(1. - u);
            gain *= match self.scene {
                Cabinet::Cinema => {
                    // Recessed fabric panels stop at the brass uprights.
                    let wall = smooth(0.085, 0.099, edge);
                    (0.08 + 0.92 * wall) * (0.1 + 0.9 * smooth(0.055, 0.076, v))
                }
                Cabinet::Loft if u > 0.90 => 0.02, // exterior through glass
                Cabinet::Loft if u < 0.185 || (u > 0.61 && v < 0.31) => 0.27,
                Cabinet::Den => 0.18 + 0.82 * smooth(0.12, 0.175, edge),
                Cabinet::Parlor => 0.20 + 0.80 * smooth(0.095, 0.17, edge),
                _ => 1.,
            };
            if self.scene == Cabinet::Cinema {
                let joint = (edge - 0.365).abs() * side;
                gain *= 0.42 + 0.58 * smooth(0., 2., joint);
            }
        }
        let diffuse = gain * falloff;
        let h = Tap::new(
            (horizontal * LEVELS) as f32 + spread,
            along,
            diffuse * top_weight,
        );
        let side_tap = Tap::new(
            (vertical * LEVELS) as f32 + spread,
            vertical_pos,
            diffuse * side_weight,
        );
        if h.gain == 0 && side_tap.gain == 0 && reflect.gain == 0 {
            return None;
        }
        // In the fixed Den view the cabinet blocks direct light. Only a
        // soft return around the housing reaches the wall and console.
        // Apply this to the cached mask for both decoder paths.
        let spill = if self.scene == Cabinet::Den && !self.fixture.panel {
            0.24 * smooth(0., 0.065, distance / size)
        } else {
            1.
        };
        let tint = rgb.map(|c| {
            (255. * spill * (albedo * 0.78 + 0.22 * (c as f32 / 112.).min(1.4))).min(255.) as u8
        });
        // The GPUI image uses source-over. Estimate the lit plate behind
        // the wash so a saturated LED does not remove the other pigments.
        // These are the same shade and lamp strengths as Environment::wall.
        let power = self.lamp[3];
        let shade = ((1. - power) * 166. + 22.) / 255.;
        let warm = self.lamp[1] < 0.69 && self.lamp[2] < 0.41;
        let ambient = power * (if warm { 12. } else { 96. }) / 255.;
        let base = std::array::from_fn(|k| {
            let room = rgb[k] as f32;
            let shaded = room * (1. - shade) + [3., 7., 19.][k] * shade;
            let lamp = if warm {
                [253., 167., 91.][k]
            } else {
                self.lamp[k] * [210., 226., 255.][k]
            };
            let strength = ambient * (1. - 0.80 * ((u + v) * 0.556).clamp(0., 1.));
            if theater {
                rgb[k]
            } else {
                (shaded + (lamp - shaded) * strength) as u8
            }
        });
        Some(Receiver {
            pixel: 0,
            horizontal: h,
            vertical: side_tap,
            reflection: reflect,
            tint,
            base,
        })
    }
}

struct Map {
    layout: Layout,
    size: [u32; 2],
    samples: Vec<Receiver>,
}

impl Map {
    fn bake(layout: Layout, art: Option<&RenderImage>) -> Self {
        let b = layout.bounds;
        let (width, height) = (f32::from(b.size.width), f32::from(b.size.height));
        let density = (520. / width.max(height)).min(1.);
        let w = (width * density).ceil().max(1.) as u32;
        let h = (height * density).ceil().max(1.) as u32;
        let mut samples = Vec::new();
        for y in 0..h {
            let py = f32::from(b.top()) + (y as f32 + 0.5) * height / h as f32;
            for x in 0..w {
                let px = f32::from(b.left()) + (x as f32 + 0.5) * width / w as f32;
                if let Some(mut receiver) = layout.receiver(px, py, art) {
                    receiver.pixel = y * w + x;
                    samples.push(receiver);
                }
            }
        }
        Self {
            layout,
            size: [w, h],
            samples,
        }
    }
    fn shade(&self, light: &Light) -> image::RgbaImage {
        let colors = palette(light);
        let mut out = image::RgbaImage::new(self.size[0], self.size[1]);
        for r in &self.samples {
            let mut energy = [0.; 3];
            r.horizontal.add(&colors, &mut energy);
            r.vertical.add(&colors, &mut energy);
            r.reflection.add(&colors, &mut energy);
            let color: Color = std::array::from_fn(|k| {
                let incident = energy[k].sqrt();
                (incident * (r.tint[k] as f32 / 255.) * 0.83).min(255.) as u8
            });
            let peak = *color.iter().max().unwrap_or(&0);
            if peak == 0 {
                continue;
            }
            let i = r.pixel as usize * 4;
            let [a, b, c] = std::array::from_fn(|k| {
                let base = u32::from(r.base[k]);
                (base + u32::from(color[k]) * (255 - base) / u32::from(peak)) as u8
            });
            out.as_mut()[i..i + 4].copy_from_slice(&[a, b, c, peak]);
        }
        out
    }
}

#[derive(Default)]
pub(super) struct Cache {
    map: Option<Map>,
    #[cfg(target_family = "wasm")]
    projection: Option<display::Projection>,
    lit: Option<(Rc<Light>, Arc<RenderImage>)>,
}
impl Cache {
    pub(super) fn paint(
        &mut self,
        layout: Layout,
        frame: Frame,
        art: Option<&RenderImage>,
        window: &mut Window,
    ) {
        let changed = self.map.as_ref().is_none_or(|m| m.layout != layout);
        if changed {
            self.map = Some(Map::bake(layout, art));
        }
        let Some(map) = self.map.as_ref() else { return };
        let light = match frame {
            Frame::Pixels(light) => {
                #[cfg(target_family = "wasm")]
                {
                    self.projection = None;
                }
                light
            }
            #[cfg(target_family = "wasm")]
            Frame::Display(video, stamp) => {
                if changed || self.projection.is_none() {
                    self.projection = display::Projection::new(map);
                }
                if let Some(projection) = &mut self.projection {
                    projection.paint(&video, stamp, map);
                }
                return;
            }
        };
        if changed || self.lit.as_ref().is_none_or(|(prev, _)| prev != &light) {
            let image = image_for(map.shade(&light));
            if let Some((_, old)) = self.lit.replace((light, image)) {
                let _ = window.drop_image(old);
            }
        }
        if let Some((_, img)) = &self.lit {
            let b = map.layout.bounds;
            let _ = window.paint_image(b, b, Default::default(), img.clone(), 0, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn panel() -> Layout {
        Layout {
            scene: Cabinet::Cinema,
            fixture: Fixture {
                size: [540., 380.],
                offset: [0.; 2],
                panel: true,
            },
            center: [500., 490.],
            bounds: Bounds::new(Default::default(), size(px(1000.), px(1000.))),
            plate: [0., 0., 1000.],
            lamp: [1.; 4],
            textured: false,
        }
    }

    #[test]
    fn den_case_blocks_the_glow_and_the_wall_return_has_a_soft_edge() {
        let mut layout = panel();
        layout.scene = Cabinet::Den;
        layout.fixture.panel = false;
        assert!(layout.receiver(749., 480., None).is_none());
        let spill = |x| {
            let r = layout.receiver(x, 480., None).unwrap();
            f32::from(r.vertical.gain) * f32::from(r.tint[0]) / 255.
        };
        assert_eq!(spill(770.), 0.);
        assert!(spill(774.) < spill(796.));
        assert!(spill(796.) > spill(884.));
    }

    #[test]
    fn strips_light_the_adjacent_wall_and_stop_at_the_fascia() {
        let layout = panel();
        let colors = palette(&Light {
            edges: [[0, 245, 0], [224, 224, 0], [230, 0, 0], [0, 0, 211]].map(|c| [c; N]),
            mirror: [[[0; 3]; N]; REFLECTION],
        });
        let light = |x, y| {
            let r = layout.receiver(x, y, None).unwrap();
            let mut energy = [0.; 3];
            r.horizontal.add(&colors, &mut energy);
            r.vertical.add(&colors, &mut energy);
            energy.map(f32::sqrt)
        };
        let [r, g, b] = light(500., 290.);
        assert!(g > 200. && r == 0. && b == 0.);
        assert!(light(500., 240.)[1] < g);
        assert!(light(222., 490.)[0] > 190.);
        assert!(light(778., 490.)[2] > 190.);
        let [r, g, b] = light(380., 690.);
        assert!(r > 100. && r == g && b == 0.);
        assert!(layout.receiver(380., 711., None).is_none());
        assert!(layout.receiver(500., 490., None).is_none());
    }

    #[test]
    fn polished_surface_mirrors_from_bottom_up_and_the_stand_blocks_light() {
        let layout = panel();
        let sample = |x, y| layout.receiver(x, y, None).unwrap().reflection;
        let near = sample(380., 691.);
        let far = sample(380., 705.);
        assert!(near.gain > sample(500., 691.).gain * 2);
        assert!(near.row >= MIRROR as u8 && far.row > near.row);
        assert!(far.index < sample(620., 705.).index);
        assert_eq!(sample(380., 681.).gain, 0);
        for scene in [Cabinet::Den, Cabinet::Loft, Cabinet::Parlor] {
            let layout = Layout { scene, ..panel() };
            assert!(layout.receiver(410., 726., None).is_none());
        }
    }
}
