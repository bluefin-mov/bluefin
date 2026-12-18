//! Still surfaces are shaded on a change of light, size or artwork only.
//! GPUI composites the resulting textures with the moving dials and player.
use super::*;
use image::{Rgba, RgbaImage};

#[derive(Default)]
pub(super) struct Environment {
    pub desk: std::rc::Rc<std::cell::Cell<f32>>,
    pub scene: Option<cabinets::Cabinet>,
}

fn replace<K: PartialEq>(
    slot: &mut Option<(K, Arc<RenderImage>)>,
    key: K,
    w: &mut Window,
    render: impl FnOnce() -> RgbaImage,
) -> Arc<RenderImage> {
    if let Some((previous, image)) = slot
        && *previous == key
    {
        return image.clone();
    }
    let image = image_for(render());
    if let Some((_, old)) = slot.replace((key, image.clone())) {
        let _ = w.drop_image(old);
    }
    image
}

fn grain(x: u32, y: u32) -> f32 {
    let n = x.wrapping_mul(0x1f123bb5) ^ y.wrapping_mul(0x9e3779b9);
    ((n ^ (n >> 16)).wrapping_mul(0x45d9f3b) >> 24) as f32 / 255. - 0.5
}

impl Environment {
    // Square plate in viewport coordinates, anchored to the cabinet feet.
    // Lighting and artwork must use exactly the same crop on rotation.
    pub(super) fn plate(
        scene: cabinets::Cabinet,
        contact_y: f32,
        width: f32,
        height: f32,
    ) -> [f32; 3] {
        use cabinets::Cabinet;
        let contact = match scene {
            Cabinet::Den => 0.645,
            Cabinet::Parlor => 0.684,
            Cabinet::Loft => 0.679,
            _ => 0.69,
        };
        let desk = contact_y.clamp(0.16, 1.) * height;
        let side = width.max(desk / contact);
        [(width - side) * 0.5, desk - side * contact, side]
    }

    pub fn wall(
        &self,
        light: [f32; 4],
        cabinets: &mut cabinets::Cabinets,
        w: &Window,
        cx: &mut Context<Bluefin>,
    ) -> gpui::Div {
        use cabinets::Cabinet;
        let scene = self.scene.unwrap_or(Cabinet::Den);
        if matches!(scene, Cabinet::Auditorium) {
            cabinets.load(scene, cx);
            return div().absolute().inset_0().bg(rgb(0x030408));
        }
        cabinets.load(scene, cx);
        cabinets.load(Cabinet::Nocturne, cx);
        // The calibrated contact line keeps the top of the console under
        // the cabinet feet without stretching the room on rotation.
        let area = w.viewport_size();
        let [left, top, side] = Self::plate(
            scene,
            self.desk.get(),
            area.width.into(),
            area.height.into(),
        );
        let power = light[3];
        let warm = light[1] < 0.69 && light[2] < 0.41;
        let shade = ((1. - power) * 166. + 22.) as u32;
        let mut layer = div()
            .absolute()
            .inset_0()
            .overflow_hidden()
            .bg(rgb(0x08090e));
        if let Some(image) = cabinets.image(scene) {
            layer = layer.child(
                div()
                    .absolute()
                    .top(px(top))
                    .left(px(left))
                    .size(px(side))
                    .child(img(image).size_full().object_fit(ObjectFit::Contain))
                    .when_some(cabinets.image(Cabinet::Nocturne), |d, art| {
                        let (x, y, width, rim) = match scene {
                            Cabinet::Den => (0.544, -0.012, 0.397, 0x725635),
                            Cabinet::Parlor => (0.528, 0.097, 0.309, 0xbd9054),
                            Cabinet::Loft => (0.456, 0.148, 0.336, 0x241910),
                            _ => (0.5, 0.127, 0.373, 0x7d7466),
                        };
                        d.child(
                            div()
                                .absolute()
                                .left(px((x - width / 2.) * side))
                                .top(px(y * side))
                                .w(px(width * side))
                                .h(px(width * side * 0.5))
                                .border(px(side * 0.004))
                                .border_color(rgb(rim))
                                .shadow_lg()
                                .child(img(art).size_full().object_fit(ObjectFit::Cover)),
                        )
                    })
                    .child(div().absolute().inset_0().bg(linear_gradient(
                        180.,
                        linear_color_stop(rgba(0x08090e00), 0.72),
                        linear_color_stop(rgb(0x08090e), 1.),
                    ))),
            );
        }
        let tint = if warm {
            0xfda75b
        } else {
            ((light[0] * 210.) as u32) << 16
                | ((light[1] * 226.) as u32) << 8
                | ((light[2] * 255.) as u32)
        };
        let tint_strength = (power * if warm { 12. } else { 96. }) as u32;
        layer
            .child(div().absolute().inset_0().bg(rgba(0x03071300 | shade)))
            .child(div().absolute().inset_0().bg(linear_gradient(
                150.,
                linear_color_stop(rgba((tint << 8) | tint_strength), 0.),
                linear_color_stop(rgba((tint << 8) | (tint_strength / 5)), 0.9),
            )))
            .child(div().absolute().inset_0().bg(linear_gradient(
                180.,
                linear_color_stop(rgba(0x02060c00), 0.52),
                linear_color_stop(rgba(0x03091094), 1.),
            )))
    }
}
#[derive(Default)]
pub(crate) struct Sleeve {
    source: Option<std::sync::Weak<RenderImage>>,
    cache: Option<([u32; 6], Arc<RenderImage>)>,
}

impl Sleeve {
    pub fn texture(
        &mut self,
        art: Option<&Arc<RenderImage>>,
        name: &str,
        side: f32,
        lamp: [f32; 4],
        w: &mut Window,
    ) -> Arc<RenderImage> {
        let source = art.map(Arc::downgrade);
        let changed = match (&source, &self.source) {
            (Some(a), Some(b)) => !a.ptr_eq(b),
            (None, None) => false,
            _ => true,
        };
        if changed && let Some((_, image)) = self.cache.take() {
            let _ = w.drop_image(image);
        }
        self.source = source;
        let width = (side * w.scale_factor()).ceil().clamp(120., 768.) as u32;
        let [r, g, b, p] = lamp.map(f32::to_bits);
        let seed = name
            .bytes()
            .fold(0u32, |a, v| a.wrapping_mul(31).wrapping_add(v as u32));
        replace(&mut self.cache, [width, r, g, b, p, seed], w, || {
            let data = art.and_then(|image| {
                let size = image.size(0);
                Some((
                    image.as_bytes(0)?,
                    size.width.0 as usize,
                    size.height.0 as usize,
                ))
            });
            jacket(width, data, seed, lamp)
        })
    }
}

pub(super) fn print(data: Option<(&[u8], usize, usize)>, u: f32, v: f32, seed: u32) -> [f32; 3] {
    if let Some((bytes, w, h)) = data
        && w > 0
        && h > 0
    {
        // RenderImage stores BGRA. Fit non-square scans inside the jacket.
        let side = w.max(h) as f32;
        let x = (u - 0.5) * side + (w as f32 - 1.) * 0.5;
        let y = (v - 0.5) * side + (h as f32 - 1.) * 0.5;
        if x < -0.5 || y < -0.5 || x >= w as f32 - 0.5 || y >= h as f32 - 0.5 {
            return [22., 26., 31.];
        }
        let (x0, y0) = (x as usize, y as usize);
        let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
        let (fx, fy) = (x.max(0.).fract(), y.max(0.).fract());
        return [2, 1, 0].map(|k| {
            let at = |i, j| bytes[(j * w + i) * 4 + k] as f32;
            let row = |j| at(x0, j) * (1. - fx) + at(x1, j) * fx;
            row(y0) * (1. - fy) + row(y1) * fy
        });
    }
    // Original abstract print when a track carries no cover.
    let r = ((u - 0.5).powi(2) + (v - 0.5).powi(2)).sqrt();
    if r < 0.011 {
        return [22., 23., 29.];
    }
    if r < 0.145 {
        return [228., 163., 91.];
    }
    if r < 0.39 {
        let a = 18. + 9. * (r * 406.).sin();
        return [a, a + 6., a + 14.];
    }
    let tint = 35. + (seed % 65) as f32;
    [tint, 147., 176.].map(|c| c * (1.27 - v * 0.69 - u * 0.3))
}

// Perspective ray intersection with the front and spine of a folded LP
// jacket and a separate disc 5 mm behind the print. Units are jacket widths.
fn jacket(width: u32, data: Option<(&[u8], usize, usize)>, seed: u32, lamp: [f32; 4]) -> RgbaImage {
    let height = (width as f32 * 0.86).ceil() as u32;
    let (sin, cos) = 0.315_f32.sin_cos();
    let pixel = 1.33 / width as f32;
    RgbaImage::from_fn(width, height, |x, y| {
        let sx = (x as f32 + 0.5) * pixel - 0.568;
        let sy = (y as f32 + 0.5) * pixel - 0.572;
        let t = 3.1 / (3.1 * cos - sx * sin);
        let u = sx * t + 0.5;
        let v = sy * t * cos + 0.5;
        let noise = grain(x, y);
        let mut color = [0, 0, 0, 255];
        let front = (0.0..=1.).contains(&u) && (0.0..=1.).contains(&v);
        let (base, power, spec) = if front {
            let edge = u.min(1. - u).min(v.min(1. - v));
            let crease = (1. - (u - 0.021).abs() * 180.).max(0.);
            let shine = (1. - (u + 0.45 * v - 0.32).abs() * 2.4).max(0.);
            let highlight = shine * shine * 21. + (1. - edge * 270.).max(0.) * 56.;
            (
                print(data, u, v, seed),
                1.16 - 0.28 * u - 0.26 * v - 0.2 * crease,
                highlight,
            )
        } else if u < 0. && u > -0.011 && (0.0..1.).contains(&v) {
            ([116., 106., 85.], 0.66, 13.)
        } else {
            let depth = 0.016;
            let dx =
                (sx * (3.1 + cos * depth) + 3.1 * sin * depth) / (3.1 * cos - sx * sin) - 0.282;
            let dy = sy * (1. + (dx + 0.282) * sin / 3.1 + cos * depth / 3.1);
            let r = (dx * dx + dy * dy).sqrt();
            if r > 0.478 || r < 0.166 {
                return Rgba([0; 4]);
            }
            let band = (1. - (dy + 0.46 * dx).abs() * 7.).max(0.);
            let groove = 0.7 + 0.3 * (r * width as f32 * 1.5).sin();
            let spec = if r > 0.47 {
                45.
            } else {
                groove * (9. + 90. * band * band)
            };
            (
                [15., 20., 29.],
                0.62,
                spec * (1. - (1.016 - u).max(0.) * 45.).max(0.),
            )
        };
        for k in 0..3 {
            let key = lamp[3] * (0.49 + 0.86 * lamp[k] * lamp[k]) * power;
            color[k] = (base[k] * (0.38 + key).sqrt()
                + spec * (0.18 + lamp[3] * lamp[k])
                + noise * 4.) as u8;
        }
        Rgba(color)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn jacket_preserves_channel_order_and_scan_shape() {
        let pixels = [0, 0, 255, 255, 255, 0, 0, 255];
        let art = Some((&pixels[..], 2, 1));
        assert_eq!(print(art, 0.25, 0.5, 0), [255., 0., 0.]);
        assert_eq!(print(art, 0.75, 0.5, 0), [0., 0., 255.]);
        assert_eq!(print(art, 0.5, 0.03, 0), [22., 26., 31.]);
    }
    #[test]
    fn tungsten_illuminates_paper() {
        let on = room::Room::default().lamp();
        let off = [0.; 4];

        let cover =
            |lamp| *jacket(240, Some((&[180, 180, 180, 255], 1, 1)), 0, lamp).get_pixel(24, 54);
        let sample = [cover(off), cover(on)];
        {
            assert!(sample[1][0] > sample[0][0] + 25);
            assert!(sample[1][0] - sample[0][0] > sample[1][2] - sample[0][2]);
        }
    }
}
