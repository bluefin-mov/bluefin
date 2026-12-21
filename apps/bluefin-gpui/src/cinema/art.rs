//! Public title artwork is keyed by exact catalog identity. Streaming
//! privileges, library paths and file names play no role in the lookup.
use super::*;
pub(crate) struct Images {
    pub logo: Option<&'static str>,
    pub still: Option<&'static str>,
}

pub(crate) fn featured(tile: &Tile) -> Option<Images> {
    // The public starter uses the credited publisher art in the package,
    // including on detail pages. No separate commercial artwork feed.
    if cfg!(all(target_family = "wasm", feature = "static-site")) {
        return None;
    }
    let key = tile.parent.as_deref().unwrap_or(&tile.id);
    let (logo, still) = match (tile.source.as_str(), key) {
        // TMDB movie 10378
        ("blender", "sample-bunny") => (
            Some("https://image.tmdb.org/t/p/w500/fW0heBZpksNXSNAeLl0wT2N7cD3.png"),
            None,
        ),
        // TMDB movie 45745
        ("blender", "sintel") => (
            Some("https://image.tmdb.org/t/p/w500/p3NwyW8Jf5AGmKk5B0K69MhiMWv.png"),
            None,
        ),
        // TMDB movie 593048
        ("commons", "commons-spring") => (
            Some("https://image.tmdb.org/t/p/w500/wL7MtOeHhOWbD9IghGlELEXpCUO.png"),
            None,
        ),
        // TMDB movie 41462
        ("loc", "film-2023602025") => (
            Some("https://image.tmdb.org/t/p/w500/3ERz970IAWlYP19OrOPRUMCPuwp.png"),
            Some("https://image.tmdb.org/t/p/w1280/r25MOqbIjOVw2lK7MrZ1dGFNjiy.jpg"),
        ),
        // TMDB series 6560
        ("internet-archive", "series-SherlockHolmes-TheCaseoftheCunninghamHeritage") => (
            Some("https://image.tmdb.org/t/p/w500/dULDFhedYPjLYLuuGiSKD2RZ8tU.png"),
            Some("https://image.tmdb.org/t/p/w1280/AhlihKYnLZmNZiIItB4RBZoJHP8.jpg"),
        ),
        // TMDB series 10393
        ("internet-archive", "series-AdventuresOfRobinHoodEp1TheComingOfRobinHood") => (
            None,
            Some("https://image.tmdb.org/t/p/w1280/vNleBASRzlBrmRrHGu1c3A8zHz2.jpg"),
        ),
        // TMDB series 1930
        ("internet-archive", "series-Beverly_Hillbillies_Ep01_The_Clampetts_Strike_Oil") => (
            Some("https://image.tmdb.org/t/p/w500/3Tz4XtoGoGy3CRWIoQ859Rlaev.png"),
            Some("https://image.tmdb.org/t/p/w1280/nA19z9LnWYebUt3iqoYvkwRKIUI.jpg"),
        ),
        // TMDB series 10377
        ("internet-archive", "series-OSB-TheBridePossessed") => (
            Some("https://image.tmdb.org/t/p/w500/fqmoTvXewWvgKPNWC4V7vtlYz8Y.png"),
            Some("https://image.tmdb.org/t/p/w1280/rYWPWFUF3N8zIEzyH2git8hbXWy.jpg"),
        ),
        // TMDB series 31179
        ("internet-archive", "series-enter_the_lone_ranger") => (
            Some("https://image.tmdb.org/t/p/w500/25TBzOciREK3l9H9w1TF5Ou1d7S.png"),
            Some("https://image.tmdb.org/t/p/w1280/hjYanQ2NcrpEbFLxCkRgBZPPV93.jpg"),
        ),
        // TMDB series 10151
        ("internet-archive", "series-501028TheJackBennyProgramS01e01PremiereShow") => (
            Some("https://image.tmdb.org/t/p/w500/jfdMg1F5pJWo0VkBgB4xuxksJnm.png"),
            Some("https://image.tmdb.org/t/p/w1280/9rLIe5VY7rqUZBlI0vDrFQUoxQs.jpg"),
        ),
        // TMDB series 3716
        ("internet-archive", "series-DragnetTheBigLamp") => (
            None,
            Some("https://image.tmdb.org/t/p/w1280/rUFm6z6YIJShFg4d23PPh6D2mut.jpg"),
        ),
        // TMDB series 15116
        ("internet-archive", "series-FlashGordon-AkimTheTerrible-1954-Ep1x05") => (
            None,
            Some("https://image.tmdb.org/t/p/w1280/zDzdKUq7mi33Rxcs3hOIH3qd2jA.jpg"),
        ),
        // TMDB series 952
        ("internet-archive", "series-Ozzie-Harriet--Ricky_the_Organizer") => (
            Some("https://image.tmdb.org/t/p/w500/xpdpObeHkFI3ctn2SkINHQKXOig.png"),
            Some("https://image.tmdb.org/t/p/w1280/z9ipjaUaoRWMl6vvQnLhpuFfkBu.jpg"),
        ),
        // TMDB series 12154
        ("internet-archive", "series-TheAdventuresOfSirLancelotEp16") => (
            Some("https://image.tmdb.org/t/p/w500/nm4iY4wASS9IBG86ZXfIlw60GOw.png"),
            Some("https://image.tmdb.org/t/p/w1280/kh9XbLvLxsUJjZrv3rfbNKtAMKs.jpg"),
        ),
        _ => return None,
    };
    Some(Images { logo, still })
}

pub(crate) fn permits(app: &Bluefin, url: &str) -> bool {
    if !app.preferences.source_enabled("wikimedia")
        || !url.starts_with("https://image.tmdb.org/t/p/")
    {
        return false;
    }
    app.items.iter().any(|t| {
        t.parent.is_none()
            && featured(t).is_some_and(|art| art.still == Some(url) || art.logo == Some(url))
            && app.preferences.permits(t)
    })
}
