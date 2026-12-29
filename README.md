<p align="center">
  <a href="https://github.com/1shin-7/ricochet"><img width="760" src="https://socialify.git.ci/1shin-7/ricochet/image?description=1&amp;language=1&amp;name=1&amp;owner=1&amp;pattern=Signal&amp;theme=Auto" alt="Ricochet · 某 SLG 游戏的活动工具"></a>
</p>

<p align="center">
  <a href="https://github.com/1shin-7/ricochet/releases/latest"><img src="https://img.shields.io/github/v/release/1shin-7/ricochet?style=for-the-badge&amp;logo=github&amp;color=6250A4" alt="最新版本"></a>
  <a href="apps/android/README.md"><img src="https://img.shields.io/badge/Android-8%2B-284C39?style=for-the-badge&amp;logo=android" alt="Android 8+"></a>
  <a href="apps/nsh/README.md"><img src="https://img.shields.io/badge/Windows-x64-225F99?style=for-the-badge" alt="Windows x64"></a>
  <a href="apps/nsh/README.md"><img src="https://img.shields.io/badge/macOS-14%2B-383942?style=for-the-badge&amp;logo=apple" alt="macOS 14+"></a>
</p>

> **Why Ricochet?**<br>
> 某 SLG 游戏的限时活动里，一发子弹可以连续跳弹。Ricochet 帮你看清下一次反射会落在哪里，也能在平台移动时提示何时松手。
>
> **How it works**<br>
> 从屏幕画面识别枪口、虚线、墙面、平台与目标，按镜面反射追踪到首次命中或反射上限，再将轨迹叠加到画面。分析在本地完成，瞄准和开火由你控制。

## Features

| 弹道与建议 | 实时辅助 | 实验室与回放 |
| --- | --- | --- |
| 360° 瞄准追踪 | 透传悬浮层 | 九个自绘关卡 |
| 斜面与多次反射 | 自适应前景色 | 角度微调与模拟试射 |
| 反射点与落点 | 活动区自适应 | 时间回退与重新试射 |
| 存活目标识别 | 转场识别 | 落点偏差对照 |
| 容错优先与就近优先 | 场景重分析 | 截图与视频导入 |
| 反射上限与跳弹偏好 | 实时预览 | 逐帧与事件定位 |
| 移动平台与薄墙追踪 | 松手轨迹快照 | 原始轨迹重放 |
| 平台锚点与松手区间 | 射击时隐藏预测线 | 视频重分析 |
| 稳定选线 | 多窗口独立会话（桌面） | 倍速与静音（桌面） |
| 运动补偿 | 录屏与日志同步转储（Android） | 分析帧导出（桌面） |
| 首次命中判定 | 转储历史管理（Android） | ZIP 导入与导出 |

## Quickstart

从 [Releases](https://github.com/1shin-7/ricochet/releases/latest) 下载对应平台的文件。也可以直接进入「实验室」，选择「X 形浮台」，按住建议线上的一点，等平台标记变绿后松手。

[Windows 与 macOS](apps/nsh/README.md)　运行 EXE，或从 DMG 将应用拖入「应用程序」。打开活动后点「捕获窗口」。macOS 需要屏幕录制权限，通用包使用本地签名，未经公证。视频逐帧定位需要 `ffprobe`，同步分析还需要 `ffmpeg`。

[Android](apps/android/README.md)　安装 APK 后授权悬浮窗，在助手页启动捕获并确认屏幕共享。录屏转储默认关闭，导出前请检查画面中的私人信息。发布页没有 APK 时可按下方步骤构建。

## Development

根目录是 Rust 2024 工作区。安装 Rust stable 和相应平台的工具链后，在仓库根目录构建。共享模块见 [SDK](crates/sdk/README.md)，平台边界见 [工程结构](docs/rebuild.md)。

### Windows

安装 Visual Studio C++ 构建工具和 Windows SDK。

```powershell
cargo build --locked --release -p ricochet
.\target\release\ricochet.exe
```

### macOS

在 macOS 14 或更新版本上安装 Xcode 命令行工具。通用 DMG 输出到 `dist/`。

```sh
rustup target add x86_64-apple-darwin aarch64-apple-darwin
bash tools/build-macos.sh
```

### Android

在 Android Studio 打开 `apps/android`，安装 JDK 21、SDK 37、NDK 29.0.13113456 和 PowerShell 7。设置 `ANDROID_HOME` 后执行以下命令。Windows 使用 `apps\android\gradlew.bat`。

```sh
rustup target add aarch64-linux-android armv7-linux-androideabi i686-linux-android x86_64-linux-android
./apps/android/gradlew -p apps/android :app:assembleDebug
```

### 构建与发布

[Dev](.github/workflows/dev.yml) 在拉取请求、主分支和 `dev` 分支推送时构建 Windows EXE、macOS 通用 DMG 和 Android 调试版 APK，也可以手动运行。桌面界面、EXE 和应用包的图标均在构建时从 [Android 启动图标](apps/android/app/src/main/res/mipmap-anydpi/ic_launcher.xml) 生成。

发布前同步更新 `Cargo.toml` 的工作区版本和 Android 的 `versionName`，递增 `versionCode`。推送对应的 `vX.Y.Z` 标签后，[Release](.github/workflows/release.yml) 校验版本并复用三端构建，按 [git-cliff 规则](cliff.toml) 从上个正式标签生成变更说明。提交标题使用 Conventional Commits，例如 `fix(replay): 修正逐帧定位`。

Android 发布签名使用仓库的 Actions secrets。将签名文件的 Base64 内容存入 `ANDROID_KEYSTORE_BASE64`，另设 `ANDROID_KEY_ALIAS`、`ANDROID_STORE_PASSWORD` 和 `ANDROID_KEY_PASSWORD`。四项均未配置时仅发布桌面附件，配置不全时停止发布。签名文件和密码请勿提交到仓库。

## Credits

[Rust](https://www.rust-lang.org/) · [NSH](https://github.com/longbridge/nsh) · [Jetpack Compose](https://developer.android.com/compose) · [FFmpeg](https://ffmpeg.org/) · [git-cliff](https://git-cliff.org/) · [Socialify](https://socialify.git.ci/) · [Shields.io](https://shields.io/)
