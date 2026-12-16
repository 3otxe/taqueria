<div align="center">

<br/>

<img src=".github/assets/logo.png" alt="taqueria" width="140" />

# taqueria

**Instagram for Windows, drawn natively. Feed, reels, stories, DMs and calls in a window that stays out of your game's way.**

<br/>

![Windows](https://img.shields.io/badge/windows-10%20·%2011-2b2a28?style=flat-square&labelColor=121110)
![Rust](https://img.shields.io/badge/rust-1.100-b5651d?style=flat-square&labelColor=121110&logo=rust&logoColor=white)
![GPUI](https://img.shields.io/badge/ui-gpui-6e6259?style=flat-square&labelColor=121110)
![Memory](https://img.shields.io/badge/memory-15%E2%80%9360%20MB-3fb950?style=flat-square&labelColor=121110)
![No Electron](https://img.shields.io/badge/electron-none-e8406c?style=flat-square&labelColor=121110)

[![Download](https://img.shields.io/badge/download-taqueria--setup.exe-f3ede2?style=for-the-badge&labelColor=161412)](https://github.com/3otxe/taqueria/releases/latest)

If taqueria saves your RAM, a ⭐ helps more people find it.

[Download](https://github.com/3otxe/taqueria/releases/latest) · [Preview](#preview) · [Features](#features) · [Getting started](#getting-started) · [How it works](#how-it-works) · [Keys](#keys) · [Disclaimer](#disclaimer)

<br/>

<img src=".github/assets/home.png" alt="taqueria home feed" width="100%" />

</div>

> [!IMPORTANT]
> taqueria is not made by, affiliated with, or endorsed by Instagram or Meta. It talks to the same web endpoints instagram.com uses, with your own session. That's against Instagram's terms, so an account can get restricted. Read the [disclaimer](#disclaimer) before signing in.

---

## Preview

<div align="center">
  <img src=".github/assets/dms.png" alt="Direct messages" width="100%" />
</div>

---

## Why

Instagram on a PC means a browser tab. A browser tab means a few hundred megabytes and a fan spinning up next to your game. I wanted the app, not the tab: something that opens instantly, sits in the tray, rings when someone calls, and never takes RAM a game needs.

So taqueria is written in Rust and drawn on the GPU with [GPUI](https://www.gpui.rs). No Electron, no HTML on screen. Counted the way Task Manager counts it, every helper process included:

| | Memory |
|---|---|
| Idle in the tray | **~15 MB** |
| Scrolling, chatting | **50–60 MB** |
| Ceiling, video calls included | **never above 250 MB** |

---

<div align="center">

<h2><a id="features"></a>Features</h2>

<table>
  <tr>
    <td width="50%" valign="top">

#### Feed and reels
- **Home feed** with the stories tray, carousels and videos that autoplay and pause as you scroll.
- **Reels**, one at a time with sound, comments beside them.
- **Stories** with the next people peeking in at the sides. Reply, like, highlights.
- **Explore** grid, search, hashtags and places.
- **Like, save, comment, repost, share** with optimistic updates that roll back if Instagram says no, and a Retry right in the toast.
- **GIF and sticker comments** play right in the thread.
- **Profiles keep loading** as you scroll: posts, reposts, tagged.
- **Calm feed** if you want it: photos from people you follow, no reels, no suggestions.

#### Messages
- **Inbox, requests and group chats** with the right group photos.
- **Text, photos, videos, voice notes, GIFs and stickers.** Paste images straight in.
- **Reactions, replies, edits, unsend**, and tapping a quote jumps to the message it answers.
- **Replies to your stories and reposts** show what they replied to, like the phone app.
- **Chats open instantly**: resting the mouse on one loads it before you click.
- **Offline? It waits.** Messages and likes go out by themselves when you're back.
- **Drag a photo onto a chat** to send it.
- **Notes** with their music, and posting your own.
- **Windows notifications you can reply to** without opening the app.

    </td>
    <td width="50%" valign="top">

#### Calls
- **Voice, video and group calls**, in and out, on Instagram's own calling.
- **A call panel above the chat**: tiles shaped like each camera, a green ring on whoever's talking.
- **Rings like a phone** with Windows' call notification, even from the tray.
- **In-game hotkeys**: <kbd>Ctrl</kbd> <kbd>Shift</kbd> <kbd>M</kbd> mutes and <kbd>Ctrl</kbd> <kbd>Shift</kbd> <kbd>D</kbd> deafens while your game has focus.
- **Push to talk** on any key or mouse button.
- **Screen share** in video calls, and a mic / camera / speaker picker.
- **Pop the call out** into a small window that stays on top.
- **Call history** in the chat, the way the phone app shows it.

#### Made for a gaming PC
- **Under 250 MB, always.** A watchdog trims caches before it gets close.
- **Game mode**: while a fullscreen game runs, no pop-ups and lighter background checks. Calls still ring.
- **Unread badge on the taskbar**, and the icon flashes when a message lands.
- **Jump list**: right-click the taskbar icon for Home, Messages, Notifications or a new message.
- **Tray icon**, start with Windows, close to tray, updates itself.
- **Pick where the cache lives**, so it can sit on whichever drive has room.
- **System or custom accent**, light, dark or follow Windows.
- **Every animation is a spring**, and they respect Windows' "animation effects" setting.
- **Keyboard first**: palette, J/K through the feed, shortcuts for everything.

    </td>
  </tr>
</table>

</div>

---

## Getting started

### Install

Grab `taqueria-setup.exe` from the [latest release](https://github.com/3otxe/taqueria/releases/latest) and run it. No admin needed: it installs for your user only, adds taqueria to the Start menu and opens it. To remove it, uninstall it from **Settings → Apps** like anything else. It asks whether to keep your sign-ins.

taqueria needs Microsoft's WebView2 Runtime. Windows 11 already has it; on Windows 10 the setup tells you if it's missing.

### From source

#### Prerequisites

- Windows 10 or 11, x64
- The MSVC toolchain (Visual Studio Build Tools)
- Rust. The exact version is pinned in `rust-toolchain.toml`; `rustup` fetches it on first build.

#### Run it

```powershell
git clone https://github.com/3otxe/taqueria.git
cd taqueria
cargo run --release -p app
```

The first launch walks you through signing in with Instagram's real login page, adding more accounts and picking the one taqueria opens on. After that it remembers you; each account gets its own sealed session. You can replay the walkthrough any time from **More**.

#### Build the installer

```powershell
cargo build --release -p app
cargo build --release -p setup
```

The app goes first because the installer carries it inside. You get `target\release\taqueria-setup.exe`.

---

## How it works

```
taqueria/
├── crates/
│   ├── app/       # The window and every screen: feed, reels, stories, profile, messages, calls
│   ├── ui/        # Design system: tokens, type, icons, emoji, buttons. Knows nothing about Instagram
│   ├── motion/    # Springs. Interruptible, frame-rate independent, honor reduced motion
│   ├── net/       # Everything Instagram: API calls, images, video, voice notes, toasts, tray, calls
│   ├── mock/      # Shared data types and time formatting
│   └── setup/     # The one-click installer and uninstaller
└── assets/        # Fonts, icons, emoji
```

Screens only ever talk to one trait, `DataSource`, so a screen never knows where its data comes from.

**Talking to Instagram.** A hidden WebView2 sits on a tiny page on instagram.com and makes same-origin requests with your cookies, exactly like the website does. Instagram's own web app never runs there, so it costs very little. Images come straight from the CDN, and video plays through Windows' own media player.

**New messages.** A second hidden page keeps Instagram's chat socket open, so a message or a call shows up the moment it's sent.

**Calls.** taqueria doesn't reimplement Meta's calling. Instagram's own call page runs hidden and does the audio, video and encryption; taqueria drives it, draws the whole call UI itself, and copies small video frames across. The call page is closed again the moment you hang up.

**Memory.** Caches are budgeted, frames are freed the moment they're replaced, and a watchdog reads the real total every ten seconds. Past 220 MB it trims.

---

<a id="keys"></a>

## Keys

| Key | Does |
|---|---|
| <kbd>Ctrl</kbd> <kbd>K</kbd> | Command palette |
| <kbd>/</kbd> | Search |
| <kbd>N</kbd> | Notifications |
| <kbd>J</kbd> <kbd>K</kbd> | Next / previous post |
| <kbd>L</kbd> · <kbd>S</kbd> | Like · save |
| <kbd>Ctrl</kbd> <kbd>R</kbd> · <kbd>F5</kbd> | Refresh the feed |
| <kbd>Ctrl</kbd> <kbd>+</kbd> <kbd>-</kbd> <kbd>0</kbd> | Zoom |
| <kbd>Ctrl</kbd> <kbd>Shift</kbd> <kbd>L</kbd> | Light / dark |
| <kbd>Alt</kbd> <kbd>↑</kbd> <kbd>↓</kbd> | Previous / next chat |
| <kbd>Alt</kbd> <kbd>R</kbd> · <kbd>L</kbd> · <kbd>F</kbd> | Reply to · heart · forward the last message |
| <kbd>Alt</kbd> <kbd>E</kbd> | Edit your last message |
| <kbd>Ctrl</kbd> <kbd>N</kbd> | New message |
| <kbd>Ctrl</kbd> <kbd>Shift</kbd> <kbd>M</kbd> · <kbd>D</kbd> | In a call: mute · deafen, even in a game |
| <kbd>Shift</kbd> <kbd>?</kbd> · <kbd>F1</kbd> | Every shortcut |
| <kbd>Esc</kbd> | Close whatever's open |

---

## Known rough edges

- GPUI can't scale or rotate elements, so a few "grow" animations resize instead.
- The bundled Apple emoji images are fine for a personal build, but Apple's license doesn't allow shipping them. Swap them out before you distribute anything.
- Calls in end-to-end encrypted chats are untested, and group calls have only had light testing.
- Screen share picks your whole screen automatically and matches Windows' English screen names.
- Tests cover the parsers and springs, not the screens.

---

<div align="center">

<h2><a id="disclaimer"></a>Disclaimer</h2>

taqueria is an independent, unofficial client. It is **not** associated with Instagram, Meta Platforms or any of their products.

It doesn't host or store anyone's content. It shows what your own account can already see on instagram.com, using the same private web endpoints the website uses. That is against Instagram's Terms of Use, and Instagram can restrict accounts that use it. **You use it at your own risk.**

</div>

---

## License

MIT, see [LICENSE.md](LICENSE.md).

<div align="center">

<br/>

**If taqueria earned a spot in your tray, [leave a star](https://github.com/3otxe/taqueria) ⭐**

</div>
