use crate::{
    layers::{LayerId::*, LayerObservation},
    recognition::{Color, Scan},
};
use layout::Rect;
use runtime::scene::Evidence;

pub(crate) fn read(s: &mut Scan<'_, '_>, client: Rect, out: &mut LayerObservation) -> bool {
    let button = client.relative(Rect::new(0.46, 0.92, 0.08, 0.05));
    let roster = s.density(client, [0.02, 0.71, 0.96, 0.16], Color::Paper) > 0.4;
    let formation = roster
        && s.score(button, Color::Blue, 16) > 0.35
        && s.density(client, [0.09, 0.925, 0.24, 0.06], Color::Dark) > 0.8;
    let evidence = if formation {
        Evidence::seen(1.)
    } else {
        Evidence::Missing
    };
    out.set(Formation, client, evidence);
    out.set(
        Roster,
        client.relative(Rect::new(0., 0.7, 1., 0.195)),
        evidence,
    );
    let field = client.relative(Rect::new(0., 0., 1., 0.687));
    let axis = field.relative(Rect::new(0.498, 0.38, 0.004, 0.25));
    let occupied = formation && s.score(axis, Color::Axis, 24) > 0.08;
    out.set(
        Battlefield,
        field,
        if occupied {
            Evidence::seen(1.)
        } else {
            Evidence::Missing
        },
    );
    if formation {
        out.controls.battle = s.button(button, Color::Blue, 0.35);
    }
    formation
}

use crate::{
    automation::{Facts, Goal},
    layers::LayerId,
};
use sdk::prelude::*;

#[derive(Scene)]
#[scene(id = "lastwar.formation")]
pub struct FormationScene;
fn roster_visible(facts: &Facts) -> bool {
    facts.roster
}
#[when(roster_visible,page=LayerId::Formation)]
fn read_roster(facts: Observed<'_, Facts>, mut state: Write<'_, FormationState>) {
    state.ready = facts.battle.is_some();
    state.frames += 1;
}
#[derive(Default)]
pub struct FormationState {
    pub ready: bool,
    pub frames: u64,
}
#[derive(GameModule, Default)]
#[module(id="formation",page=LayerId,observation=Facts,goal=Goal,handlers(read_roster))]
pub struct FormationModule {
    pub state: FormationState,
    pub config: (),
    pub assets: (),
}
