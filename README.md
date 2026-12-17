# Ricochet 0.4.0 — cached scenes and low-latency tracking

Screen-only Android ricochet preview with Material 3 Expressive, transparent touch-through overlay, and Kotlin core. No game-memory access or input injection.

## Changes from 0.3.0

- Bulk RGBA reads and reusable pixel, mask and queue buffers. The capture/aim, map reconstruction and expensive Hough fallback run on separate threads, with latest-only rendering and bounded fallback freshness. Normal guide detection searches at half resolution and refines the line in a narrow strip at full capture resolution. Full-resolution dash detection is retained if coarse detection fails.
- Static scene caching: three startup scene observations, then cheap strong-color probes every 50 ms. Two persistent observations of at least four changed probes trigger rebuilding and another settling cycle. A full validation is performed at least every 5 s when active. Existing five-sample grid fusion remains in use. Exact tile signatures and viewport dimensions index a bounded eight-entry geometry cache. Cache is session-local; it is not a library of hard-coded game levels.
- Ideal reflection on axis-aligned and diagonal lattice faces uses exact sign changes and coordinate swaps, without stepping the origin by an epsilon. Full-resolution line fitting and a shorter angular deadband reduce input quantization. No gravity, air drag, energy loss or random spread. Exact vertex behavior remains a heuristic; a small input or boundary error can still change the hit sequence near a corner.
- Adaptive high-contrast foreground samples local background off the line. Light/dark foreground uses an opposite-color outline. Small hollow bounce markers and a larger filled terminal marker; game aim guide stays visible. Adaptive foreground is configurable, with cyan as the fixed-color option. The dashboard displays fresh tracking Hz, not display refresh rate.
- `MovingGeometry.kt` introduces reusable local-space translating shapes, timestamped pose samples, velocity estimation and bounded extrapolation. This is an offline-tested core interface, not a live moving-platform detector. The present overlay only traces instantaneous grid geometry; moving bodies between grid points may be misrepresented. Automatic object identification, path endpoints, motion period, time-of-impact and release-time suggestions are not implemented.

## Build

Android Studio, JDK 17, Gradle 8.13, Android SDK 36. `gradle :app:assembleDebug`. APK output: `app/build/outputs/apk/debug/app-debug.apk` when successful. No Android SDK/Gradle was available here; Android compilation and device latency are not verified.

## Tests

- `./tools/grid-regression.sh`: 35/42 prior images recognized, including some frames with no visible aim; 360 synthetic raycast directions, 36 synthetic visual directions (reference and hybrid fast/fallback), both diagonal orientations and circular wrapping passed.
- `./tools/performance.sh`: on the same 42 old images, reference 35 guides, fast route 30, all five missed reference guides recoverable by the separate fallback. JVM sample timings: reference median 4.15 ms/p95 7.84 ms; fast route median 1.66 ms/p95 5.33 ms. Scene probe median 0.35 ms, full geometry median 8.76 ms. 64 consecutive ideal diagonal reflections, foreground contrast, 80 unchanged probes, persistent scene change detection, exact geometry-cache reuse, and synthetic translating body extrapolation passed. These timings omit Android capture, scheduling, display, thermal throttling and asynchronous fallback latency.
- `./tools/video-regression.sh`: previously annotated 82687.mp4 eight projectile points: mean 2.879 px, max 7.577 px in 706x1536 coordinates; unchanged from 0.3.0 within numerical tolerance. Not independent holdout validation.
- 82713.mp4: sampled frames showed the screen-share consent dialog rather than usable game footage. No new on-device latency or collision accuracy measurement was possible from it.

Detailed logs: `tools/*-v04.txt`. The compact source archive includes the three built-in screenshot assets and test scripts. Extra screenshot/video fixtures are separate (compatible with 0.3.0 test fixtures). Extract extra fixtures into the project directory. The game-specific normalized grid calibration assumes the same full-screen viewport and brick lattice. No claim of verified 60 FPS, perfect accuracy, or moving-body support.
