//! The marker tuple is both the access declaration and the callback signature.
//! A handler cannot ask for further borrows once a callback starts.
use super::{Dependency, GameModule, Input};

#[doc(hidden)]
pub struct Context<'a, M: GameModule> {
    pub(super) state: Option<&'a mut M::State>,
    pub(super) shared: Option<&'a M::State>,
    pub(super) assets: &'a M::Assets,
    pub(super) config: &'a M::Config,
    pub(super) input: &'a Input<'a, M::Page, M::Observation>,
}

mod private {
    pub trait Sealed {}
}
#[doc(hidden)]
pub trait Item<M: GameModule>: private::Sealed {
    const ACCESS: Dependency;
    type Value<'a>;
    fn get<'a>(cx: &mut Context<'a, M>) -> Self::Value<'a>;
}
macro_rules! item {
    ($name:ident,$output:ty,|$ctx:ident|$bind:expr) => {
        pub struct $name;
        impl private::Sealed for $name {}
        impl<M: GameModule> Item<M> for $name {
            const ACCESS: Dependency = Dependency::$name;
            type Value<'a> = $output;
            fn get<'a>($ctx: &mut Context<'a, M>) -> Self::Value<'a> {
                $bind
            }
        }
    };
}

item!(Read, super::Read<'a, M::State>, |cx| {
    let state = cx
        .shared
        .get_or_insert_with(|| cx.state.take().expect("validated state access"));
    super::Read(*state)
});
item!(Write, super::Write<'a, M::State>, |cx| super::Write(
    cx.state.take().expect("validated state access")
));
item!(Config, super::Config<'a, M::Config>, |cx| super::Config(
    cx.config
));
item!(Assets, super::Assets<'a, M::Assets>, |cx| super::Assets(
    cx.assets
));
item!(Observed, super::Observed<'a, M::Observation>, |cx| {
    super::Observed(cx.input.observation)
});
item!(Stamp, crate::Stamp, |cx| cx.input.stamp);
item!(Clock, super::Clock, |cx| super::Clock {
    now_us: cx.input.stamp.us
});
item!(Capabilities, action::Capabilities, |cx| cx
    .input
    .capabilities);
item!(Frame, crate::Frame<'a>, |cx| cx
    .input
    .frame
    .expect("frame checked before dispatch"));
item!(OptionalFrame, Option<crate::Frame<'a>>, |cx| cx.input.frame);

pub trait Bindings<M: GameModule>: private::Sealed {
    const ACCESS: &'static [Dependency];
    type Values<'a>;
    #[doc(hidden)]
    fn bind<'a>(cx: &mut Context<'a, M>) -> Self::Values<'a>;
}
impl private::Sealed for () {}
impl<M: GameModule> Bindings<M> for () {
    const ACCESS: &'static [Dependency] = &[];
    type Values<'a> = ();
    fn bind<'a>(_: &mut Context<'a, M>) {}
}

macro_rules! bindings{
    () => {};
    ($head:ident $(,$tail:ident)*)=>{
        impl<$head:private::Sealed,$($tail:private::Sealed,)*> private::Sealed for ($head,$($tail,)*){}
        impl<M:GameModule,$head:Item<M>,$($tail:Item<M>,)*> Bindings<M> for ($head,$($tail,)*){
            const ACCESS:&'static[Dependency]=&[$head::ACCESS,$($tail::ACCESS,)*];
            type Values<'a>=($head::Value<'a>,$($tail::Value<'a>,)*);
            fn bind<'a>(cx:&mut Context<'a,M>)->Self::Values<'a>{
                ($head::get(cx),$($tail::get(cx),)*)
            }
        }
        bindings!($($tail),*);
    };
}
bindings!(A, B, C, D, E, F, G, H, I, J, K, L);
