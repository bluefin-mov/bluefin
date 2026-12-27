//! Temporary desktop control panel for a user's existing Music Assistant.
//! Dropping the panel aborts its job and releases its credentials. A command
//! already accepted by a remote player may still take effect.
#![forbid(unsafe_code)]
use super::*;
use api::{Account, Change, Command, Mode, Now, Page, Player, Playlist, Server, Song};
use input::Input;
use std::{
    hash::{BuildHasher, RandomState},
    sync::OnceLock,
};
use uuid::Uuid;
use zeroize::Zeroizing;

mod api;
mod input;
mod view;

#[derive(Default)]
pub(super) struct State(Option<Box<Panel>>);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Players,
    Songs,
    Favorites,
    Playlists,
    Queue,
}

#[derive(Clone, Copy)]
enum Event {
    Close,
    Reset,
    Paste,
    Submit,
    Clear,
    Show(Tab, usize),
    Select(usize),
    Refresh,
    Track(usize, Mode),
    Control(Command),
    QueueItem(usize, Command),
    Favorite(usize),
    Import(usize),
}

enum Reply {
    Server(Server),
    Connected(Account),
    Players(Vec<Player>),
    Songs(Page<Song>),
    Lists(Page<Playlist>),
    Queue(Now),
    Favorite,
    Import(String),
}

struct Panel {
    // Listeners capture only this revision and an action. A superseded row
    // cannot act on the same index of a new page, account, player or queue.
    revision: Uuid,
    owner: Option<u64>,
    from: Shelf,
    server: Option<Server>,
    token: Zeroizing<String>,
    account: Option<Arc<Account>>,
    input: gpui::Entity<Input>,
    tab: Tab,
    players: Vec<Player>,
    player: Option<Player>,
    now: Option<Now>,
    songs: Option<Page<Song>>,
    lists: Option<Page<Playlist>>,
    search: String,
    job: Option<instance::Job<Reply>>,
    status: String,
    scroll: ScrollHandle,
}

impl Panel {
    fn new(owner: Option<u64>, from: Shelf, cx: &mut Context<Bluefin>) -> Self {
        Self {
            owner,
            from,
            revision: Uuid::new_v4(),
            input: Input::new(cx),
            server: None,
            account: None,
            token: Default::default(),
            tab: Tab::Players,
            players: vec![],
            player: None,
            now: None,
            songs: None,
            lists: None,
            search: String::new(),
            job: None,
            status: String::new(),
            scroll: ScrollHandle::new(),
        }
    }

    fn editing(&self) -> bool {
        self.owner.is_some()
            && self.job.is_none()
            && (self.server.is_none()
                || self.tab == Tab::Songs
                    && self
                        .account
                        .as_ref()
                        .is_some_and(|a| a.supports(Command::Search)))
    }

    fn start(
        &mut self,
        status: &'static str,
        cx: &mut Context<Bluefin>,
        task: impl Future<Output = api::Result<Reply>> + Send + 'static,
    ) {
        self.revision = Uuid::new_v4();
        self.status = status.into();
        let mut job = instance::run(async move { task.await.map_err(str::to_owned) });
        job.on_completion(cx, |_, cx| cx.notify());
        self.job = Some(job);
    }

    fn paste(&mut self, cx: &mut Context<Bluefin>) {
        let Some(text) = cx
            .read_from_clipboard()
            .and_then(|v| v.text())
            .map(Zeroizing::new)
        else {
            self.status = "Copy the text first, then paste.".into();
            return;
        };
        let value = text.trim();
        if self.server.is_some() && self.account.is_none() {
            self.token = Default::default();
            if !api::valid_token(value) {
                self.status = "Copy the access token from your Music Assistant profile.".into();
                return;
            }
            self.token.push_str(value);
        } else if self.editing() {
            if self
                .account
                .as_ref()
                .is_some_and(|account| account.contains_token(value))
            {
                self.status = "Copy a title or artist to search the library.".into();
                return;
            }
            if self.server.is_none() && !value.starts_with("https://") {
                self.status = "Paste your server’s HTTPS address here.".into();
                return;
            }
            self.input.update(cx, |input, _| input.set(value));
        }
    }

    fn handle(&mut self, event: Event, cx: &mut Context<Bluefin>) {
        if self.owner.is_none() || self.job.is_some() {
            return;
        }
        self.status.clear();
        match event {
            Event::Paste => return self.paste(cx),
            Event::Clear => {
                self.token = Default::default();
                self.input.update(cx, |input, _| input.set(""));
                if self.tab != Tab::Songs {
                    return;
                }
            }
            Event::Submit if self.account.is_none() => {
                if let Some(server) = self.server.clone() {
                    let token = std::mem::take(&mut self.token);
                    self.start("Verifying your account…", cx, async move {
                        server.connect(token).await.map(Reply::Connected)
                    });
                } else {
                    let address = self.input.read(cx).value.clone();
                    self.start("Checking server…", cx, async move {
                        Server::probe(address).await.map(Reply::Server)
                    });
                }
                return;
            }
            _ => {}
        }
        let Some(account) = self.account.clone() else {
            return;
        };
        match event {
            Event::Submit | Event::Clear => {
                if self.tab != Tab::Songs {
                    return;
                }
                self.search = self.input.read(cx).value.trim().to_owned();
                self.fetch(Tab::Songs, 0, account, cx);
            }
            Event::Show(tab, offset) => {
                if tab != Tab::Songs || self.tab != Tab::Songs || offset == 0 {
                    self.search.clear();
                    self.input.update(cx, |input, _| input.set(""));
                }
                self.fetch(tab, offset, account, cx);
            }
            Event::Select(index) => {
                let Some(player) = self.players.get(index).cloned() else {
                    return;
                };
                self.player = Some(player);
                self.now = None;
                self.tab = Tab::Songs;
                self.scroll = ScrollHandle::new();
                self.refresh(account, cx);
            }
            Event::Refresh => self.refresh(account, cx),
            Event::Import(index) => {
                let Some(list) = self.lists.as_ref().and_then(|p| p.rows.get(index)).cloned()
                else {
                    return;
                };
                self.start("Reading playlist metadata…", cx, async move {
                    account.import(list).await.map(Reply::Import)
                });
            }
            Event::Favorite(index) => {
                let Some(song) = self.songs.as_ref().and_then(|p| p.rows.get(index)).cloned()
                else {
                    return;
                };
                self.start("Updating Music Assistant favorites…", cx, async move {
                    account.favorite(&song).await?;
                    Ok(Reply::Favorite)
                });
            }
            Event::Track(..) | Event::Control(_) | Event::QueueItem(..) => {
                let (Some(player), Some(now)) = (self.player.clone(), self.now.as_ref()) else {
                    return;
                };
                let change = match event {
                    Event::Track(index, mode) => self
                        .songs
                        .as_ref()
                        .and_then(|p| p.rows.get(index))
                        .cloned()
                        .map(|song| Change::Track(song, mode)),
                    Event::Control(op) => Some(Change::Control(op)),
                    Event::QueueItem(index, op) => now
                        .items
                        .get(index)
                        .cloned()
                        .map(|entry| Change::Item(entry, op)),
                    _ => None,
                };
                let Some(change) = change else { return };
                self.now = None;
                self.start("Updating player…", cx, async move {
                    account.change(&player, change).await.map(Reply::Queue)
                });
            }
            _ => {}
        }
    }

    fn refresh(&mut self, account: Arc<Account>, cx: &mut Context<Bluefin>) {
        let Some(player) = self.player.clone() else {
            return;
        };
        self.now = None;
        self.start("Refreshing player…", cx, async move {
            account.now(&player).await.map(Reply::Queue)
        });
    }

    fn fetch(&mut self, tab: Tab, offset: usize, account: Arc<Account>, cx: &mut Context<Bluefin>) {
        self.tab = tab;
        self.scroll = ScrollHandle::new();
        self.songs = None;
        self.lists = None;
        match tab {
            Tab::Players => {
                self.players.clear();
                self.start("Finding available players…", cx, async move {
                    account.players().await.map(Reply::Players)
                });
            }
            Tab::Songs | Tab::Favorites => {
                let query = self.search.clone();
                self.start("Loading songs…", cx, async move {
                    account
                        .songs(offset, &query, tab == Tab::Favorites)
                        .await
                        .map(Reply::Songs)
                });
            }
            Tab::Playlists => self.start("Loading playlists…", cx, async move {
                account.playlists(offset).await.map(Reply::Lists)
            }),
            Tab::Queue => self.refresh(account, cx),
        }
    }

    fn poll(&mut self, cx: &mut Context<Bluefin>) -> Option<String> {
        let reply = self.job.as_ref()?.poll()?;
        self.job = None;
        self.revision = Uuid::new_v4();
        self.status.clear();
        match reply {
            Err(message) => {
                if message == api::SIGN_IN {
                    *self = Self::new(self.owner, self.from, cx);
                }
                self.status = message;
            }
            Ok(Reply::Server(server)) => {
                self.server = Some(server);
                self.input = Input::new(cx);
            }
            Ok(Reply::Connected(account)) => {
                self.account = Some(Arc::new(account));
                self.handle(Event::Show(Tab::Players, 0), cx);
            }
            Ok(Reply::Players(players)) => self.players = players,
            Ok(Reply::Songs(page)) => self.songs = Some(page),
            Ok(Reply::Lists(page)) => self.lists = Some(page),
            Ok(Reply::Queue(now)) => {
                self.now = Some(now);
                if self.tab == Tab::Songs && self.songs.is_none() {
                    self.handle(Event::Show(Tab::Songs, 0), cx);
                }
            }
            Ok(Reply::Favorite) => {
                let offset = self.songs.as_ref().map_or(0, |p| p.offset);
                if let Some(account) = self.account.clone() {
                    self.fetch(self.tab, offset, account, cx);
                }
            }
            Ok(Reply::Import(raw)) => return Some(raw),
        }
        None
    }
}

impl Bluefin {
    fn ma_owner(&self) -> Option<u64> {
        // Match exactly the destination chosen by import_music_playlist.
        // A process-local keyed tag also fences re-login as the same user,
        // without retaining a second copy of the Bluefin credential.
        static KEY: OnceLock<RandomState> = OnceLock::new();
        let session = self
            .library
            .session
            .as_ref()
            .or(self.on_device.session.as_ref())?;
        Some(KEY.get_or_init(RandomState::new).hash_one((
            session.music_scope()?,
            &session.base,
            &session.token,
        )))
    }

    pub(super) fn open_music_assistant(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.shelf, Shelf::Settings | Shelf::Remote) {
            self.finish_field(false);
        }
        self.searching = false;
        self.marked = None;
        self.music_assistant.0 = Some(Box::new(Panel::new(self.ma_owner(), self.shelf, cx)));
        w.focus(&self.focus, cx);
        cx.notify();
    }

    fn ma_current(&mut self) -> Option<&mut Panel> {
        let panel = self.music_assistant.0.as_ref()?;
        if panel.owner != self.ma_owner() || panel.from != self.shelf {
            self.music_assistant = State::default();
            return None;
        }
        self.music_assistant.0.as_deref_mut()
    }

    fn ma_event(&mut self, revision: Uuid, event: Event, cx: &mut Context<Self>) {
        let Some(panel) = self.ma_current() else {
            cx.notify();
            return;
        };
        if revision != panel.revision {
            return;
        }
        match event {
            Event::Close => self.music_assistant = State::default(),
            Event::Reset => *panel = Panel::new(panel.owner, panel.from, cx),
            _ => panel.handle(event, cx),
        }
        cx.notify();
    }

    fn ma_key(&mut self, e: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(panel) = self.ma_current() else {
            cx.notify();
            return;
        };
        let key = e.keystroke.key.as_str();
        let modified = e.keystroke.modifiers.platform || e.keystroke.modifiers.control;
        let revision = panel.revision;
        let event = match key {
            "escape" | "back" => Event::Close,
            "v" if modified && !e.is_held => Event::Paste,
            "enter" if !e.is_held && panel.input.read(cx).marked.is_none() => Event::Submit,
            "backspace" | "delete" if panel.server.is_some() && panel.account.is_none() => {
                Event::Clear
            }
            "left" | "right" | "backspace" | "delete" | "a"
                if panel.editing() && (key != "a" || modified) =>
            {
                panel.input.update(cx, |input, cx| {
                    input.edit(key);
                    cx.notify();
                });
                cx.stop_propagation();
                return;
            }
            _ => return,
        };
        self.ma_event(revision, event, cx);
        cx.stop_propagation();
    }

    pub(super) fn music_assistant_surface(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Div> {
        if let Some(raw) = self.ma_current()?.poll(cx) {
            if self.music_import.busy() {
                self.music_assistant.0.as_mut()?.status =
                    "Finish the current Bluefin playlist import first.".into();
            } else {
                self.music_assistant = State::default();
                self.browse(Shelf::Music);
                self.music_page = music_library::Page::Collection;
                self.music_lane = music_library::Lane::Playlists;
                self.in_menu = false;
                self.import_music_playlist(raw, cx);
                return None;
            }
        }
        Some(self.music_assistant.0.as_ref()?.view(&self.focus, w, cx))
    }
}
