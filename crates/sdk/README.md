# Rust SDK 与实例调度

[独立示例](tests/consumer/src/lib.rs) 只依赖 `sdk`。它把一次读取计数的请求拆成打开面板和确认数值两步，使用离线 `Simulator` 记录动作。启用和关闭 `macros` 时共用相同的业务函数、观察序列与结果断言。

```powershell
cargo test --locked --offline -p sdk
cargo test --locked --offline -p sdk --no-default-features
cargo test --locked --offline --manifest-path crates/sdk/tests/consumer/Cargo.toml --target-dir target/sdk-check
cargo test --locked --offline --manifest-path crates/sdk/tests/consumer/Cargo.toml --target-dir target/sdk-check --no-default-features
```

## 声明处理器

模块实现 [GameModule](../runtime/src/behavior.rs)，每个实例独占一份状态。`parts` 拆出状态、只读资源和配置。`Handler::bind` 通过元组指定函数能借用的依赖。下列两种声明接收相同的输入。

```rust
#[on(Signal::Started)]
fn initialize(mut state: Write<'_, u32>, config: Config<'_, u32>) {
    *state = *config;
}
```

```rust
Handler::<Self>::bind::<(deps::Write, deps::Config)>(
    "initialize",
    Trigger::On(|event| event == Signal::Started),
    |(state, config)| {
        initialize(state, config);
        Effect::None
    },
)
```

[依赖绑定](../runtime/src/behavior/deps.rs) 支持 `Read`、`Write`、`Assets`、`Config`、`Observed`、`Stamp`、`Clock`、`Capabilities`、`Frame`、`OptionalFrame`。宏以 `Option<Frame<'_>>` 表示可选图像。没有图像时，要求 `Frame` 的处理器不会消耗执行次数，意图可以继续寻找可用的后备处理器。异步工作先复制所需的 [Crop](../vision/src/provider.rs)，帧借用不能离开调用。

同一处理器允许重复读取同一状态。写入排斥其他读写。宏将冲突定位到参数，手写版本在装配时返回含模块名和处理器名的 `ExclusiveState`。模块装配失败不会留下已绑定的部分处理器。可参考[手写测试](tests/handwritten.rs)、[两种写法的对照](tests/declarations.rs)和[非法声明](declarations.md)。

## 场景、顺序和预算

[游戏装配](../../games/) 将场景类型映射到具体页面键。手写代码先调用 `schedule.register_scene::<SearchScene>(LayerId::Search)?`，再按依赖顺序调用 `mount`。宏在 `#[game(..., scenes(SearchScene = LayerId::Search))]` 注册场景，按字段顺序装配模块。`scene::<SearchScene>()` 返回该实例注册的页面键。场景类型、名称和页面键必须唯一，页面处理器引用的键必须已注册。

搜索模块 声明 `requires(World)`，手写等价项为 `Requirement::of::<World>()`。依赖须按类型和标识同时匹配已装配模块。禁用依赖会同时暂停下游，恢复时保留下游各自的开关。每个实例有独立的开关、优先级和预算。

[Schedule](../runtime/src/behavior/schedule.rs) 先按调用方给定的事件顺序分发 `on`，再按每帧一次的规则运行 `when`。同类处理器依次比较模块、页面、处理器优先级，高值先执行。同级优先页面处理器，再按注册顺序执行。意图优先匹配可交互页面，返回 `Unsupported` 时继续寻找后备实现。`set_priority` 如导致同一页面及目标出现同级决策，会返回 `AmbiguousIntent` 并保留原顺序。

`set_budget(n)` 按源帧限制处理器调用次数。重复传入同一帧不补充预算。超限的信号和观察不积压，待解析的意图保留到下一帧。已有请求时驱动给决策预留一个调用名额，预算为零时只推进期限检查。`usage()` 分别统计本帧已调用、缺失图像和受限的次数。动作队列满时返回 `Busy`。[调度测试](tests/schedule.rs) 覆盖禁用依赖、重排、回退和过期输入。

## 请求和反馈

[Driver](../runtime/src/driver.rs) 接收业务观察、场景信号与映射，使用单调微秒时钟。每个实例通过一条 [Lane](../runtime/src/intent.rs) 合并相同目标，每帧最多提交一个步骤。动作提交前重新验证场景、布局、交互状态和目标期限。提交票据只表示执行器接受了动作，必须等到更新的观察才能确认。默认不重试，安全重试会从新观察重新定位目标。没有新图像时可调用 `expire` 推进超时。

`TypedIntent<G, O>` 通过 `goal` 选择目标，通过 `output` 从最终确认观察生成业务结果。例如 `request_typed(OpenSearch, deadline_us)` 返回 [Receipt<SearchContent>](../runtime/src/feedback.rs)。相同目标共享请求 ID 和动作，已接纳的每个订阅各自取得一次结果。驱动容量分别限制排队目标数和未交付订阅数。`try_result` 在等待时返回 `None`，交付成功或失败一次后也返回 `None`。超时、取消、断连和确认观察缺少业务数据分别反映在结果中。

离线模拟 记录观察顺序、配置、动作和类型化反馈。回放示例 读取标注图，用相同配置重新执行并比较结果。模拟执行器只保留动作记录和取消票据。

## 平台与高频分析

[Host](../runtime/src/host.rs) 按槽位和代次隔离实例，回调通过租约检查绑定是否仍然有效。[平台窗口接口](../platform/src/window.rs) 分开进程发现、指定窗口捕获和位置查询。桌面前端位于 [apps/nsh](../../apps/nsh/src/application.rs)，Android 桥接位于 [apps/android/native](../../apps/android/native/src/lib.rs)。

活动分析 直接调用 [geometry](../geometry/src/lib.rs) 和活动物理。实时射线不等待业务调度。每个[后台工作器](../runtime/src/jobs.rs) 保留一个待执行任务和一个结果，使用实例、版本和有效期筛除过期结果。

[素材仓库](../vision/src/assets.rs) 按摘要和转换参数共享准备好的资源。[坐标映射](../layout/src/mapping.rs) 区分捕获、客户区、逻辑区域、棋盘、表面和输入空间。[场景解析](../runtime/src/scene.rs) 独立维护各层存在、可见、交互和内容状态。窗口大小、DPI 或方向变化后重新绑定映射。旧映射不得继续提交动作。
