# Ricochet 0.3.0 — grid-based experimental rebuild

Android screen-only ricochet preview with a Material 3 Expressive dashboard, transparent touch-through overlay, and pure Kotlin geometry. No game memory access or input injection.

## Changes from 0.2.0

- Live capture and trajectory lab use GridScene. The observed game uses a 20-column, 42-row grid inside the calibrated playfield, with whole and diagonal half-tiles. The lattice is reconstructed from sampled pixels, not hard-coded per-level polygons. Shared edges are cancelled and collinear faces merged. The calibrated layout is specific to the provided portrait recordings, not a general map detector.
- GridFusion votes on tile shapes over five scene samples; large changes reset the history. Warm glow is treated as uncertain; some guide/reticle occlusions are repaired using agreeing neighbors.
- Guide detection uses oriented dash fitting plus a fallback Hough fit with periodic dash validation. The player's cloak resolves the directed line polarity. AimFilter smooths circular angles and perpendicular origin jitter, keeps a 0.15-degree angular deadband and fast response to deliberate movement. Missing observations expire after 110 ms.
- Live overlay draws the reflected part of the current path only, leaving the game's original guide visible. Historic shot trails are no longer drawn. Latest-only render mailbox prevents stale frames queuing. Dashboard and non-game frames clear the overlay.
- Ideal specular reflection; no gravity, drag or restitution correction. Exact vertex collision is handled by the existing corner policy (not confirmed against the game).

## Build

Use Android Studio or JDK 17, Gradle 8.13 and Android SDK 36. Run `gradle :app:assembleDebug`. The APK is generated at `app/build/outputs/apk/debug/app-debug.apk` if the build succeeds. No SDK or Gradle was available in the development container, so the Android changes have not been compiled or tested on-device.

## Regression

`./tools/grid-regression.sh` runs the Kotlin core on included assets and any installed extra fixtures. The full run used six screenshots and 36 sampled frames from the first nine seconds of 82708.mp4. It detected a guide in 35/42 total inputs, including 29/36 live frames; some frames contain no visible guide. This is detection coverage, not accuracy. 360 synthetic raycast directions, 36 synthetic visual guide directions, both diagonal reflection orientations and circular angle wrapping passed. New video geometry uses 16 merged edges in the first four samples. `tools/grid-results.txt` contains actual output.

`./tools/video-regression.sh` evaluates the older 82687.mp4 fixture set with the grid model, using the offline shot latch (no longer drawn in the live overlay). Eight manually annotated projectile samples: mean residual 2.879 px, max 7.577 px at normalized 706x1536. These are previously observed/calibration data, not a holdout result. `tools/video-results.txt` contains actual output. Extra fixtures are available separately from the compact source bundle; unpack into the project directory.

Limitations: fixed normalized playfield calibration assumes the same full-screen game viewport and brick lattice; character/reticle occlusions and uncertain guide orientation can still cause errors. The fallback can be more expensive than the normal dash detector. Live latency, sustained frame rate, touch-through, and Android compilation are unverified. No claims of pixel-perfect physical prediction or complete gameplay coverage.
