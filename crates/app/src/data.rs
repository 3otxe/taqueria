//! The seam between the screens and their data: `MockDataSource`, or `live::InstagramDataSource`.

use std::{
    collections::{HashMap, HashSet},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use gpui_kit::{App, Global};
use mock::{Message, Post, Story, Thread, User};

/// Blocking data access. Always called on a background thread.
pub trait DataSource: Send + Sync + 'static {
    fn users(&self) -> Vec<User>;
    fn threads(&self) -> Vec<Thread>;
    /// The first page of chats and the cursor of the next one (`None`: that's all of them).
    fn threads_page(&self) -> (Vec<Thread>, Option<String>) {
        (self.threads(), None)
    }
    /// The chats after `cursor`, and the next cursor.
    fn more_threads(&self, _cursor: &str) -> (Vec<Thread>, Option<String>) {
        (Vec::new(), None)
    }
    fn messages(&self, thread: &Thread) -> Vec<Message>;
    fn feed(&self) -> Vec<Post>;
    fn stories(&self) -> Vec<Story>;
    /// Real account data: no simulated activity (fake typing etc.).
    fn is_live(&self) -> bool {
        false
    }
    /// Calls (live only; mock mode has none). Start rings the other side.
    fn call_start(&self, _thread: &Thread, _video: bool) -> Result<(), String> {
        Err("Calls need your Instagram account".into())
    }
    /// "mute", "unmute", "deafen", "undeafen" or "end".
    fn call_cmd(&self, _cmd: &str) {}
    /// Close the call page once the call is over (frees its memory).
    fn call_close(&self) {}
    /// Join or decline the incoming call.
    fn call_answer(&self, _join: bool) {}
    /// Post your note (replacing the current one) / delete it.
    fn post_note(&self, _text: &str) -> Result<(), String> {
        Ok(())
    }
    fn delete_note(&self) -> Result<(), String> {
        Ok(())
    }
    /// People asking to follow you.
    fn follow_requests(&self) -> Vec<u64> {
        Vec::new()
    }
    /// Confirm or delete a follow request.
    fn answer_follow_request(&self, _user: u64, _approve: bool) -> Result<(), String> {
        Ok(())
    }
    /// Notifications, newest first. Mock mode builds its own in the panel.
    fn activity(&self) -> Vec<ActivityItem> {
        Vec::new()
    }
    /// "Suggested for you". Mock mode builds its own in the rail.
    fn suggested(&self) -> Vec<Suggestion> {
        Vec::new()
    }
    /// A profile; `user` 0 is you. `None` if it can't be loaded.
    fn profile(&self, user: u64) -> Option<ProfileData>;
    /// Frames (image seeds) of a highlight, by `HighlightData::key`.
    fn highlight_frames(&self, key: &str) -> Vec<u64>;
    /// Comments under a post, oldest first as Instagram lists them.
    fn comments(&self, post: &Post) -> Vec<CommentData>;
    /// Your current note, for the notes tray.
    fn my_note(&self) -> Option<String> {
        None
    }
    /// Everyone else's notes above the inbox: (user, note, music preview url).
    fn notes_tray(&self) -> Vec<(u64, String, Option<String>)> {
        Vec::new()
    }
    /// Replies under one comment ("View replies (n)").
    fn replies(&self, _post: &Post, _comment: &CommentData) -> Vec<CommentData> {
        Vec::new()
    }

    // ---- Paging and lookups (defaults: nothing more). Always called on a background thread.
    /// The next feed page after what `feed` / earlier `feed_more` calls returned; empty when done.
    fn feed_more(&self) -> Vec<Post> {
        Vec::new()
    }
    /// People who liked a post ("Liked by" list).
    fn likers(&self, _post: &Post) -> Vec<u64> {
        Vec::new()
    }
    fn followers(&self, _user: u64) -> Vec<u64> {
        Vec::new()
    }
    fn following(&self, _user: u64) -> Vec<u64> {
        Vec::new()
    }
    /// One page of `user`'s followers (or who they follow), narrowed to `query` when it isn't
    /// empty, and the cursor for the next page (`None` at the end).
    fn follow_page(&self, user: u64, followers: bool, _query: &str, cursor: Option<&str>) -> (Vec<u64>, Option<String>) {
        if cursor.is_some() {
            return (Vec::new(), None);
        }
        (if followers { self.followers(user) } else { self.following(user) }, None)
    }
    /// Users matching a search, best first.
    fn search_users(&self, _query: &str) -> Vec<u64> {
        Vec::new()
    }
    /// The 1:1 conversation with `user`, if one exists.
    fn thread_for_user(&self, _user: u64) -> Option<u64> {
        None
    }
    /// People, hashtags and places for a search-box query.
    fn search(&self, query: &str) -> SearchHits {
        SearchHits { users: self.search_users(query), ..Default::default() }
    }
    /// Posts of a hashtag or place page.
    fn collection(&self, _key: &CollectionKey) -> Vec<Post> {
        Vec::new()
    }
    /// Profile "Tagged" and "Reposts" tabs.
    fn tagged(&self, _user: u64) -> Vec<Post> {
        Vec::new()
    }
    fn reposts(&self, _user: u64) -> Vec<Post> {
        Vec::new()
    }
    /// The "Requests" folder of Messages.
    fn requests(&self) -> Vec<Thread> {
        Vec::new()
    }

    // ---- Account actions. Real Instagram requests in live mode. The UI applies them
    // optimistically through `Overrides` and reverts + toasts on `Err`.
    fn set_like(&self, _post: &Post, _on: bool) -> Result<(), String> {
        Ok(())
    }
    fn set_saved(&self, _post: &Post, _on: bool) -> Result<(), String> {
        Ok(())
    }
    /// `reply_to`: the comment (`CommentData::key`) this answers, if any.
    fn add_comment(&self, _post: &Post, text: &str, _reply_to: Option<&str>) -> Result<CommentData, String> {
        Ok(CommentData { key: String::new(), user: 0, text: text.to_owned(), at: mock::now(), likes: 0, replies: 0 })
    }
    /// `Ok(true)`: a follow request is pending (private account) rather than following.
    fn set_follow(&self, _user: u64, _on: bool) -> Result<bool, String> {
        Ok(false)
    }
    fn send_message(&self, _thread: &Thread, _text: &str) -> Result<(), String> {
        Ok(())
    }
    /// React with `emoji`, or (`on` false) take your reaction back.
    fn react_message(&self, _thread: &Thread, _message: &Message, _emoji: char, _on: bool) -> Result<(), String> {
        Ok(())
    }
    /// A post or reel by Instagram media id (shared in DMs).
    fn media_post(&self, _media_id: &str) -> Option<Post> {
        None
    }
    fn mark_thread_read(&self, _thread: &Thread) {}
    /// Send `text` as a reply to `reply_to` (swipe-to-reply).
    fn send_reply(&self, thread: &Thread, text: &str, _reply_to: &Message) -> Result<(), String> {
        self.send_message(thread, text)
    }
    fn accept_request(&self, _thread: &Thread) -> Result<(), String> {
        Ok(())
    }
    /// GIFs (or stickers) for the composer's picker.
    fn gifs(&self, _query: &str, _stickers: bool) -> Vec<GifItem> {
        Vec::new()
    }
    fn send_gif(&self, _thread: &Thread, _gif: &GifItem, _sticker: bool) -> Result<(), String> {
        Ok(())
    }
    /// Upload and send a photo or video file.
    fn send_photo(&self, _thread: &Thread, _bytes: &[u8], _filename: &str, _mime: &str) -> Result<(), String> {
        Ok(())
    }
    /// Upload and send a recorded voice note (M4A) with its waveform.
    fn send_voice(&self, _thread: &Thread, _m4a: &[u8], _amplitudes: &[f32]) -> Result<(), String> {
        Ok(())
    }
    /// Someone's current story, if they have one (profile avatar ring).
    fn story_of(&self, _user: u64) -> Option<Story> {
        None
    }
    /// Reels tab: first page, then (`more`) the next ones.
    fn reels(&self, _more: bool) -> Vec<Post> {
        Vec::new()
    }
    /// Explore grid: first page, then (`more`) the next ones.
    fn explore(&self, _more: bool) -> Vec<Post> {
        Vec::new()
    }
    /// Saved posts: all, or one collection.
    fn saved(&self, _collection: Option<&str>) -> Vec<Post> {
        Vec::new()
    }
    fn collections(&self) -> Vec<SavedCollection> {
        Vec::new()
    }
    /// Your profile's editable fields.
    fn profile_form(&self) -> Option<ProfileForm> {
        None
    }
    fn save_profile(&self, _form: &ProfileForm) -> Result<(), String> {
        Ok(())
    }
    fn pin_thread(&self, _thread: &Thread, _on: bool) -> Result<(), String> {
        Ok(())
    }
    fn mute_thread(&self, _thread: &Thread, _on: bool) -> Result<(), String> {
        Ok(())
    }
    fn delete_thread(&self, _thread: &Thread) -> Result<(), String> {
        Ok(())
    }
    fn edit_message(&self, _thread: &Thread, _message: &Message, _text: &str) -> Result<(), String> {
        Ok(())
    }
    fn unsend(&self, _thread: &Thread, _message: &Message) -> Result<(), String> {
        Ok(())
    }
    /// Send a message (text, photo, video or shared post) on to another chat.
    fn forward(&self, _from: &Thread, _message: &Message, _to: &Thread) -> Result<(), String> {
        Ok(())
    }
    fn set_repost(&self, _post: &Post, _on: bool) -> Result<(), String> {
        Ok(())
    }
    /// Send a post into a conversation.
    fn share_post(&self, _post: &Post, _thread: &Thread) -> Result<(), String> {
        Ok(())
    }
    /// The post's web address (Copy link).
    fn post_link(&self, _post: &Post) -> Option<String> {
        None
    }
    fn set_comment_like(&self, _post: &Post, _comment: &CommentData, _on: bool) -> Result<(), String> {
        Ok(())
    }
    fn delete_comment(&self, _post: &Post, _comment: &CommentData) -> Result<(), String> {
        Ok(())
    }
    fn set_story_like(&self, _story: &Story, _segment: usize, _on: bool) -> Result<(), String> {
        Ok(())
    }
    /// Reply to a story frame (it arrives in your DMs with them).
    fn story_reply(&self, _story: &Story, _segment: usize, _text: &str) -> Result<(), String> {
        Ok(())
    }
    /// Tell Instagram a story frame was viewed.
    fn mark_story_seen(&self, _story: &Story, _segment: usize) {}
    /// The offline banner's "Reconnect": one cheap request, which clears the banner if it succeeds.
    fn reconnect(&self) {}
    /// The logged-out banner's "Log in": Instagram's own login window.
    fn log_in(&self) {}
}

#[derive(Clone, Debug, PartialEq)]
pub struct SavedCollection {
    pub id: String,
    pub name: String,
    pub cover: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct ProfileForm {
    pub name: String,
    pub username: String,
    pub bio: String,
    pub website: String,
    /// Fields Instagram expects back unchanged (email, phone, gender, …).
    pub keep: Vec<(String, String)>,
}

/// A GIF / sticker search result.
#[derive(Clone, Debug, PartialEq)]
pub struct GifItem {
    pub id: String,
    /// The MP4 (GIFs), for a first-frame thumbnail.
    pub url: String,
    /// A still-decodable image (stickers: animated WebP), drawn directly when present.
    pub still: Option<String>,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Debug, Default)]
pub struct SearchHits {
    pub users: Vec<u64>,
    /// (name without '#', subtitle)
    pub hashtags: Vec<(String, String)>,
    /// (location id, title, subtitle)
    pub places: Vec<(String, String, String)>,
}

/// A grid of posts opened from search.
#[derive(Clone, Debug, PartialEq)]
pub enum CollectionKey {
    Hashtag(String),
    Place { id: String, title: String },
}

impl CollectionKey {
    pub fn title(&self) -> String {
        match self {
            CollectionKey::Hashtag(t) => format!("#{t}"),
            CollectionKey::Place { title, .. } => title.clone(),
        }
    }
}

/// Optimistic UI state layered over loaded data, shared by every screen so a follow, like, save or
/// viewed story shows the same everywhere at once.
#[derive(Default)]
pub struct Overrides {
    pub following: HashMap<u64, bool>,
    pub liked: HashMap<u64, bool>,
    pub saved: HashMap<u64, bool>,
    pub reposted: HashMap<u64, bool>,
    /// Follow requests you sent (private accounts) or cancelled this run.
    pub requested: HashMap<u64, bool>,
    /// Users whose story you've viewed this run (rings turn grey).
    pub seen_stories: HashSet<u64>,
}
impl Global for Overrides {}

pub fn overrides(cx: &App) -> &Overrides {
    cx.global::<Overrides>()
}

pub fn is_following(cx: &App, user: u64, loaded: bool) -> bool {
    overrides(cx).following.get(&user).copied().unwrap_or(loaded)
}

/// A follow request to `user` is pending.
pub fn is_requested(cx: &App, user: u64, loaded: bool) -> bool {
    overrides(cx).requested.get(&user).copied().unwrap_or(loaded)
}

pub fn is_liked(cx: &App, post: u64, loaded: bool) -> bool {
    overrides(cx).liked.get(&post).copied().unwrap_or(loaded)
}

pub fn is_saved(cx: &App, post: u64, loaded: bool) -> bool {
    overrides(cx).saved.get(&post).copied().unwrap_or(loaded)
}

pub fn story_seen(cx: &App, user: u64, loaded: bool) -> bool {
    loaded || overrides(cx).seen_stories.contains(&user)
}

/// Run an account action on a worker; on failure undo the optimistic change and say so in a toast.
pub fn act(
    cx: &mut App,
    what: &'static str,
    revert: impl FnOnce(&mut App) + 'static,
    f: impl FnOnce(&dyn DataSource) -> Result<(), String> + Send + 'static,
) {
    let source = cx.global::<Data>().0.clone();
    cx.spawn(async move |cx| {
        let result = cx.background_executor().spawn(async move { f(&*source) }).await;
        if let Err(e) = result {
            eprintln!("[action] {what}: {e}");
            let _ = cx.update(|cx| {
                revert(cx);
                crate::shell::toast(cx, format!("Couldn't {what}"), "Try again in a moment.", 3);
                cx.refresh_windows();
            });
        }
    })
    .detach();
}

pub fn set_following(cx: &mut App, user: u64, on: bool) {
    set_following_hint(cx, user, on, false);
}

/// Follow / unfollow. `private`: the account is private, so a follow becomes "Requested" at once
/// (their follower count doesn't move). Unfollowing also cancels a pending request.
pub fn set_following_hint(cx: &mut App, user: u64, on: bool, private: bool) {
    let o = overrides(cx);
    let (before_f, before_r) = (o.following.get(&user).copied(), o.requested.get(&user).copied());
    {
        let o = cx.global_mut::<Overrides>();
        if on && private {
            o.requested.insert(user, true);
        } else {
            o.following.insert(user, on);
            o.requested.insert(user, false);
        }
    }
    cx.refresh_windows();
    let source = cx.global::<Data>().0.clone();
    cx.spawn(async move |cx| {
        let result = cx.background_executor().spawn(async move { source.set_follow(user, on) }).await;
        let _ = cx.update(|cx| {
            let o = cx.global_mut::<Overrides>();
            match result {
                // Instagram made it a request: not following, count unchanged.
                Ok(true) => {
                    o.following.insert(user, false);
                    o.requested.insert(user, true);
                }
                Ok(false) => {}
                Err(e) => {
                    eprintln!("[action] follow: {e}");
                    match before_f {
                        Some(b) => drop(o.following.insert(user, b)),
                        None => drop(o.following.remove(&user)),
                    }
                    match before_r {
                        Some(b) => drop(o.requested.insert(user, b)),
                        None => drop(o.requested.remove(&user)),
                    }
                    crate::shell::toast(cx, if on { "Couldn't follow" } else { "Couldn't unfollow" }, "Try again in a moment.", 3);
                }
            }
            cx.refresh_windows();
        });
    })
    .detach();
}

pub fn is_reposted(cx: &App, post: u64) -> bool {
    overrides(cx).reposted.get(&post).copied().unwrap_or(false)
}

/// Repost / undo, shown at once and reverted with a toast if Instagram refuses.
pub fn set_reposted(cx: &mut App, post: &Post, on: bool) {
    let (id, p) = (post.id, post.clone());
    let before = overrides(cx).reposted.get(&id).copied();
    cx.global_mut::<Overrides>().reposted.insert(id, on);
    crate::shell::toast(cx, if on { "Reposted" } else { "Repost removed" }, "", 0);
    // The Reposts tab was cached when first opened.
    crate::profile::reload(cx);
    cx.refresh_windows();
    act(
        cx,
        if on { "repost" } else { "remove the repost" },
        move |cx| match before {
            Some(b) => drop(cx.global_mut::<Overrides>().reposted.insert(id, b)),
            None => drop(cx.global_mut::<Overrides>().reposted.remove(&id)),
        },
        move |d| d.set_repost(&p, on),
    );
}

pub fn set_liked(cx: &mut App, post: &Post, on: bool) {
    let (id, p) = (post.id, post.clone());
    let before = overrides(cx).liked.get(&id).copied();
    cx.global_mut::<Overrides>().liked.insert(id, on);
    cx.refresh_windows();
    act(
        cx,
        if on { "like" } else { "unlike" },
        move |cx| match before {
            Some(b) => drop(cx.global_mut::<Overrides>().liked.insert(id, b)),
            None => drop(cx.global_mut::<Overrides>().liked.remove(&id)),
        },
        move |d| d.set_like(&p, on),
    );
}

pub fn set_saved(cx: &mut App, post: &Post, on: bool) {
    let (id, p) = (post.id, post.clone());
    let before = overrides(cx).saved.get(&id).copied();
    cx.global_mut::<Overrides>().saved.insert(id, on);
    cx.refresh_windows();
    act(
        cx,
        if on { "save" } else { "unsave" },
        move |cx| match before {
            Some(b) => drop(cx.global_mut::<Overrides>().saved.insert(id, b)),
            None => drop(cx.global_mut::<Overrides>().saved.remove(&id)),
        },
        move |d| d.set_saved(&p, on),
    );
}

/// A story frame was shown: grey ring everywhere now, and tell Instagram (fire-and-forget).
pub fn mark_story_seen(cx: &mut App, story: &Story, segment: usize) {
    cx.global_mut::<Overrides>().seen_stories.insert(story.user);
    let (source, s) = (cx.global::<Data>().0.clone(), story.clone());
    cx.background_executor().spawn(async move { source.mark_story_seen(&s, segment) }).detach();
}

#[derive(Clone, Debug)]
pub struct CommentData {
    /// Instagram's comment id (live), or a mock index; empty for your not-yet-confirmed comments.
    pub key: String,
    pub user: u64,
    pub text: String,
    pub at: i64,
    pub likes: u64,
    pub replies: u64,
}

#[derive(Clone, Debug)]
pub struct ProfileData {
    pub bio: String,
    pub posts: u64,
    pub followers: u64,
    pub following: u64,
    pub is_private: bool,
    pub verified: bool,
    pub you_follow: bool,
    /// Your follow request is pending (private account).
    pub requested: bool,
    pub grid: Vec<Post>,
    pub highlights: Vec<HighlightData>,
}

#[derive(Clone, Debug)]
pub struct HighlightData {
    pub key: String,
    pub title: String,
    /// Cover image seed.
    pub cover: u64,
}

/// One notification row; `user` indexes the `Users` table.
#[derive(Clone, Debug)]
pub struct ActivityItem {
    pub user: u64,
    /// Instagram's sentence, usually starting with the username.
    pub text: String,
    pub at: i64,
    /// Post thumbnail image seed, when the notification is about a post.
    pub thumb: Option<u64>,
    /// Follow notifications: whether you follow them back.
    pub following: Option<bool>,
}

#[derive(Clone, Debug)]
pub struct Suggestion {
    pub user: u64,
    /// "Followed by x + 2 more"
    pub context: String,
    /// Avatar image seeds for the small facepile.
    pub facepile: Vec<u64>,
}

/// Deterministic mock data with 50–400 ms simulated latency.
pub struct MockDataSource;

impl MockDataSource {
    fn latency(&self, salt: u64) {
        let ms = 50 + mock::Rng::new(salt).below(351) as u64;
        std::thread::sleep(Duration::from_millis(ms));
    }

    /// Account actions: a short round trip that always succeeds.
    fn action(&self, salt: u64) -> Result<(), String> {
        std::thread::sleep(Duration::from_millis(50 + mock::Rng::new(0xAC_0000 ^ salt).below(151) as u64));
        Ok(())
    }
}

/// Mock feed paging: `feed` returns the first posts, each `feed_more` the next page.
/// shortcut: one global cursor (MockDataSource is a unit struct), fine for the single feed view.
static MOCK_FEED_OFFSET: AtomicUsize = AtomicUsize::new(MOCK_FEED_FIRST);
const MOCK_FEED_FIRST: usize = 60;
const MOCK_FEED_PAGE: usize = 30;

/// `n` distinct mock users (never you), deterministic per seed.
fn mock_people(seed: u64, n: usize) -> Vec<u64> {
    let mut rng = mock::Rng::new(seed);
    let mut out: Vec<u64> = Vec::new();
    while out.len() < n.min(mock::USER_COUNT - 1) {
        let u = 1 + rng.below(mock::USER_COUNT as u32 - 1) as u64;
        if !out.contains(&u) {
            out.push(u);
        }
    }
    out
}

/// Case-insensitive substring match on username or name; prefix matches first.
fn mock_search(users: &[User], query: &str) -> Vec<u64> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    let mut hits: Vec<(bool, u64)> = users
        .iter()
        .filter(|u| u.id != 0)
        .filter_map(|u| {
            let (un, name) = (u.username.to_lowercase(), u.name.to_lowercase());
            (un.contains(&q) || name.contains(&q)).then(|| (!(un.starts_with(&q) || name.starts_with(&q)), u.id))
        })
        .collect();
    hits.sort();
    hits.into_iter().map(|h| h.1).take(50).collect()
}

impl DataSource for MockDataSource {
    fn users(&self) -> Vec<User> {
        mock::users()
    }
    fn threads(&self) -> Vec<Thread> {
        self.latency(1);
        mock::threads()
    }
    fn messages(&self, thread: &Thread) -> Vec<Message> {
        self.latency(100 + thread.id);
        mock::messages(thread)
    }
    fn feed(&self) -> Vec<Post> {
        self.latency(2);
        MOCK_FEED_OFFSET.store(MOCK_FEED_FIRST, Ordering::Relaxed);
        mock::posts().into_iter().take(MOCK_FEED_FIRST).collect()
    }
    fn feed_more(&self) -> Vec<Post> {
        let start = MOCK_FEED_OFFSET.fetch_add(MOCK_FEED_PAGE, Ordering::Relaxed);
        self.latency(8 + start as u64);
        mock::posts().into_iter().skip(start).take(MOCK_FEED_PAGE).collect()
    }
    fn likers(&self, post: &Post) -> Vec<u64> {
        self.latency(9 + post.id);
        mock_people(0x11_0000 + post.id, post.likes.min(60) as usize)
    }
    fn followers(&self, user: u64) -> Vec<u64> {
        self.latency(10 + user);
        mock_people(0x12_0000 + user, 40)
    }
    fn following(&self, user: u64) -> Vec<u64> {
        self.latency(11 + user);
        mock_people(0x13_0000 + user, 30)
    }
    fn follow_page(&self, user: u64, followers: bool, query: &str, cursor: Option<&str>) -> (Vec<u64>, Option<String>) {
        const PAGE: usize = 40;
        self.latency(if followers { 10 } else { 11 } + user);
        let mut all = mock_people(if followers { 0x12_0000 } else { 0x13_0000 } + user, if followers { 200 } else { 130 });
        let q = query.trim().to_lowercase();
        if !q.is_empty() {
            let users = mock::users();
            all.retain(|id| users.iter().find(|u| u.id == *id).is_some_and(|u| u.username.to_lowercase().contains(&q) || u.name.to_lowercase().contains(&q)));
        }
        let from = cursor.and_then(|c| c.parse::<usize>().ok()).unwrap_or(0).min(all.len());
        let to = (from + PAGE).min(all.len());
        (all[from..to].to_vec(), (to < all.len()).then(|| to.to_string()))
    }
    fn search_users(&self, query: &str) -> Vec<u64> {
        self.latency(12);
        mock_search(&mock::users(), query)
    }
    fn thread_for_user(&self, user: u64) -> Option<u64> {
        mock::threads().iter().find(|t| t.user == user).map(|t| t.id)
    }
    fn set_like(&self, post: &Post, _on: bool) -> Result<(), String> {
        self.action(post.id)
    }
    fn set_saved(&self, post: &Post, _on: bool) -> Result<(), String> {
        self.action(post.id)
    }
    fn add_comment(&self, post: &Post, text: &str, _reply_to: Option<&str>) -> Result<CommentData, String> {
        self.action(post.id)?;
        Ok(CommentData { key: String::new(), user: 0, text: text.to_owned(), at: mock::now(), likes: 0, replies: 0 })
    }
    fn set_follow(&self, user: u64, _on: bool) -> Result<bool, String> {
        self.action(user).map(|_| false)
    }
    fn send_message(&self, thread: &Thread, _text: &str) -> Result<(), String> {
        self.action(thread.id)
    }
    fn react_message(&self, _thread: &Thread, message: &Message, _emoji: char, _on: bool) -> Result<(), String> {
        self.action(message.id)
    }
    fn stories(&self) -> Vec<Story> {
        self.latency(3);
        mock::stories()
    }
    fn profile(&self, user: u64) -> Option<ProfileData> {
        self.latency(4 + user);
        let mut rng = mock::Rng::new(0x9_0000 + user);
        let own = user == 0;
        // Your profile shows a full grid; others show the mock posts they authored (often a few).
        let grid: Vec<Post> = if own { mock::posts().into_iter().take(36).collect() } else { mock::posts().into_iter().filter(|p| p.user == user).collect() };
        Some(ProfileData {
            bio: if own { "Shooting light, mostly at golden hour. Film and digital between Lisbon and Porto. Prints and commissions open for spring; say hi in DMs.".into() } else { mock::sentence(&mut rng, 4, 14) },
            posts: grid.len() as u64,
            followers: if own { 12_480 } else { rng.below(50_000) as u64 },
            following: if own { 318 } else { rng.below(900) as u64 },
            is_private: !own && rng.chance(0.15),
            verified: !own && rng.chance(0.05),
            you_follow: !own && rng.chance(0.5),
            requested: false,
            highlights: [("Lisbon", 0xA11), ("Studio", 0xB22), ("Film", 0xC33)]
                .into_iter()
                .filter(|_| own || rng.chance(0.6))
                .map(|(title, seed)| HighlightData { key: format!("mock:{seed}"), title: title.into(), cover: seed + user })
                .collect(),
            grid,
        })
    }
    fn highlight_frames(&self, key: &str) -> Vec<u64> {
        let seed: u64 = key.trim_start_matches("mock:").parse().unwrap_or(1);
        (0..4).map(|i| seed * 31 + i).collect()
    }
    fn replies(&self, post: &Post, comment: &CommentData) -> Vec<CommentData> {
        self.latency(9 + post.id);
        let mut rng = mock::Rng::new(0xEE_0000 + post.id * 131 + comment.key.parse::<u64>().unwrap_or(0));
        (0..comment.replies.min(12))
            .map(|i| CommentData {
                key: format!("{}.{i}", comment.key),
                user: rng.below(mock::USER_COUNT as u32) as u64,
                text: mock::sentence(&mut rng, 1, 9),
                at: comment.at + 60 * (i as i64 + 1) * (1 + rng.below(60) as i64),
                likes: if rng.chance(0.3) { rng.below(12) as u64 } else { 0 },
                replies: 0,
            })
            .collect()
    }
    fn comments(&self, post: &Post) -> Vec<CommentData> {
        self.latency(7 + post.id);
        let mut rng = mock::Rng::new(0xC0_0000 + post.id);
        let n = post.comments.min(24) as u64;
        (0..n)
            .map(|i| CommentData {
                key: i.to_string(),
                user: rng.below(mock::USER_COUNT as u32) as u64,
                text: mock::sentence(&mut rng, 1, 12),
                at: post.posted_at + 60 * (i as i64 + 1) * (1 + rng.below(90) as i64),
                likes: if rng.chance(0.4) { rng.below(40) as u64 } else { 0 },
                replies: if rng.chance(0.2) { 1 + rng.below(4) as u64 } else { 0 },
            })
            .collect()
    }
}

/// The active data source, shared by all views.
#[derive(Clone)]
pub struct Data(pub Arc<dyn DataSource>);
impl Global for Data {}

/// Users are needed everywhere and cheap to generate, so they are loaded synchronously at startup.
pub struct Users(pub Arc<Vec<User>>);
impl Global for Users {}

/// Real account data on screen: hide anything mock-only rather than invent it.
pub fn is_live(cx: &App) -> bool {
    cx.global::<Data>().0.is_live()
}

/// Re-read the user table after a load: live sources discover users as content arrives.
pub fn refresh_users(cx: &mut App) {
    let users = cx.global::<Data>().0.users();
    if users.len() != cx.global::<Users>().0.len() || cx.global::<Data>().0.is_live() {
        cx.set_global(Users(Arc::new(users)));
    }
}

pub fn user(cx: &App, id: u64) -> &User {
    let users = &cx.global::<Users>().0;
    &users[id as usize % users.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mock_lookups() {
        let users = mock::users();
        let q = users[7].username[..3].to_uppercase();
        let hits = mock_search(&users, &q);
        assert!(hits.contains(&7) && !hits.contains(&0));
        assert!(hits.iter().all(|&id| users[id as usize].username.to_lowercase().contains(&q.to_lowercase()) || users[id as usize].name.to_lowercase().contains(&q.to_lowercase())));
        assert!(mock_search(&users, "  ").is_empty());
        let p = mock_people(5, 40);
        assert_eq!((p.len(), p, mock_people(5, 40).len()), (40, mock_people(5, 40), 40));
    }
}
