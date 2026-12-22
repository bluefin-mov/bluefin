//! Complete public texts. Keep one verified copy and index the pages into it.
use super::*;
#[cfg(all(target_family = "wasm", feature = "static-site"))]
mod scans;
mod binding;
mod leaf;
mod turn;
use gpui::{IndentAdjustment, LineFragment, LineWrapper, Pixels};
use leaf::Gesture;
use turn::Turn;

pub(super) struct Reader {
    #[cfg(all(target_family = "wasm", feature = "static-site"))]
    edition: Option<scans::Edition>,
    tile: Tile,
    bookmark: progress::Key,
    pub(super) pending: Option<host::Pending>,
    error: String,
    text: String,
    original: Option<String>,
    emphasis: Vec<Range<usize>>,
    plain: bool,
    pages: Vec<Range<usize>>,
    page: usize,
    layout: Option<PageLayout>,
    scroll: ScrollHandle,
    right_scroll: ScrollHandle,
    credits: bool,
    cover: Option<Arc<RenderImage>>,
    jacket: Option<instance::Job<image::RgbaImage>>,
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
    columns: usize,
    leaf: Pixels,
    height: Pixels,
    gutter: Pixels,
    top: Pixels,
    foot: Pixels,
    margin: Pixels,
    short: bool,
}

const EDGE: f32 = 8.;
const BAR: f32 = 44.;
const GAP: f32 = 8.;

fn typeface() -> &'static str {
    if cfg!(target_os = "tvos") {
        "Georgia"
    } else {
        "Lora"
    }
}

impl PageLayout {
    fn new(size: gpui::Size<Pixels>, tv: bool, zoom: f32) -> Self {
        let (w, h) = (f32::from(size.width), f32::from(size.height));
        let short = h < 480. && w >= 560.;
        let margin = if w < 940. || h < 540. {
            10.
        } else if tv {
            32.
        } else {
            22.
        };
        let columns = if w >= 740. && w > h { 2 } else { 1 };
        let height =
            (h - 2. * (margin + EDGE) - (BAR + GAP) * if short { 1. } else { 2. }).max(56.);
        // Limit line length even on ultra-wide monitors. The margins belong to
        // the paper, so the wrapper and both faces use identical dimensions.
        let available = (w - 2. * (margin + EDGE)) / columns as f32;
        let cap = if tv { 890. } else { 680. };
        let leaf = available
            .min(cap)
            .min((height * 0.92).max(if short && columns == 1 { 590. } else { 500. }))
            .floor()
            .max(110.);
        let small = height < 400.;
        let font = if tv {
            26.
        } else if small {
            17.
        } else if leaf < 410. {
            18.
        } else {
            20.
        };
        let font = (font * zoom).round();
        let line = (font * 1.44).round();
        let gutter = (leaf * 0.108).clamp(24., 72.).round();
        let outer = (leaf * 0.073).clamp(16., 55.).round();
        let top = (height * 0.064).clamp(12., 54.).round();
        let foot = (height * 0.085).clamp(27., 76.).round();
        Self {
            width: px(leaf - gutter - outer),
            font: px(font),
            line: px(line),
            rows: (((height - top - foot) / line) as usize).max(1),
            columns,
            leaf: px(leaf),
            height: px(height),
            gutter: px(gutter),
            top: px(top),
            foot: px(foot),
            margin: px(margin),
            short,
        }
    }

    fn closed(self) -> Self {
        Self { columns: 1, ..self }
    }

    fn book_width(self) -> Pixels {
        self.leaf * self.columns as f32 + px(2. * EDGE)
    }

    fn book_height(self) -> Pixels {
        self.height + px(2. * EDGE)
    }

    fn volume(self) -> gpui::Div {
        div()
            .relative()
            .w(self.book_width())
            .h(self.book_height())
            .flex_none()
    }

    fn first(self, page: usize) -> usize {
        page - page % self.columns
    }

    fn pages(self, text: &str, wrapper: &mut LineWrapper) -> Vec<Range<usize>> {
        let mut pages = vec![];
        let mut start = 0;
        let mut offset = 0;
        let mut rows = 0;
        let mut checked = 0;
        for line in text.split_inclusive('\n') {
            let fragments = [LineFragment::text(line.trim_end_matches(['\r', '\n']))];
            let wraps =
                wrapper.wrap_line(&fragments, self.width - px(3.), IndentAdjustment::NoIndent);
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

// Gutenberg text files are normally wrapped at a fixed column. Undo only
// likely soft breaks in prose, leaving indented poetry, tables and headings
// intact. Keep the complete publisher file available through Info.
fn gutenberg_copy(raw: &str) -> Option<String> {
    let (_, rest) = raw.split_once("*** START OF THE PROJECT GUTENBERG EBOOK ")?;
    let (marker, rest) = rest.split_once(" ***")?;
    if marker.is_empty() || marker.len() > 512 {
        return None;
    }
    let (body, _) = rest.rsplit_once(&format!(
        "*** END OF THE PROJECT GUTENBERG EBOOK {marker} ***"
    ))?;
    let mut out = String::with_capacity(body.len());
    let mut join = false;
    let mut blank = false;
    for line in body.lines().map(str::trim_end) {
        if line.is_empty() {
            blank = true;
            continue;
        }
        let flush = !line.starts_with(char::is_whitespace);
        if !out.is_empty() {
            out.push_str(if blank {
                "\n\n"
            } else if join && flush {
                " "
            } else {
                "\n"
            });
        }
        // Very wide typewriter margins used to center front matter can
        // consume an entire line on a phone. Preserve small verse indents.
        out.push_str(if line.starts_with("        ") {
            line.trim_start()
        } else {
            line
        });
        blank = false;
        join = flush && (55..=85).contains(&line.chars().count()) && !line.contains("  ");
    }
    out.retain(|ch| ch != '\r');
    (!out.is_empty()).then_some(out)
}

// Resolve paired Gutenberg emphasis before pagination. The byte ranges can
// then cross a page break without leaking a literal underscore on either side.
fn typeset_emphasis(raw: String) -> (String, Vec<Range<usize>>) {
    if !raw.contains('_') {
        return (raw, vec![]);
    }
    let mut out = String::with_capacity(raw.len());
    let mut spans = Vec::new();
    let mut start = None;
    let mut copied = 0;
    for (i, _) in raw.match_indices('_') {
        let prev = raw[..i].chars().next_back();
        let next = raw[i + 1..].chars().next();
        if prev.is_none_or(|c| !c.is_alphanumeric()) && next.is_some_and(char::is_alphanumeric) {
            start = Some(i);
        } else if let Some(a) = start.take()
            && i > a + 1
            && next.is_none_or(|c| !c.is_alphanumeric())
            && !raw[a..i].contains("\n\n")
        {
            out.push_str(&raw[copied..a]);
            let offset = out.len();
            out.push_str(&raw[a + 1..i]);
            spans.push(offset..out.len());
            copied = i + 1;
        }
    }
    out.push_str(&raw[copied..]);
    (out, spans)
}

impl Reader {
    #[cfg(target_os = "tvos")]
    pub(super) fn focus_description(&self) -> &'static str {
        if !self.error.is_empty() {
            "reader-error"
        } else if self.pages.is_empty() {
            "reader-loading"
        } else if self.closed {
            "reader-cover"
        } else if self.page == 0 {
            "reader-first"
        } else {
            "reader-spread"
        }
    }

    #[cfg(not(target_os = "tvos"))]
    pub(super) fn at_top(&self) -> bool {
        self.scroll.offset().y >= px(-0.5) && self.right_scroll.offset().y >= px(-0.5)
    }
    fn new(
        tile: Tile,
        cover: Option<Arc<RenderImage>>,
        pending: Option<host::Pending>,
        error: String,
    ) -> Self {
        let bookmark = progress::Key::new(&tile);
        let anchor = bookmark.position() as usize;
        Self {
            #[cfg(all(target_family = "wasm", feature = "static-site"))]
            edition: None,
            bookmark,
            jacket: None,
            cover,
            closed: anchor == 0,
            zoom: 1.,
            turn_animation: None,
            touch: Default::default(),
            anchor,
            tile,
            pending,
            error,
            text: String::new(),
            original: None,
            emphasis: vec![],
            plain: false,
            pages: vec![],
            page: 0,
            layout: None,
            scroll: ScrollHandle::new(),
            right_scroll: ScrollHandle::new(),
            credits: false,
        }
    }

    pub(super) fn synchronize(&mut self, prefs: &Availability, cx: &mut Context<Bluefin>) {
        #[cfg(all(target_family = "wasm", feature = "static-site"))]
        if self.edition.is_some() {
            // Access is governed by a live grant, independent of the public
            // starter catalog. The grant owner also handles expiry.
            return;
        }
        if !prefs.permits(&self.tile) {
            self.pending = None;
            self.jacket = None;
            self.text.clear();
            self.original = None;
            self.pages.clear();
            self.error = "This edition is unavailable with the current source choices.".into();
            return;
        }
        if let Some(result) = self.jacket.as_ref().and_then(instance::Job::poll) {
            self.jacket = None;
            if let Ok(image) = result {
                self.cover = Some(image_for(image));
            }
        }
        if let Some(job) = &mut self.jacket {
            job.notify_on_completion(cx);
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
                    let formatted = match self.tile.source.as_str() {
                        editions::ARCHIVE => reading_copy(&self.text),
                        "gutenberg" => gutenberg_copy(&self.text).map(|prose| {
                            let (prose, emphasis) = typeset_emphasis(prose);
                            self.emphasis = emphasis;
                            prose
                        }),
                        _ => None,
                    };
                    if let Some(prose) = formatted {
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

    fn reflow(&mut self, layout: PageLayout, cx: &App) {
        #[cfg(all(target_family = "wasm", feature = "static-site"))]
        if self.is_scan() {
            if self.layout != Some(layout) {
                self.page = layout.first(self.anchor.min(self.pages.len()-1));
                self.layout = Some(layout);
                self.reset_scroll();
            }
            return;
        }
        if self.text.is_empty() || self.layout == Some(layout) {
            return;
        }
        let mut wrapper = cx
            .text_system()
            .line_wrapper(gpui::font(typeface()), layout.font);
        // Pin the reading position across several consecutive zoom steps.
        let anchor = self.anchor;
        self.turn_animation = None;
        self.pages = layout.pages(&self.text, &mut wrapper);
        self.page = self
            .pages
            .partition_point(|p| p.end <= anchor)
            .min(self.pages.len().saturating_sub(1));
        self.page = layout.first(self.page);
        self.reset_scroll();
        self.layout = Some(layout);
    }

    fn reset_scroll(&self) {
        self.scroll.set_offset(Default::default());
        self.right_scroll.set_offset(Default::default());
    }

    fn checkpoint(&self) {
        #[cfg(all(target_family = "wasm", feature = "static-site"))]
        if self.is_scan() {
            self.bookmark.save(self.anchor as u64, self.pages.len() as u64);
            return;
        }
        if self.text.is_empty() {
            return;
        }
        let total = if self.plain {
            self.original.as_ref().map_or(self.text.len(), String::len)
        } else {
            self.text.len()
        };
        self.bookmark.save(
            (self.anchor as u64 * total as u64) / self.text.len() as u64,
            total as u64,
        );
    }

    fn stride(&self) -> usize {
        self.layout.map_or(1, |l| l.columns)
    }

    fn turn(&mut self, forward: bool) {
        if self.closed && !self.credits {
            if forward && !self.pages.is_empty() {
                self.closed = false;
                self.turn_animation = Some(Turn::new(None, true));
            }
            return;
        }
        // A fallback font can add an extra line. A remote must still reach it
        // on either page, in reading order, before turning the sheet.
        let line = self.layout.map_or(px(27.), |layout| layout.line);
        let stride = self.stride();
        let facing = !self.credits && stride == 2 && self.page + 1 < self.pages.len();
        let mut handles = [&self.scroll, &self.right_scroll];
        let visible = &mut handles[..if facing { 2 } else { 1 }];
        if !forward {
            visible.reverse();
        }
        for handle in visible {
            let mut offset = handle.offset();
            let bottom = -handle.max_offset().y;
            let step = (handle.bounds().size.height - line).max(line);
            if forward && offset.y > bottom + px(0.5) {
                offset.y = (offset.y - step).max(bottom);
            } else if !forward && offset.y < px(-0.5) {
                offset.y = (offset.y + step).min(px(0.));
            } else {
                continue;
            }
            handle.set_offset(offset);
            return;
        }
        if self.credits || self.pages.is_empty() {
            return;
        }
        let old = self.page;
        if forward && self.page + stride < self.pages.len() {
            self.page += stride;
        } else if !forward && self.page > 0 {
            self.page -= stride;
        } else if !forward {
            self.closed = true;
        } else {
            return;
        }
        self.anchor = self.pages[self.page].start;
        self.checkpoint();
        self.turn_animation = Some(Turn::new(Some(old), forward));
        self.reset_scroll();
        if !forward && !self.closed {
            self.scroll.scroll_to_bottom();
            if stride > 1 {
                self.right_scroll.scroll_to_bottom();
            }
        }
    }
}

impl Bluefin {
    pub(super) fn open_reader(&mut self, tile: Tile) {
        let (pending, error) = match host::read_book(&tile) {
            Ok(job) => (Some(job), String::new()),
            Err(e) => (None, e),
        };
        self.home.remember(&tile);
        let cover = self.artwork(&tile);
        let mut reader = Reader::new(tile, cover, pending, error);
        if reader.pending.is_some() && (reader.closed || reader.cover.is_none()) {
            reader.jacket = previews::jacket(&reader.tile, reader.cover.is_some());
        }
        self.reader = Some(reader);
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
            "escape" | "back" if !reader.credits => {
                #[cfg(all(target_family = "wasm", feature = "static-site"))]
                if reader.library_handle().is_some() {
                    reader.release_scans(_w);
                    self.library_cards("return-from-reader");
                }
                self.reader = None;
            }
            "escape" | "back" | "i" | "info" => {
                reader.credits = !reader.credits;
                reader.reset_scroll();
            }
            "enter" if reader.credits => cx.open_url(&reader.tile.source_url),
            "enter" | "space" if !reader.error.is_empty() && !reader.credits => {
                let tile = reader.tile.clone();
                self.open_reader(tile);
            }
            "enter" | "space" | "right" | "down" | "pagedown" => reader.turn(true),
            // A leftward flick can also lift the front cover on the remote.
            "left" if cfg!(target_os = "tvos") && reader.closed && !reader.credits => {
                reader.turn(true)
            }
            "left" | "up" | "pageup" => reader.turn(false),
            "home" | "end" if !reader.credits => {
                reader.closed = false;
                reader.page = if key == "home" {
                    0
                } else {
                    reader
                        .layout
                        .map_or(0, |l| l.first(reader.pages.len().saturating_sub(1)))
                };
                reader.anchor = reader.pages.get(reader.page).map_or(0, |r| r.start);
                reader.checkpoint();
                reader.reset_scroll();
            }
            _ => {}
        }
    }

    pub(super) fn reader(
        &mut self,
        w: &mut Window,
        _ink: u32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let tv = cfg!(target_os = "tvos") || self.television;
        let area = crate::visible_area(w);
        // Artwork may have finished downloading while the text was loading.
        if let Some(reader) = self.reader.as_ref()
            && reader.closed
            && reader.cover.is_none()
            && let Some(cover) = self.artwork(&reader.tile)
        {
            self.reader.as_mut().unwrap().cover = Some(cover);
        }
        let reader = self.reader.as_mut().unwrap();
        let l = PageLayout::new(area.size, tv, reader.zoom);
        reader.reflow(l, cx);
        #[cfg(all(target_family = "wasm", feature = "static-site"))]
        if reader.is_scan() {
            reader.update_scans(l, w, cx);
        }
        let reader = self.reader.as_ref().unwrap();
        let narrow = area.size.width < px(360.) || (l.short && area.size.width < px(690.));
        let control = |id, label: &'static str, key| {
            let button = reader_button(id, label, narrow);
            button.on_click(cx.listener(move |this, _, w, cx| {
                this.reader_key(key, w, cx);
                this.changed(cx);
            }))
        };
        let source = || {
            let url = reader.tile.source_url.clone();
            reader_button("reader-source", "Open source ↗", narrow)
                .on_click(move |_, _, cx| cx.open_url(&url))
        };
        let header = div()
            .h(px(BAR))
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
                    .text_center()
                    .text_size(px(if tv { 20. } else { 15. }))
                    .font_weight(FontWeight::MEDIUM)
                    .child(reader.title().to_owned()),
            )
            .when(!reader.credits, |d| {
                d.child(control("book-info", "Info", "i"))
            });
        let mut footer = div()
            .h(px(BAR))
            .flex_none()
            .flex()
            .justify_between()
            .items_center();
        let mut body = div()
            .id("reader-content")
            .flex_1()
            .min_h_0()
            .flex()
            .items_center()
            .justify_center();
        if reader.credits || !reader.error.is_empty() {
            let message = if reader.credits {
                &reader.tile.credit
            } else {
                &reader.error
            };
            body = body.child(
                div()
                    .id("book-text")
                    .size_full()
                    .max_w(px(740.))
                    .p(px(18.))
                    .overflow_y_scroll()
                    .restrict_scroll_to_axis()
                    .track_scroll(&reader.scroll)
                    .text_size(l.font)
                    .line_height(l.line)
                    .child(message.clone()),
            );
            if reader.credits {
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
            } else {
                footer = footer.child(control("retry-reader", "Try again", "enter"));
            }
            footer = footer.child(source());
        } else if reader.pending.is_some() || reader.pages.is_empty() {
            body = body.child(l.volume().child(reader.closed_book(l)));
            footer = footer.justify_center().children(self.page_progress(_ink, cx));
        } else {
            let total = reader.pages.len();
            let mut scene = reader.spread(l, w, cx).id("reading-stage");
            #[cfg(not(target_os = "tvos"))]
            {
                scene = scene.on_pinch(cx.listener(|this, e: &gpui::PinchEvent, w, cx| {
                    if let Some(r) = &mut this.reader
                        && !r.closed
                    {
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
                        w.prevent_default();
                        cx.notify();
                    }
                }));
            }
            body = body.child(scene);
            if reader.closed {
                footer = footer
                    .justify_center()
                    .gap_3()
                    .child(div().text_sm().child(if tv {
                        "Select to open"
                    } else {
                        "Swipe to open"
                    }))
                    .child(control("open-cover", "Open ›", "right"));
            } else {
                let last = (reader.page + l.columns).min(total);
                let position = if last > reader.page + 1 {
                    format!("{}–{} / {total}", reader.page + 1, last)
                } else {
                    format!("{} / {total}", reader.page + 1)
                };
                let counter = div()
                    .text_size(px(if tv {
                        18.
                    } else if narrow {
                        12.
                    } else {
                        14.
                    }))
                    .font_weight(FontWeight::MEDIUM)
                    .child(position);
                footer = footer
                    .child(control("previous-page", "‹", "left"))
                    .child(control("smaller", "A−", "-"))
                    .child(counter)
                    .child(control("larger", "A+", "+"))
                    .child(
                        control("next-page", "›", "right").when(last == total, |d| d.opacity(0.45)),
                    );
            }
        }
        // Keep all five controls within thumb reach. Short landscape screens
        // share one toolbar, returning the second bar's height to the pages.
        let frame = div()
            .w(if l.short {
                area.size.width - l.margin * 2.
            } else {
                l.book_width()
            })
            .h_full()
            .flex()
            .flex_col()
            .gap(px(GAP));
        let frame = if l.short {
            frame
                .child(
                    div()
                        .w_full()
                        .h(px(BAR))
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(header.flex_1().min_w_0())
                        .child(footer.w(px(if narrow { 280. } else { 350. }))),
                )
                .child(body)
        } else {
            frame
                .child(header.w_full())
                .child(body)
                .child(footer.w_full())
        };
        div()
            .absolute()
            .inset_0()
            .flex()
            .justify_center()
            .bg(binding::wash(165., 0x382f29ff, 0x191614ff))
            .text_color(rgb(0xf6ecd9))
            .pl(area.origin.x + l.margin)
            .pr(w.viewport_size().width - area.right() + l.margin)
            .pt(area.origin.y + l.margin)
            .pb(w.viewport_size().height - area.bottom() + l.margin)
            .child(frame)
    }
}

fn reader_button(id: &'static str, label: &'static str, narrow: bool) -> gpui::Stateful<gpui::Div> {
    let name = match id {
        "previous-page" => "Previous page",
        "next-page" => "Next page",
        "smaller" => "Decrease text size",
        "larger" => "Increase text size",
        "open-cover" => "Open book",
        "book-info" => "Book information",
        "close-reader" => label.trim_start_matches("‹ "),
        _ => label,
    };
    let arrow = matches!(id, "previous-page" | "next-page");
    let zoom = matches!(id, "smaller" | "larger");
    div()
        .id(id)
        .accessibility_id(id)
        .role(gpui::Role::Button)
        .aria_label(name)
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .rounded_full()
        .h(px(BAR))
        .min_w(px(44.))
        .px(px(if narrow { 8. } else { 13. }))
        .text_size(px(if arrow {
            29.
        } else if zoom {
            18.
        } else {
            15.
        }))
        .font_weight(FontWeight::MEDIUM)
        .when(arrow || zoom, |d| {
            d.px_0().w(px(if narrow { 44. } else { 58. }))
        })
        .when(zoom, |d| d.font_family(typeface()))
        .when(arrow || id == "open-cover", |d| d.bg(rgba(0xffefcf18)))
        .hover(|d| d.bg(rgba(0xffefcf2b)))
        .active(|d| d.bg(rgba(0xffefcf43)))
        .child(label)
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
    fn gutenberg_copy_keeps_verse_and_requires_matching_markers() {
        let text = "*** START OF THE PROJECT GUTENBERG EBOOK 11 ***\r\n\r\nA line of prose that extends to the original text column and\r\nwraps to another line.\r\n\r\n    A verse\r\n    A rhyme\r\n*** END OF THE PROJECT GUTENBERG EBOOK 11 ***";
        assert_eq!(
            gutenberg_copy(text).unwrap(),
            "A line of prose that extends to the original text column and wraps to another line.\n\n    A verse\n    A rhyme"
        );
        assert!(gutenberg_copy(&text.replacen("11", "12", 1)).is_none());
        let (words, spans) =
            typeset_emphasis("A _très_ long _turn of phrase_ and an_id here".into());
        assert_eq!(words, "A très long turn of phrase and an_id here");
        assert_eq!(&words[spans[0].clone()], "très");
        assert_eq!(&words[spans[1].clone()], "turn of phrase");
    }

    #[test]
    fn pagination_preserves_every_utf8_byte_and_never_stalls() {
        let app = HeadlessAppContext::new(gpui_platform::bench_text_system());
        let mut wrapper = app
            .text_system()
            .line_wrapper(gpui::font(".SystemUIFont"), px(18.));
        let layout = PageLayout {
            width: px(260.),
            rows: 7,
            ..PageLayout::new(size(px(390.), px(844.)), false, 1.)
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

    fn touch(
        app: &mut HeadlessAppContext,
        window: WindowHandle<Bluefin>,
        id: u64,
        phase: TouchPhase,
        x: f32,
        y: f32,
    ) {
        app.update_window(window.into(), |_, w, cx| {
            w.dispatch_event(
                PlatformInput::Touch(TouchEvent {
                    id: TouchId(id),
                    phase,
                    position: point(px(x), px(y)),
                    ..Default::default()
                }),
                cx,
            );
        })
        .unwrap();
        draw(app, window);
    }

    fn tap(app: &mut HeadlessAppContext, window: WindowHandle<Bluefin>, x: f32, y: f32) {
        for phase in [TouchPhase::Started, TouchPhase::Ended] {
            touch(app, window, 1, phase, x, y);
        }
    }

    fn test_app(render: bool) -> HeadlessAppContext {
        let app = if render {
            HeadlessAppContext::with_platform(
                gpui_platform::bench_text_system(),
                Arc::new(()),
                gpui_platform::current_headless_renderer,
            )
        } else {
            HeadlessAppContext::new(gpui_platform::bench_text_system())
        };
        app.text_system()
            .add_fonts(vec![std::borrow::Cow::Borrowed(include_bytes!(
                "../assets/lora/Lora.ttf"
            ))])
            .unwrap();
        app
    }

    #[test]
    fn swipes_pinch_and_remote_follow_the_same_pages() {
        use TouchPhase::*;
        let folder = std::env::var_os("BLUEFIN_RENDER_DIR").map(std::path::PathBuf::from);
        let mut app = test_app(folder.is_some());
        let settings = Availability {
            enabled: true,
            country: "US".into(),
            ..Default::default()
        };
        let tile = catalog::load(&settings)
            .into_iter()
            .find(|t| t.id == "book-11")
            .unwrap();
        let passage = "Alice was beginning to get very tired of sitting by her sister on the bank, and of having nothing to do: once or twice she had peeped into the book her sister was reading, but it had no pictures or conversations in it, “and what is the use of a book,” thought Alice “without pictures or conversations?”\n\nSo she was considering in her own mind (as well as she could, for the hot day made her feel very sleepy and stupid), whether the pleasure of making a daisy-chain would be worth the trouble of getting up and picking the daisies, when suddenly a White Rabbit with pink eyes ran close by her.\n\nThere was nothing so very remarkable in that, nor did Alice think it so very much out of the way to hear the Rabbit say to itself, “Oh dear! Oh dear! I shall be late!” But when the Rabbit actually took a watch out of its waistcoat-pocket, and looked at it, and then hurried on, Alice started to her feet.\n\n";
        for (name, width, height, tv, stride) in [
            ("phone", 390., 844., false, 1),
            ("landscape", 844., 390., false, 2),
            ("desktop", 1180., 800., false, 2),
            ("tv", 1280., 720., true, 2),
            ("compact", 320., 568., false, 1),
            ("short", 568., 320., false, 1),
        ] {
            app.update(|cx| cx.set_reduce_motion(false));
            let window = app
                .open_window(size(px(width), px(height)), |w, cx| {
                    cx.new(|cx| {
                        let mut root = Bluefin::new(w, cx);
                        root.television = tv;
                        root.preferences = settings.clone();
                        let mut reader = Reader::new(tile.clone(), None, None, String::new());
                        reader.text = passage.repeat(24);
                        root.reader = Some(reader);
                        root
                    })
                })
                .unwrap();
            let capture = |app: &mut HeadlessAppContext, state: &str| {
                if let Some(folder) = &folder {
                    let image = app.capture_screenshot(window.into()).unwrap();
                    image
                        .save(folder.join(format!("reader-{name}-{state}.png")))
                        .unwrap();
                }
            };
            let page = |app: &mut HeadlessAppContext| {
                window
                    .update(app, |root, _, _| {
                        let r = root.reader.as_ref().unwrap();
                        assert_eq!(r.stride(), stride, "{name}");
                        (!r.closed).then_some(r.page)
                    })
                    .unwrap()
            };
            draw(&mut app, window);
            assert_eq!(page(&mut app), None);
            capture(&mut app, "cover");
            if stride == 2 {
                let y = height * 0.5;
                let x = width * 0.65;
                let volume = f32::from(PageLayout::new(size(px(width), px(height)), tv, 1.).book_width());
                touch(&mut app, window, 1, Started, x, y);
                for (phase, offset) in [("lifting", 0.25), ("spine", 0.50), ("opening", 0.75)] {
                    touch(&mut app, window, 1, Moved, x - volume * offset, y);
                    window
                        .update(&mut app, |root, w, cx| {
                            let (old, next, fraction) =
                                root.reader.as_ref().unwrap().transition(w, cx).unwrap();
                            assert_eq!((old, next), (None, 0));
                            assert!((fraction - offset).abs() < 0.002);
                        })
                        .unwrap();
                    capture(&mut app, phase);
                }
                touch(&mut app, window, 1, Cancelled, x - volume * 0.75, y);
                assert_eq!(page(&mut app), None);
            }
            let y = height * 0.5;
            let x = width * 0.76;
            tap(&mut app, window, x, y);
            assert_eq!(page(&mut app), Some(0));
            touch(&mut app, window, 1, Started, x, y);
            capture(&mut app, "open");
            touch(&mut app, window, 1, Moved, width * 0.37, y);
            window
                .update(&mut app, |root, w, cx| {
                    let (old, next, fraction) =
                        root.reader.as_ref().unwrap().transition(w, cx).unwrap();
                    assert_eq!((old, next), (Some(0), stride));
                    assert!((0.3..0.6).contains(&fraction));
                })
                .unwrap();
            capture(&mut app, "turn");
            touch(&mut app, window, 1, Ended, width * 0.37, y);
            assert_eq!(page(&mut app), Some(stride), "{name}");
            touch(&mut app, window, 1, Started, x, y);
            touch(&mut app, window, 1, Moved, x - 23., y);
            touch(&mut app, window, 1, Ended, x - 23., y);
            assert_eq!(page(&mut app), Some(stride));
            touch(&mut app, window, 1, Started, x - 100., y);
            touch(&mut app, window, 2, Started, x, y);
            touch(&mut app, window, 1, Moved, x - 150., y);
            touch(&mut app, window, 1, Ended, x - 150., y);
            touch(&mut app, window, 2, Ended, x, y);
            window
                .update(&mut app, |root, _, cx| {
                    let r = root.reader.as_ref().unwrap();
                    assert!((r.zoom - 1.5).abs() < 0.01, "{name}");
                    let end = (r.page + stride).min(r.pages.len());
                    assert!(
                        r.pages[r.page..end]
                            .iter()
                            .any(|range| range.contains(&r.anchor))
                    );
                    cx.set_reduce_motion(true);
                })
                .unwrap();
            if name == "phone" {
                capture(&mut app, "zoom");
            }
            key(&mut app, window, "0");
            assert_eq!(page(&mut app), Some(stride));
            key(&mut app, window, "left");
            assert_eq!(page(&mut app), Some(0));
            window
                .update(&mut app, |root, w, cx| {
                    assert!(root.reader.as_ref().unwrap().transition(w, cx).is_none());
                })
                .unwrap();
            if name == "short" {
                tap(&mut app, window, width - 32., 32.);
                assert_eq!(page(&mut app), Some(1));
                tap(&mut app, window, width - 268., 32.);
                assert_eq!(page(&mut app), Some(0));
            }
            key(&mut app, window, "left");
            assert_eq!(page(&mut app), None);
            key(&mut app, window, "enter");
            assert_eq!(page(&mut app), Some(0));
            window
                .update(&mut app, |root, w, cx| {
                    assert!(root.reader.as_ref().unwrap().transition(w, cx).is_none());
                })
                .unwrap();
        }
    }

    #[test]
    #[ignore = "live CC0 publisher and an isolated default profile"]
    fn live_archive_books_read_without_a_country_selection() {
        let mut app = test_app(false);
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
        let mut app = test_app(folder.is_some());
        app.update(|cx| cx.set_reduce_motion(true));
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
                            "{id}: {} verified bytes, {} reading pages",
                            r.original.as_ref().unwrap_or(&r.text).len(),
                            r.pages.len()
                        );
                        r.pages.len()
                    })
                    .unwrap();
                let stride = if tv { 2 } else { 1 };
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
                assert_eq!(page(&mut app), stride);
                key(&mut app, window, "right");
                assert_eq!(page(&mut app), 2 * stride);
                if let Some(folder) = &folder {
                    let image = app.capture_screenshot(window.into()).unwrap();
                    image.save(folder.join(format!("reader-{id}.png"))).unwrap();
                }
                if tv {
                    key(&mut app, window, "left");
                } else {
                    tap(&mut app, window, 57., 812.);
                }
                assert_eq!(page(&mut app), stride);
                key(&mut app, window, "i");
                key(&mut app, window, "escape");
                assert_eq!(page(&mut app), stride);
                key(&mut app, window, "end");
                key(&mut app, window, "right");
                assert_eq!(page(&mut app), (pages - 1) / stride * stride);
                key(&mut app, window, "home");
                assert_eq!(page(&mut app), 0);
                key(&mut app, window, "i");
                key(&mut app, window, "f");
                window
                    .update(&mut app, |root, _, _| {
                        let r = root.reader.as_ref().unwrap();
                        assert!(
                            r.plain
                                && !r.credits
                                && r.text.contains("*** START OF THE PROJECT GUTENBERG EBOOK ")
                        );
                    })
                    .unwrap();
                key(&mut app, window, "i");
                key(&mut app, window, "f");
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
