# taqueria

native windows instagram client. rust, drawn on the gpu w gpui (gpui-kit 0.12). no electron, no browser ui, every animation is a spring. the code still calls it lumen inside (crate names, data folder), the app itself says taqueria

runs on fake data by default so u can poke at it without an insta acc

## run it

windows 10/11 x64, msvc toolchain, rust 1.100.1 (pinned in `rust-toolchain.toml`, rustup grabs it for u)

```powershell
cargo run --release -p app
```

real account instead of mock data:

```powershell
cargo run --release -p app -- --live
```

(or set `LUMEN_LIVE=1`). first time it pops instagrams real login page, after that it remembers u

### heads up abt --live

this is NOT instagrams official api. it uses the same private web endpoints instagram.com uses, with ur own session. thats against their terms so ur account can get restricted or banned. use a burner if u care. mock mode never touches the network

## what it does

- **feed**: stories tray, posts, like / save / comment / repost / share, liked by, post view w comments + replies
- **reels**: one at a time w sound, scroll or arrows between them, comments panel on the side
- **stories**: viewer w the next ppls stories peeking on the sides, reply, like, highlights
- **profile**: urs or anyones, tabs, followers / following, notes, edit profile
- **dms**: inbox + requests, text / photos / vids / voice notes / gifs / stickers, reactions, typing dots. windows notifications u can reply to straight from the toast
- **search + notifications**: side panels like insta web
- **misc**: ctrl+k palette, emoji picker, zoom, light/dark, tray icon + start w windows, smooth wheel scrolling

## keys

| key | does |
|---|---|
| ctrl+k | command palette |
| / | search |
| n | notifications |
| shift+? or f1 | all the shortcuts |
| ctrl + / ctrl - / ctrl 0 | zoom in / out / reset |
| ctrl+shift+l | light / dark |
| f11 | slow mo, every spring at 0.2x |
| f12 | frame time overlay |
| esc | close whatevers open |

stories and reels have their own: arrows, space pauses, m mutes

## whats where

```
crates/
  motion/  springs. Animated<T>, presets, interruptible, respects windows animation effects off
  ui/      design system. tokens, type, dm sans, icons, emoji, buttons n avatars. no insta stuff
  mock/    seeded fake users, dms, posts, stories + generated gradient pics
  net/     the insta part. hidden webview2, api calls, cdn images, video/audio thru windows
           media player, voice recording, toasts, tray, new message polling
  app/     the window n every screen
```

screens only talk to the `DataSource` trait in `crates/app/src/data.rs`. `MockDataSource` fakes it, `InstagramDataSource` in `live.rs` is the real one. swap n nothing else changes


## how the live mode works

a hidden webview2 sits on `instagram.com/robots.txt` (tiny, insta origin) n does same origin `fetch()` calls w ur cookies. instagrams own web app never loads on it so it stays like ~70mb. login happens once in a visible webview2 window on instas real login page. images come straight from the cdn over winhttp. nothing u see is html, its all drawn by the app

## known jank

- gpui cant scale or rotate elements, so "scale" anims resize stuff or transform svgs. text never scales, no letter spacing either
- apple emoji pngs in `assets/emoji/` are fine for a private build but apples license dosnt let u ship them. the 256mb source font isnt in the repo
- mica backdrop only on windows 11, win 10 gets a solid bg
- no tests to speak of besides the spring physics n mock data (`cargo test -p motion -p mock`)
