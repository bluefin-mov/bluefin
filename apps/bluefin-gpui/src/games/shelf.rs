//! Stable game IDs, with a separate visible order for each shelf.
//! PC software runs in its own client. Only fixed actions may cross this boundary.
use super::*;

pub(super) const PAGE: usize = 48;
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(super) enum Group {
    #[default]
    All,
    Together,
    Party,
    Retro,
    Library,
    #[cfg(not(target_os = "tvos"))]
    Homebrew,
    Pc,
    Emulators,
}
impl Group {
    pub const TABS: [(Group, &'static str); 7] = [
        (Self::All, "All"),
        (Self::Together, "2 players"),
        (Self::Party, "Party"),
        (Self::Retro, "Retro"),
        (Self::Library, "My games"),
        (Self::Pc, "PC play"),
        (Self::Emulators, "Emulators"),
    ];
    pub fn tab(self) -> Self {
        #[cfg(not(target_os = "tvos"))]
        if self == Self::Homebrew {
            return Self::Library;
        }
        self
    }
    pub fn next(self) -> Self {
        let i = Self::TABS
            .iter()
            .position(|(g, _)| *g == self.tab())
            .unwrap_or_default();
        Self::TABS[(i + 1) % Self::TABS.len()].0
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Row {
    Game(usize),
    Choose(System),
    Example(System),
    Systems,
    SystemPage(usize),
    Phone,
    PhonePlay,
    Remote,
    Receive,
    Source,
    RememberLink,
    Reload(usize),
    ForgetLink(usize),
    SyncLink(usize),
    Harbor,
    #[cfg(not(target_os = "tvos"))]
    Discover,
    #[cfg(not(target_os = "tvos"))]
    Library,
    #[cfg(not(target_family = "wasm"))]
    CancelSource,
    Page(usize),
    Route(Route),
    #[cfg(not(target_os = "tvos"))]
    Files,
    #[cfg(not(target_os = "tvos"))]
    Folder,
    #[cfg(not(any(target_os = "tvos", target_family = "wasm")))]
    Remember,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Route {
    #[cfg(not(target_os = "tvos"))]
    Homebrew(&'static homebrew::Listing),
    #[cfg(not(target_os = "tvos"))]
    Octo,
    Moonlight,
    Steam,
    #[cfg(not(target_os = "tvos"))]
    Sunshine,
    #[cfg(target_family = "wasm")]
    Web,
    #[cfg(target_family = "wasm")]
    LocalSteam(u32),
    #[cfg(not(target_os = "tvos"))]
    BigPicture,
    #[cfg(all(target_family = "wasm", not(feature = "static-site")))]
    Host,
}
#[cfg(target_family = "wasm")]
#[wasm_bindgen::prelude::wasm_bindgen(module = "/game-controls.js")]
extern "C" {
    #[wasm_bindgen::prelude::wasm_bindgen(js_name=openMoonlightWeb)]
    fn web_stream();
    #[wasm_bindgen::prelude::wasm_bindgen(js_name=gamePlatform)]
    fn web_platform() -> u8;
}
pub(super) fn browser_desktop() -> bool {
    #[cfg(target_family = "wasm")]
    {
        web_platform() == 3
    }
    #[cfg(not(target_family = "wasm"))]
    {
        false
    }
}
fn apple() -> bool {
    #[cfg(target_family = "wasm")]
    {
        web_platform() == 1
    }
    #[cfg(not(target_family = "wasm"))]
    {
        cfg!(target_os = "tvos")
    }
}
impl Route {
    pub fn title(self) -> &'static str {
        match self {
            #[cfg(not(target_os = "tvos"))]
            Self::Homebrew(pick) => pick.title,
            #[cfg(not(target_os = "tvos"))]
            Self::Octo => "Make a CHIP-8 game",
            Self::Moonlight => "Moonlight + Sunshine",
            Self::Steam => "Steam Link",
            #[cfg(not(target_os = "tvos"))]
            Self::Sunshine => "Set up Sunshine on your PC",
            #[cfg(target_family = "wasm")]
            Self::LocalSteam(_) => "Open your installed Steam game?",
            #[cfg(target_family = "wasm")]
            Self::Web => "Moonlight Web",
            #[cfg(not(target_os = "tvos"))]
            Self::BigPicture => "Steam Big Picture",
            #[cfg(all(target_family = "wasm", not(feature = "static-site")))]
            Self::Host => "Host a party on the web",
        }
    }
    pub fn explanation(self) -> &'static str {
        match self {
            #[cfg(not(target_os = "tvos"))]
            Self::Homebrew(pick) => pick.instructions,
            #[cfg(not(target_os = "tvos"))]
            Self::Octo => {
                "Write your own game in the Octo web editor. Choose classic CHIP-8, stay within 3,584 bytes and use Save .ch8. Come back to My games and choose Add game files. Octo is an external site."
            }
            Self::Steam => {
                "Turn on Remote Play in Steam on your PC or Steam Deck. Open Steam Link here, select that computer and confirm its PIN in Steam. Choose a game in Steam Link."
            }
            Self::Moonlight => {
                "Run Sunshine on your gaming PC. In Moonlight on this device, select your PC. Enter the pairing PIN in Sunshine on the PC. Pick Desktop or a published game in Moonlight."
            }
            #[cfg(not(target_os = "tvos"))]
            Self::Sunshine => {
                "Install Sunshine on the computer running the games. Set up a local account there and pair your Moonlight client. Use a trusted network and only games you have permission to stream."
            }
            #[cfg(target_family = "wasm")]
            Self::LocalSteam(_) => {
                "Only the numeric application ID is sent to your Steam client. Confirm the title and application ID before opening."
            }
            #[cfg(target_family = "wasm")]
            Self::Web => {
                "Use your own Moonlight Web server paired with Sunshine. You’ll enter its HTTPS address and confirm before opening its player in another tab. The Sunshine settings page is a different service."
            }
            #[cfg(not(target_os = "tvos"))]
            Self::BigPicture => {
                "Open the controller interface in your installed Steam client. To add individual games to Bluefin instead, choose My games and add the steamapps folder from your PC or SteamOS library."
            }
            #[cfg(all(target_family = "wasm", not(feature = "static-site")))]
            Self::Host => {
                "Open Bluefin on the web, choose Party, then start Caption Current or Common Ground. Everyone joins with a phone by scanning the code on the host screen."
            }
        }
    }
    pub fn action(self) -> &'static str {
        match self {
            #[cfg(not(target_os = "tvos"))]
            Self::Homebrew(pick) => pick.action,
            #[cfg(not(target_os = "tvos"))]
            Self::Octo => "Open Octo editor",
            Self::Moonlight | Self::Steam if apple() => "View in App Store",
            Self::Moonlight => {
                #[cfg(not(any(target_os = "tvos", target_family = "wasm")))]
                if import::moonlight::available() {
                    return "Open Moonlight";
                }
                "Get Moonlight"
            }
            Self::Steam => "Get Steam Link",
            #[cfg(not(target_os = "tvos"))]
            Self::Sunshine => "Sunshine setup guide",
            #[cfg(target_family = "wasm")]
            Self::LocalSteam(_) => "Open game in Steam",
            #[cfg(target_family = "wasm")]
            Self::Web => "Connect to my server",
            #[cfg(not(target_os = "tvos"))]
            Self::BigPicture => "Open Steam",
            #[cfg(all(target_family = "wasm", not(feature = "static-site")))]
            Self::Host => "Open Bluefin on the web",
        }
    }
    pub fn open(self, g: &mut Games, cx: &mut Context<Bluefin>) {
        #[cfg(target_os = "tvos")]
        {
            unsafe extern "C" {
                fn bluefin_tv_game_store(app: u8);
            }
            // SAFETY: the Swift host accepts a fixed app selector, never an external URL.
            unsafe {
                bluefin_tv_game_store(match self {
                    Self::Moonlight => 1,
                    Self::Steam => 0,
                });
            }
            let _ = cx;
        }
        #[cfg(not(target_os = "tvos"))]
        match self {
            Self::Homebrew(pick) => pick.open(g, cx),
            #[cfg(not(target_family = "wasm"))]
            Self::Moonlight if import::moonlight::available() => {
                if let Err(e) = import::moonlight::launch(&[]) {
                    g.notice = e.into()
                }
            }
            Self::Octo => cx.open_url("https://johnearnest.github.io/Octo/"),
            Self::Moonlight if apple() => cx.open_url("https://apps.apple.com/app/id1000551566"),
            Self::Steam if apple() => cx.open_url("https://apps.apple.com/app/id1246969117"),
            Self::Steam => cx.open_url("https://store.steampowered.com/remoteplay/"),
            Self::Moonlight => cx.open_url("https://moonlight-stream.org/"),
            Self::Sunshine => cx.open_url("https://docs.lizardbyte.dev/projects/sunshine/latest/"),
            #[cfg(target_family = "wasm")]
            Self::Web => web_stream(),
            #[cfg(target_family = "wasm")]
            Self::LocalSteam(id) => cx.open_url(&format!("steam://rungameid/{id}")),
            Self::BigPicture => cx.open_url("steam://open/bigpicture"),
            #[cfg(all(target_family = "wasm", not(feature = "static-site")))]
            Self::Host => cx.open_url("https://bluefin.mov/#games"),
        }
        g.leave()
    }
}
impl Games {
    pub(super) fn shelf(&self) -> Vec<Row> {
        use Row::*;
        #[cfg(not(target_family = "wasm"))]
        if self.network.host().is_some() {
            return vec![CancelSource, Source];
        }
        let mut rows = Vec::with_capacity(26);
        let party = || (PARTIES..BUILTINS).map(Game);
        match self.group {
            Group::All => {
                rows.extend([0, BEACON, 4, 7, 8].map(Game));
                rows.extend((EXTRAS..=MAKER).map(Game));
                rows.extend(party());
                rows.extend([9, 2, 5, 6, 1, 3].map(Game));
                rows.extend((CLASSICS..PARTIES).map(Game));
                rows.extend((BUILTINS..self.rows.len()).take(PAGE).map(Game));
                if self.personal.len() > PAGE {
                    rows.push(Page(PAGE));
                }
            }
            Group::Together => rows.extend([7, 8, EXTRAS + 1, 9, 1, CLASSICS + 4].map(Game)),
            Group::Party => {
                rows.extend(party());
                #[cfg(all(target_family = "wasm", not(feature = "static-site")))]
                rows.push(Route(self::Route::Host));
                rows.extend([2, 1].map(Game));
                rows.push(PhonePlay);
            }
            Group::Retro => {
                rows.extend((CLASSICS..PARTIES).map(Game));
                if CONNECT {
                    rows.push(Phone)
                }
            }
            Group::Emulators => self.system_rows(&mut rows),
            Group::Pc => {
                rows.push(Remote);
                #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
                rows.push(Route(self::Route::BigPicture));
                #[cfg(target_family = "wasm")]
                if browser_desktop() {
                    rows.push(Route(self::Route::BigPicture))
                }
                rows.push(Route(self::Route::Moonlight));
                rows.push(Route(self::Route::Steam));
                #[cfg(target_family = "wasm")]
                if cfg!(feature = "static-site") || browser_desktop() {
                    rows.push(Route(self::Route::Web));
                }
                #[cfg(not(target_os = "tvos"))]
                rows.push(Route(self::Route::Sunshine));
            }
            #[cfg(not(target_os = "tvos"))]
            Group::Homebrew => {
                rows.push(Files);
                rows.extend(
                    homebrew::PICKS
                        .iter()
                        .map(|pick| Route(self::Route::Homebrew(pick))),
                );
                rows.push(Library);
            }
            Group::Library => {
                #[cfg(not(target_os = "tvos"))]
                {
                    rows.push(Files);
                    if !cfg!(target_family = "wasm")
                        || cfg!(feature = "static-site")
                        || browser_desktop()
                    {
                        rows.push(Folder)
                    }
                }
                #[cfg(not(any(target_os = "tvos", target_family = "wasm")))]
                rows.push(Remember);
                rows.push(Source);
                if self
                    .bookmarks
                    .candidate
                    .as_deref()
                    .and_then(bookmarks::address)
                    .is_some_and(|u| !self.bookmarks.links.contains(&u))
                {
                    rows.push(RememberLink);
                }
                for i in 0..self.bookmarks.links.len() {
                    rows.extend([Reload(i), ForgetLink(i), SyncLink(i)]);
                }
                #[cfg(not(target_os = "tvos"))]
                if homebrew::available() {
                    rows.push(Discover);
                }
                rows.push(Game(MAKER));
                if !self
                    .bookmarks
                    .links
                    .iter()
                    .any(|s| s == source_sync::HARBOR)
                {
                    rows.push(Harbor);
                }
                #[cfg(not(target_os = "tvos"))]
                if !cfg!(target_family = "wasm") || browser_desktop() {
                    rows.push(Route(self::Route::Octo));
                }
                rows.push(Receive);
                if CONNECT {
                    rows.push(Phone)
                }
                if self.offset >= PAGE {
                    rows.push(Page(self.offset - PAGE))
                }
                rows.extend(
                    (BUILTINS + self.offset..self.rows.len())
                        .take(PAGE)
                        .map(Game),
                );
                if self.personal.len() > self.offset + PAGE {
                    rows.push(Page(self.offset + PAGE))
                }
            }
        }
        rows
    }
}
impl Bluefin {
    pub(super) fn game_group(&mut self, group: Group, cx: &mut Context<Self>) {
        #[cfg(not(target_family = "wasm"))]
        self.games.network.cancel();
        self.games.access.activate();
        #[cfg(target_family = "wasm")]
        import::cancel_game_imports();
        self.games.system = None;
        self.games.group = group;
        self.games.offset = 0;
        self.games.notice.clear();
        self.selected = 0;
        self.in_menu = false;
        self.scroll.set_offset(Default::default());
        cx.notify();
    }
    pub(super) fn show_import(&mut self, first: usize) {
        self.games.system = None;
        self.games.group = Group::Library;
        self.games.offset = first / PAGE * PAGE;
        self.selected = self
            .games
            .shelf()
            .iter()
            .position(|row| *row == Row::Game(BUILTINS + first))
            .unwrap_or(0);
        self.scroll.set_offset(Default::default());
        self.scroll.scroll_to_item(self.selected + 1);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn each_title_is_reachable_once_and_services_are_separate() {
        let mut g = Games::default();
        let mut ids: Vec<_> = g
            .shelf()
            .into_iter()
            .map(|r| match r {
                Row::Game(i) => i,
                _ => panic!("setup in game list"),
            })
            .collect();
        ids.sort();
        assert_eq!(ids, (0..BUILTINS).collect::<Vec<_>>());
        assert_eq!(g.rows.len(), BUILTINS);
        for (group, _) in Group::TABS {
            g.group = group;
            assert!(!g.shelf().is_empty());
        }
    }
}
