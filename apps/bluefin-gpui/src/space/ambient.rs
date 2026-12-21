use super::geometry;
pub(crate) fn uniforms(
    id: usize,
    now: f64,
    daylight: [f32; 8],
    manhattan: &std::cell::Cell<(i64, geometry::sky::Uniforms)>,
    reduced: bool,
    flame: [f32; 8],
) -> geometry::sky::Uniforms {
    let mut sky = if id == 5 {
        // Recheck UTC at presentation, including the first frame after
        // waking a suspended tab. Keep orbit math out of the frame loop.
        let (last, cached) = manhattan.get();
        let tick = now.floor() as i64;
        if tick == last {
            cached
        } else {
            let updated = geometry::sky::new_york(now);
            manhattan.set((tick, updated));
            updated
        }
    } else {
        let mut local = [0.; geometry::sky::WORDS];
        local[..8].copy_from_slice(&daylight);
        local[9] = -1.;
        local[11] = 0.0045;
        geometry::sky::local_sun(&mut local, now);
        local[40..43].fill(1.);
        local[43] = local[5];
        local[68..72].fill(1.);
        local
    };
    if id == 5 {
        sky[60..68].copy_from_slice(&flame);
    }
    if matches!(id, 2 | 5) {
        // Common period of the 1024 s water cycle and both beacon
        // intervals (2 s red, 1.5 s white). Reserve -1 for steady lamps.
        sky[24] = if reduced {
            -1.
        } else {
            now.rem_euclid(3072.) as f32
        };
        if id == 5 {
            let seconds = sky[24].max(0.).rem_euclid(1024.);
            let (fleet, lamps) = sky[72..].split_at_mut(geometry::marine::PASSAGES.len() * 4);
            for (i, ship) in geometry::marine::PASSAGES.iter().enumerate() {
                fleet[4 * i..4 * i + 4].copy_from_slice(&ship.pose(seconds));
                lamps[4 * i..4 * i + 4].copy_from_slice(&ship.lamps);
            }
        }
        sky[25] = sky[23];
        sky[26] = geometry::sky::lighting_hour(now);
    }
    sky
}
