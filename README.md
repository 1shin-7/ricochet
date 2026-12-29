<p align="center">
  <strong>English</strong> · <a href="README.zh-CN.md" lang="zh-CN">简体中文</a>
</p>

<p align="center">
  <a href="https://github.com/1shin-7/ricochet"><img width="760" src="https://socialify.git.ci/1shin-7/ricochet/image?description=1&amp;descriptionEditable=A%20cross-platform%20Rust%20framework%20for%20screen-based%20automation&amp;language=1&amp;name=1&amp;owner=1&amp;pattern=Signal&amp;theme=Auto" alt="Ricochet · A cross-platform Rust framework for screen-based automation"></a>
</p>

<p align="center">
  <a href="https://github.com/1shin-7/ricochet/releases/latest"><img src="https://img.shields.io/github/v/release/1shin-7/ricochet?style=for-the-badge&amp;logo=github&amp;color=6250A4" alt="Latest release"></a>
  <a href="apps/android/README.md"><img src="https://img.shields.io/badge/Android-8%2B-284C39?style=for-the-badge&amp;logo=android" alt="Android 8+"></a>
  <a href="apps/nsh/README.md"><img src="https://img.shields.io/badge/Windows-x64-225F99?style=for-the-badge" alt="Windows x64"></a>
  <a href="apps/nsh/README.md"><img src="https://img.shields.io/badge/macOS-14%2B-383942?style=for-the-badge&amp;logo=apple" alt="macOS 14+"></a>
</p>

> **Why Ricochet?**<br>
> A window can move, a dialog can cover a button, and a panel can take a few frames to open. Ricochet lets Rust applications describe a goal and check it against what appears on screen.
>
> **How it works**<br>
> Each instance tracks its own screen regions and scene layers. Ask for a counter value and the runtime can determine whether the panel needs to open, recheck the target before acting and wait for a fresh frame to confirm the reading.

The SDK ships with an offline action simulator. The live clients provide visual guidance and leave input to the user. One example is trajectory prediction for an event in a strategy game (SLG).

## Features

- Capture and layout
  - Process discovery and per-window capture
  - RGB, RGBA and BGRA frame access
  - Anchored regions, nested layouts and grids
  - Coordinate transforms, DPI changes and rotation
- Visual recognition
  - Region cropping, pixel sampling and color density
  - Multi-point color matching
  - Detector interfaces for text and objects
  - Shared asset preparation and per-frame result caching
- Scene tracking
  - Layer presence, visibility, interactivity and content changes
  - Parent layers, occlusion and mutually exclusive scenes
  - Confidence thresholds, transition delays and evidence expiry
- Runtime and SDK
  - Concurrent sessions and isolated instance state
  - Session lifecycle and stale callback protection
  - Rust macros and manual module registration
  - Module dependencies and state access checks
  - Event, condition and page handlers
  - Priority scheduling, fallback handlers and per-frame budgets
  - Background workers, bounded queues and stale result rejection
- Goals and feedback
  - Typed requests and results
  - Request deduplication and shared results
  - Prerequisite planning and cycle detection
  - Target revalidation and confirmation from new frames
  - Retry limits, deadlines, cancellation and disconnect handling
- Action simulation
  - Input capability selection
  - Tap, click, swipe and key press primitives
  - Submission tickets and action cancellation
  - Pluggable executors and offline action recording
- Geometry and diagnostics
  - Ray intersections, reflections and moving target interception
  - Timestamped event streams and per-instance replay clocks
  - Frame indexing, trace replay and video reanalysis
  - Checksummed log blocks, partial recovery and ZIP export

## Quickstart

### Try the SDK offline

Install stable Rust, clone the repository and run the [standalone SDK example](crates/sdk/tests/consumer/src/lib.rs) from the repository root. It uses simulated panel observations to demonstrate how two requests share one action and receive the same confirmed count.

```sh
cargo test --locked --manifest-path crates/sdk/tests/consumer/Cargo.toml --target-dir target/sdk-check
```

### Use a client

Download a build from [Releases](https://github.com/1shin-7/ricochet/releases/latest). Open the lab or load a recording to explore the desktop client without a running game.

- [Windows](apps/nsh/README.md) — Run the x64 executable with the Visual C++ x64 runtime installed.
- [macOS](apps/nsh/README.md) — Drag Ricochet from the DMG to Applications. Screen Recording permission is required for capture. The universal app is ad hoc signed and has not been notarized.
- [Android](apps/android/README.md) — Install the APK or [build it locally](#android). Grant overlay permission and confirm screen sharing when starting capture.

Desktop video frame stepping uses `ffprobe`. Synchronized video analysis also requires `ffmpeg` on your `PATH`.

## Development

The [Rust workspace](Cargo.toml) uses the 2024 edition. Start with the [SDK](crates/sdk/src/lib.rs), [runtime](crates/runtime/src) and [platform adapters](crates/platform/src). Run the following commands from the repository root.

### Windows

Install the Visual Studio C++ build tools and Windows SDK.

```powershell
cargo build --locked --release -p ricochet
.\target\release\ricochet.exe
```

### macOS

Install the Xcode command line tools on macOS 14 or later. The packaging script writes the universal DMG to `dist/`.

```sh
rustup target add x86_64-apple-darwin aarch64-apple-darwin
bash tools/build-macos.sh
```

### Android

Open `apps/android` in Android Studio. Install JDK 21, Android SDK 37, NDK 29.0.13113456 and PowerShell 7. Set `ANDROID_HOME`. On Windows, use `apps\android\gradlew.bat` in the second command.

```sh
rustup target add aarch64-linux-android armv7-linux-androideabi i686-linux-android x86_64-linux-android
./apps/android/gradlew -p apps/android :app:assembleDebug
```

### Builds and releases

[Dev](.github/workflows/dev.yml) builds the Windows executable, universal DMG and Android debug APK on pull requests, pushes to `master`, `main` or `dev`, and manual runs. Desktop builds generate their icons from the [Android launcher icon](apps/android/app/src/main/res/mipmap-anydpi/ic_launcher.xml).

Use English [Conventional Commits](https://www.conventionalcommits.org/en/v1.0.0/) for release summaries. Match the workspace version to Android's `versionName`, increment `versionCode` and push a `vX.Y.Z` tag. [Release](.github/workflows/release.yml) checks the versions, reuses the builds and generates notes with [git-cliff](cliff.toml).

For Android signing, set the repository secrets `ANDROID_KEYSTORE_BASE64`, `ANDROID_KEY_ALIAS`, `ANDROID_STORE_PASSWORD` and `ANDROID_KEY_PASSWORD`. With all four unset, only the desktop packages are published. A partial configuration stops publication.

## Credits

[Rust](https://www.rust-lang.org/) · [NSH](https://github.com/longbridge/nsh) · [Jetpack Compose](https://developer.android.com/compose) · [FFmpeg](https://ffmpeg.org/) · [git-cliff](https://git-cliff.org/) · [Socialify](https://socialify.git.ci/) · [Shields.io](https://shields.io/)
