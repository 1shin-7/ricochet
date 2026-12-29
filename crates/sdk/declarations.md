处理器直接调用和装配时使用同一个函数。以下声明应在编译时被拒绝。

排他写入与同一状态的读取不能重叠。

```compile_fail
use sdk::prelude::*;
#[when(|_|true)]
fn alias(_:Read<'_,u32>,_:Write<'_,u32>){}
```

帧借用只在同步调用期间有效。

```compile_fail
use sdk::prelude::*;
#[on(Signal::Tick)]
async fn keep(_:Frame<'_>){}
```

未知依赖无法装配。

```compile_fail
use sdk::prelude::*;
#[on(Signal::Tick)]
fn read(_:String){}
```

同一个处理器只能在模块内注册一次。

```compile_fail
use sdk::prelude::*;
#[on(Signal::Tick)]
fn run(){}
#[derive(GameModule)]
#[module(id="demo",handlers(run,run))]
struct Demo {state:(),assets:(),config:()}
```

业务意图必须返回对应目标的 Decision。

```compile_fail,E0308
use sdk::prelude::*;
#[intent(())]
fn plan()->bool {true}
#[derive(GameModule)]
#[module(id="demo",handlers(plan))]
struct Demo {state:(),assets:(),config:()}
```

模块不能使用其他模块的私有状态类型。

```compile_fail,E0308
use sdk::prelude::*;
#[when(|_|true)]
fn read(_:Read<'_,bool>){}
#[derive(GameModule)]
#[module(id="demo",handlers(read))]
struct Demo {state:u32,assets:(),config:()}
```

资源必须存在并且路径相对所属 crate。

```compile_fail
use sdk::prelude::*;
#[derive(AssetBundle)]
#[assets(namespace="demo")]
struct Colors{#[asset("unknown/absent.bin")] color:Asset}
```

同一项优先级只能声明一次。

```compile_fail
use sdk::prelude::*;
#[on(Signal::Tick, priority=1, priority=2)]
fn tick(){}
```

未绑定场景的处理器不能指定场景优先级。

```compile_fail
use sdk::prelude::*;
#[on(Signal::Tick, page_priority=10)]
fn tick(){}
```

装配要求的模块不能指向自己。

```compile_fail
use sdk::prelude::*;
#[derive(GameModule)]
#[module(id="main",requires(Main))]
struct Main {state:(),assets:(),config:()}
```

业务意图的输出类型约束确认观察后的结果。

```compile_fail,E0053
use sdk::prelude::*;
#[derive(Intent)]
#[output(u32)]
struct ReadCount;
impl TypedIntent<(),()> for ReadCount {
    fn goal(&self){}
    fn output(self,_:&())->Result<bool,Failure>{Ok(true)}
}
```

一个意图只能声明一个输出类型。

```compile_fail
use sdk::prelude::*;
#[derive(Intent)]
#[output(u32)]
#[output(bool)]
struct ReadCount;
```
