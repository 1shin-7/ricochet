//! The desktop host selects its language before starting capture or media workers.
//! English (US) is the default, including callers without a platform locale.
use std::fmt::{Debug, Display};
use std::sync::atomic::{AtomicBool, Ordering};

static CHINESE: AtomicBool = AtomicBool::new(false);

pub fn set_locale(tag: &str) {
    let language = tag.split(['-', '_']).next().unwrap_or_default();
    CHINESE.store(language.eq_ignore_ascii_case("zh"), Ordering::Relaxed);
}

fn chinese() -> bool {
    CHINESE.load(Ordering::Relaxed)
}

macro_rules! messages {
    ($($key:ident: $en:literal, $zh:literal;)*) => {
        $(pub fn $key() -> &'static str {
            if chinese() { $zh } else { $en }
        })*
    };
}

macro_rules! formatted {
    ($($key:ident($($arg:ident: $bound:ident),+): $en:literal, $zh:literal;)*) => {
        $(pub fn $key($($arg: impl $bound),+) -> String {
            if chinese() { format!($zh, $($arg),+) } else { format!($en, $($arg),+) }
        })*
    };
}

messages! {
    paused: "Paused", "已暂停";
    frame_expired: "Frame expired", "画面已过期";
    session_busy_try_again: "Session busy. Try again.", "会话正忙，请重试";
    open_trajectory_first: "Open a frame with a trajectory first", "请先打开包含轨迹的画面";
    window_scan_unavailable: "Window scan unavailable", "窗口扫描不可用";
    unknown_level: "Unknown level", "未知关卡";
    offline_capture_unavailable: "Window capture unavailable offline", "离线模式无法采集窗口";
    window_already_added: "Window already added", "此窗口已在辅助列表中";
    window_capture_unavailable: "Window capture unavailable", "窗口采集不可用";
    unsupported_source_on_this_platform: "Unsupported source on this platform", "当前平台不支持此来源";
    fire: "Fire", "开火";
    first_frame: "First frame", "起始帧";
    last_frame: "Last frame", "末帧";
    scene_changed: "Scene changed", "场景变化";
    targets_changed: "Targets changed", "目标变化";
    release_now: "Release now", "可松手";
    first_target_changed: "First target changed", "首个目标变化";
    first_impact_changed: "First impact changed", "首撞变化";
    no_exportable_prediction: "No prediction to export", "此帧没有可导出的预测";
    window_closed: "Window closed", "窗口已关闭";
    end_of_video: "End of video", "已到达录屏末尾";
    frame_changed_export_again: "Frame changed. Export again.", "分析帧已改变，请重新导出";
    analysis_frame_exported: "Analysis frame exported", "已导出分析帧";
    no_game_window_found: "No game window found", "未找到游戏窗口";
    restore_the_game_window_first: "Restore the game window first", "请先还原游戏窗口";
    high_noon: "High Noon", "午时已到";
    world_map_search: "World map · Search", "大世界 · 搜索";
    special_event: "Special event", "特殊事件";
    formation: "Formation", "战斗编队";
    unconfirmed_scene: "Unconfirmed scene", "场景未确认";
    no_markers: "No markers", "当前无标记";
    unknown_scene: "Unknown scene", "未匹配场景";
    replaced_by_a_newer_frame: "Replaced by a newer frame", "已被新帧替换";
    waiting_for_a_frame: "Waiting for a frame", "等待画面";
    no_trajectory: "No trajectory", "无轨迹";
    waiting_for_focus: "Waiting for focus", "等待前台";
    no_frame_available: "No frame available", "找不到当前画面";
    window_closed_or_capture_stopped: "Window closed or capture stopped", "窗口已关闭或采集已停止";
    navigation: "Navigation", "主导航";
    capture: "Capture", "捕获";
    lab: "Lab", "实验室";
    replay: "Replay", "回放";
    settings: "Settings", "设置";
    dismiss: "Dismiss", "关闭提示";
    bounce_limit: "Bounce limit", "最大反射次数";
    use_suggested_aim: "Use suggested aim", "采用建议方向";
    test_shot: "Test shot", "试射";
    all_targets_hit: "All targets hit", "全部命中";
    in_flight: "In flight", "飞行中";
    aim_direction: "Aim angle", "瞄准方向";
    reset_level: "Reset level", "重置关卡";
    no_video_frames: "No readable frames in this recording", "录屏中没有可读取的帧";
    open_media_or_archive: "Open media or archive", "打开画面或转储";
    images_videos_and_archives: "Images, videos and archives", "图片、录屏与转储";
    export_analysis_frame: "Export analysis frame", "导出分析帧";
    analysis_archive: "Analysis archive", "分析转储";
    target_selection: "Target selection", "选敌偏好";
    widest_margin: "Widest margin", "容错大";
    nearest: "Nearest", "就近";
    bounce_preference: "Bounce preference", "跳弹优先级";
    fewer: "Fewer", "减少";
    more: "More", "增多";
    maximum: "Maximum", "尽量满反射";
    predicted_path: "Predicted path", "预测轨迹";
    show_path_at_release: "Show path at release", "显示松手时轨迹";
    hide_prediction_during_flight: "Hide prediction during flight", "射击时隐藏预测射线";
    aim_guidance: "Aim guidance", "建议方向";
    platform_release_zone: "Platform release zone", "移动平台松手区间";
    target_markers: "Target markers", "敌人标记";
    wall_outlines: "Wall outlines", "墙体轮廓";
    color_mode: "Color mode", "颜色模式";
    system: "System", "跟随系统";
    light: "Light", "浅色";
    dark: "Dark", "深色";
    aim: "Aim", "瞄准策略";
    markers: "Markers", "画面标记";
    appearance: "Appearance", "外观";
    settings_categories: "Settings categories", "设置分类";
    session_settings: "Session settings", "会话设置";
    live_capture: "Live capture", "实时捕获";
    show_live_preview: "Show live preview", "显示实时预览";
    back_to_settings: "Back to settings", "返回设置";
    app_data_folder_unavailable: "App data folder unavailable", "无法定位应用数据目录";
    invalid_window: "Invalid window", "窗口已失效";
    window_minimized: "Window minimized", "窗口已最小化";
    process_ended_scan_again: "Process ended. Scan again.", "所选进程已退出，请重新扫描";
    window_changed_scan_again: "Window changed. Scan again.", "所选窗口已关闭或重建，请重新扫描";
    compact_window: "Compact window", "紧凑窗口";
    expand_window: "Expand window", "展开窗口";
    available_windows: "Available windows", "可捕获窗口";
    added: "Added", "已加入";
    choose_capture_window: "Choose capture window", "选择捕获窗口";
    choose_window: "Choose window", "选择窗口";
    rescan: "Rescan", "重新扫描";
    cancel: "Cancel", "取消";
    view_session: "View session", "查看会话";
    start_capture: "Start capture", "开始捕获";
    scanning: "Scanning", "扫描中";
    connecting: "Connecting", "连接中";
    capture_window: "Capture window", "捕获窗口";
    checking_processes: "Checking processes", "正在检查进程";
    cannot_list_processes: "Cannot list processes", "无法读取进程列表";
    capturing: "Capturing", "捕获中";
    switch_session: "Switch session", "切换会话";
    pause_capture: "Pause capture", "暂停捕获";
    resume_capture: "Resume capture", "继续捕获";
    stop_capture: "Stop capture", "停止捕获";
    export_current_frame: "Export current frame", "导出当前分析帧";
    live_preview: "Live preview", "实时预览";
    detection: "Detection", "识别结果";
    session_stopped: "Session stopped", "会话已停止";
    visible: "Visible", "显示中";
    cannot_create_overlay: "Cannot create overlay", "无法创建悬浮窗";
    waiting_for_display: "Waiting for display", "等待显示器";
    display_size_unavailable: "Display size unavailable", "显示器尺寸不可用";
    trajectory: "Trajectory", "轨迹";
    waiting_for_platform: "Waiting for platform", "等待平台";
    scene: "Scene", "场景";
    frame_size: "Frame size", "画面尺寸";
    analysis_time: "Analysis time", "分析耗时";
    walls_targets: "Walls / Targets", "墙面 / 目标";
    aim_angle: "Aim angle", "瞄准角度";
    bounces: "Bounces", "反射次数";
    ammo_left: "Ammo left", "剩余子弹";
    nearby_events: "Nearby events", "附近事件";
    replay_frame: "Replay frame", "回放帧";
    playback_controls: "Playback controls", "播放控制";
    go_to_start: "Go to start", "回到起点";
    previous_frame: "Previous frame", "上一帧";
    pause: "Pause", "暂停";
    play: "Play", "播放";
    next_frame: "Next frame", "下一帧";
    lab_level: "Lab level", "实验室关卡";
    open_file: "Open file", "打开文件";
    view_frame: "View frame", "查看画面";
    analysis_and_layers: "Analysis and layers", "查看分析与图层";
    close_file: "Close file", "关闭文件";
    screen_permission_required: "Allow Screen Recording in System Settings > Privacy & Security, then reopen Ricochet.", "请在系统设置的隐私与安全性中允许屏幕录制，然后重新打开客户端";
    window_scan_failed: "Cannot list shareable windows. Scan again.", "无法读取可共享窗口，请重新扫描";
    rescan_window: "Window unavailable. Scan again.", "所选窗口已失效，请重新扫描";
    check_capture_permission: "Cannot capture this window. Check Screen Recording permission or scan again.", "无法捕获所选窗口，请检查屏幕录制权限或重新扫描";
    window_hidden_or_closed: "Window hidden or closed", "窗口不可见或已关闭";
    position: "Position", "播放位置";
    video_controls: "Video controls", "视频播放控制";
    buffering: "Buffering", "缓冲中";
    no_frame_index: "No frame index", "无帧索引";
    unmute: "Unmute", "取消静音";
    mute: "Mute", "静音";
    video: "Video", "视频";
    speed: "Speed", "播放速度";
    sync_analysis: "Sync analysis", "同步分析画面";
    frame_step_hint: "Install ffprobe for frame stepping", "安装 FFprobe 后可逐帧定位";
    playback_options_and_layers: "Playback options and layers", "查看播放选项与图层";
    close_video: "Close video", "关闭视频";
    gpu_readback_timed_out: "GPU readback timed out", "GPU 读回超时";
    readback_queue_closed: "Readback queue closed", "读回队列已关闭";
    capture_thread_changed: "Capture thread changed", "捕获线程已改变";
    could_not_create_capture_texture: "Could not create capture texture", "无法创建捕获纹理";
    unsupported_texture_format: "Unsupported texture format", "不支持的捕获纹理格式";
    capture_texture_released: "Capture texture released", "捕获纹理已释放";
    invalid_texture_stride: "Invalid texture stride", "捕获纹理行跨度无效";
    could_not_copy_frame: "Could not copy frame", "无法复制捕获画面";
    pixel_smile: "Pixel smile", "像素笑脸";
    twin_gates: "Twin gates", "双门";
    stacked_slopes: "Stacked slopes", "多层斜面";
    thin_wall: "Thin wall", "薄墙遮挡";
    shuttle_platform: "Shuttle platform", "水平往返浮台";
    twin_platforms: "Twin platforms", "双浮台转向";
    sliding_wall: "Sliding wall", "移动薄墙";
    diamond_platforms_219: "Diamond platforms · 219", "菱阵浮台 · 219";
    x_shaped_platform: "X-shaped platform", "X 形浮台";
}

formatted! {
    session_start_failed(e: Debug): "Could not start session: {:?}", "打开会话失败 {:?}";
    archive_create_failed(e: Display): "Could not create archive · {}", "新建转储失败 · {}";
    archive_write_failed(e: Display): "Could not save archive · {}", "写入转储失败 · {}";
    invalid_session_state(e: Debug): "Invalid session state: {:?}", "实例状态异常 {:?}";
    seek_failed(e: Display): "Seek failed · {}", "定位失败 · {}";
    could_not_read_archive(e: Display): "Could not read archive · {}", "转储读取失败 · {}";
    traces_mismatches(arg0: Display, arg1: Display): "Traces: {} · Mismatches: {}", "{} 条轨迹，{} 条不一致";
    recording_progress(arg0: Display, arg1: Display, arg2: Display): "Recording   {} / {}   ·   {:.3} s", "转储   {} / {}   ·   {:.3} s";
    capture_count(n: Display): "Capturing  {}", "捕获中  {}";
    targets_left(arg0: Display): "Targets left: {}", "剩余 {} 个目标";
    bounce_count(arg0: Display): "Bounces: {}", "{} 次反射";
    impact_error_px(e: Display): "Impact error: {:.1} px", "落点偏差 {:.1} px";
    settings_read_failed(e: Display): "Could not read settings · {}", "读取设置失败 · {}";
    settings_write_failed(e: Display): "Could not save settings · {}", "设置保存失败 · {}";
    video_analysis_unavailable(s: Display): "Video analysis unavailable · {}", "视频分析不可用 · {}";
    process_list_failed(e: Display): "Could not list processes · {}", "无法获取进程列表 · {}";
    window_list_failed(e: Display): "Could not list windows · {}", "无法枚举窗口 · {}";
    capture_read_failed(error: Display): "Could not read captured frame · {}", "读取捕获画面失败 · {}";
    no_process_window(arg0: Display): "PID {}  ·  No window", "PID {}  ·  窗口不可用";
    process_not_running(arg0: Display): "{} is not running", "{} 未运行";
    process_count(arg0: Display, arg1: Display): "{} · Processes: {}", "{} · {} 个进程";
    overlay_status(arg0: Display): "Overlay · {}", "叠加层 · {}";
    playback_failed(message: Display): "Could not play video · {}", "系统播放器无法打开此视频 · {}";
    frame(arg0: Display): "Frame {}", "第 {} 帧";
    frame_progress(arg0: Display, arg1: Display): "Frame {} / {}", "第 {} / {} 帧";
}

pub fn course(key: &str, fallback: &'static str) -> &'static str {
    match key {
        "smile" => pixel_smile(),
        "gates" => twin_gates(),
        "slopes" => stacked_slopes(),
        "shelf" => thin_wall(),
        "shuttle" => shuttle_platform(),
        "duo" => twin_platforms(),
        "wall" => sliding_wall(),
        "diamonds" => diamond_platforms_219(),
        "cross" => x_shaped_platform(),
        _ => fallback,
    }
}
