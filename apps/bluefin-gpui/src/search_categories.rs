//! Category shortcuts are local. Drawing and keyboard movement share the same
//! grid, including the partially filled last row on wide screens.
use super::*;

const CATEGORIES: [(Shelf, &str); 10] = [
    (Shelf::Movies, "Movies"),
    (Shelf::Series, "TV Shows"),
    (Shelf::Music, "Music"),
    (Shelf::Live, "Channels"),
    (Shelf::Podcasts, "Podcasts"),
    (Shelf::Books, "Books"),
    (Shelf::Audiobooks, "Audiobooks"),
    (Shelf::Sports, "Sports"),
    (Shelf::YouTube, "YouTube"),
    (Shelf::Collections, "Collections"),
];

fn columns(width: f32) -> usize {
    if width < 278. {
        1
    } else if width < 590. {
        2
    } else if width < 930. {
        3
    } else {
        5
    }
}

fn destination(index: usize) -> Shelf {
    match CATEGORIES[index].0 {
        Shelf::Live => Shelf::Guide,
        shelf => shelf,
    }
}

// All paths are drawn in local coordinates. Nothing is fetched just to show
// a search category. The label has a dedicated baseline below the artwork.
fn illustration(shelf: Shelf) -> (u32, u32, gpui::Svg) {
    let (a, b, strokes) = match shelf {
        Shelf::Movies => (
            0x23305a,
            0x677abe,
            "M9 22h62v36H9zM9 22l-1-12 60-8 2 12L9 22M22 8l10 10M44 5l10 10M9 32h62M34 39v12l12-6z",
        ),
        Shelf::Series => (
            0x113758,
            0x388ba3,
            "M16 8h48Q73 8 73 17v27q0 8-9 8H16q-9 0-9-8V17q0-9 9-9zM26 59h28M35 21v18l16-9z",
        ),
        Shelf::Music => (
            0x352655,
            0x936bb6,
            "M45 36V7L69 2v28M45 15l24-5M45 36c0 9-17 11-17 3s17-11 17-3M69 30c0 9-17 11-17 3s17-11 17-3M31 9a25 25 0 1 0 20 36M30 18a16 16 0 1 0 8 30",
        ),
        Shelf::Live => (
            0x123753,
            0x4370a3,
            "M33 32a7 7 0 1 0 14 0 7 7 0 1 0-14 0M27 18a19 19 0 0 0 0 28M53 18a19 19 0 0 1 0 28M20 10a30 30 0 0 0 0 44M60 10a30 30 0 0 1 0 44M38 39l-6 21M42 39l6 21M35 51h10",
        ),
        Shelf::Podcasts => (
            0x3c285d,
            0x7667b3,
            "M28 14a12 12 0 0 1 24 0v14a12 12 0 0 1-24 0zM19 24v4a21 21 0 0 0 42 0v-4M40 49v10M29 59h22M28 17h7M28 24h7M45 17h7M45 24h7M9 17v16M71 17v16",
        ),
        Shelf::Books => (
            0x193e4c,
            0x459591,
            "M40 17C30 8 19 6 5 8v43c16-2 23 0 35 8 12-8 19-10 35-8V8c-14-2-25 0-35 9v42M14 18q10-1 18 5M14 27q10-1 18 5M14 36q10-1 18 5M48 23q8-6 18-5M48 32q8-6 18-5M48 41q8-6 18-5",
        ),
        Shelf::Audiobooks => (
            0x313055,
            0x6576ad,
            "M11 39v-7a29 29 0 1 1 58 0v7M23 34H12c-10 0-10 23 0 23h11zM57 34h11c10 0 10 23 0 23H57zM32 29v10M40 21v26M48 27v14",
        ),
        Shelf::Sports => (
            0x0e3d50,
            0x418aab,
            "M12 32a28 28 0 1 0 56 0 28 28 0 1 0-56 0M12 32h56M40 4v56M20 12c15 10 15 30 0 40M60 12C45 22 45 42 60 52",
        ),
        Shelf::YouTube => (
            0x442d55,
            0x96658e,
            "M19 11Q40 8 61 11c10 1 11 6 11 21s-1 20-11 21q-21 3-42 0C9 52 8 47 8 32s1-20 11-21zM34 21v22l19-11z",
        ),
        _ => (
            0x223955,
            0x687fa1,
            "M17 14h46M24 6h32M14 22h52q7 0 7 7v22q0 7-7 7H14q-7 0-7-7V29q0-7 7-7zM21 32v16M30 32v16M39 32v16M49 32l8 16",
        ),
    };
    let icon = gpui::svg().data(format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 80 64"><g transform="rotate(-9 40 32) scale(.86) translate(6 5)"><path d="{strokes}" stroke="black" stroke-width="3.3" stroke-linejoin="round" stroke-linecap="round" fill="none"/></g></svg>"#).as_bytes());
    (a, b, icon)
}

impl Bluefin {
    pub(super) fn category_grid(&self) -> bool {
        self.shelf == Shelf::Search
            && self.parent.is_none()
            && self.query.trim().is_empty()
            && self.finder.scope == search::Scope::All
    }

    pub(super) fn category_key(&mut self, key: &str, stage: cinema::Stage) -> bool {
        if !self.category_grid() || self.finder.cursor.is_some() {
            return false;
        }
        let cols = columns(stage.width);
        let last = CATEGORIES.len() - 1;
        let i = self.selected.min(last);
        let next = match key {
            "down" => {
                if i / cols == last / cols {
                    i
                } else {
                    (i + cols).min(last)
                }
            }
            "up" if i >= cols => i - cols,
            "up" => return false,
            "left" if i % cols == 0 => {
                self.in_menu = true;
                return true;
            }
            "left" => i - 1,
            "right" => {
                if i % cols + 1 == cols {
                    i
                } else {
                    (i + 1).min(last)
                }
            }
            "enter" | "space" => {
                self.browse(destination(i));
                return true;
            }
            "back" | "escape" | "tab" => {
                self.in_menu = true;
                return true;
            }
            _ => return false,
        };
        self.selected = next;
        // The header and each category row are siblings on the main scroller.
        self.scroll.scroll_to_item(2 + next / cols);
        true
    }

    pub(super) fn search_shortcuts(
        &self,
        mut list: gpui::Stateful<gpui::Div>,
        width: f32,
        ink: u32,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let cols = columns(width);
        let h = (width / cols as f32 * 0.54).clamp(88., 132.);
        let art_height = h - 40.;
        let highlight = !cfg!(target_os = "tvos")
            && !self.in_menu && !self.searching && self.finder.cursor.is_none();
        list = list.child(
            div()
                .flex_none()
                .text_lg()
                .font_weight(FontWeight::SEMIBOLD)
                .child("Browse by category"),
        );
        for (row_index, chunk) in CATEGORIES.chunks(cols).enumerate() {
            let mut row = div().flex().gap_3().flex_none();
            for (col, &(shelf, title)) in chunk.iter().enumerate() {
                let i = row_index * cols + col;
                let (start, end, art) = illustration(shelf);
                let selected = highlight && self.selected == i;
                row = row.child(
                    div()
                        .id(("shortcut", shelf as usize))
                        .cursor_pointer()
                        .relative()
                        .overflow_hidden()
                        .flex_1()
                        .min_w_0()
                        .h(px(h))
                        .rounded(px(18.))
                        .border_2()
                        .border_color(if selected { rgb(ink) } else { rgba(0) })
                        .bg(linear_gradient(
                            55.,
                            linear_color_stop(rgb(start), 0.),
                            linear_color_stop(rgb(end), 1.),
                        ))
                        .hover(|s| s.border_color(rgb(material::LILAC)))
                        .active(|s| s.opacity(0.8))
                        .child(
                            art.absolute()
                                .top(px(3.))
                                .right(px(5.))
                                .w(px(art_height * 1.25))
                                .h(px(art_height))
                                .text_color(rgba(0xeaf1ffbb)),
                        )
                        .child(
                            div()
                                .absolute()
                                .bottom(px(10.))
                                .left_3()
                                .right_2()
                                .truncate()
                                .font_weight(FontWeight::BOLD)
                                .text_size(px(if width / cols as f32 > 168. { 18. } else { 16. }))
                                .text_color(rgb(0xffffff))
                                .child(title),
                        )
                        .on_click(cx.listener(move |v, _, _, cx| {
                            v.browse(destination(i));
                            v.changed(cx);
                        })),
                );
            }
            for _ in chunk.len()..cols {
                row = row.child(div().flex_1().min_w_0());
            }
            list = list.child(row);
        }
        list
    }
}
