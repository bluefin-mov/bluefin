//! Choose a neutral field from the visible ink of a title or station mark.
//! RenderImage owns BGRA pixels. Keep neither the artwork nor its URL here.
use super::*;

#[derive(Clone, Copy)]
struct Sample {
    color: u32,
    cutout: bool,
}

fn linear(v: u8) -> f32 {
    let s = f32::from(v) / 255.;
    if s <= 0.04045 {
        s / 12.92
    } else {
        ((s + 0.055) / 1.055).powf(2.4)
    }
}

fn light(r: u8, g: u8, b: u8) -> f32 {
    0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
}

fn sample(bytes: &[u8]) -> Sample {
    // Transparent margins must not vote for black. Weight antialiasing by
    // coverage, and cap contrast credit so a few highlights cannot dominate.
    let mut ink = 0.;
    let mut clear = 0;
    let mut count = 0;
    let mut scores = [0.; 3];
    let colors = [NAVY, SILVER, material::PAPER];
    let levels = colors.map(|c| light((c >> 16) as u8, (c >> 8) as u8, c as u8));
    let stride = (bytes.len() / 4).div_ceil(1024).max(1);
    for p in bytes.chunks_exact(4).step_by(stride) {
        count += 1;
        if p[3] < 32 {
            clear += 1;
            continue;
        }
        let alpha = f32::from(p[3]) / 255.;
        let l = light(p[2], p[1], p[0]);
        ink += alpha;
        for (score, bg) in scores.iter_mut().zip(levels) {
            let fg = bg + (l - bg) * alpha;
            let contrast = (fg.max(bg) + 0.05) / (fg.min(bg) + 0.05);
            *score += alpha * contrast.min(4.5);
        }
    }
    let [dark, silver, paper] = scores;
    let color = if dark >= paper && dark >= silver {
        NAVY
    } else if silver >= paper * 0.98 {
        SILVER
    } else {
        material::PAPER
    };
    Sample {
        color,
        cutout: ink > 0. && clear * 20 >= count,
    }
}

// A bounded direct-mapped cache also covers art owned by attached libraries.
// Adjacent repaints and changes of theme reuse the source sample.
fn inspect(art: &RenderImage) -> Sample {
    const SLOTS: usize = 256;
    thread_local! {
        static CACHE:std::cell::RefCell<[Option<(usize,Sample)>;SLOTS]>=const {std::cell::RefCell::new([None;SLOTS])};
    }
    CACHE.with_borrow_mut(|cache| {
        let id = art.id.0;
        let slot = &mut cache[id % SLOTS];
        if let Some((key, value)) = *slot
            && key == id
        {
            return value;
        }
        let value = sample(art.as_bytes(0).unwrap_or_default());
        *slot = Some((id, value));
        value
    })
}

pub(crate) fn background(art: &RenderImage) -> u32 {
    inspect(art).color
}

fn plate(art: Arc<RenderImage>, color: u32, w: f32, h: f32, r: f32) -> gpui::Div {
    let pad = (h.min(w) * 0.105).min(18.);
    div()
        .flex_none()
        .w(px(w))
        .h(px(h))
        .rounded(px(r))
        .bg(rgb(color))
        .flex()
        .items_center()
        .justify_center()
        .overflow_hidden()
        .child(
            img(art)
                .w(px(w - 2. * pad))
                .h(px(h - 2. * pad))
                .object_fit(ObjectFit::Contain),
        )
}

pub(super) fn heading(art: Arc<RenderImage>, width: f32, height: f32) -> gpui::Div {
    let color = background(&art);
    plate(art, color, width, height, (height * 0.16).min(14.))
}

pub(crate) fn card(art: Arc<RenderImage>, w: f32, h: f32, r: f32) -> gpui::AnyElement {
    let field = inspect(&art);
    if field.cutout {
        plate(art, field.color, w, h, r)
            .absolute()
            .top_0()
            .left_0()
            .into_any_element()
    } else {
        fitted(art, w, h).rounded(px(r)).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn transparent_margins_do_not_choose_the_backing() {
        for (ink, bg) in [
            ([0, 0, 0, 255], SILVER),
            ([255, 255, 255, 255], NAVY),
            ([5, 9, 33, 255], SILVER),
            ([0, 210, 245, 255], NAVY),
        ] {
            let mut pixels = vec![255, 255, 255, 0].repeat(99);
            pixels.extend(ink);
            let mark = sample(&pixels);
            assert_eq!(mark.color, bg);
            assert!(mark.cutout);
        }
        assert!(!sample(&[0, 0, 0, 0]).cutout);
        assert!(!sample(&[0, 0, 0, 255, 255, 255, 255, 255]).cutout);
        let mixed = sample(&[0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 255, 255, 0, 0, 0, 0]);
        assert_ne!(mixed.color, NAVY);
    }
}
