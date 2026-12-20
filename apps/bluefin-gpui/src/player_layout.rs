//! Values shared by the GPUI dock and hosts that display a protected decoder plane.
pub const PREVIEW_WIDTH: f32 = 80.;
pub const PREVIEW_HEIGHT: f32 = 45.;
pub const BAR_HEIGHT: f32 = 62.;
pub const BAR_LIMIT: f32 = 580.;
pub const NAV_CLEARANCE: f32 = 74.;

pub const HUES: [u32; 5] = [0xffa75b, 0x66dbda, 0x939eff, 0xff8f95, 0xe6f1ff];

// Local wall clock only. No location, account or smart-home access.
pub fn white_at(minute: u32) -> u32 {
    let points = [
        (0, 0xff8a3a_u32),
        (330, 0xff8a3a),
        (420, HUES[0]),
        (600, 0xffdec1),
        (780, 0xfff4ea),
        (960, 0xffe3cb),
        (1170, HUES[0]),
        (1350, 0xff8a3a),
        (1440, 0xff8a3a),
    ];
    for pair in points.windows(2) {
        let ((start, a), (end, b)) = (pair[0], pair[1]);
        if minute <= end {
            let f = (minute - start) as f32 / (end - start) as f32;
            let t = f * f * (3. - 2. * f);
            let blend = |shift: u32| {
                let value = |v: u32| ((v >> shift) & 255) as f32;
                ((value(a) * (1. - t) + value(b) * t).round() as u32) << shift
            };
            return blend(16) | blend(8) | blend(0);
        }
    }
    HUES[0]
}
