//! Directional focus uses the rectangles the viewer sees, in logical points.
//! A narrow row may have fewer columns. Keep the original horizontal aim when
//! crossing it, so the return trip lands on the same poster.
use gpui::{Bounds, Pixels, px};

// Coordinates include the old scroll offset. A feature button can be fully
// visible while its title and artwork are still above the viewport.
pub(super) fn reveal_axis(
    lo: Pixels,
    hi: Pixels,
    start: Pixels,
    end: Pixels,
    pos: Pixels,
    limit: Pixels,
    show_start: bool,
) -> Pixels {
    let margin = px(8.);
    if show_start && hi - pos <= end {
        return px(0.);
    }
    let adjust = if hi - lo > end - start - margin * 2. || lo < start + margin {
        start + margin - lo
    } else {
        (end - margin - hi).min(px(0.))
    };
    (pos + adjust).clamp(-limit, px(0.))
}

#[derive(Default)]
pub(super) struct Cadence(Option<(Direction, std::time::Instant)>);

impl Cadence {
    // Observe the focus engine's actual pace. Never synthesize an extra
    // direction, predict swipe velocity or continue once the remote stops.
    pub fn step(&mut self, direction: Direction, now: std::time::Instant) -> bool {
        let previous = self.0.take();
        if !direction.vertical() {
            return false;
        }
        self.0 = Some((direction, now));
        previous.is_some_and(|(key, at)| {
            key == direction
                && now.saturating_duration_since(at) < std::time::Duration::from_millis(170)
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Direction {
    Left,
    Right,
    Up,
    Down,
}

impl Direction {
    pub fn parse(key: &str) -> Option<Self> {
        match key {
            "left" => Some(Self::Left),
            "right" => Some(Self::Right),
            "up" => Some(Self::Up),
            "down" => Some(Self::Down),
            _ => None,
        }
    }

    pub fn vertical(self) -> bool {
        matches!(self, Self::Up | Self::Down)
    }

    pub fn score(self, from: Bounds<Pixels>, to: Bounds<Pixels>, aim: f32) -> Option<f32> {
        let project = |r: Bounds<Pixels>| -> (f32, f32, f32, f32) {
            let (l, t, r, b) = (
                r.left().into(),
                r.top().into(),
                r.right().into(),
                r.bottom().into(),
            );
            match self {
                Self::Down => (t, b, l, r),
                Self::Up => (-b, -t, l, r),
                Self::Right => (l, r, t, b),
                Self::Left => (-r, -l, t, b),
            }
        };
        let (_, end, start, stop) = project(from);
        let (near, _, a, b) = project(to);
        // Don't count a nested button (e.g. an Info icon) as another card.
        // Horizontal moves stay on the same row, even at its trailing edge.
        if near < end - 2. || (!self.vertical() && a.max(start) >= b.min(stop)) {
            return None;
        }
        let center = if self.vertical() {
            aim
        } else {
            (start + stop) / 2.
        };
        let gap = (a - center).max(center - b).max(0.);
        Some(
            (near - end).max(0.)
                + gap.min(96.) * 0.6
                + gap * 0.015
                + ((a + b) / 2. - center).abs() * 0.002,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{point, px, size};

    #[test]
    fn fast_vertical_navigation_stops_on_pause_reversal_or_horizontal_input() {
        let mut cadence = Cadence::default();
        let start = std::time::Instant::now();
        let mut press = |d, ms| cadence.step(d, start + std::time::Duration::from_millis(ms));
        use Direction::*;
        assert!(!press(Down, 0));
        assert!(!press(Down, 240));
        assert!(press(Down, 360));
        assert!(press(Down, 440));
        assert!(!press(Up, 520));
        assert!(press(Up, 630));
        assert!(!press(Left, 725));
        assert!(!press(Up, 805));
        assert!(!press(Up, 1090));
    }

    fn rect(x: f32, y: f32, w: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(w), px(70.)))
    }

    #[test]
    fn returning_to_the_feature_restores_the_page_origin_without_hiding_the_button() {
        let reveal = |top: f32, offset: f32, header: bool| {
            reveal_axis(
                px(top + offset),
                px(top + offset + 50.),
                px(22.),
                px(778.),
                px(offset),
                px(3000.),
                header,
            )
        };
        // Same button, first just inside the viewport, then far above it.
        assert_eq!(reveal(620., -550., true), px(0.));
        assert_eq!(reveal(620., -2100., true), px(0.));
        // An unrelated shelf keeps its place. A very tall header still
        // leaves the button visible, even when the whole image cannot fit.
        assert_eq!(reveal(620., -550., false), px(-550.));
        assert_eq!(reveal(920., -2100., true), px(-890.));
        assert_eq!(reveal(920., 0., false), px(-200.));
    }

    #[test]
    fn horizontal_edges_do_not_leak_to_adjacent_rows_or_nested_icons() {
        let here = rect(90., 80., 140.);
        for (key, x) in [("left", 0.), ("right", 240.)] {
            let d = Direction::parse(key).unwrap();
            assert!(d.score(here, rect(x, 80., 80.), 0.).is_some());
            assert!(d.score(here, rect(x, 160., 80.), 0.).is_none());
            assert!(d.score(here, rect(174., 80., 44.), 0.).is_none());
        }
    }

    #[test]
    fn remembered_column_survives_a_single_wide_row() {
        for (d, y) in [(Direction::Down, 160.), (Direction::Up, 0.)] {
            let here = rect(0., 80., 900.);
            let score = |x| d.score(here, rect(x, y, 130.), 790.).unwrap();
            assert!(score(720.) < score(420.));
            assert!(score(420.) < score(0.));
        }
    }
}
