//! Complete public texts. Keep one verified copy and index the pages into it.
use super::*;
mod leaf;
use gpui::{IndentAdjustment, LineFragment, LineWrapper, Pixels};
use leaf::{Gesture, Turn};

pub(super) struct Reader {
    tile: Tile,
    pending: Option<host::Pending>,
    error: String,
    text: String,
    original: Option<String>,
    plain: bool,
    pages: Vec<Range<usize>>,
    page: usize,
    layout: Option<PageLayout>,
    scroll: ScrollHandle,
    credits: bool,
    cover: Option<Arc<RenderImage>>,
    closed: bool,
    zoom: f32,
    turn_animation: Option<Turn>,
    touch: Gesture,
    anchor: usize,
}

#[derive(Clone, Copy, PartialEq)]
struct PageLayout {
    width: Pixels,
    font: Pixels,
    line: Pixels,
    rows: usize,
}

impl PageLayout {
    fn new(w: &Window, tv: bool, zoom: f32) -> Self {
        let size = crate::visible_area(w).size;
        let compact = size.width < px(940.) || size.height < px(540.);
        let (margin, max_width, font, line) = if compact {
            (10., 720., 18., 27.)
        } else if tv {
            (32., 1000., 26., 38.)
        } else {
            (22., 760., 20., 31.)
        };
        // Reserve the header, page controls and their spacing on both axes.
        let font = (font * zoom).round();
        let line = (line * zoom).round();
        let width = (size.width - px(2. * margin + 48.)).clamp(px(80.), px(max_width));
        let height = size.height - px(2. * margin + 166.);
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

// The OCR export of Standard Ebooks includes the scanned jacket and
// boilerplate as body text. Keep the verified original available under Info.
// Never guess where the introduction ends in an unfamiliar transcription.
fn reading_copy(raw: &str) -> Option<String> {
    let (notice, body) = raw.split_once("standardebooks.org.")?;
    if notice.len() > 4096
        || !notice.contains("This ebook is the product of many hours")
        || !notice.contains("Standard Ebooks is a volunteer-driven project")
        || body.trim().is_empty()
    {
        return None;
    }
    let mut out = String::with_capacity(body.len());
    let mut previous = 0;
    for line in body.lines() {
        let line = line.trim();
        if line.is_empty() {
            previous = 0;
            continue;
        }
        if !out.is_empty() {
            out.push_str(if previous == 0 {
                "\n\n"
            } else if previous >= 42 {
                " "
            } else {
                "\n"
            });
        }
        previous = line.chars().count();
        out.push_str(line);
    }
    Some(out)
}

impl Reader {
    pub(super) fn synchronize(&mut self, prefs: &Availability, cx: &mut Context<Bluefin>) {
        if !prefs.permits(&self.tile) {
            self.pending = None;
            self.text.clear();
            self.original = None;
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
                    if self.tile.source == editions::ARCHIVE
                        && let Some(prose) = reading_copy(&self.text)
                    {
                        self.original = Some(std::mem::replace(&mut self.text, prose));
                    }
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
        let font = if cfg!(target_os = "tvos") {
            w.text_style().font()
        } else {
            gpui::font("Lora")
        };
        let mut wrapper = cx.text_system().line_wrapper(font, layout.font);
        // Pin the reading position across several consecutive zoom steps.
        let anchor = self.anchor;
        self.turn_animation = None;
        self.pages = layout.pages(&self.text, &mut wrapper);
        self.page = self
            .pages
            .partition_point(|p| p.end <= anchor)
            .min(self.pages.len().saturating_sub(1));
        self.scroll.set_offset(Default::default());
        self.layout = Some(layout);
    }

    fn turn(&mut self, forward: bool) {
        if self.closed && !self.credits {
            if forward && !self.pages.is_empty() {
                self.closed = false;
                self.turn_animation = Some(Turn::new(None, true));
            }
            return;
        }
        let old = self.page;
        let before = self.scroll.offset().y;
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
        } else if !forward && self.page == 0 && !self.credits && !self.pages.is_empty() {
            self.closed = true;
        }
        if self.closed || self.page != old {
            self.anchor = self.pages.get(self.page).map_or(0, |r| r.start);
            self.turn_animation = Some(Turn {
                offset: before,
                ..Turn::new(Some(old), forward)
            });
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
        let cover = self.artwork(&tile);
        self.reader = Some(Reader {
            cover,
            closed: true,
            zoom: 1.,
            turn_animation: None,
            touch: Default::default(),
            anchor: 0,
            tile,
            pending,
            error,
            text: String::new(),
            original: None,
            plain: false,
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
        reader.turn_animation = None;
        match key {
            "+" | "=" | "-" | "0" if !reader.credits => {
                reader.zoom = match key {
                    "0" => 1.,
                    "-" => reader.zoom - 0.12,
                    _ => reader.zoom + 0.12,
                }
                .clamp(0.78, 1.85);
            }
            "f" if reader.credits && reader.original.is_some() => {
                let Some(original) = reader.original.as_mut() else {
                    return;
                };
                reader.anchor = ((reader.anchor as f64 / reader.text.len().max(1) as f64)
                    * original.len() as f64) as usize;
                std::mem::swap(&mut reader.text, original);
                reader.plain = !reader.plain;
                reader.credits = false;
                reader.layout = None;
            }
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
                reader.closed = false;
                reader.page = if key == "home" {
                    0
                } else {
                    reader.pages.len().saturating_sub(1)
                };
                reader.anchor = reader.pages.get(reader.page).map_or(0, |r| r.start);
                reader.scroll.set_offset(Default::default());
            }
            _ => {}
        }
    }

    pub(super) fn reader(
        &mut self,
        w: &mut Window,
        ink: u32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let tv = cfg!(target_os = "tvos") || self.television;
        let layout = PageLayout::new(w, tv, self.reader.as_ref().unwrap().zoom);
        let size = crate::visible_area(w).size;
        let margin = if size.width < px(940.) || size.height < px(540.) {
            10.
        } else if tv {
            32.
        } else {
            22.
        };
        let width = layout.width + px(48.);
        let height = (size.height - px(2. * margin + 116.)).max(px(48.));
        self.reader.as_mut().unwrap().reflow(layout, w, cx);
        let reader = self.reader.as_ref().unwrap();
        let url = reader.tile.source_url.clone();
        let control = |id, label, key| {
            self.button(id, label, ink)
                .when(
                    matches!(id, "next-page" | "previous-page" | "smaller" | "larger"),
                    |d| {
                        d.px_0()
                            .w(px(if size.width >= px(360.) { 58. } else { 44. }))
                            .text_lg()
                    },
                )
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
                    .child(
                        reader
                            .tile
                            .title
                            .split_once(" by ")
                            .map_or(reader.tile.title.as_str(), |p| p.0)
                            .to_owned(),
                    ),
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
            if reader.original.is_some() {
                footer = footer.child(control(
                    "format-reader",
                    if reader.plain {
                        "Reading view"
                    } else {
                        "Original text"
                    },
                    "f",
                ));
            }
            footer = footer.child(source());
        } else if reader.pending.is_some() {
            body = body.child("Loading the complete book…");
        } else if !reader.error.is_empty() {
            body = body.child(reader.error.clone());
            footer = footer
                .child(control("retry-reader", "Try again", "enter"))
                .child(source());
        } else if !reader.pages.is_empty() {
            let total = reader.pages.len();
            let mut scene = reader.spread(width, height, ink, w, cx).id("reading-stage");
            #[cfg(not(target_os = "tvos"))]
            {
                scene = scene.on_pinch(cx.listener(|this, e: &gpui::PinchEvent, _, cx| {
                    if let Some(r) = &mut this.reader {
                        let next =
                            (r.touch.wheel.unwrap_or(r.zoom) * (1. + e.delta)).clamp(0.78, 1.85);
                        match e.phase {
                            gpui::TouchPhase::Ended => {
                                r.zoom = next;
                                r.touch.wheel = None;
                            }
                            gpui::TouchPhase::Cancelled => r.touch.wheel = None,
                            _ => r.touch.wheel = Some(next),
                        }
                        cx.notify()
                    }
                }));
            }
            if reader.closed {
                scene = scene
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, w, cx| {
                        this.reader_key("right", w, cx);
                        this.changed(cx);
                    }));
                footer = footer
                    .child(div().text_sm().child(if tv {
                        "Select to open"
                    } else {
                        "Swipe to open"
                    }))
                    .child(control("open-cover", "Open ›", "right"));
            } else {
                let counter = div()
                    .text_sm()
                    .child(format!("{} / {}", reader.page + 1, total));
                footer = footer
                    .child(control("previous-page", "‹", "left"))
                    .child(control("smaller", "A−", "-"))
                    .child(counter)
                    .child(control("larger", "A+", "+"))
                    .child(
                        control("next-page", "›", "right")
                            .when(reader.page + 1 == total, |d| d.opacity(0.45)),
                    );
            }
            body = div()
                .id("reader-content")
                .flex_1()
                .min_h_0()
                .flex()
                .items_center()
                .justify_center()
                .child(scene);
        }
        div().size_full().flex().justify_center().child(
            div()
                .w(width)
                .h_full()
                .flex()
                .flex_col()
                .gap(px(8.))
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
    fn optional_reading_view_only_recognizes_marked_front_matter() {
        let text = "Title\n\nThis ebook is the product of many hours\nStandard Ebooks is a volunteer-driven project\nstandardebooks.org.\n\nA chapter\n\n\nFirst paragraph.\n\nAnother paragraph.";
        assert_eq!(
            reading_copy(text).as_deref(),
            Some("A chapter\n\nFirst paragraph.\n\nAnother paragraph.")
        );
        assert!(reading_copy("An introduction. See standardebooks.org.\nForeword").is_none());
        assert!(reading_copy(text.split_once("standardebooks.org.").unwrap().0).is_none());
    }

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
        key(&mut app, window, "right"); // open the cover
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
                        assert!(r.closed);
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
                key(&mut app, window, "right"); // open the cover
                window
                    .update(&mut app, |root, _, _| {
                        assert!(
                            root.reader.as_ref().unwrap().scroll.bounds().size.height > px(400.)
                        )
                    })
                    .unwrap();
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
