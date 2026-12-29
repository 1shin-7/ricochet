use crate::{
    layers::{LayerId::*, LayerObservation},
    recognition::{Color, Scan},
};
use layout::Rect;
use runtime::scene::Evidence;

pub(crate) fn event(
    s: &mut Scan<'_, '_>,
    client: Rect,
    overlay: Rect,
    out: &mut LayerObservation,
) -> bool {
    let modal = s.density(overlay, [0.04, 0., 0.91, 0.07], Color::Dark) > 0.55
        && s.density(overlay, [0.34, 0.925, 0.32, 0.05], Color::Blue) > 0.42;
    out.set(
        EventPanel,
        overlay,
        if modal {
            Evidence::seen(1.)
        } else {
            Evidence::Missing
        },
    );
    if modal {
        let back = Rect::new(
            overlay.x + 0.012 * overlay.w,
            overlay.y + overlay.h - 0.153 * overlay.w,
            0.133 * overlay.w,
            0.11 * overlay.w,
        );
        out.controls.back = s.button(back, Color::Blue, 0.32);
    }
    let strip = Rect::new(client.x, client.y, overlay.w, overlay.w);
    let visible = overlay.x - client.x > overlay.w * 0.65;
    let base = if modal && !visible {
        Evidence::Occluded
    } else if s.density(strip, [0.17, 0.02, 0.46, 0.11], Color::Resource) > 0.043
        && s.density(strip, [0.17, 0.02, 0.46, 0.11], Color::Ink) > 0.02
    {
        if modal {
            Evidence::seen(0.85).partial()
        } else {
            Evidence::seen(0.85)
        }
    } else {
        Evidence::Unknown
    };
    out.set(Base, client, base);
    modal
}
pub(crate) fn read(
    s: &mut Scan<'_, '_>,
    client: Rect,
    top: Rect,
    sheet: bool,
    modal: bool,
    out: &mut LayerObservation,
) {
    let lens = top.relative(Rect::new(0.844, 0.235, 0.063, 0.064));
    let toolbar = !modal
        && s.score(lens, Color::Blue, 16) > 0.27
        && s.density(top, [0.344, 0.245, 0.044, 0.048], Color::Blue) > 0.27;
    let banner = top.relative(Rect::new(0.02, 0.095, 0.96, 0.037));
    let notice =
        s.score(banner, Color::Ink, 32) > 0.025 && s.score(banner, Color::Text, 32) > 0.035;
    out.set(
        Announcement,
        banner,
        if notice {
            Evidence::seen(1.)
        } else {
            Evidence::Missing
        },
    );
    let tools = if toolbar {
        Evidence::seen(1.)
    } else {
        Evidence::Missing
    };
    out.set(
        Toolbar,
        top.relative(Rect::new(0.075, 0.03, 0.84, 0.28)),
        if notice { tools.partial() } else { tools },
    );
    out.set(
        World,
        client,
        if toolbar {
            Evidence::seen(if sheet { 1. } else { 0.8 })
        } else if modal {
            Evidence::Occluded
        } else {
            Evidence::Unknown
        },
    );
    if toolbar && !notice && !sheet {
        out.controls.open_search = s.button(lens, Color::Blue, 0.27);
    }
}

use crate::{
    automation::{Facts, Goal},
    layers::LayerId,
};
use sdk::prelude::*;

#[derive(Scene)]
#[scene(id = "lastwar.world")]
pub struct WorldScene;
#[derive(Scene)]
#[scene(id = "lastwar.event")]
pub struct EventScene;

#[intent(Goal::EnterWorld)]
fn enter_world(facts: Observed<'_, Facts>) -> Decision<Goal> {
    if facts.world || facts.search {
        Decision::Satisfied
    } else if facts.event {
        Decision::Require(Goal::ClosePanel)
    } else {
        Decision::Wait
    }
}

#[intent(Goal::ClosePanel)]
fn close_panel(facts: Observed<'_, Facts>) -> Decision<Goal> {
    if facts.event {
        facts.back.map_or(Decision::Wait, |target| {
            Decision::Plan(ActionPlan::activate(target))
        })
    } else if facts.world || facts.search {
        Decision::Satisfied
    } else {
        Decision::Wait
    }
}
#[derive(GameModule, Default)]
#[module(id="world",page=LayerId,observation=Facts,goal=Goal,handlers(enter_world,close_panel))]
pub struct World {
    pub state: (),
    pub config: (),
    pub assets: (),
}
