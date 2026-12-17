# Ricochet · Android demo

A local, screenshot-based 2D ricochet visualizer. Kotlin-only prototype with a platform-independent JVM core. The Android UI uses official Jetpack Compose Material 3 Expressive components and theme, with dynamic color, light/dark modes, expressive motion, shape-morphing primary controls, standard segmented buttons and sliders, and an expanded-width two-pane layout.

## Build

- Android Studio with SDK 36, JDK 17, Gradle 8.13, and network access to Google Maven / Maven Central.
- Open the project root in Android Studio; sync with Gradle 8.13. Alternatively, with Gradle 8.13 installed, run `gradle :app:assembleDebug`.
- Debug APK output: `app/build/outputs/apk/debug/app-debug.apk`.
- No Gradle wrapper JAR is bundled because the authoring environment has no Gradle or network access. To generate it locally: `gradle wrapper --gradle-version 8.13`.
- Minimum Android version: API 26. Target API 36. No Internet permission.

## Use

1. Open the app. Trajectory lab contains three provided screenshots, automatically fitted geometry and aim direction. Tap/drag on the screenshot or change the direction slider. Reset restores the detected direction. Change max reflections (0–24), opacity, line width and debug outlines under Overlay settings.
2. For live mode, grant display-over-other-apps permission, then tap Start assistant and consent to full-display capture. Return to the portrait fullscreen game. The assistant uses its cyan line to show the predicted trajectory, optional impact points, and white endpoint. It hides the trajectory when aim detection fails.
3. Stop from the persistent capture notification or the MainActivity. A single overlay is non-focusable and non-touchable; the window opacity is limited to below the system-reported touch obscuring threshold on Android 12+.

## Modules

- `core/Geometry.kt`: oriented polygon edges, nearest entering-face ray intersection, specular reflection, orthogonal corner policy, finite range, and escape handling. N reflections produce at most N+1 segments, ending at the next collision or maximum range/bounds.
- `core/Vision.kt`: downsampled orange mask, morphological closing/opening, connected-component filtering, hole filling, contour tracing, RDP simplification, robust rectangle fitting, yellow dashed-line RANSAC/PCA, green player heuristic, and muzzle offset.
- `app/MainActivity.kt`: Material Expressive settings and interactive offline lab.
- `app/CaptureService.kt`: MediaProjection, foreground notification, latest-frame ImageReader, independent click-through Canvas overlay, analysis on HandlerThread, 500 ms scene refresh, capture resize handling.
- `tools/Smoke.kt`: JVM tests and generated screenshot diagnostics. Purple lines represent detected collision edges, cyan lines predicted paths, white circle the termination point.

## Verification

Run `./tools/smoke.sh` with Kotlin CLI and Java installed. `tools/smoke-results.txt` records the actual run. The geometric smoke checks cover horizontal reflection, a two-wall corner and finite range. All three screenshot tests assert aim direction, first-hit location tolerance, and path construction. The screenshots do not provide real projectile trajectories; later reflections are predictions, not validated ground truth. The measured timings are one cold desktop JVM run, not Android device latency.

## Limitations / follow-up

- The Android project has not been compiled or run on a device in the authoring environment (no Android SDK, Gradle or dependency network). API compatibility, Compose rendering, FGS lifecycle and real-device click-through require local verification.
- Vision is tuned to the supplied portrait game images; yellow reticles, overlays, occlusion, tile texture and other colors can cause false/missing edges. It is not a generic game detector. Capture of protected windows, app-only sharing and mismatched aspect ratio are not supported. A game may block overlay windows.
- Full-display projection is requested to align overlay coordinates. Android/OEM behavior may still differ; no private system APIs or permission bypasses are used. The overlay can be included in full-display capture; cyan/purple colors reduce but do not eliminate feedback. On other aspect ratios the live ROI may need calibration.
- The initial muzzle is estimated from the visible aim-line endpoint and green scarf; it does not read hidden game state. Point projectile, perfect reflection, static walls, no gravity/drag, no target collision. No actual game physics parameters have been established. Scene updates can lag a changing map by 500 ms.
- Settings persist locally. Frames remain in memory; no screenshots are recorded by the live app. No game input is injected and no automatic shot selection is performed.

## Official references

- https://developer.android.com/develop/ui/compose/designsystems/material3
- https://developer.android.com/reference/kotlin/androidx/compose/material3/MaterialExpressiveTheme.composable
- https://developer.android.com/develop/ui/compose/components/button
- https://developer.android.com/media/grow/media-projection
- https://developer.android.com/reference/android/view/WindowManager.LayoutParams

### v0.1.1 screenshot regression

The three added screenshots are in `tools/fixtures/`. Aim detection now fits repeated, similarly oriented yellow connected components at a regular pitch, including guide pixels below the playable area. This reduces contamination by projectile trails and ammo icons. The detector still estimates the muzzle from the first visible dash and uses the green scarf to resolve direction. Its thresholds are calibrated on these six screenshots, not arbitrary game artwork. `tools/smoke.sh` runs all six fixtures. The two flight screenshots additionally compare predicted segments against manually annotated projectile tips and trails; they do not establish that the currently displayed aim was the launch direction. No flight tracker, shot association, projectile radius calibration or Android device validation has been implemented in this revision.

### v0.2.0 — video-calibrated geometry

- `ConstrainedFit`: removes redundant nearly collinear vertices, snaps supported edges within 10° of multiples of 45°, estimates line offsets from original downsampled contour samples, intersects neighboring lines and rejects excessive displacement or reversed edges. Falls back to the original polygon on invalid fits.
- `SceneFusion`: majority vote over the last three sampled brick masks; resets on dimension changes or >12% mask disagreement. Live scene reconstruction is refreshed every 180 ms. A scene reset invalidates active shot history.
- `ShotLatch`: six-slot HUD ammo count; when count drops by exactly one, freeze the previous valid aim (maximum 250 ms old). Cyan represents current aim; violet represents frozen predicted shot paths, retained for 2.4 s. Ammo recognition is a game-specific heuristic; the actual launch timestamp is not available, and shot paths are predictions, not live projectile tracking. Multiple shots between frames cannot be recovered.
- `tools/video-regression.sh` runs on 60 included frames extracted from 82687.mp4 at 30 fps starting at 12.8 s, resized to 706×1536. `tools/VideoRegression.kt` uses the same core and an eight-point manually annotated projectile reference. It automatically latches the ammo 2→1 event on frame 9 (around 13.07 s), using frame 8's aim of −50.047°. Mean point-to-predicted-segment distance 2.56 px, maximum 8.51 px; single shot, selected samples after second and third reflections, no statistical claim about other levels. These figures include annotation error. This is an in-sample regression, not an independent test set. The exact video extraction command is `ffmpeg -ss 12.8 -i 82687.mp4 -t 2 -vf 'fps=30,scale=706:1536' -q:v 3 tools/video-fixtures/reg%03d.jpg`.
- `tools/smoke.sh` covers six screenshot fixtures, basic geometry, constrained fitting, temporal fusion/reset and shot latch state. See `tools/smoke-results.txt` and `tools/video-results.txt` for actual logs.
- Android app source includes these core changes and retains the existing Material 3 Expressive UI. No Gradle/SDK is present in the authoring environment; APK compilation, M3E rendering and real-device touch-through remain unverified. No Gradle wrapper is included. Use JDK 17, SDK 36 and Gradle 8.13 to build as above.
- The live overlay is not a true physical simulation of projectile radius, velocity, lifetime or target collision; paths are idealized point-ray reflections and shot expiry is fixed. HUD capture timing, small map changes, overlays and device scaling can affect results.
