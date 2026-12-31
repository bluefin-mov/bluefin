//! Stable geometry for the feature and title page, independent of network or
//! decoder timing. All image sizes share the same content identity.
use super::*;
pub(crate) mod art;
pub(crate) mod marks;
pub(super) use marks::card as fitted;

#[derive(Clone, Copy, Debug)]
pub(super) struct Stage {
    pub full_screen: bool,
    pub(super) ink: u32,
    pub(super) bleed: f32,
    pub(super) guide_insets: Option<(f32, f32)>,
    home_height: Option<f32>,
    stacked: bool,
    short: bool,
    pub(super) width: f32,
    pub(super) height: f32,
}

#[derive(Clone, Copy, Debug)]
struct Frame {
    height: f32,
    art_width: f32,
    art_height: f32,
    copy_width: f32,
    inset: f32,
    font: f32,
    tight: bool,
}

impl Stage {
    pub fn new(w: f32, h: f32, nav: &Layout) -> Self {
        // Mirror the outer padding, 8pt rail margins and sidebar plus gap.
        // Read the actual viewport on every resize, including split windows.
        let inset = if nav.compact {
            10.
        } else if nav.top {
            32.
        } else {
            22.
        };
        let sidebar = if !nav.side {
            0.
        } else if nav.compact {
            184.
        } else {
            222.
        };
        let width = (w - 2. * inset - 16. - sidebar).max(1.);
        Self {
            full_screen: false,
            ink: material::PAPER,
            bleed: 0.,
            guide_insets: None,
            home_height: None,
            stacked: w <= h || width < 486.,
            short: h < 540.,
            width,
            height: h,
        }
    }

    pub fn full_screen(mut self, width: f32) -> Self {
        self.full_screen = true;
        self.width = width;
        self
    }

    // Reserve the Home toolbar, shortcut row and their actual layout gaps.
    // A source image never decides whether navigation fits in the viewport.
    pub fn home(mut self, compact: bool, top: bool, insets: Option<(f32, f32)>) -> Self {
        if self.stacked {
            return self;
        }
        let edges = insets.map_or_else(
            || {
                if self.full_screen {
                    0.
                } else if compact {
                    20.
                } else {
                    44.
                }
            },
            |(start, end)| start + end,
        );
        let toolbar = if top { 0. } else { 50. + 12. };
        self.home_height = Some((self.height - edges - toolbar - 42. - 12. - 8.).max(128.));
        self
    }

    fn card_radius(self) -> f32 {
        if self.home_height.is_some() { material::PANEL_RADIUS } else { 28. }
    }

    fn video(self) -> Frame {
        let width = self.width;
        let height = width * (9. / 16.);
        let inset = (width * 0.052).clamp(14., 98.);
        let copy_width = if width < 560. {
            width - inset * 2.
        } else {
            (width * 0.52).clamp(340., 900.).min(width - inset * 2.)
        };
        Frame {
            height,
            art_width: width,
            art_height: height,
            copy_width,
            inset,
            font: (width * 0.067).clamp(25., 84.).min(self.height * 0.092),
            tight: width < 890. || self.short,
        }
    }

    fn frame(self, detail: bool) -> Frame {
        let width = self.width;
        // Allocate a native widescreen canvas before network artwork arrives.
        // A different source aspect is fitted *inside* it, never zoomed.
        if self.stacked {
            let inset = (width * 0.049).clamp(14., 32.);
            let art_height = width * 9. / 16.;
            let font = (width * 0.096).clamp(25., 53.);
            let tight = width < 550.;
            let copy_height = 2. * (font * 1.09).ceil() + if tight { 132. } else { 170. };
            return Frame {
                height: art_height + copy_height,
                art_width: width,
                art_height,
                copy_width: (width - inset * 2.).max(1.),
                inset,
                font,
                tight,
            };
        }
        let tight = self.short || width < 875.;
        let inset = (width * 0.031).clamp(15., 68.);
        let ideal = width * if detail { 0.614 } else { 0.586 };
        let budget = (self.height
            * if self.short {
                0.66
            } else if detail {
                0.65
            } else {
                0.57
            })
        .max(176.);
        let art_width = ideal.min(budget * 16. / 9.).min((width - 242.).max(0.));
        let art_height = art_width * 9. / 16.;
        let height = self.home_height.unwrap_or_else(|| art_height.max(if tight { 202. } else { 290. }));
        let copy_width = (width - art_width - 1.55 * inset).min(820.);
        Frame {
            height,
            art_width,
            art_height,
            copy_width,
            inset,
            font: (copy_width * 0.119).min(height * 0.159).clamp(22., 84.),
            tight,
        }
    }
}

impl Frame {
    fn title(&self, title: &str, lines: usize, cx: &Context<Bluefin>) -> (f32, f32) {
        // Use actual glyph advances, including non-Latin scripts. Keep the
        // title reserve fixed as covers arrive so actions never move.
        let mut face = gpui::font(if cfg!(target_family = "wasm") {
            "Inter"
        } else {
            ".SystemUIFont"
        });
        face.weight = FontWeight::BOLD;
        let fragments = [gpui::LineFragment::text(title)];
        let mut size = self.font.round();
        let min = (size * 0.63).max(19.).ceil();
        while size > min {
            let mut wrapper = cx.text_system().line_wrapper(face.clone(), px(size));
            if wrapper
                .wrap_line(
                    &fragments,
                    px(self.copy_width * 0.96),
                    gpui::IndentAdjustment::NoIndent,
                )
                .nth(lines - 1)
                .is_none()
            {
                break;
            }
            size = (size * 0.9).floor().max(min);
        }
        (size, (size * 1.09).ceil())
    }
}

// Keep alpha intact so every card can fill its own bounds around the mark.
pub(super) fn decode_logo(bytes: Vec<u8>) -> Result<image::RgbaImage, String> {
    let logo = instance::decode_artwork(bytes, (800, 400))?;
    if logo.width() < 80 || logo.height() < 18 {
        return Err("Title art is too small".into());
    }
    let ink: u64 = logo.pixels().map(|p| u64::from(p[3])).sum();
    if ink < u64::from(logo.width()) * u64::from(logo.height()) * 2 {
        return Err("Empty title art".into());
    }
    Ok(logo)
}

pub(super) fn symbol(action: Action) -> gpui::Svg {
    match action {
        Action::Play => gpui::svg().data(br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="black" d="M5 4.5Q5 1 8 2.8L21 10.4Q23.5 12 21 13.6L8 21.2Q5 23 5 19.5Z"/></svg>"#),
        Action::Read | Action::Chapters => nav_icon(Shelf::Books),
        _ => gpui::svg().data(br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path stroke="black" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round" fill="none" d="M4 12h15m-7-7 7 7-7 7"/></svg>"#),
    }
}

fn caption(t: &Tile) -> String {
    if matches!(
        t.source_title.as_str(),
        "Continue Watching" | "Up Next" | "Continue watching" | "Up next"
    ) {
        return t.source_title.to_uppercase();
    }
    match (t.shelf, t.category.as_str()) {
        (Shelf::Series, "Episode") => "EPISODE",
        (Shelf::Series, _) => "TV SERIES",
        (Shelf::Books, _) => "BOOK",
        (Shelf::Audiobooks, _) => "AUDIOBOOK",
        (Shelf::Music, "MusicArtist") => "ARTIST",
        (Shelf::Music, "MusicAlbum") => "ALBUM",
        (Shelf::Music, _) => "MUSIC",
        (Shelf::Podcasts, _) => "PODCAST",
        (Shelf::Movies, _) => "FILM",
        _ => return t.shelf.title().to_uppercase(),
    }
    .into()
}

fn fit_size(iw: f32, ih: f32, w: f32, h: f32) -> (f32, f32) {
    let scale = (w / iw).min(h / ih);
    (iw * scale, ih * scale)
}

// GPUI can expand a percentage-sized image to its intrinsic aspect ratio
// before object-fit runs. Specify BOTH dimensions, centered inside the slot,
// so even 4:3 and 2.39:1 art cannot overlap the copy or hit a parent clip.
fn fit_image(art: Arc<RenderImage>, w: f32, h: f32) -> gpui::Img {
    let size = art.size(0);
    let (iw, ih) = (size.width.0.max(1) as f32, size.height.0.max(1) as f32);
    let (width, height) = fit_size(iw, ih, w, h);
    img(art)
        .absolute()
        .left(px((w - width) * 0.5))
        .top(px((h - height) * 0.5))
        .w(px(width))
        .h(px(height))
        .object_fit(ObjectFit::Contain)
}

pub(super) fn is_video(tile: &Tile) -> bool {
    tile.shelf.cinema() || tile.shelf == Shelf::YouTube || tile.category == "MusicVideo"
}

pub(super) fn source_action(tile: &Tile) -> bool {
    !tile.source_url.is_empty() && tile.action != Action::Open && !youtube::is_release(tile)
}

pub(super) fn primary(tile: &Tile) -> Action {
    if series::direct(tile) {
        Action::Play
    } else {
        tile.action
    }
}

// Read a sparse grid from the existing CPU-side pixels. No GPU readback,
// full-frame filter, or image mutation. A dark frame retains its contrast.
fn exposure(art: &RenderImage) -> u32 {
    let Some(bytes) = art.as_bytes(0) else {
        return 74;
    };
    let size = art.size(0);
    let (w, h) = (size.width.0 as usize, size.height.0 as usize);
    let mut light = [0u32; 48];
    for y in 4..10 {
        for x in 0..8 {
            let i = ((h * y / 10) * w + w * (x + 1) / 16) * 4;
            if let Some([b, g, r, _]) = bytes.get(i..i + 4) {
                light[(y - 4) * 8 + x] = (19 * *b as u32 + 183 * *g as u32 + 54 * *r as u32) >> 8;
            }
        }
    }
    // Protect text across highlights without letting a single specular
    // reflection dim a whole scene.
    let (_, level, _) = light.select_nth_unstable(38);
    shade_for_level(*level)
}

fn shade_for_level(level: u32) -> u32 {
    // Aim for a level of 65 under the silver text. Navy has a luma of
    // approximately 22. Leave already-dark frames almost untouched.
    let alpha = 255u32.saturating_sub(255 * (65 - 22) / level.saturating_sub(22).max(1));
    alpha.clamp(22, 166)
}

pub(super) fn synopsis_copy(
    text: &str,
    width: f32,
    size: f32,
    lines: usize,
    cx: &Context<Bluefin>,
) -> String {
    let mut face = gpui::font(if cfg!(target_family = "wasm") {
        "Inter"
    } else {
        ".SystemUIFont"
    });
    face.weight = FontWeight::SEMIBOLD;
    let mut wrapper = cx.text_system().line_wrapper(face, px(size));
    let paragraph = text.lines().next().unwrap_or_default().trim();
    let fragments = [gpui::LineFragment::text(paragraph)];
    let mut wraps = wrapper.wrap_line(
        &fragments,
        px(width * 0.94),
        gpui::IndentAdjustment::NoIndent,
    );
    // Leave room for the ellipsis. Use the platform's break opportunities
    // so languages without spaces also get a complete, readable excerpt.
    match wraps.nth(lines - 1) {
        Some(b) => format!(
            "{}…",
            paragraph[..b.ix].trim_end_matches([' ', ',', ';', ':'])
        ),
        None => paragraph.to_owned(),
    }
}

// Offset a single translucent shadow. Repainting each glyph on four sides
// made small text look outlined and multiplied shaping and raster work.
pub(super) fn overlay_text(
    value: String,
    size: f32,
    line: f32,
    lines: usize,
    weight: FontWeight,
    shadow: bool,
) -> gpui::Div {
    let label = || {
        div()
            .text_size(px(size))
            .line_height(px(line))
            .line_clamp(lines)
            .text_ellipsis()
            .font_weight(weight)
            .child(value.clone())
    };
    div()
        .relative()
        .w_full()
        .flex_none()
        .when(shadow, |d| {
            d.child(
                label()
                    .absolute()
                    .top(px((size * 0.035).clamp(1., 2.)))
                    .w_full()
                    .text_color(rgba((NAVY << 8) | 158)),
            )
        })
        .child(label().relative())
}

pub(super) fn aspect(image: &RenderImage) -> f32 {
    let size = image.size(0);
    size.width.0.max(1) as f32 / size.height.0.max(1) as f32
}

pub(super) fn banner(width: f32, height: f32, inset: f32) -> gpui::Div {
    div()
        .absolute()
        .top_0()
        .left_0()
        .w(px(width))
        .h(px(height))
        .flex()
        .flex_col()
        .justify_end()
        .items_start()
        .gap_1()
        .px(px(inset))
        .pb(px(inset * 0.85))
        .text_color(rgb(material::PAPER))
        .bg(linear_gradient(
            180.,
            linear_color_stop(rgba(NAVY << 8), 0.22),
            // Leave the bottom of the fitted still visible behind the synopsis.
            linear_color_stop(rgba((NAVY << 8) | 208), 1.),
        ))
}

pub(super) fn wordmark(
    art: Arc<RenderImage>,
    max_w: f32,
    max_h: f32,
    scene: Option<&RenderImage>,
) -> gpui::Div {
    let ratio = aspect(&art);
    let width = (max_h * ratio).min(max_w);
    marks::heading(art, width, width / ratio, scene)
}

impl Bluefin {
    pub(super) fn feature<'a>(&self, tiles: &[&'a Tile]) -> Option<&'a Tile> {
        if self.parent.is_some()
            || self.all_titles
            || !matches!(
                self.shelf,
                Shelf::Home
                    | Shelf::Movies
                    | Shelf::Series
                    | Shelf::Books
                    | Shelf::Audiobooks
                    | Shelf::Music
                    | Shelf::Podcasts
            )
            || !self.query.is_empty()
            || !self.category.is_empty()
            || !self.source.is_empty()
            || self.sort != Sort::Featured
        {
            return None;
        }
        if self.shelf == Shelf::Home {
            return self
                .home
                .selection
                .as_ref()
                .and_then(|target| {
                    tiles
                        .iter()
                        .copied()
                        .chain(self.home_release())
                        .find(|t| target.matches(t))
                })
                .or_else(|| tiles.first().copied())
                .or_else(|| self.home_release());
        }
        tiles.iter().copied().find(|t| t.action != Action::Open)
    }

    pub(super) fn rotate_feature(&mut self, forward: bool) {
        let rows = self.results();
        let Some(first) = self.feature(&rows) else {
            return;
        };
        let picks: Vec<_> = rows
            .into_iter()
            .filter(|t| t.category != "Film extras")
            .chain(self.home_release())
            .collect();
        if picks.len() < 2 {
            return;
        }
        let current = picks
            .iter()
            .position(|t| std::ptr::eq(*t, first))
            .unwrap_or(0);
        let next = (current + if forward { 1 } else { picks.len() - 1 }) % picks.len();
        self.home.selection = Some(surface::Target::from(picks[next]));
    }

    fn feature_brand(&self, tile: &Tile) -> Option<art::Images> {
        // Home can render from the package alone. Do not contact an
        // external image provider before the viewer browses a title.
        if !self.preferences.source_enabled("wikimedia") {
            return None;
        }
        let mut images = art::featured(tile)?;
        if self.shelf == Shelf::Home && self.detail.is_none() {
            images.logo = images.logo.filter(|u| self.previews.image_url(u).is_some());
            images.still = images
                .still
                .filter(|u| self.previews.image_url(u).is_some());
        }
        Some(images)
    }

    fn feature_logo(&self, tile: &Tile) -> Option<String> {
        attached::logo(tile).or_else(|| self.feature_brand(tile)?.logo.map(str::to_owned))
    }

    fn feature_visual(&self, tile: &Tile) -> (Option<String>, Option<Arc<RenderImage>>) {
        let key =
            attached::backdrop(tile).or_else(|| self.feature_brand(tile)?.still.map(str::to_owned));
        let image = match tile.source.as_str() {
            instance::DEVICE => self.on_device.backdrop(tile),
            instance::LIBRARY => self.library.backdrop(tile),
            _ => key.as_deref().and_then(|k| self.previews.image_url(k)),
        }
        .or_else(|| self.artwork(tile))
        .or_else(|| self.poster(tile));
        (key, image)
    }

    fn stage_art(
        &self,
        tile: &Tile,
        stage: Stage,
        frame: Frame,
        video: bool,
        visual: (Option<String>, Option<Arc<RenderImage>>),
        cx: &Context<Self>,
    ) -> gpui::Div {
        let (key, art) = visual;
        let home_panel = stage.home_height.is_some();
        let mut scene = div().absolute().inset_0().overflow_hidden()
            .when(home_panel, |d| d.rounded(px(stage.card_radius())));
        if let Some(key) = key {
            scene = scene.when_some(self.previews.visible_url(key, cx), |d, layer| {
                d.child(layer)
            });
        }
        if let Some(art) = art {
            let size = art.size(0);
            let wide = size.width.0 > size.height.0;
            if video && (wide || home_panel) {
                // A soft local shadow belongs to the copy, never the entire still.
                let r = if home_panel {
                    stage.card_radius()
                } else if stage.full_screen || stage.bleed > 0. {
                    0.
                } else if frame.tight {
                    24.
                } else {
                    34.
                };
                scene = if home_panel {
                    // The image paints its own rounded bounds. A parent's
                    // overflow clip does not round the texture on every host.
                    scene.child(
                        gpui::img(art.clone())
                            .absolute()
                            .top_0()
                            .left_0()
                            .w(px(frame.art_width))
                            .h(px(frame.art_height))
                            .rounded(px(r))
                            .object_fit(gpui::ObjectFit::Cover),
                    )
                } else {
                    scene.child(fitted(art.clone(), frame.art_width, frame.art_height, r))
                };
                if stage.width >= 590. {
                    let shade = (exposure(&art) * 5 / 4).min(205);
                    #[cfg(not(target_os = "tvos"))]
                    let shadow = gpui::Background::reading_shadow(rgba((NAVY << 8) | shade));
                    #[cfg(target_os = "tvos")]
                    let shadow = rgba((NAVY << 8) | shade.min(97));
                    scene = scene.child(
                        div()
                            .absolute()
                            .top_0()
                            .left_0()
                            .w(px(frame.art_width))
                            .h(px(frame.art_height))
                            .rounded(px(r))
                            .bg(shadow),
                    );
                }
            } else {
                // A portrait-only source keeps its own proportions and never
                // becomes a cropped backdrop. Reserve the same scroll extent.
                let (width, height, top) = if video && stage.width < 590. {
                    (frame.art_width * 0.48, frame.art_height, 0.)
                } else if video {
                    (
                        frame.art_width * 0.34,
                        frame.art_height * 0.78,
                        frame.art_height * 0.14,
                    )
                } else {
                    (
                        frame.art_width,
                        frame.art_height,
                        if stage.stacked {
                            0.
                        } else {
                            (frame.height - frame.art_height) * 0.5
                        },
                    )
                };
                scene = scene.child(
                    div()
                        .absolute()
                        .right_0()
                        .top(px(top))
                        .w(px(width))
                        .h(px(height))
                        .child(fitted(
                            art,
                            width,
                            height,
                            if tile.shelf == Shelf::Books { 8. } else { 18. },
                        )),
                );
            }
        } else {
            if video && self.home_root() && self.detail.is_none() {
                scene = scene.child(home::backdrop(
                    tile, frame.art_width, frame.art_height,
                    if home_panel { stage.card_radius() } else { 0. },
                ));
            }
            scene = scene.when_some(self.previews.visible(tile, cx), |d, layer| d.child(layer));
            if !video
                && matches!(
                    tile.shelf,
                    Shelf::Books | Shelf::Audiobooks | Shelf::Podcasts | Shelf::Music
                )
            {
                let h = frame.art_height * 0.94;
                let w = h * if tile.shelf == Shelf::Books {
                    0.687
                } else {
                    1.
                };
                let top = if stage.stacked {
                    0.
                } else {
                    (frame.height - frame.art_height) * 0.5
                };
                scene = scene.child(
                    div()
                        .absolute()
                        .right_0()
                        .top(px(top))
                        .w(px(frame.art_width))
                        .h(px(frame.art_height))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(jacket::jacket(tile, w, h)),
                );
            }
        }
        scene
    }

    pub(super) fn feature_card(
        &self,
        t: &Tile,
        stage: Stage,
        detail: bool,
        multiple: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let video = is_video(t);
        let separate = video && stage.width < 590.;
        let on_home = !detail && self.home_root();
        let carousel = on_home && (multiple || self.home_release().is_some());
        let visual = if youtube::is_release(t) && self.shelf == Shelf::Home {
            let image = self.release_art.get_or_init(|| {
                cx.svg_renderer()
                    .render_single_frame(include_bytes!("../assets/crab-rave.svg"), 1.)
                    .ok()
            });
            (None, image.clone())
        } else {
            self.feature_visual(t)
        };
        let pending = visual.0.as_deref().is_some_and(|url| {
            !self.previews.failed(url) && self.previews.image_url(url).is_none()
        });
        let ratio = visual
            .1
            .as_deref()
            .filter(|_| !pending)
            .map(aspect)
            .unwrap_or(16. / 9.);
        let split = separate && ratio <= 1.;
        let frame = if video {
            let mut f = stage.video();
            f.art_width += stage.bleed * 2.;
            // The Home panel owns the bounds, even while artwork is loading.
            // Other pages may still size their stills to the source aspect.
            if let Some(height) = stage.home_height {
                f.art_height = height;
                f.font = f.font.min(height * 0.14).max(19.);
            } else if (on_home && t.source == requests::SOURCE) || (ratio - 16. / 9.).abs() < 0.02 {
                // Explore can return a poster, a title mark or a still.
                // Reserve the same space while it loads so an arriving
                // cover cannot shift every shelf during a swipe.
                f.art_height = (f.art_width * 9. / 16.).round();
            } else if ratio > 1. {
                f.art_height = (f.art_width / ratio).round();
            } else if split {
                f.art_height = (f.art_width * 0.48 / ratio).min(stage.height * 0.68);
            }
            if detail && !separate && ratio > 1. {
                // A 4:3 still at full column width can extend past the bottom
                // in landscape. Fit it inside the visible detail pane.
                let margin = if stage.full_screen {
                    0.
                } else if stage.short {
                    36.
                } else {
                    60.
                };
                f.art_height = f.art_height.min((stage.height - margin).max(192.));
            }
            f.height = f.art_height;
            if separate {
                f.font = (stage.width * 0.08)
                    .clamp(24., 40.)
                    .min(f.art_height * 0.19);
                f.copy_width = stage.width;
                f.inset = 0.;
            }
            f
        } else {
            stage.frame(detail)
        };
        let Frame {
            height,
            inset,
            tight,
            ..
        } = frame;
        let first = surface::Target::from(t);
        let info = first.clone();
        let focus = if cfg!(target_os = "tvos")
            || self.in_menu
            || (!detail && (self.rail_focus.is_some() || self.shuffle.focus.is_some()))
        {
            None
        } else {
            Some(if detail {
                self.detail_choice
            } else {
                self.feature_choice
            })
        };
        let has_source = source_action(t);
        let action = primary(t);
        let resume = on_home && home::continuing(t);
        let listing = on_home && (action == Action::Open || t.source == requests::SOURCE);
        let label = match action {
            _ if listing => match t.shelf {
                Shelf::Books => "Where to read",
                Shelf::Music | Shelf::Podcasts | Shelf::Audiobooks => "Where to listen",
                _ => "Where to watch",
            },
            Action::Open if t.shelf == Shelf::Books && t.source == "apple-books" => {
                "View in store ↗"
            }
            Action::Play if resume && t.parent.is_some() && material::progress(t).is_none() => {
                "Play next"
            }
            Action::Play if youtube::is_release(t) && self.shelf == Shelf::Home => "YouTube",
            Action::Play | Action::Read
                if t.source_title.eq_ignore_ascii_case("Continue Watching")
                    || material::progress(t).is_some() =>
            {
                "Resume"
            }
            Action::Browse if resume && t.shelf == Shelf::Podcasts => "Resume",
            Action::Browse if t.shelf == Shelf::Podcasts => "Show episodes",
            Action::Browse if t.shelf == Shelf::Series => "Episodes",
            _ => action.label(),
        };
        let short = video || stage.stacked || height < 263. || stage.short;
        let visible = if stage.short && on_home && video && !self.television {
            height.min((stage.height - 146.).max(155.))
        } else if stage.full_screen {
            height.min(stage.height)
        } else {
            height.min((stage.height - if detail { 36. } else { 96. }).max(164.))
        };
        let summary = t.description.trim();
        let summary = summary
            .split_once(". ")
            .filter(|(lead, _)| lead.chars().count() >= 48)
            .map_or(summary, |(lead, _)| &summary[..=lead.len()]);
        let (display_title, author) = if t.shelf == Shelf::Books && t.source == editions::ARCHIVE {
            t.title.rsplit_once(" by ").unwrap_or((&t.title, ""))
        } else {
            (t.title.as_str(), "")
        };
        let meta = if !author.is_empty() {
            author.to_owned()
        } else if !t.subtitle.trim().is_empty() && t.subtitle != t.category && t.subtitle != t.title
        {
            t.subtitle.clone()
        } else {
            String::new()
        };
        let synopsis = (!detail || stage.full_screen)
            && !stage.stacked
            && visible > 474.
            && !summary.is_empty()
            && summary != meta
            && t.category != "Episode";
        // Flat buttons share the page surface. Only controls with actual
        // artwork behind them need to interrupt a render pass for a copy.
        let page_ink = (separate || !video).then_some(stage.ink);
        let primary = self
            .action_pill(
                "feature-start",
                label,
                Some(action),
                focus == Some(0),
                tight,
                page_ink,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if detail {
                    if let Some(t) = this.detail.clone() {
                        this.activate(t, cx);
                    }
                } else {
                    this.select_target(&first, listing, cx);
                }
                this.changed(cx);
            }));
        let mut actions = div()
            .flex()
            .items_center()
            .flex_none()
            .flex_wrap()
            .gap(px(if tight { 10. } else { 14. }))
            .when(separate, |d| d.w_full().justify_center());
        if self.tv_details(t) && !self.airing_now(t) {
            actions = actions.child(self.recording_controls(t, SILVER, cx));
        } else {
            actions = actions.child(primary.when(separate, |d| d.flex_1()));
        }
        if !detail && !listing {
            actions = actions.child(
                self.action_pill(
                    "feature-info",
                    "Details",
                    None,
                    focus == Some(1),
                    tight,
                    page_ink,
                )
                .when(separate, |d| d.flex_1())
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.select_target(&info, true, cx);
                    this.changed(cx);
                })),
            );
            if self.television && self.shelf != Shelf::Home {
                actions = actions.child(
                    self.action_pill(
                        "feature-all",
                        if self.shelf.has_library() {
                            "My Library"
                        } else {
                            "All titles"
                        },
                        None,
                        focus == Some(2),
                        tight,
                        page_ink,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.all_titles = true;
                        this.selected = 0;
                        this.reset_scroll();
                        this.changed(cx);
                    })),
                );
            }
        } else if series::direct(t) {
            actions = actions.child(
                self.action_pill(
                    "feature-episodes",
                    "Episodes",
                    Some(Action::Browse),
                    focus == Some(1),
                    tight,
                    page_ink,
                )
                .when(separate, |d| d.flex_1())
                .on_click(cx.listener(|this, _, _, cx| {
                    if let Some(show) = this.detail.clone().filter(series::direct) {
                        this.browse_children(show);
                        this.changed(cx);
                    }
                })),
            );
        } else if detail && has_source {
            let url = t.source_url.clone();
            actions = actions.child(
                self.action_pill(
                    "feature-source",
                    if t.shelf == Shelf::Live {
                        "Schedule ↗"
                    } else {
                        "Source ↗"
                    },
                    None,
                    focus == Some(1),
                    tight,
                    page_ink,
                )
                .on_click(move |_, _, cx| cx.open_url(&url)),
            );
        }
        let key = self.feature_logo(t);
        let logo = match t.source.as_str() {
            instance::DEVICE => self.on_device.title_logo(t),
            instance::LIBRARY => self.library.title_logo(t),
            _ => key.as_deref().and_then(|k| self.previews.image_url(k)),
        };
        let logo_load = key.and_then(|k| self.previews.visible_url(k, cx));
        let lines = if detail && !stage.stacked && visible >= 430. {
            4
        } else if detail && !stage.stacked && visible >= 323. {
            3
        } else {
            2
        };
        let heading = if let Some(art) = logo {
            let max_h = if separate {
                (frame.art_height * 0.30).min(78.)
            } else if video {
                (visible * 0.25).min(frame.font * 2.4)
            } else if detail && !stage.stacked {
                (height * 0.36).min(frame.font * 3.1)
            } else {
                frame.font * 2.06
            };
            wordmark(
                art,
                frame.copy_width
                    * if split {
                        0.46
                    } else if separate {
                        0.68
                    } else {
                        1.
                    },
                max_h,
                visual
                    .1
                    .as_deref()
                    .filter(|_| video && !split),
            )
        } else {
            let mut title_frame = frame;
            if split {
                title_frame.copy_width = frame.art_width * 0.52 - 2. * stage.bleed.max(12.);
            }
            let (title_size, line) = title_frame.title(display_title, lines, cx);
            overlay_text(
                display_title.to_owned(),
                title_size,
                line,
                lines,
                FontWeight::BOLD,
                video,
            )
        };
        let body_size = (frame.copy_width * 0.034).clamp(if video { 14. } else { 15. }, 21.);
        let mut heading = Some(heading);
        let upper = separate.then(|| {
            let inset = (frame.art_width - stage.width) * 0.5;
            let w = if split {
                frame.art_width * 0.52
            } else {
                frame.art_width
            };
            let mut layer = banner(w, frame.art_height, inset.max(12.))
                .when(split, |d| d.bg(rgb(NAVY)).justify_center())
                .when(split && carousel, |d| d.pb(px(48.)))
                .child(heading.take().unwrap());
            if !summary.is_empty() && summary != meta && frame.art_height >= 165. {
                let size = body_size * 0.94;
                layer = layer.child(overlay_text(
                    synopsis_copy(summary, w - 2. * inset.max(12.), size, 2, cx),
                    size,
                    body_size * 1.28,
                    2,
                    FontWeight::MEDIUM,
                    true,
                ));
            }
            layer
        });
        let mut copy = div()
            .relative()
            .flex()
            .flex_col()
            .flex_none()
            .justify_center()
            .w(px(frame.copy_width))
            .when(separate || stage.stacked && !video, |d| {
                d.items_center().text_center().pt(px(15.))
            })
            .gap(px(if separate {
                4.
            } else if tight {
                7.
            } else {
                11.
            }))
            .when(
                on_home && !video && (resume || self.library_member(t)),
                |d| {
                    d.child(home::badge(
                        t,
                        if resume {
                            home::label(t)
                        } else {
                            "From My Library"
                        },
                        material::progress(t),
                        self.preferences.glass,
                    ))
                },
            )
            .when(
                !short && (!on_home || (!resume && !self.library_member(t))),
                |d| {
                    d.child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .w(px(21.))
                                    .h(px(3.))
                                    .rounded_full()
                                    .bg(rgb(PERIWINKLE)),
                            )
                            .child(
                                overlay_text(
                                    caption(t),
                                    (body_size * 0.76).clamp(11., 17.),
                                    19.,
                                    1,
                                    FontWeight::BOLD,
                                    video,
                                )
                                .flex_1(),
                            ),
                    )
                },
            )
            .when_some(heading, |d, h| d.child(h));
        if !meta.is_empty() && !(video && !separate && height < 180. && t.category != "Episode") {
            copy = copy.child(overlay_text(
                meta,
                body_size,
                body_size * 1.28,
                1,
                FontWeight::MEDIUM,
                video && !separate,
            ));
        }
        if synopsis {
            let lines = if stage.full_screen && visible >= 660. {
                3
            } else {
                2
            };
            let size = body_size * 0.94;
            copy = copy.child(overlay_text(
                synopsis_copy(summary, frame.copy_width, size, lines, cx),
                size,
                body_size * 1.28,
                lines,
                FontWeight::MEDIUM,
                video && !separate,
            ));
        }
        copy = copy.child(
            div()
                .flex()
                .w_full()
                .when(stage.stacked && !video, |d| d.justify_center())
                .pt(px(if separate { 10. } else { 5. }))
                .child(actions),
        );
        let arrow_bottom = if separate {
            0.
        } else {
            height - visible + (visible * 0.084).clamp(16., 68.)
        };
        let progress = resume.then(|| material::progress(t)).flatten();
        let context = if resume {
            Some(home::label(t))
        } else if on_home && self.library_member(t) {
            Some("From My Library")
        } else {
            None
        };

        div()
            .id(if detail { "detail-stage" } else { "hero" })
            .relative()
            .flex()
            .flex_col()
            .flex_none()
            .w_full()
            .when(!separate, |d| d.rounded(px(stage.card_radius())).overflow_hidden().h(px(height)).pl(px(inset)))
            .when(video && stage.bleed > 0., |d| {
                d.mx(px(-stage.bleed))
                    .w(px(frame.art_width))
                    .when(!on_home || stage.home_height.is_none(), |d| d.rounded_none())
            })
            .when(separate, |d| d.pt(px(frame.art_height)).items_center())
            .when(stage.stacked && !video, |d| d.pt(px(frame.art_height)))
            .when(!separate && video, |d| d.bg(rgb(NAVY)).text_color(rgb(material::PAPER)))
            .when(!video, |d| d.justify_center())
            .when(video && !separate, |d| {
                d.when(stage.full_screen && !on_home, |d| d.rounded_none())
                    .justify_end()
                    .pb(px(arrow_bottom))
            })
            .child(self.stage_art(t, stage, frame, video, visual, cx))
            .when_some(upper,|d,layer|d.child(layer))
            .when_some(logo_load, |d, layer| d.child(layer))
            .child(copy)
            .when_some(context.filter(|_| video), |d, title| d.child(
                div().absolute().top(px(12.)).left(px(16.)).child(home::badge(t, title, progress, self.preferences.glass))
            ))
            .when(carousel, |d| {
                let mut controls = div().absolute()
                    .when(split, |d| d.left(px(stage.bleed.max(12.))).top(px(frame.art_height - 52.))
                        .rounded_full().when(self.preferences.glass, |d| d.child(material::glass(1000., SILVER, false))))
                    .when(!split && (separate || !video && stage.stacked), |d| d.top(px(((frame.art_height - 44.) * 0.5).max(0.))).left(px(5.)).right(px(5.)).justify_between())
                    .when(!separate && (video || !stage.stacked), |d| d.bottom(px(arrow_bottom)).right(px(inset))
                        .rounded_full().when(!self.preferences.glass,|d| d.bg(rgba((NAVY<<8)|161))).px_1()
                        .when(self.preferences.glass, |d| d.child(material::glass(1000., SILVER, false))))
                    .flex().items_center();
                for (id, forward, path) in [("previous-feature", false, "M15 5 8 12l7 7"), ("next-feature", true, "M9 5l7 7-7 7")] {
                    controls = controls.child(div().id(id).size(px(44.)).flex().items_center()
                        .justify_center().rounded_full().cursor_pointer()
                        .relative()
                        .when(!split && (separate || !video && stage.stacked), |d| d.child(div().absolute().inset(px(5.)).rounded_full()
                            .when(self.preferences.glass,|d| d.child(material::rim(1000., SILVER, false)))
                            .when(!self.preferences.glass,|d| d.bg(rgba((NAVY<<8)|123)))))
                        .hover(|d| d.bg(rgba(0xffffff18)))
                        .child(gpui::svg().data(format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="none" stroke="black" stroke-width="2.3" stroke-linecap="round" stroke-linejoin="round" d="{path}"/></svg>"#).as_bytes()).size(px(19.)).text_color(rgb(material::PAPER)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.rotate_feature(forward);
                            this.feature_choice = 0;
                            this.changed(cx);
                        })));
                }
                d.child(controls)
            })
    }

    fn action_pill(
        &self,
        id: &'static str,
        label: &'static str,
        action: Option<Action>,
        focused: bool,
        tight: bool,
        page_ink: Option<u32>,
    ) -> gpui::Stateful<gpui::Div> {
        let bright = focused
            || !cfg!(target_os = "tvos")
                && !self.television
                && action.is_some()
                && (self.in_menu || self.rail_focus.is_some() && self.detail.is_none());
        let ink = if self.preferences.glass {
            page_ink.unwrap_or(material::PAPER)
        } else if bright {
            NAVY
        } else {
            material::PAPER
        };
        div()
            .id(id)
            .relative()
            .flex_none()
            .cursor_pointer()
            .rounded(px(if tight { 20. } else { 24. }))
            .flex()
            .gap_2()
            .items_center()
            .justify_center()
            .h(px(if tight { 46. } else { 54. }))
            .px(px(if tight { 15. } else { 24. }))
            .text_size(px(if tight { 15. } else { 18. }))
            .font_weight(FontWeight::BOLD)
            .when(!self.preferences.glass, |d| {
                d.bg(if bright {
                    rgb(PERIWINKLE)
                } else {
                    rgba((NAVY << 8) | 208)
                })
            })
            .text_color(rgb(ink))
            .when(bright && !self.preferences.glass, |d| {
                d.child(texture::layer(
                    &self.selection,
                    if tight { 20. } else { 24. },
                ))
            })
            .when(self.preferences.glass, |d| {
                let radius = if tight { 20. } else { 24. };
                d.child(if page_ink.is_some() {
                    material::rim(radius, ink, bright)
                } else {
                    material::glass(radius, ink, bright)
                })
            })
            .when(bright && !self.preferences.glass, |d| {
                d.child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded(px(if tight { 20. } else { 24. }))
                        .bg(rgba(0xe3e8ffaf)),
                )
            })
            .when(
                focused && (!self.preferences.glass || self.television),
                |d| d.border_2().border_color(rgb(ink)),
            )
            .hover(|s| s.opacity(0.91))
            .active(|s| s.opacity(0.72))
            .when_some(action, |d, kind| {
                d.child(
                    symbol(kind)
                        .size(px(if tight { 16. } else { 19. }))
                        .text_color(rgb(ink)),
                )
            })
            .when(id == "feature-info", |d| {
                d.child(crate::info_icon().size(px(20.)).text_color(rgb(ink)))
            })
            .child(div().relative().child(label))
    }

    pub(super) fn title_page(
        &self,
        stage: Stage,
        insets: Option<(gpui::Pixels, gpui::Pixels)>,
        ink: u32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let tile = self.detail.as_ref().unwrap();

        let mut page = div()
            .id("detail")
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .overflow_y_scroll()
            .track_scroll(&self.detail_scroll)
            .restrict_scroll_to_axis()
            .gap_4()
            .when(!stage.full_screen, |d| d.p_2().px(px(stage.bleed.max(8.))))
            .when_some(insets, |d, (start, end)| d.pt(start + px(8.)).pb(end))
            .children(self.page_progress(ink, cx))
            .child(self.feature_card(tile, stage, true, false, cx));
        let mut meta = div().flex().flex_wrap().items_center().gap_3().child(
            self.button("close-detail", "‹ Back", ink)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.close_detail();
                    this.changed(cx);
                })),
        );
        // A stylized mark should never be the only way to read the name.
        if match tile.source.as_str() {
            instance::DEVICE => self.on_device.title_logo(tile),
            instance::LIBRARY => self.library.title_logo(tile),
            _ => self
                .feature_logo(tile)
                .and_then(|k| self.previews.image_url(&k)),
        }
        .is_some()
        {
            meta = meta.child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(tile.title.clone()),
            );
        }
        for text in [&tile.category, &tile.source_title] {
            if !text.is_empty() && text != &tile.subtitle {
                meta = meta.child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(text.clone()),
                );
            }
        }
        if series::direct(tile) && !tile.source_url.is_empty() {
            let url = tile.source_url.clone();
            meta = meta.child(
                self.button("series-source", "Source ↗", ink)
                    .when(self.detail_choice == 2, |d| {
                        d.border_2().border_color(rgb(ink))
                    })
                    .on_click(move |_, _, cx| cx.open_url(&url)),
            );
        }
        page = page.child(meta.when(stage.full_screen, |d| d.mx_10()));
        if let Some(section) = self.availability_section(tile, ink, cx) {
            page = page.child(section.when(stage.full_screen, |d| d.mx_10()));
        }
        if !tile.description.is_empty() && tile.description != tile.subtitle {
            page = page.child(
                div()
                    .when(stage.full_screen, |d| d.mx_10())
                    .max_w(px(930.))
                    .text_size(px(17.))
                    .line_height(px(25.))
                    .child(tile.description.clone()),
            );
        }
        if !tile.credit.is_empty() {
            page = page.child(
                div()
                    .when(stage.full_screen, |d| d.mx_10())
                    .max_w(px(950.))
                    .text_sm()
                    .line_height(px(21.))
                    .child(tile.credit.clone()),
            );
        }
        page.pb_4()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn artwork_fills_one_axis_without_losing_edges_or_stretching() {
        for (iw, ih, w, h) in [
            (180., 233., 342., 342.),
            (900., 900., 44., 44.),
            (1600., 900., 58., 86.),
            (1024., 768., 202., 151.5),
            (1920., 800., 390., 219.),
        ] {
            let (width, height) = fit_size(iw, ih, w, h);
            assert!(width <= w + 0.001 && height <= h + 0.001);
            assert!((width - w).abs() < 0.001 || (height - h).abs() < 0.001);
            assert!((width / height - iw / ih).abs() < 0.0001);
        }
    }
    #[test]
    fn shade_preserves_dark_stills_and_protects_copy_on_light_stills() {
        assert_eq!(shade_for_level(0), 22);
        assert_eq!(shade_for_level(56), 22);
        for light in 76..=205 {
            let shade = shade_for_level(light);
            let shown = (light * (255 - shade) + 22 * shade) / 255;
            assert!((64..=86).contains(&shown));
        }
        assert_eq!(shade_for_level(255), 166);
    }
    #[test]
    fn video_fills_the_stage_and_print_covers_have_separate_space() {
        for (w, h, tv) in [
            (320., 568., false),
            (390., 844., false),
            (844., 390., false),
            (820., 1180., false),
            (1180., 820., false),
            (1280., 720., true),
            (1920., 1080., true),
            (2560., 1080., false),
        ] {
            let layout = Layout::new(&catalog::ordered(&[]), w, h, tv);
            let stage = Stage::new(w, h, &layout);
            let video = if tv { stage.full_screen(w) } else { stage };
            let hero = video.video();
            assert_eq!(hero.art_width, video.width);
            assert_eq!(hero.height, hero.art_height);
            assert!(hero.copy_width + hero.inset <= video.width);
            for detail in [false, true] {
                let f = stage.frame(detail);
                assert!((f.art_width / f.art_height - 16. / 9.).abs() < 0.001);
                if stage.stacked {
                    assert_eq!(f.art_width, stage.width);
                    assert!(f.height - f.art_height >= 176.);
                } else {
                    assert!(f.copy_width + f.inset + f.art_width <= stage.width);
                    assert!(f.art_height <= f.height);
                }
            }
        }
    }

    #[test]
    fn unreadable_logos_use_text_and_dark_ink_has_a_light_backing() {
        let logo = |color| {
            let img = image::RgbaImage::from_pixel(200, 64, image::Rgba(color));
            let mut buf = std::io::Cursor::new(Vec::new());
            img.write_to(&mut buf, image::ImageFormat::Png).unwrap();
            decode_logo(buf.into_inner())
        };
        assert!(logo([0, 0, 0, 0]).is_err());
        assert!(decode_logo(vec![0, 1, 2]).is_err());
        assert_eq!(logo([220, 210, 240, 255]).unwrap().dimensions(), (200, 64));
        let dark = logo([8, 22, 37, 255]).unwrap();
        let color = marks::background(&image_for(dark.clone()));
        let [_, r, g, b] = color.to_be_bytes();
        assert!(r.max(g).max(b) > 180 && r.max(g).max(b) - r.min(g).min(b) > 36);
        assert_eq!(dark.get_pixel(18, 15).0, [8, 22, 37, 255]);
    }

    #[cfg(feature = "render-tests")]
    #[test]
    #[ignore = "requires a WGPU adapter"]
    fn rendered_art_keeps_all_edges_on_phone_tablet_and_tv() {
        let mut app = gpui::HeadlessAppContext::with_platform(
            gpui_platform::bench_text_system(),
            Arc::new(()),
            gpui_platform::current_headless_renderer,
        );
        for (w, h, tv) in [
            (390., 844., false),
            (844., 390., false),
            (820., 1180., false),
            (1280., 720., true),
        ] {
            let handle = app
                .open_window(size(px(w), px(h)), |win, cx| {
                    cx.new(|cx| {
                        let mut root = Bluefin::new(win, cx);
                        root.television = tv;
                        root.preferences = Availability {
                            enabled: true,
                            country: "US".into(),
                            ..Default::default()
                        };
                        root.items = catalog::load(&root.preferences);
                        root.browse(Shelf::Movies);
                        root.detail = root
                            .results()
                            .into_iter()
                            .find(|t| t.id == "sample-bunny")
                            .cloned();
                        assert!(root.detail.is_some());
                        root
                    })
                })
                .unwrap();
            for (iw, ih) in [(480, 270), (400, 300), (480, 200)] {
                // The narrow magenta perimeter disappears on either axis if the
                // renderer zooms to fill, and its bounds catch accidental stretch.
                let bytes = image::RgbaImage::from_fn(iw, ih, |x, y| {
                    image::Rgba(if x < 8 || y < 8 || x >= iw - 8 || y >= ih - 8 {
                        [255, 0, 255, 255]
                    } else {
                        [8, 24, 40, 255]
                    })
                });
                handle
                    .update(&mut app, |r, _, cx| {
                        *r.bunny = image_for(bytes);
                        cx.notify();
                    })
                    .unwrap();
                app.run_until_parked();
                let image = app.capture_screenshot(handle.into()).unwrap();
                if let Some(folder) = std::env::var_os("BLUEFIN_RENDER_DIR") {
                    image
                        .save(std::path::PathBuf::from(folder).join(format!("test-{w}-{iw}.png")))
                        .unwrap();
                }
                let mut edges = [0usize; 4];
                let (mut l, mut r, mut t, mut b) = (u32::MAX, 0, u32::MAX, 0);
                let mark = |p: &image::Rgba<u8>| {
                    p[0] > p[1].saturating_add(16) && p[2] > p[1].saturating_add(16)
                };
                for (x, y, _) in image.enumerate_pixels().filter(|(_, _, p)| mark(p)) {
                    l = l.min(x);
                    r = r.max(x);
                    t = t.min(y);
                    b = b.max(y);
                }
                assert!(l < r && t < b);
                for x in l..=r {
                    edges[0] += mark(image.get_pixel(x, t + 1)) as usize;
                    edges[1] += mark(image.get_pixel(x, b - 1)) as usize;
                }
                for y in t..=b {
                    edges[2] += mark(image.get_pixel(l + 1, y)) as usize;
                    edges[3] += mark(image.get_pixel(r - 1, y)) as usize;
                }
                assert!(
                    edges.iter().all(|&n| n > 45),
                    "{w}×{h} source {iw}×{ih} lost edges {edges:?}"
                );
                let aspect = (r - l + 1) as f32 / (b - t + 1) as f32;
                assert!(
                    (aspect - iw as f32 / ih as f32).abs() < 0.045,
                    "{w}×{h} source {iw}×{ih} rendered as {aspect}"
                );
            }
        }
    }
}
