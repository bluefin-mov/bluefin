//! Check one explicitly chosen territory at a time. Results belong to this
//! detail only and cannot grant playback, request or download rights.
use super::*;
use bluefin_catalog::MediaKind;
type Report = (CountryCode, Vec<Link>);
#[derive(Default)]
pub(super) struct Regions {
    pub video: Option<CatalogId>,
    pub price: Option<(u64, MediaKind)>,
    open: bool,
    page: usize,
    job: Option<(CountryCode, instance::Job<Vec<Link>>)>,
    reports: Vec<Report>,
}
impl Regions {
    pub fn for_title(id: Option<CatalogId>) -> Self {
        Self {
            video: id.filter(|id| matches!(id, CatalogId::TmdbMovie(_) | CatalogId::TmdbSeries(_))),
            ..Self::default()
        }
    }
    pub fn enabled(&self) -> bool {
        self.video.is_some() || self.price.is_some()
    }
    pub fn poll(&mut self, cx: &mut Context<Bluefin>) {
        let Some((country, job)) = &mut self.job else {
            return;
        };
        job.notify_on_completion(cx);
        if let Some(result) = job.poll() {
            let country = country.clone();
            self.reports.retain(|(c, _)| *c != country);
            self.reports
                .insert(0, (country, result.unwrap_or_default()));
            self.reports.truncate(8);
            self.job = None;
        }
    }
    fn check(&mut self, owner: Option<Owner>, country: CountryCode) {
        let (video, price) = (self.video, self.price);
        self.job = Some((
            country.clone(),
            instance::run(async move {
                let watch = async {
                    let Some(id) = video else { return vec![] };
                    if let Some(owner) = owner
                        && let Ok(data) = owner.offers(id, Some(country.clone())).await
                        && data.iter().any(|l| l.kind == Kind::Offer)
                    {
                        return data;
                    }
                    catalog::watch(id, country.clone())
                        .await
                        .unwrap_or_default()
                };
                let price = async {
                    if let Some((id, kind)) = price {
                        listings::prices(id, kind, Some(country.clone()))
                            .await
                            .unwrap_or_default()
                    } else {
                        vec![]
                    }
                };
                let (mut links, prices) = futures_util::future::join(watch, price).await;
                links.extend(prices);
                links.retain(|l| l.kind == Kind::Offer);
                Ok(links)
            }),
        ));
    }
}
impl Bluefin {
    pub(super) fn comparison_view(&self, p: &Panel, ink: u32, cx: &mut Context<Self>) -> gpui::Div {
        let mut view = div().flex().flex_col().gap_2().min_w_0();
        let id = p.id.clone();
        let shown = p.comparison.open;
        view = view.child(
            self.button(
                "compare-countries",
                if shown {
                    "Close comparison"
                } else {
                    "Compare countries"
                },
                ink,
            )
            .on_click(cx.listener(move |ui, _, _, cx| {
                let owner = ui.requests.owner.clone();
                if let Some(p) = ui.requests.panel.as_mut().filter(|p| p.id == id) {
                    p.comparison.open = !p.comparison.open;
                    if p.comparison.open
                        && p.comparison.reports.is_empty()
                        && let Some(country) = p.country.clone()
                    {
                        p.comparison.check(owner, country);
                    } else if !p.comparison.open {
                        p.comparison.job = None;
                    }
                    ui.changed(cx);
                }
            })),
        );
        if !shown {
            return view;
        }
        let mut choices = div()
            .id("compared-regions")
            .flex()
            .flex_wrap()
            .gap_1()
            .w_full()
            .min_w_0()
            .flex_none();
        let quick = [
            "US", "GB", "CA", "AU", "DE", "FR", "IN", "JP", "BR", "ES", "MX", "IT",
        ];
        let codes = quick.into_iter().chain(
            crate::markets::MARKETS
                .iter()
                .map(|(c, _)| *c)
                .filter(|c| !quick.contains(c)),
        );
        const SIZE: usize = 12;
        let page = p.comparison.page;
        let total = crate::markets::MARKETS.len().div_ceil(SIZE);
        let mut pages = div()
            .flex()
            .items_center()
            .gap_2()
            .child(format!("Countries {} / {total}", page + 1));
        for (name, caption, index) in [
            ("country-prev", "Previous", (page + total - 1) % total),
            ("country-next", "Next", (page + 1) % total),
        ] {
            let id = p.id.clone();
            pages = pages.child(self.button(name, caption, ink).on_click(cx.listener(
                move |ui, _, _, cx| {
                    if let Some(p) = ui
                        .requests
                        .panel
                        .as_mut()
                        .filter(|p| p.id == id && p.comparison.open)
                    {
                        p.comparison.page = index;
                        ui.changed(cx);
                    }
                },
            )));
        }
        view = view.child(pages);
        for code in codes.skip(page * SIZE).take(SIZE) {
            let id = p.id.clone();
            let active = p
                .comparison
                .job
                .as_ref()
                .map(|t| &t.0)
                .or_else(|| p.comparison.reports.first().map(|t| &t.0))
                .is_some_and(|c| c.as_str() == code);
            choices = choices.child(
                self.button(code, code, ink)
                    .flex_none()
                    .when(active, |d| d.bg(rgb(PERIWINKLE)).text_color(rgb(NAVY)))
                    .on_click(cx.listener(move |ui, _, _, cx| {
                        let owner = ui.requests.owner.clone();
                        if let Some(p) = ui
                            .requests
                            .panel
                            .as_mut()
                            .filter(|p| p.id == id && p.comparison.open)
                            && let Ok(country) = CountryCode::parse(code)
                        {
                            p.comparison.check(owner, country);
                            ui.changed(cx);
                        }
                    })),
            );
        }
        view = view.child(choices).child(div().text_xs().child(
            "Check a country to add it here. Access depends on the provider and your account.",
        ));
        if let Some((country, _)) = &p.comparison.job {
            view = view.child(format!("Checking {country}…"));
        }
        for (country, links) in &p.comparison.reports {
            let name = crate::markets::MARKETS
                .iter()
                .find(|(c, _)| *c == country.as_str())
                .map_or(country.as_str(), |v| v.1);
            let mut group = div()
                .flex()
                .flex_col()
                .gap_2()
                .p_3()
                .rounded_xl()
                .bg(rgba((ink << 8) | 15))
                .child(div().font_weight(FontWeight::BOLD).child(name.to_owned()));
            let mut count = 0;
            for link in links
                .iter()
                .filter(|l| l.expires > chrono::Utc::now().timestamp() as u64)
            {
                let link = link.clone();
                group = group.child(
                    div()
                        .id((gpui::SharedString::from(format!("region-{country}")), count))
                        .min_h(px(44.))
                        .flex()
                        .items_center()
                        .cursor_pointer()
                        .child(div().flex_1().min_w_0().child(link.label()))
                        .child("↗")
                        .on_click(cx.listener(move |ui, _, _, cx| {
                            if let Err(e) = link.open(cx) {
                                ui.error = e.into();
                                ui.changed(cx);
                            }
                        })),
                );
                count += 1;
            }
            if count == 0 {
                group = group.child(
                    div()
                        .text_sm()
                        .child("No current offer could be verified here."),
                );
            }
            view = view.child(group);
        }
        view.child(div().text_xs().child(if p.comparison.video.is_some() {
            "Sources include TMDB with JustWatch and available stores."
        } else {
            "Store prices may change."
        }))
    }
}
