//! Extract only canonical TMDB image tokens for a resolved public movie or
//! series. HTML, user-submitted URLs and SVG documents are never rendered.
#[cfg(all(target_family = "wasm", feature = "static-site"))]
use super::*;

#[derive(Default)]
pub(super) struct TitleArt {
    pub logo: Option<String>,
    pub still: Option<String>,
    #[cfg(all(target_family = "wasm", feature = "static-site"))]
    pending: Option<instance::Job<(Option<String>, Option<String>)>>,
    #[cfg(all(target_family = "wasm", feature = "static-site"))]
    started: bool,
}

#[cfg(any(test, all(target_family = "wasm", feature = "static-site")))]
fn parse(
    kind: &str,
    id: u64,
    canonical: &str,
    body: &str,
) -> Result<(Option<String>, Option<String>), String> {
    let invalid = || "Missing title artwork".to_string();
    let path = format!("https://www.themoviedb.org/{kind}/{id}");
    let slug = canonical
        .strip_prefix(&path)
        .and_then(|s| s.strip_suffix("/images/logos"))
        .ok_or_else(invalid)?;
    if (!slug.is_empty() && !slug.starts_with('-'))
        || slug.contains(['/', '?', '#', '"', '\\'])
        || !body.contains(&format!(r#"<link rel="canonical" href="{canonical}">"#))
    {
        return Err(invalid());
    }
    let token = |s: &str| {
        (8..=92).contains(&s.len())
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    };
    let bg = body
        .split_once("/t/p/w1920_and_h800_multi_faces/")
        .and_then(|(_, s)| s.split_once(".jpg"))
        .map(|(s, _)| s)
        .filter(|s| token(s))
        .map(|s| format!("https://image.tmdb.org/t/p/w1280/{s}.jpg"));
    let list = body
        .split_once(r#"<ul class="images logos "#)
        .and_then(|(_, s)| s.split_once("</ul>"))
        .map_or("", |(s, _)| s);
    let logo = list
        .split("<li ")
        .skip(1)
        .take(40)
        .filter_map(|li| {
            let tag = li.split_once('>')?.0;
            if !tag.contains(r#"data-image-kind="title_logo""#) {
                return None;
            }
            let lang = tag.split_once(r#"data-language=""#)?.1.split_once('"')?.0;
            if !matches!(lang, "en-US" | "en-GB" | "en" | "xx-XX") {
                return None;
            }
            let file = tag
                .split_once(r#"data-image-url="https://image.tmdb.org/t/p/original/"#)?
                .1
                .split_once('"')?
                .0;
            let name = file
                .strip_suffix(".png")
                .or_else(|| file.strip_suffix(".svg"))?;
            token(name).then_some((!tag.contains(r#"data-primary="true""#), name))
        })
        .min_by_key(|v| v.0)
        .map(|(_, name)| format!("https://image.tmdb.org/t/p/w500/{name}.png"));
    Ok((logo, bg))
}

#[cfg(all(target_family = "wasm", feature = "static-site"))]
impl TitleArt {
    pub fn update(&mut self, identity: Option<CatalogId>, cx: &mut Context<Bluefin>) {
        if cfg!(all(target_family="wasm",feature="static-site")) { return; }
        if !self.started {
            let (kind, id) = match identity {
                Some(CatalogId::TmdbMovie(id)) => ("movie", id),
                Some(CatalogId::TmdbSeries(id)) => ("tv", id),
                _ => return,
            };
            self.started = true;
            self.pending = Some(instance::run(async move {
                let (url, body) = host::watch_page(&format!("/catalog/art/{kind}/{id}")).await?;
                parse(kind, id, &url, &body)
            }));
        }
        if let Some(job) = &mut self.pending {
            job.notify_on_completion(cx);
            if let Some(result) = job.poll() {
                self.pending = None;
                if let Ok((logo, still)) = result {
                    self.logo = logo;
                    self.still = still;
                }
            }
        }
    }
}

#[test]
fn art_requires_a_bound_canonical_and_a_typed_logo() {
    let canonical = "https://www.themoviedb.org/movie/37-title/images/logos";
    let body = format!(
        r#"<link rel="canonical" href="{canonical}"><style>url('/t/p/w1920_and_h800_multi_faces/backdropA.jpg')</style><ul class="images logos compact"><li data-image-kind="company_logo" data-image-url="https://image.tmdb.org/t/p/original/badbrand.png" data-language="en-US"></li><li data-image-kind="title_logo" data-image-url="https://image.tmdb.org/t/p/original/TitleArt.svg" data-language="en-US"></li></ul>"#
    );
    let (logo, bg) = parse("movie", 37, canonical, &body).unwrap();
    assert!(logo.unwrap().ends_with("/w500/TitleArt.png"));
    assert!(bg.unwrap().ends_with("/w1280/backdropA.jpg"));
    assert!(parse("movie", 3, canonical, &body).is_err());
    assert!(parse("tv", 37, canonical, &body).is_err());
    assert!(
        parse(
            "movie",
            37,
            canonical,
            &body.replace("TitleArt", "../private")
        )
        .unwrap()
        .0
        .is_none()
    );
}
