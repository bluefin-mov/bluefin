//! Bounded CPU sampling once per cover. The compositor only moves gradient
//! stops and angles. It never blurs, resizes, or uploads the cover per frame.
use super::*;
use std::sync::Weak;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Palette([u32; 3]);
impl Default for Palette {
    fn default() -> Self {
        Self([0x37477c, 0x1f535d, 0x683863])
    }
}

fn sample(bytes: &[u8], width: usize, height: usize) -> Palette {
    if width == 0
        || height == 0
        || width.checked_mul(height).and_then(|v| v.checked_mul(4)) != Some(bytes.len())
    {
        return Palette::default();
    }
    // Quantize into 64 bins, weighting saturated regions above neutral borders.
    let mut bins = [[0u32; 5]; 64];
    for row in 0..height.min(24) {
        for col in 0..width.min(24) {
            let x = ((2 * col + 1) as u64 * width as u64 / (2 * width.min(24)) as u64) as usize;
            let y = ((2 * row + 1) as u64 * height as u64 / (2 * height.min(24)) as u64) as usize;
            let i = (y * width + x) * 4;
            let (r, g, b) = (bytes[i + 2] as u32, bytes[i + 1] as u32, bytes[i] as u32);
            if bytes[i + 3] < 160 || r.max(g).max(b) < 14 {
                continue;
            }
            let bin = &mut bins[((r >> 6) * 16 + (g >> 6) * 4 + (b >> 6)) as usize];
            bin[0] += 12 + r.max(g).max(b) - r.min(g).min(b);
            bin[1] += 1;
            bin[2] += r;
            bin[3] += g;
            bin[4] += b;
        }
    }
    bins.sort_unstable_by_key(|v| std::cmp::Reverse(v[0]));
    if bins[0][1] == 0 {
        return Palette::default();
    }
    let mut colors = [0; 3];
    for (j, c) in colors.iter_mut().enumerate() {
        let [_, count, r, g, b] = if bins[j][1] == 0 { bins[0] } else { bins[j] };
        let peak = r.max(g).max(b).max(64 * count);
        // Keep even a white cover dark enough beneath white text.
        let scale = [99, 79, 92][j];
        *c = ((12 + r * scale / peak) << 16)
            | ((13 + g * scale / peak) << 8)
            | (21 + b * scale / peak);
    }
    Palette(colors)
}

#[derive(Default)]
pub(super) struct Light {
    cover: Option<Weak<RenderImage>>,
    colors: Palette,
    phase: f32,
    last: Option<f64>,
}
impl Light {
    pub(super) fn update(
        &mut self,
        cover: Option<&Arc<RenderImage>>,
        playing: bool,
        reduced: bool,
    ) {
        let next = cover.map(Arc::downgrade);
        if !match (&self.cover, &next) {
            (Some(a), Some(b)) => a.ptr_eq(b),
            (None, None) => true,
            _ => false,
        } {
            self.colors = cover
                .and_then(|image| {
                    let size = image.size(0);
                    Some(sample(
                        image.as_bytes(0)?,
                        size.width.0 as usize,
                        size.height.0 as usize,
                    ))
                })
                .unwrap_or_default();
            self.cover = next;
        }
        if !playing || reduced {
            self.last = None;
            return;
        }
        let now = motion::now();
        if let Some(previous) = self.last.replace(now) {
            self.phase = (self.phase + (now - previous).clamp(0., 400.) as f32 * 0.00018)
                % (std::f32::consts::TAU * 10.);
        }
    }
    pub(super) fn background(&self) -> gpui::Div {
        let [a, b, c] = self.colors.0;
        let t = self.phase;
        let overlay = |color: u32, angle: f32, stop: f32| {
            div().absolute().inset_0().bg(linear_gradient(
                angle,
                linear_color_stop(rgba((color << 8) | 229), 0.),
                linear_color_stop(rgba(color << 8), stop),
            ))
        };
        div()
            .absolute()
            .inset_0()
            .bg(linear_gradient(
                130. + 55. * t.sin(),
                linear_color_stop(rgb(a), 0.),
                linear_color_stop(rgb(0x090d18), 1.),
            ))
            .child(overlay(
                b,
                242. + 60. * (0.7 * t).cos(),
                0.64 + 0.18 * (t * 1.3).sin(),
            ))
            .child(overlay(
                c,
                42. + 53. * (1.1 * t).cos(),
                0.56 + 0.15 * (t * 0.8).cos(),
            ))
            .child(overlay(0x070b14, 0., 0.72))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn album_light_samples_bgra_and_rejects_bad_buffers() {
        let red = sample(&[0, 0, 255, 255], 1, 1).0[0];
        assert!((red >> 16) > (red & 255));
        assert_eq!(sample(&[255, 0, 0, 0], 1, 1), Palette::default());
        assert_eq!(sample(&[0; 4], usize::MAX, 2), Palette::default());
        assert_eq!(sample(&[0; 4], 2, 2), Palette::default());
        for c in sample(&[255; 4], 1, 1).0 {
            assert!((c & 255) <= 120 && c >> 16 <= 120 && (c >> 8) & 255 <= 120);
        }
    }
    #[test]
    fn album_light_freezes_when_paused_or_motion_reduced() {
        let mut light = Light::default();
        light.update(None, true, false);
        light.update(None, false, false);
        assert!(light.last.is_none());
        let t = light.phase;
        light.update(None, true, true);
        assert!(light.last.is_none());
        assert_eq!(t, light.phase);
    }
}
