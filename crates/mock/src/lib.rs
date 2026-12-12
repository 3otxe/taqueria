//! Deterministic mock data (seeded RNG) and procedural images. No dependencies, no I/O.
//! Text stays within Latin-1 + the bundled emoji set so it never falls back to a system font.

mod image;
mod rng;
mod words;

pub use image::{ASPECTS, Aspect, render_gradient};
pub use rng::Rng;

/// Fixed "now" (2026-12-01 12:00 UTC) so timestamps are reproducible.
pub const NOW: i64 = 1_796_126_400;
pub const USER_COUNT: usize = 240;
pub const THREAD_COUNT: usize = 200;
pub const POST_COUNT: usize = 300;
/// The first thread is the long one used for the scroll benchmark.
pub const LONG_THREAD_MESSAGES: usize = 2000;

#[derive(Clone, Debug)]
pub struct User {
    pub id: u64,
    pub name: String,
    pub username: String,
    /// Seed for the procedural avatar.
    pub avatar_seed: u64,
    /// Hue (0..1) used for the initials fallback.
    pub hue: f32,
    /// Blue check next to the name.
    pub verified: bool,
    /// Whether you follow them, when a response said so (`friendship_status.following`).
    pub you_follow: Option<bool>,
}

impl User {
    pub fn initials(&self) -> String {
        self.name.split(' ').filter_map(|w| w.chars().next()).take(2).collect()
    }
}

#[derive(Clone, Debug)]
pub struct Thread {
    pub id: u64,
    /// The other person (a group's first member).
    pub user: u64,
    /// Everyone but you; more than one for groups.
    pub members: Vec<u64>,
    /// A group's name, if it has one.
    pub title: Option<String>,
    /// The newest message is yours.
    pub last_from_me: bool,
    /// When the others last read the thread (unix s); `None` when unknown (mock: always seen).
    pub seen_at: Option<i64>,
    pub preview: String,
    pub last_at: i64,
    pub unread: bool,
    pub message_count: usize,
    pub muted: bool,
    /// Minutes since the other person was last active (0 = active now).
    pub active_ago: Option<i64>,
    pub unread_count: u32,
    /// The other person's note (inbox notes tray).
    pub note: Option<String>,
    /// A group's custom photo (image seed), if it has one.
    pub icon: Option<u64>,
    /// A music note's 30 s preview.
    pub note_audio: Option<String>,
    /// Pinned to the top of the chat list.
    pub pinned: bool,
}

#[derive(Clone, Debug)]
pub enum MessageBody {
    Text(String),
    /// Photo or sticker.
    Image { seed: u64, aspect: Aspect },
    /// A video: its still, and the file when known.
    Video { seed: u64, aspect: Aspect, url: Option<String> },
    /// Voice note, by length, and the file when known.
    Voice { ms: u64, url: Option<String> },
    /// Anything else, as Instagram describes it ("Sent a reel").
    Notice(String),
    /// A sticker or GIF: drawn bare, no bubble; `anim` is its animated WebP when known.
    Sticker { seed: u64, aspect: Aspect, anim: Option<String> },
    /// A shared post / reel / profile card.
    Share { seed: Option<u64>, aspect: Aspect, title: String, text: String, avatar: Option<u64>, reel: bool, media_id: String },
    /// View-once (or view-twice) photo or video; Instagram web can't open these.
    ViewOnce { replayable: bool },
    /// A call-log row: audio or video, started or ended, or missed.
    Call { video: bool, ended: bool, missed: bool },
}

#[derive(Clone, Debug)]
pub struct Message {
    pub id: u64,
    pub thread: u64,
    pub from_me: bool,
    /// Who sent it (user index; yours is 0). Matters in group chats.
    pub sender: u64,
    pub sent_at: i64,
    pub body: MessageBody,
    pub reactions: Vec<char>,
    /// Who left each of `reactions` (same order; 0 = you).
    pub reactors: Vec<u64>,
    /// The sender's nickname in a group chat, shown instead of the username.
    pub nickname: Option<String>,
    /// Quoted message this replies to: (whose, text); whose is "you" for yours.
    pub reply: Option<(String, String)>,
}

#[derive(Clone, Debug)]
pub struct Post {
    pub id: u64,
    pub user: u64,
    pub image_seed: u64,
    pub aspect: Aspect,
    pub caption: String,
    pub likes: u32,
    pub liked: bool,
    pub comments: u32,
    pub reposts: u32,
    pub shares: u32,
    pub posted_at: i64,
    /// Carousel: image seeds of slides 2.. (`image_seed` is slide 1). Empty for a single photo.
    pub slides: Vec<u64>,
    /// Playable file for videos and reels (live data).
    pub video: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Story {
    pub user: u64,
    pub seen: bool,
    /// One procedural 9:16 image per segment.
    pub segments: Vec<u64>,
    /// Per segment: its video file, for video frames (live data). Shorter than `segments` = none.
    pub videos: Vec<Option<String>>,
    /// Per segment: you already liked it (live data). Shorter than `segments` = not liked.
    pub liked: Vec<bool>,
}

pub fn users() -> Vec<User> {
    let mut rng = Rng::new(0x5EED_0001);
    (0..USER_COUNT as u64)
        .map(|id| {
            let first = rng.pick(words::FIRST);
            let last = rng.pick(words::LAST);
            let username = match rng.below(4) {
                0 => format!("{}.{}", first.to_lowercase(), last.to_lowercase()),
                1 => format!("{}{}", first.to_lowercase(), rng.below(999)),
                2 => format!("{}_{}", rng.pick(words::HANDLE), first.to_lowercase()),
                _ => format!("{}{}", first.to_lowercase(), last.to_lowercase()),
            };
            User { id, name: format!("{first} {last}"), username, avatar_seed: rng.next_u64(), hue: rng.unit(), verified: id % 17 == 5, you_follow: None }
        })
        .collect()
}

pub fn threads() -> Vec<Thread> {
    let mut rng = Rng::new(0x5EED_0002);
    let mut t = NOW - 60 * 4;
    (0..THREAD_COUNT as u64)
        .map(|id| {
            t -= (rng.unit().powi(3) * 86_400.0 * 6.0) as i64 + 30;
            let message_count = if id == 0 { LONG_THREAD_MESSAGES } else { 20 + rng.below(280) as usize };
            let (preview, unread) = (sentence(&mut rng, 3, 14), id < 40 && rng.chance(0.45));
            // Separate stream so the fields above keep their existing values.
            let mut x = Rng::new(0x5EED_0005 ^ id.wrapping_mul(0x9E37_79B9_7F4A_7C15));
            let preview = match x.below(10) {
                0 => "Liked a message".into(),
                1 => "Sent an attachment".into(),
                2..=4 if !unread => format!("You: {preview}"),
                _ => preview,
            };
            Thread {
                id,
                user: 1 + id,
                members: vec![1 + id],
                title: None,
                last_from_me: preview.starts_with("You: "),
                seen_at: None,
                preview,
                last_at: t,
                unread,
                message_count,
                muted: x.chance(0.1),
                active_ago: match x.below(10) {
                    0..=2 => Some(0),
                    3..=5 => Some(1 + x.below(600) as i64),
                    _ => None,
                },
                unread_count: if unread { 1 + x.below(5) } else { 0 },
                note: (id < 40 && x.chance(0.3)).then(|| sentence(&mut x, 1, 5)),
                note_audio: None,
                pinned: false,
                icon: None,
            }
        })
        .collect()
}

/// All messages of a thread, oldest first. Deterministic per thread id.
pub fn messages(thread: &Thread) -> Vec<Message> {
    let mut rng = Rng::new(0x5EED_1000 ^ thread.id.wrapping_mul(0x9E37_79B9_7F4A_7C15));
    let n = thread.message_count;
    // Walk backwards from the thread's last activity to spread messages across the past year.
    let span = (NOW - thread.last_at + 86_400 * 365).max(1);
    let mut gaps: Vec<i64> = (0..n).map(|_| burst_gap(&mut rng, span, n)).collect();
    gaps.reverse();
    let mut at = thread.last_at - gaps.iter().sum::<i64>();
    let mut from_me = rng.chance(0.5);
    (0..n)
        .map(|i| {
            at += gaps[i];
            if rng.chance(0.38) {
                from_me = !from_me;
            }
            let body = if rng.chance(0.06) {
                MessageBody::Image { seed: rng.next_u64(), aspect: *rng.pick(ASPECTS) }
            } else {
                MessageBody::Text(message_text(&mut rng))
            };
            let reactions = if rng.chance(0.08) { vec![*rng.pick(&REACTIONS)] } else { Vec::new() };
            let reactors = reactions.iter().map(|_| if from_me { thread.user } else { 0 }).collect();
            Message { id: thread.id << 20 | i as u64, thread: thread.id, from_me, sender: if from_me { 0 } else { thread.user }, sent_at: at, body, reactions, reactors, nickname: None, reply: None }
        })
        .collect()
}

/// Mostly seconds-to-minutes apart, occasionally days (so date separators appear).
fn burst_gap(rng: &mut Rng, span: i64, n: usize) -> i64 {
    if rng.chance(0.06) { (span as f64 / n as f64 * 12.0 * rng.unit() as f64) as i64 + 3600 } else { 5 + rng.below(240) as i64 }
}

pub const REACTIONS: [char; 6] = ['❤', '😂', '😮', '😢', '😡', '👍'];

fn message_text(rng: &mut Rng) -> String {
    match rng.below(100) {
        0..=3 => (0..1 + rng.below(3)).map(|_| *rng.pick(words::EMOJI)).collect(),
        4..=5 => {
            // A long unbroken string to exercise wrapping.
            let base = rng.pick(words::LONG_TOKENS);
            format!("check this {base}")
        }
        6..=55 => sentence(rng, 1, 8),
        56..=88 => sentence(rng, 6, 22),
        _ => {
            let a = sentence(rng, 12, 30);
            let b = sentence(rng, 8, 24);
            format!("{a} {b}")
        }
    }
}

pub fn sentence(rng: &mut Rng, min: u32, max: u32) -> String {
    let n = min + rng.below(max - min + 1);
    let mut s = String::new();
    for i in 0..n {
        if i > 0 {
            s.push(' ');
        }
        let w = rng.pick(words::WORDS);
        if i == 0 {
            let mut c = w.chars();
            if let Some(f) = c.next() {
                s.extend(f.to_uppercase());
                s.push_str(c.as_str());
            }
        } else {
            s.push_str(w);
        }
    }
    match rng.below(10) {
        0..=5 => {}
        6 => s.push('?'),
        7 => s.push('!'),
        _ => {
            s.push(' ');
            s.push(*rng.pick(words::EMOJI));
        }
    }
    s
}

pub fn posts() -> Vec<Post> {
    let mut rng = Rng::new(0x5EED_0003);
    let mut t = NOW - 600;
    (0..POST_COUNT as u64)
        .map(|id| {
            t -= 600 + rng.below(30_000) as i64;
            let likes = (rng.unit().powi(4) * 48_000.0) as u32 + rng.below(40);
            Post {
                id,
                user: rng.below(USER_COUNT as u32) as u64,
                image_seed: rng.next_u64(),
                aspect: *rng.pick(ASPECTS),
                caption: sentence(&mut rng, 4, 26),
                likes,
                liked: rng.chance(0.12),
                comments: (likes / 40) + rng.below(12),
                reposts: if id % 3 == 0 { 0 } else { likes / (17 + (id % 13) as u32) },
                shares: likes / (9 + (id % 7) as u32),
                posted_at: t,
                slides: if id % 5 == 2 { (1..=(2 + id % 4)).map(|i| id * 977 + i).collect() } else { Vec::new() },
                video: None,
            }
        })
        .collect()
}

pub fn stories() -> Vec<Story> {
    let mut rng = Rng::new(0x5EED_0004);
    (0..24u64)
        .map(|i| Story {
            videos: Vec::new(),
            liked: Vec::new(),
            user: 2 + i * 3,
            seen: i > 15,
            segments: (0..2 + rng.below(4)).map(|_| rng.next_u64()).collect(),
        })
        .collect()
}

static CLOCK: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(NOW);

/// "Now" for time labels: the fixed mock instant unless live data set the real clock.
pub fn now() -> i64 {
    CLOCK.load(std::sync::atomic::Ordering::Relaxed)
}

/// Live data calls this with the real Unix time so labels like "3h" are relative to today.
pub fn set_now(unix_secs: i64) {
    CLOCK.store(unix_secs, std::sync::atomic::Ordering::Relaxed);
}

static UTC_OFFSET: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);

/// Seconds east of UTC for clock and day labels; 0 (UTC) keeps the mock data reproducible.
pub fn set_utc_offset(secs: i64) {
    UTC_OFFSET.store(secs, std::sync::atomic::Ordering::Relaxed);
}

fn local(at: i64) -> i64 {
    at + UTC_OFFSET.load(std::sync::atomic::Ordering::Relaxed)
}

/// "4m", "3h", "2d", "Mar 14" style relative time.
pub fn relative_time(at: i64) -> String {
    let d = (now() - at).max(0);
    match d {
        0..60 => "now".into(),
        60..3600 => format!("{}m", d / 60),
        3600..86_400 => format!("{}h", d / 3600),
        86_400..604_800 => format!("{}d", d / 86_400),
        _ => format!("{}w", d / 604_800),
    }
}

/// Days since the Unix epoch (for date separators).
pub fn day_index(at: i64) -> i64 {
    at.div_euclid(86_400)
}

/// "Today", "Yesterday", or "14 Mar 2026".
pub fn day_label(at: i64) -> String {
    let today = day_index(local(now()));
    match today - day_index(local(at)) {
        0 => "Today".into(),
        1 => "Yesterday".into(),
        _ => {
            let (y, m, d) = civil(day_index(local(at)));
            const M: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
            format!("{d} {} {y}", M[(m - 1) as usize])
        }
    }
}

/// Chat time break: "3:42 PM" (today), "Mon 3:42 PM" (this week), "Mar 4, 3:42 PM" (this year),
/// else "3/4/2025, 3:42 PM". UTC, like the rest of the mock clock.
pub fn time_break_label(at: i64) -> String {
    let at = local(at);
    let (day, secs) = (day_index(at), at.rem_euclid(86_400));
    let (h, min) = (secs / 3600, secs % 3600 / 60);
    let clock = format!("{}:{min:02} {}", (h + 11) % 12 + 1, if h < 12 { "AM" } else { "PM" });
    let (y, m, d) = civil(day);
    const W: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    const M: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    match day_index(local(now())) - day {
        0 => clock,
        1..=6 => format!("{} {clock}", W[(day + 4).rem_euclid(7) as usize]),
        _ if y == civil(day_index(local(now()))).0 => format!("{} {d}, {clock}", M[(m - 1) as usize]),
        _ => format!("{m}/{d}/{y}, {clock}"),
    }
}

/// Post date as Instagram writes it: "November 21", or "November 21, 2024" in another year.
pub fn long_date(at: i64) -> String {
    const M: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    let (y, m, d) = civil(day_index(local(at)));
    if y == civil(day_index(local(now()))).0 { format!("{} {d}", M[(m - 1) as usize]) } else { format!("{} {d}, {y}", M[(m - 1) as usize]) }
}

/// Howard Hinnant's days → (year, month, day).
fn civil(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// "1,234" / "12.4K" style counts.
pub fn compact_count(n: u32) -> String {
    match n {
        0..10_000 => {
            let s = n.to_string();
            if s.len() > 3 { format!("{},{}", &s[..s.len() - 3], &s[s.len() - 3..]) } else { s }
        }
        _ => format!("{:.1}K", n as f32 / 1000.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deterministic_and_sized() {
        let a = threads();
        let b = threads();
        assert_eq!(a.len(), THREAD_COUNT);
        assert_eq!(a[3].preview, b[3].preview);
        let m = messages(&a[0]);
        assert_eq!(m.len(), LONG_THREAD_MESSAGES);
        assert!(m.windows(2).all(|w| w[0].sent_at <= w[1].sent_at), "messages must be chronological");
        assert_eq!(posts().len(), POST_COUNT);
    }

    #[test]
    fn calendar() {
        assert_eq!(civil(0), (1970, 1, 1));
        assert_eq!(day_label(NOW), "Today");
        assert_eq!(long_date(NOW), "December 1");
        assert_eq!(long_date(NOW - 365 * 86_400 * 2), "December 1, 2024");
        // NOW is Tue 2026-12-01 12:00 UTC.
        assert_eq!(time_break_label(NOW - 18 * 60), "11:42 AM");
        assert_eq!(time_break_label(NOW - 86_400 + 3 * 3600 + 42 * 60), "Mon 3:42 PM");
        assert_eq!(time_break_label(NOW - 272 * 86_400), "Mar 4, 12:00 PM");
        assert_eq!(time_break_label(NOW - 365 * 86_400 - 12 * 3600), "12/1/2025, 12:00 AM");
        assert_eq!(compact_count(1234), "1,234");
        assert_eq!(compact_count(48_210), "48.2K");
    }
}
