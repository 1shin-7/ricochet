<p align="center">
  <a href="README.md" lang="en">English</a> · <strong>简体中文</strong>
</p>

<p align="center">
  <a href="https://github.com/1shin-7/ricochet"><img width="760" src="https://socialify.git.ci/1shin-7/ricochet/image?description=1&amp;descriptionEditable=%E5%9F%BA%E4%BA%8E%E5%B1%8F%E5%B9%95%E7%94%BB%E9%9D%A2%E7%9A%84%E8%B7%A8%E5%B9%B3%E5%8F%B0%20Rust%20%E8%87%AA%E5%8A%A8%E5%8C%96%E6%A1%86%E6%9E%B6&amp;language=1&amp;name=1&amp;owner=1&amp;pattern=Signal&amp;theme=Auto" alt="Ricochet · 基于屏幕画面的跨平台 Rust 自动化框架"></a>
</p>

<p align="center">
  <a href="https://github.com/1shin-7/ricochet/releases/latest"><img src="https://img.shields.io/github/v/release/1shin-7/ricochet?style=for-the-badge&amp;logo=github&amp;color=6250A4" alt="最新版本"></a>
  <a href="apps/android/README.md"><img src="https://img.shields.io/badge/Android-8%2B-284C39?style=for-the-badge&amp;logo=android" alt="Android 8+"></a>
  <a href="apps/nsh/README.md"><img src="https://img.shields.io/badge/Windows-x64-225F99?style=for-the-badge" alt="Windows x64"></a>
  <a href="apps/nsh/README.md"><img src="https://img.shields.io/badge/macOS-14%2B-383942?style=for-the-badge&amp;logo=apple" alt="macOS 14+"></a>
</p>

> **为什么选择 Ricochet？**<br>
> 窗口会移动，弹窗可能遮住按钮，面板也可能过几帧才打开。借助 Ricochet，你可以在 Rust 中声明目标，再根据屏幕变化确认目标是否达成。
>
> **工作原理**<br>
> 每个实例独立跟踪屏幕区域和场景图层。例如，收到读取计数器的请求后，运行时会判断是否需要打开面板，在执行前复核目标位置，再从新画面中确认读数。

SDK 内置离线模拟器。实时客户端提供视觉提示，操作由用户完成。目前已为某款 SLG 游戏的一项活动实现轨迹预测。

## 功能

- 画面采集与布局
  - 进程发现与独立窗口采集
  - RGB、RGBA 与 BGRA 帧读取
  - 区域锚定、嵌套布局与网格定位
  - 坐标变换、DPI 适配与屏幕旋转
- 视觉识别
  - 区域裁剪、像素采样与颜色密度统计
  - 多点图色匹配
  - 文本与物体检测接口
  - 共享素材预处理与帧内结果缓存
- 场景跟踪
  - 图层存在性、可见性、交互状态与内容变化
  - 父子图层、遮挡与互斥场景
  - 置信度阈值、转场延迟与证据过期
- 运行时与 SDK
  - 并发会话与实例状态隔离
  - 会话生命周期管理与过期回调拦截
  - Rust 宏与手动模块注册
  - 模块依赖与状态访问检查
  - 事件、条件与页面处理器
  - 优先级调度、后备处理器与逐帧预算
  - 后台任务、有界队列与过期结果过滤
- 目标与反馈
  - 类型化请求与结果
  - 请求去重与结果分发
  - 前置目标规划与循环依赖检测
  - 目标复核与新帧反馈确认
  - 重试限制、截止时间、取消与断连处理
- 动作模拟
  - 输入能力选择
  - 点按、单击、滑动与按键原语
  - 提交票据与动作取消
  - 可插拔执行器与离线动作记录
- 几何计算与诊断
  - 射线求交、镜面反射与移动目标拦截
  - 时间戳事件流与实例独立回放时钟
  - 帧索引、轨迹重放与视频重分析
  - 日志分块校验、部分恢复与 ZIP 导出

## 快速开始

### 离线体验 SDK

安装 Rust 稳定版并克隆仓库，在根目录运行 [SDK 独立示例](crates/sdk/tests/consumer/src/lib.rs)。示例用模拟的面板状态演示两个读取请求如何共用一次操作，并在新画面到达后分别收到相同的读数。

```sh
cargo test --locked --manifest-path crates/sdk/tests/consumer/Cargo.toml --target-dir target/sdk-check
```

### 使用客户端

从 [发布页](https://github.com/1shin-7/ricochet/releases/latest) 下载对应平台的文件。无需启动游戏即可进入桌面客户端的实验室或打开本地录屏。

- [Windows](apps/nsh/README.md)　安装 Visual C++ x64 运行库后运行 EXE。
- [macOS](apps/nsh/README.md)　从 DMG 将应用拖入「应用程序」。捕获画面需要屏幕录制权限。通用包使用本地签名，未经公证。
- [Android](apps/android/README.md)　安装 APK 或[本地构建](#android)。授权悬浮窗，启动捕获时确认屏幕共享。

桌面视频逐帧定位需要 `ffprobe`，同步分析还需要 `ffmpeg`。请将它们加入 `PATH`。

## 开发

[Rust 工作区](Cargo.toml) 使用 2024 版。可以从 [SDK](crates/sdk/README.md)、[运行时](crates/runtime/src) 和 [平台适配器](crates/platform/src) 开始了解工程。以下命令均在仓库根目录执行。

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

发布前同步更新 `Cargo.toml` 的工作区版本和 Android 的 `versionName`，递增 `versionCode`。推送对应的 `vX.Y.Z` 标签后，[Release](.github/workflows/release.yml) 校验版本并复用三端构建，按 [git-cliff 规则](cliff.toml) 从上个正式标签生成变更说明。提交标题使用英文，遵循 [Conventional Commits](https://www.conventionalcommits.org/zh-hans/v1.0.0/) 规范。

Android 发布签名使用仓库的 Actions secrets。将签名文件的 Base64 内容存入 `ANDROID_KEYSTORE_BASE64`，另设 `ANDROID_KEY_ALIAS`、`ANDROID_STORE_PASSWORD` 和 `ANDROID_KEY_PASSWORD`。四项均未配置时仅发布桌面附件，配置不全时停止发布。签名文件和密码请勿提交到仓库。

## 致谢

[Rust](https://www.rust-lang.org/) · [NSH](https://github.com/longbridge/nsh) · [Jetpack Compose](https://developer.android.com/compose) · [FFmpeg](https://ffmpeg.org/) · [git-cliff](https://git-cliff.org/) · [Socialify](https://socialify.git.ci/) · [Shields.io](https://shields.io/)
