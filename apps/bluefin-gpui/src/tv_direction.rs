//! Directional focus uses the rectangles the viewer sees, in logical points.
//! A narrow row may have fewer columns. Keep the original horizontal aim when
//! crossing it, so the return trip lands on the same poster.
use gpui::{Bounds, Pixels};

#[derive(Clone, Copy, Debug)]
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

    fn rect(x: f32, y: f32, w: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(w), px(70.)))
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
