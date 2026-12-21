//! ISO 3166-1 choices. Coverage and rights are checked per provider.
use super::*;

pub(crate) const MARKETS: &[(&str, &str)] = &[
    ("AF", "Afghanistan"),
    ("AL", "Albania"),
    ("DZ", "Algeria"),
    ("AS", "American Samoa"),
    ("AD", "Andorra"),
    ("AO", "Angola"),
    ("AI", "Anguilla"),
    ("AQ", "Antarctica"),
    ("AG", "Antigua and Barbuda"),
    ("AR", "Argentina"),
    ("AM", "Armenia"),
    ("AW", "Aruba"),
    ("AU", "Australia"),
    ("AT", "Austria"),
    ("AZ", "Azerbaijan"),
    ("BS", "Bahamas"),
    ("BH", "Bahrain"),
    ("BD", "Bangladesh"),
    ("BB", "Barbados"),
    ("BY", "Belarus"),
    ("BE", "Belgium"),
    ("BZ", "Belize"),
    ("BJ", "Benin"),
    ("BM", "Bermuda"),
    ("BT", "Bhutan"),
    ("BO", "Bolivia"),
    ("BQ", "Bonaire, Sint Eustatius and Saba"),
    ("BA", "Bosnia and Herzegovina"),
    ("BW", "Botswana"),
    ("BV", "Bouvet Island"),
    ("BR", "Brazil"),
    ("IO", "British Indian Ocean Territory"),
    ("BN", "Brunei Darussalam"),
    ("BG", "Bulgaria"),
    ("BF", "Burkina Faso"),
    ("BI", "Burundi"),
    ("CV", "Cabo Verde"),
    ("KH", "Cambodia"),
    ("CM", "Cameroon"),
    ("CA", "Canada"),
    ("KY", "Cayman Islands"),
    ("CF", "Central African Republic"),
    ("TD", "Chad"),
    ("CL", "Chile"),
    ("CN", "China"),
    ("CX", "Christmas Island"),
    ("CC", "Cocos (Keeling) Islands"),
    ("CO", "Colombia"),
    ("KM", "Comoros"),
    ("CG", "Congo"),
    ("CD", "Congo, The Democratic Republic of the"),
    ("CK", "Cook Islands"),
    ("CR", "Costa Rica"),
    ("HR", "Croatia"),
    ("CU", "Cuba"),
    ("CW", "Curaçao"),
    ("CY", "Cyprus"),
    ("CZ", "Czechia"),
    ("CI", "Côte d'Ivoire"),
    ("DK", "Denmark"),
    ("DJ", "Djibouti"),
    ("DM", "Dominica"),
    ("DO", "Dominican Republic"),
    ("EC", "Ecuador"),
    ("EG", "Egypt"),
    ("SV", "El Salvador"),
    ("GQ", "Equatorial Guinea"),
    ("ER", "Eritrea"),
    ("EE", "Estonia"),
    ("SZ", "Eswatini"),
    ("ET", "Ethiopia"),
    ("FK", "Falkland Islands (Malvinas)"),
    ("FO", "Faroe Islands"),
    ("FJ", "Fiji"),
    ("FI", "Finland"),
    ("FR", "France"),
    ("GF", "French Guiana"),
    ("PF", "French Polynesia"),
    ("TF", "French Southern Territories"),
    ("GA", "Gabon"),
    ("GM", "Gambia"),
    ("GE", "Georgia"),
    ("DE", "Germany"),
    ("GH", "Ghana"),
    ("GI", "Gibraltar"),
    ("GR", "Greece"),
    ("GL", "Greenland"),
    ("GD", "Grenada"),
    ("GP", "Guadeloupe"),
    ("GU", "Guam"),
    ("GT", "Guatemala"),
    ("GG", "Guernsey"),
    ("GN", "Guinea"),
    ("GW", "Guinea-Bissau"),
    ("GY", "Guyana"),
    ("HT", "Haiti"),
    ("HM", "Heard Island and McDonald Islands"),
    ("VA", "Holy See (Vatican City State)"),
    ("HN", "Honduras"),
    ("HK", "Hong Kong"),
    ("HU", "Hungary"),
    ("IS", "Iceland"),
    ("IN", "India"),
    ("ID", "Indonesia"),
    ("IR", "Iran"),
    ("IQ", "Iraq"),
    ("IE", "Ireland"),
    ("IM", "Isle of Man"),
    ("IL", "Israel"),
    ("IT", "Italy"),
    ("JM", "Jamaica"),
    ("JP", "Japan"),
    ("JE", "Jersey"),
    ("JO", "Jordan"),
    ("KZ", "Kazakhstan"),
    ("KE", "Kenya"),
    ("KI", "Kiribati"),
    ("KW", "Kuwait"),
    ("KG", "Kyrgyzstan"),
    ("LA", "Laos"),
    ("LV", "Latvia"),
    ("LB", "Lebanon"),
    ("LS", "Lesotho"),
    ("LR", "Liberia"),
    ("LY", "Libya"),
    ("LI", "Liechtenstein"),
    ("LT", "Lithuania"),
    ("LU", "Luxembourg"),
    ("MO", "Macao"),
    ("MG", "Madagascar"),
    ("MW", "Malawi"),
    ("MY", "Malaysia"),
    ("MV", "Maldives"),
    ("ML", "Mali"),
    ("MT", "Malta"),
    ("MH", "Marshall Islands"),
    ("MQ", "Martinique"),
    ("MR", "Mauritania"),
    ("MU", "Mauritius"),
    ("YT", "Mayotte"),
    ("MX", "Mexico"),
    ("FM", "Micronesia, Federated States of"),
    ("MD", "Moldova"),
    ("MC", "Monaco"),
    ("MN", "Mongolia"),
    ("ME", "Montenegro"),
    ("MS", "Montserrat"),
    ("MA", "Morocco"),
    ("MZ", "Mozambique"),
    ("MM", "Myanmar"),
    ("NA", "Namibia"),
    ("NR", "Nauru"),
    ("NP", "Nepal"),
    ("NL", "Netherlands"),
    ("NC", "New Caledonia"),
    ("NZ", "New Zealand"),
    ("NI", "Nicaragua"),
    ("NE", "Niger"),
    ("NG", "Nigeria"),
    ("NU", "Niue"),
    ("NF", "Norfolk Island"),
    ("KP", "North Korea"),
    ("MK", "North Macedonia"),
    ("MP", "Northern Mariana Islands"),
    ("NO", "Norway"),
    ("OM", "Oman"),
    ("PK", "Pakistan"),
    ("PW", "Palau"),
    ("PS", "Palestine, State of"),
    ("PA", "Panama"),
    ("PG", "Papua New Guinea"),
    ("PY", "Paraguay"),
    ("PE", "Peru"),
    ("PH", "Philippines"),
    ("PN", "Pitcairn"),
    ("PL", "Poland"),
    ("PT", "Portugal"),
    ("PR", "Puerto Rico"),
    ("QA", "Qatar"),
    ("RO", "Romania"),
    ("RU", "Russian Federation"),
    ("RW", "Rwanda"),
    ("RE", "Réunion"),
    ("BL", "Saint Barthélemy"),
    ("SH", "Saint Helena, Ascension and Tristan da Cunha"),
    ("KN", "Saint Kitts and Nevis"),
    ("LC", "Saint Lucia"),
    ("MF", "Saint Martin (French part)"),
    ("PM", "Saint Pierre and Miquelon"),
    ("VC", "Saint Vincent and the Grenadines"),
    ("WS", "Samoa"),
    ("SM", "San Marino"),
    ("ST", "Sao Tome and Principe"),
    ("SA", "Saudi Arabia"),
    ("SN", "Senegal"),
    ("RS", "Serbia"),
    ("SC", "Seychelles"),
    ("SL", "Sierra Leone"),
    ("SG", "Singapore"),
    ("SX", "Sint Maarten (Dutch part)"),
    ("SK", "Slovakia"),
    ("SI", "Slovenia"),
    ("SB", "Solomon Islands"),
    ("SO", "Somalia"),
    ("ZA", "South Africa"),
    ("GS", "South Georgia and the South Sandwich Islands"),
    ("KR", "South Korea"),
    ("SS", "South Sudan"),
    ("ES", "Spain"),
    ("LK", "Sri Lanka"),
    ("SD", "Sudan"),
    ("SR", "Suriname"),
    ("SJ", "Svalbard and Jan Mayen"),
    ("SE", "Sweden"),
    ("CH", "Switzerland"),
    ("SY", "Syria"),
    ("TW", "Taiwan"),
    ("TJ", "Tajikistan"),
    ("TZ", "Tanzania"),
    ("TH", "Thailand"),
    ("TL", "Timor-Leste"),
    ("TG", "Togo"),
    ("TK", "Tokelau"),
    ("TO", "Tonga"),
    ("TT", "Trinidad and Tobago"),
    ("TN", "Tunisia"),
    ("TM", "Turkmenistan"),
    ("TC", "Turks and Caicos Islands"),
    ("TV", "Tuvalu"),
    ("TR", "Türkiye"),
    ("UG", "Uganda"),
    ("UA", "Ukraine"),
    ("AE", "United Arab Emirates"),
    ("GB", "United Kingdom"),
    ("US", "United States"),
    ("UM", "United States Minor Outlying Islands"),
    ("UY", "Uruguay"),
    ("UZ", "Uzbekistan"),
    ("VU", "Vanuatu"),
    ("VE", "Venezuela"),
    ("VN", "Vietnam"),
    ("VG", "Virgin Islands, British"),
    ("VI", "Virgin Islands, U.S."),
    ("WF", "Wallis and Futuna"),
    ("EH", "Western Sahara"),
    ("YE", "Yemen"),
    ("ZM", "Zambia"),
    ("ZW", "Zimbabwe"),
    ("AX", "Åland Islands"),
];

pub(super) struct Choice {
    pub id: String,
    pub title: String,
    pub description: String,
    pub reason: Option<String>,
}

pub(super) fn choices(country: &str) -> Vec<Choice> {
    let mut sources = bluefin_catalog::free_libraries::sources(Some(country))
        .into_iter()
        .map(|s| Choice {
            id: s.id,
            title: s.title,
            description: s.description,
            reason: s.eligibility.reason,
        })
        .collect::<Vec<_>>();
    for (id, title, description) in [
        (
            "wikimedia",
            "Wikipedia & Wikidata",
            "Explore movies, series, music and podcast listings. Check credits and provider links.",
        ),
        (
            "apple-books",
            "Apple Books",
            "Find books and audiobooks in your chosen store. Without a country, listings use the US store.",
        ),
        (
            "podcasts",
            "Podcasts",
            "Listen to supported publisher feeds and follow shows in Bluefin.",
        ),
    ] {
        sources.push(Choice {
            id: id.into(),
            title: title.into(),
            description: description.into(),
            reason: None,
        });
    }
    #[cfg(all(target_family = "wasm", feature = "static-site"))]
    {
        sources.retain(|source| matches!(source.id.as_str(),"wikimedia"|"podcasts") || catalog::web_source(&source.id));
        for (id, title, description) in [
            ("stories", "Storybooks Canada", "Read or listen to children’s stories in text and audio editions."),
            ("open-shows", "Space documentaries", "Series from ESO and ESA/Hubble."),
            ("open-films", "More open films", "Additional films from the Blender Foundation."),
            ("broadcasters", "Public broadcasters", "Selected TV and radio streams and links to station players."),
            ("open-scores", "OpenLigaDB", "Shared match results and goal timelines in Sports."),
        ] {
            sources.push(Choice { id:id.into(), title:title.into(), description:description.into(),reason:None });
        }
    }
    sources
}

impl Bluefin {
    pub(super) fn market_controls(&self, ink: u32, cx: &mut Context<Self>) -> gpui::Div {
        let mut view = div().flex().flex_col().gap_2();
        let index = self.settings.market_page;
        let label = if index.is_some() {
            "Close countries"
        } else {
            "Other countries"
        };
        view = view.child(self.button("all-markets", label, ink).on_click(cx.listener(
            move |ui, _, _, cx| {
                ui.settings.market_page = if index.is_none() {
                    Some(
                        MARKETS
                            .iter()
                            .position(|(code, _)| *code == ui.preferences.country)
                            .unwrap_or(0)
                            / 16,
                    )
                } else {
                    None
                };
                ui.changed(cx);
            },
        )));
        let Some(index) = index else { return view };
        let mut tabs = div().id("market-ranges").flex().flex_wrap().gap_1();
        for (i, page) in MARKETS.chunks(16).enumerate() {
            let range = format!(
                "{}–{}",
                page.first().unwrap().1.chars().next().unwrap(),
                page.last().unwrap().1.chars().next().unwrap()
            );
            tabs = tabs.child(
                div()
                    .id(("market-range", i))
                    .flex()
                    .items_center()
                    .h(px(44.))
                    .px_2()
                    .rounded_lg()
                    .cursor_pointer()
                    .when(index == i, |d| d.bg(rgb(PERIWINKLE)).text_color(rgb(NAVY)))
                    .child(range)
                    .on_click(cx.listener(move |ui, _, _, cx| {
                        ui.settings.market_page = Some(i);
                        ui.changed(cx);
                    })),
            );
        }
        view = view.child(tabs);
        for &(code, label) in MARKETS.chunks(16).nth(index).unwrap_or_default() {
            view = view.child(
                self.button(code, label, ink)
                    .when(code == self.preferences.country, |d| {
                        d.bg(rgb(PERIWINKLE)).text_color(rgb(NAVY))
                    })
                    .on_click(cx.listener(move |ui, _, _, cx| {
                        let mut prefs = ui.preferences.clone();
                        prefs.country = code.to_owned();
                        ui.settings.market_page = None;
                        ui.save_sources(prefs);
                        ui.changed(cx);
                    })),
            );
        }
        view
    }

    pub(super) fn next_market(&mut self) {
        let next = MARKETS
            .iter()
            .position(|&(code, _)| code == self.preferences.country)
            .map_or(0, |i| (i + 1) % MARKETS.len());
        let mut prefs = self.preferences.clone();
        prefs.country = MARKETS[next].0.into();
        self.save_sources(prefs);
        self.selected = 3;
    }
}

#[test]
fn countries_and_source_switches_are_unique_and_valid() {
    let codes: std::collections::BTreeSet<_> = MARKETS
        .iter()
        .map(|&(code, _)| bluefin_catalog::CountryCode::parse(code).unwrap())
        .collect();
    assert_eq!(codes.len(), MARKETS.len());
    let sources = choices("GB");
    let ids: std::collections::BTreeSet<_> = sources.iter().map(|row| &row.id).collect();
    assert_eq!(ids.len(), sources.len());
}

// Only an explicit user preference persists. Ask the same origin once, on
// opening a public catalog, without cookies or any title or library data.
#[derive(Default)]
pub(super) struct Hint {
    country: Option<bluefin_catalog::CountryCode>,
    #[cfg(all(feature = "static-site", target_family = "wasm"))]
    pending: Option<instance::Job<bluefin_catalog::CountryCode>>,
    #[cfg(all(feature = "static-site", target_family = "wasm"))]
    requested: bool,
}

impl Hint {
    pub(super) fn country(&self, selected: &str) -> Option<bluefin_catalog::CountryCode> {
        bluefin_catalog::CountryCode::parse(selected)
            .ok()
            .or_else(|| self.country.clone())
            .or_else(|| suggested(selected))
    }
    #[cfg(all(feature = "static-site", target_family = "wasm"))]
    pub(super) fn update(&mut self, start: bool, cx: &mut Context<Bluefin>) -> bool {
        if start && !self.requested {
            self.requested = true;
            self.pending = Some(instance::run(async {
                let code = host::market_hint()
                    .await
                    .ok()
                    .and_then(|v| v.as_string())
                    .ok_or("No suggested country")?;
                bluefin_catalog::CountryCode::parse(&code).map_err(|_| "Unknown country".into())
            }));
        }
        if let Some(job) = self.pending.as_mut() {
            job.notify_on_completion(cx);
            if let Some(result) = job.poll() {
                self.pending = None;
                self.country = result.ok();
                return self.country.is_some();
            }
        }
        false
    }
}

// Used for discovery only. Locale is never an entitlement or a change to
// the saved country used by public publishers.
pub(crate) fn suggested(selected: &str) -> Option<bluefin_catalog::CountryCode> {
    use bluefin_catalog::CountryCode;
    if let Ok(code) = CountryCode::parse(selected) {
        return Some(code);
    }
    #[cfg(target_family = "wasm")]
    if let Some(tag) = web_sys::window().and_then(|w| w.navigator().language()) {
        return region_from_locale(&tag);
    }
    None
}

#[cfg(any(test, target_family = "wasm"))]
fn region_from_locale(locale: &str) -> Option<bluefin_catalog::CountryCode> {
    let mut parts = locale.split('-').skip(1);
    let mut code = parts.next()?;
    if code.len() == 4 {
        code = parts.next()?;
    }
    MARKETS
        .iter()
        .find(|(c, _)| c.eq_ignore_ascii_case(code))
        .and_then(|(c, _)| bluefin_catalog::CountryCode::parse(c).ok())
}

#[test]
fn suggestions_require_a_real_region_and_preserve_explicit_choices() {
    assert_eq!(region_from_locale("zh-Hant-TW").unwrap().as_str(), "TW");
    assert_eq!(region_from_locale("en-GB").unwrap().as_str(), "GB");
    assert!(region_from_locale("fr").is_none());
    assert!(region_from_locale("es-419").is_none());
    assert!(region_from_locale("fr-u-ca-gregory").is_none());
    let hint = Hint {
        country: region_from_locale("en-CA"),
        ..Default::default()
    };
    assert_eq!(hint.country("").unwrap().as_str(), "CA");
    assert_eq!(hint.country("AU").unwrap().as_str(), "AU");
}
