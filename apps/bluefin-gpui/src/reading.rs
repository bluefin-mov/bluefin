//! Complete public texts. Keep one verified copy and index the pages into it.
use super::*;
use gpui::{IndentAdjustment, LineFragment, LineWrapper, Pixels};

pub(super) struct Reader {
    tile: Tile,
    pending: Option<host::Pending>,
    error: String,
    text: String,
    pages: Vec<Range<usize>>,
    page: usize,
    layout: Option<PageLayout>,
    scroll: ScrollHandle,
    credits: bool,
}

#[derive(Clone, Copy, PartialEq)]
struct PageLayout {
    width: Pixels,
    font: Pixels,
    line: Pixels,
    rows: usize,
}

impl PageLayout {
    fn new(w: &Window, tv: bool) -> Self {
        let size = w.viewport_size();
        let compact = size.width < px(940.) || size.height < px(540.);
        let (margin, max_width, font, line) = if compact {
            (10., 720., 18., 27.)
        } else if tv {
            (32., 1000., 26., 38.)
        } else {
            (22., 760., 20., 31.)
        };
        // Reserve the header, page controls and their spacing on both axes.
        let width = (size.width - px(2. * margin + 24.)).clamp(px(80.), px(max_width));
        let height = size.height - px(2. * margin + 120.);
        Self {
            width,
            font: px(font),
            line: px(line),
            rows: ((height / px(line)) as usize).max(1),
        }
    }

    fn pages(self, text: &str, wrapper: &mut LineWrapper) -> Vec<Range<usize>> {
        let mut pages = vec![];
        let mut start = 0;
        let mut offset = 0;
        let mut rows = 0;
        let mut checked = 0;
        for line in text.split_inclusive('\n') {
            let fragments = [LineFragment::text(line.trim_end_matches(['\r', '\n']))];
            let wraps = wrapper.wrap_line(&fragments, self.width, IndentAdjustment::NoIndent);
            for index in std::iter::once(0).chain(wraps.map(|b| b.ix)) {
                let end = offset + index;
                // Fold runs of blank pages into their neighbor without
                // repeatedly scanning the same whitespace in long OCR files.
                if rows == self.rows {
                    if !text[checked..end].trim().is_empty() {
                        pages.push(start..end);
                        start = end;
                    }
                    checked = end;
                    rows = 0;
                }
                rows += 1;
            }
            offset += line.len();
        }
        if let Some(last) = pages.last_mut()
            && text[start..].trim().is_empty()
        {
            last.end = text.len();
        } else if start < text.len() {
            pages.push(start..text.len());
        }
        pages
    }
}

impl Reader {
    pub(super) fn synchronize(&mut self, prefs: &Availability, cx: &mut Context<Bluefin>) {
        if !prefs.permits(&self.tile) {
            self.pending = None;
            self.text.clear();
            self.pages.clear();
            self.error = "This edition is unavailable with the current source choices.".into();
            return;
        }
        if let Some(result) = self.pending.as_ref().and_then(host::Pending::poll) {
            self.pending = None;
            if let Err(e) = result.and_then(|response| {
                if self.tile.source == editions::ARCHIVE && self.tile.parent.is_none() {
                    let file = editions::transcript(&self.tile, &response)?;
                    self.pending = Some(host::read_book(&file)?);
                    self.tile = file;
                } else {
                    self.text = host::preferences()?.book_text(&self.tile, &response)?;
                }
                Ok(())
            }) {
                self.error = e;
            }
        }
        if let Some(job) = &mut self.pending {
            job.notify_on_completion(cx);
        }
    }

    fn reflow(&mut self, layout: PageLayout, w: &Window, cx: &App) {
        if self.text.is_empty() || self.layout == Some(layout) {
            return;
        }
        let font = if cfg!(target_family = "wasm") {
            gpui::font("Ubuntu")
        } else {
            w.text_style().font()
        };
        let mut wrapper = cx.text_system().line_wrapper(font, layout.font);
        let anchor = self.pages.get(self.page).map_or(0, |r| r.start);
        self.pages = layout.pages(&self.text, &mut wrapper);
        self.page = self.pages.partition_point(|p| p.end <= anchor);
        self.scroll.set_offset(Default::default());
        self.layout = Some(layout);
    }

    fn turn(&mut self, forward: bool) {
        // A fallback font or a small window can add an extra line. Never
        // jump past it, including on a remote with no touch scrolling.
        let mut offset = self.scroll.offset();
        let bottom = -self.scroll.max_offset().y;
        let line = self.layout.map_or(px(27.), |layout| layout.line);
        let step = (self.scroll.bounds().size.height - line).max(line);
        // GPUI Pixels orders +0 above -0. Ignore subpixel rounding at either edge.
        if forward && offset.y > bottom + px(0.5) {
            offset.y = (offset.y - step).max(bottom);
        } else if !forward && offset.y < px(-0.5) {
            offset.y = (offset.y + step).min(px(0.));
        } else if !self.credits && forward && self.page + 1 < self.pages.len() {
            self.page += 1;
            offset.y = px(0.);
        } else if !self.credits && !forward && self.page > 0 {
            self.page -= 1;
            self.scroll.scroll_to_bottom();
        }
        self.scroll.set_offset(offset);
    }
}

impl Bluefin {
    pub(super) fn open_reader(&mut self, tile: Tile) {
        let (pending, error) = match host::read_book(&tile) {
            Ok(job) => (Some(job), String::new()),
            Err(e) => (None, e),
        };
        self.reader = Some(Reader {
            tile,
            pending,
            error,
            text: String::new(),
            pages: vec![],
            page: 0,
            layout: None,
            scroll: ScrollHandle::new(),
            credits: false,
        });
    }

    pub(super) fn reader_key(&mut self, key: &str, _w: &mut Window, cx: &mut Context<Self>) {
        let Some(reader) = &mut self.reader else {
            return;
        };
        match key {
            "escape" | "back" if !reader.credits => self.reader = None,
            "escape" | "back" | "i" | "info" => {
                reader.credits = !reader.credits;
                reader.scroll.set_offset(Default::default());
            }
            "enter" if reader.credits => cx.open_url(&reader.tile.source_url),
            "enter" | "space" if !reader.error.is_empty() && !reader.credits => {
                let tile = reader.tile.clone();
                self.open_reader(tile);
            }
            "enter" | "space" | "right" | "down" | "pagedown" => reader.turn(true),
            "left" | "up" | "pageup" => reader.turn(false),
            "home" | "end" if !reader.credits => {
                reader.page = if key == "home" {
                    0
                } else {
                    reader.pages.len().saturating_sub(1)
                };
                reader.scroll.set_offset(Default::default());
            }
            _ => {}
        }
    }

    pub(super) fn reader(
        &mut self,
        w: &Window,
        ink: u32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let layout = PageLayout::new(w, cfg!(target_os = "tvos") || self.television);
        self.reader.as_mut().unwrap().reflow(layout, w, cx);
        let reader = self.reader.as_ref().unwrap();
        let url = reader.tile.source_url.clone();
        let control = |id, label, key| {
            self.button(id, label, ink)
                .on_click(cx.listener(move |this, _, w, cx| {
                    this.reader_key(key, w, cx);
                    this.changed(cx);
                }))
        };
        let source = || {
            self.button("reader-source", "Open source ↗", ink)
                .on_click(move |_, _, cx| cx.open_url(&url))
        };
        let header = div()
            .w_full()
            .flex_none()
            .flex()
            .items_center()
            .gap_2()
            .child(control(
                "close-reader",
                if reader.credits {
                    "‹ Back"
                } else {
                    "‹ Library"
                },
                "escape",
            ))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .text_ellipsis()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(reader.tile.title.clone()),
            )
            .when(!reader.credits, |d| {
                d.child(control("book-info", "Info", "i"))
            });
        let mut body = div()
            .id("book-text")
            .w_full()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .restrict_scroll_to_axis()
            .track_scroll(&reader.scroll)
            .text_size(layout.font)
            .line_height(layout.line);
        let mut footer = div()
            .w_full()
            .flex_none()
            .flex()
            .items_center()
            .justify_between();
        if reader.credits {
            body = body.child(reader.tile.credit.clone());
            footer = footer.child(source());
        } else if reader.pending.is_some() {
            body = body.child("Loading the complete book…");
        } else if !reader.error.is_empty() {
            body = body.child(reader.error.clone());
            footer = footer
                .child(control("retry-reader", "Try again", "enter"))
                .child(source());
        } else if let Some(range) = reader.pages.get(reader.page) {
            // Keep CRLF in the verified backing text. GPUI breaks on LF.
            body = body.child(
                reader.text[range.clone()]
                    .trim_start_matches(['\r', '\n'])
                    .trim_end()
                    .replace('\r', ""),
            );
            footer = footer
                .child(
                    control("previous-page", "‹ Prev", "left")
                        .when(reader.page == 0, |d| d.opacity(0.45)),
                )
                .child(div().text_sm().child(format!(
                    "{} / {}",
                    reader.page + 1,
                    reader.pages.len()
                )))
                .child(
                    control("next-page", "Next ›", "right")
                        .when(reader.page + 1 == reader.pages.len(), |d| d.opacity(0.45)),
                );
        }
        div().size_full().flex().justify_center().child(
            div()
                .w(layout.width)
                .h_full()
                .flex()
                .flex_col()
                .gap(px(12.))
                .child(header)
                .child(body)
                .child(footer),
        )
    }
}

#[cfg(all(test, feature = "render-tests", not(target_family = "wasm")))]
mod tests {
    use super::*;
    use gpui::{
        HeadlessAppContext, PlatformInput, TouchEvent, TouchId, TouchPhase, WindowHandle, point,
    };
    use std::time::{Duration, Instant};

    #[test]
    fn pagination_preserves_every_utf8_byte_and_never_stalls() {
        let app = HeadlessAppContext::new(gpui_platform::bench_text_system());
        let mut wrapper = app
            .text_system()
            .line_wrapper(gpui::font(".SystemUIFont"), px(18.));
        let layout = PageLayout {
            width: px(260.),
            font: px(18.),
            line: px(27.),
            rows: 7,
        };
        let text = format!(
            "{}{}{}",
            "🌊 été 日本語\r\n\r\n".repeat(300),
            "é".repeat(2000),
            "\n".repeat(35)
        );
        let pages = layout.pages(&text, &mut wrapper);
        assert!(pages.len() > 30);
        assert!(pages.iter().all(|r| !text[r.clone()].trim().is_empty()));
        assert_eq!(
            pages.iter().map(|r| &text[r.clone()]).collect::<String>(),
            text
        );
    }

    fn draw(app: &mut HeadlessAppContext, window: WindowHandle<Bluefin>) {
        app.run_until_parked();
        app.update_window(window.into(), |_, w, cx| w.draw(cx).clear(cx))
            .unwrap();
    }

    fn key(app: &mut HeadlessAppContext, window: WindowHandle<Bluefin>, key: &str) {
        window
            .update(app, |root, w, cx| {
                root.key(
                    &KeyDownEvent {
                        keystroke: gpui::Keystroke::parse(key).unwrap(),
                        is_held: false,
                        prefer_character_input: false,
                    },
                    w,
                    cx,
                );
            })
            .unwrap();
        draw(app, window);
    }

    fn tap(app: &mut HeadlessAppContext, window: WindowHandle<Bluefin>, x: f32, y: f32) {
        for phase in [TouchPhase::Started, TouchPhase::Ended] {
            app.update_window(window.into(), |_, w, cx| {
                w.dispatch_event(
                    PlatformInput::Touch(TouchEvent {
                        id: TouchId(1),
                        phase,
                        position: point(px(x), px(y)),
                        predicted_position: None,
                        force: None,
                    }),
                    cx,
                );
            })
            .unwrap();
            draw(app, window);
        }
    }

    #[test]
    #[ignore = "live CC0 publisher and an isolated default profile"]
    fn live_archive_books_read_without_a_country_selection() {
        let mut app = HeadlessAppContext::new(gpui_platform::bench_text_system());
        let window = app
            .open_window(size(px(390.), px(844.)), |w, cx| {
                cx.new(|cx| {
                    let mut root = Bluefin::new(w, cx);
                    root.browse(Shelf::Books);
                    assert_eq!(root.preferences.country, "unselected");
                    root
                })
            })
            .unwrap();
        let started = Instant::now();
        loop {
            draw(&mut app, window);
            let ready = window
                .update(&mut app, |root, _, _| {
                    let page = &root.editions[0];
                    assert!(page.error.is_empty(), "{}", page.error);
                    !page.loading()
                })
                .unwrap();
            if ready {
                break;
            }
            assert!(started.elapsed() < Duration::from_secs(20));
            std::thread::sleep(Duration::from_millis(20));
        }
        window
            .update(&mut app, |root, _, _| {
                let works = root.results();
                let first = works.first().expect("no Archive works");
                assert_eq!(first.source, editions::ARCHIVE);
                assert_eq!(first.action, Action::Read);
                eprintln!("{} works, first: {}", works.len(), first.title);
            })
            .unwrap();
        key(&mut app, window, "enter");
        loop {
            draw(&mut app, window);
            let ready = window
                .update(&mut app, |root, _, _| {
                    let reader = root.reader.as_ref().expect("No book opened");
                    assert!(reader.error.is_empty(), "{}", reader.error);
                    if reader.pending.is_some() {
                        return false;
                    }
                    assert!(reader.tile.parent.is_some());
                    assert!(reader.text.len() > 1000 && reader.pages.len() > 1);
                    eprintln!(
                        "{} verified {} bytes, {} pages",
                        reader.tile.title,
                        reader.text.len(),
                        reader.pages.len()
                    );
                    true
                })
                .unwrap();
            if ready {
                break;
            }
            assert!(started.elapsed() < Duration::from_secs(70));
            std::thread::sleep(Duration::from_millis(20));
        }
        key(&mut app, window, "right");
        window
            .update(&mut app, |root, _, _| {
                assert_eq!(root.reader.as_ref().unwrap().page, 1)
            })
            .unwrap();
        key(&mut app, window, "escape");
    }

    #[test]
    #[ignore = "live publisher and an isolated US test profile with Gutenberg enabled"]
    fn live_books_shelf_opens_turns_and_closes_on_phone_and_tv() {
        let folder = std::env::var_os("BLUEFIN_RENDER_DIR").map(std::path::PathBuf::from);
        let mut app = if folder.is_some() {
            HeadlessAppContext::with_platform(
                gpui_platform::bench_text_system(),
                Arc::new(()),
                gpui_platform::current_headless_renderer,
            )
        } else {
            HeadlessAppContext::new(gpui_platform::bench_text_system())
        };
        for (width, height, tv, books) in [
            (390., 844., false, ["book-11", "ebook-84"]),
            (1280., 720., true, ["book-1342", "ebook-1661"]),
        ] {
            let window = app
                .open_window(size(px(width), px(height)), |w, cx| {
                    cx.new(|cx| {
                        let mut root = Bluefin::new(w, cx);
                        root.television = tv;
                        root.appearance = Some(if tv {
                            WindowAppearance::Dark
                        } else {
                            WindowAppearance::Light
                        });
                        root.browse(Shelf::Books);
                        root.editions[0].started = true;
                        root
                    })
                })
                .unwrap();
            draw(&mut app, window);
            for id in books {
                window
                    .update(&mut app, |root, _, _| {
                        let tile = root
                            .results()
                            .into_iter()
                            .find(|t| t.id == id)
                            .expect("missing US Gutenberg test profile");
                        assert_eq!(tile.action, Action::Read);
                        root.rail_focus = Some(surface::Target::from(tile));
                    })
                    .unwrap();
                key(&mut app, window, "enter");
                let started = Instant::now();
                loop {
                    draw(&mut app, window);
                    let ready = window
                        .update(&mut app, |root, _, _| {
                            let reader =
                                root.reader.as_ref().expect("Read did not open the reader");
                            assert_eq!(reader.tile.id, id);
                            assert!(reader.error.is_empty(), "{}", reader.error);
                            reader.pending.is_none()
                        })
                        .unwrap();
                    if ready {
                        break;
                    }
                    assert!(started.elapsed() < Duration::from_secs(50));
                    std::thread::sleep(Duration::from_millis(15));
                }
                let pages = window
                    .update(&mut app, |root, _, _| {
                        let r = root.reader.as_ref().unwrap();
                        assert!(r.scroll.bounds().size.height > px(400.));
                        assert!(r.pages.len() > 10);
                        assert_eq!(r.page, 0);
                        assert_eq!(
                            r.pages
                                .iter()
                                .map(|range| &r.text[range.clone()])
                                .collect::<String>(),
                            r.text
                        );
                        eprintln!(
                            "{id}: {} verified bytes, {} pages, {:?} viewport",
                            r.text.len(),
                            r.pages.len(),
                            r.scroll.bounds()
                        );
                        r.pages.len()
                    })
                    .unwrap();
                let page = |app: &mut HeadlessAppContext| {
                    window
                        .update(app, |root, _, _| root.reader.as_ref().unwrap().page)
                        .unwrap()
                };
                if tv {
                    key(&mut app, window, "right");
                } else {
                    tap(&mut app, window, 330., 812.);
                }
                assert_eq!(page(&mut app), 1);
                key(&mut app, window, "right");
                assert_eq!(page(&mut app), 2);
                if let Some(folder) = &folder {
                    let image = app.capture_screenshot(window.into()).unwrap();
                    image.save(folder.join(format!("reader-{id}.png"))).unwrap();
                }
                if tv {
                    key(&mut app, window, "left");
                } else {
                    tap(&mut app, window, 57., 812.);
                }
                assert_eq!(page(&mut app), 1);
                key(&mut app, window, "i");
                key(&mut app, window, "escape");
                assert_eq!(page(&mut app), 1);
                key(&mut app, window, "end");
                key(&mut app, window, "right");
                assert_eq!(page(&mut app), pages - 1);
                key(&mut app, window, "home");
                assert_eq!(page(&mut app), 0);
                if tv {
                    key(&mut app, window, "escape");
                } else {
                    tap(&mut app, window, 60., 32.);
                }
                window
                    .update(&mut app, |root, _, _| {
                        assert!(root.reader.is_none());
                        assert_eq!(root.shelf, Shelf::Books);
                        assert!(
                            root.rail_focus
                                .as_ref()
                                .unwrap()
                                .matches(root.items.iter().find(|t| t.id == id).unwrap())
                        );
                    })
                    .unwrap();
            }
        }
    }
}
