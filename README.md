# Lumen — UI & motion prototype

A native Windows desktop client prototype (Instagram-style) in Rust on **GPUI via gpui-kit 0.12**.
All data is mock data; the app makes no network calls. Design tokens and springs come from

## Run

Requires Windows 10/11 x64, the MSVC toolchain, and Rust **1.100.1** (pinned in `rust-toolchain.toml`;
gpui-pre 0.3.15 uses APIs that are unstable on 1.99). rustup installs it automatically.

```powershell
cargo run --release -p app
```

Tests (spring physics, mock data):

```powershell
cargo test -p motion -p mock
```

## Keys

| Key | Action |
|---|---|
| Ctrl+K | Command palette (fuzzy people / conversations, ↑ ↓ Enter, Esc) |
| F11 | Slow motion: every spring at 0.2× |
| F12 | GPUI frame-time overlay (draw-time percentiles; no redraw loop) |
| Ctrl+Shift+L | Light / dark |
| Esc | Dismiss palette / story viewer |

Settings → Debug has buttons for toasts, slow motion, the frame overlay, and simulating Windows'
"Animation effects" off (reduced motion → 120 ms crossfades).

## Crate layout

```
crates/
├── motion/  Spring { response, damping } presets, Animated<T> (f32, Pixels, Point, Size, Bounds, Hsla),
│            interruptible retargeting, reduced-motion crossfades, global time-scale. Built on
│            gpui::SpringConfig::step (analytic, frame-rate independent). Unit tests in src/tests.rs.
├── ui/      Design system: tokens (theme.rs), type scale (typography.rs), embedded assets + font
│            registration (assets.rs), Apple-emoji inline text (emoji_text.rs), primitives
│            (Pressable, IconButton, avatar, story_ring, skeleton). No Instagram logic.
├── mock/    Seeded deterministic users / threads / messages / posts / stories and procedural images.
└── app/     Window, shell (custom title bar, sidebar), Messages, Feed, overlays (story viewer,
             palette, toasts), image cache.
```

**`DataSource` trait:** `crates/app/src/data.rs`. `MockDataSource` adds 50–400 ms latency; views call
it on background threads, so a network-backed source can replace it without touching views.

## Notes and known limits

- **Fonts:** DM Sans (variable, wght axis) and DM Mono, from the OFL fontsource packages, converted
  to TTF in `assets/fonts/`. Only the Latin subset is bundled; GPUI's fallback searches system fonts
  only, so mock text is kept to Latin-1.
- **Emoji:** GPUI's Windows text path only draws COLR color glyphs, and Apple Color Emoji is CBDT.
  57 Apple emoji were extracted at 64 px into `assets/emoji/` (324 KB) and are drawn as inline images
  over EM-SPACE placeholders (`ui::emoji_text`). The 256 MB source font is not shipped. Apple's
  license does not allow redistributing these outside Apple platforms: fine for a private prototype,
  not for shipping.
- **No element scale/rotate in GPUI:** "scale" effects animate real sizes (images, shapes) or use
  SVG transforms (icons). Text never scales. No letter-spacing either, so tracking tokens are unused.
- **Mica** is enabled on Windows 11 (build ≥ 22000); Windows 10 uses an opaque surface.
- Images are generated on worker threads at display size and cached under a 64 MB budget (LRU,
  GPU atlas tiles released on eviction).
