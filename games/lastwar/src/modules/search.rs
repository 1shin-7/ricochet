use crate::{
    asset::blue,
    layers::{LayerId, LayerObservation},
    recognition::{Color, Scan},
};
use layout::Rect;
use runtime::scene::Evidence;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum SearchTab {
    Hunt,
    Gather,
    Elite,
}

/// Only the slider position is measured. Level ranges can vary by tab and event.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SearchContent {
    pub tab: Option<SearchTab>,
    pub selected_card: Option<u8>,
    pub level_percent: Option<u8>,
}
impl SearchContent {
    fn read(s: &mut Scan<'_, '_>, sheet: Rect) -> Self {
        fn unique(mut predicate: impl FnMut(u8) -> bool) -> Option<u8> {
            let mut matches = (0..3).filter(|i| predicate(*i));
            let first = matches.next()?;
            matches.next().is_none().then_some(first)
        }
        let tab = unique(|i| {
            s.density(
                sheet,
                [0.047 + 0.308 * i as f64, 0.053, 0.28, 0.052],
                Color::Tab,
            ) > 0.6
        })
        .map(|i| [SearchTab::Hunt, SearchTab::Gather, SearchTab::Elite][i as usize]);
        let selected_card = unique(|i| {
            let x = 0.032 + 0.323 * i as f64;
            [x, x + 0.24]
                .into_iter()
                .any(|u| s.density(sheet, [u, 0.40, 0.045, 0.046], Color::Highlight) > 0.12)
                && s.density(sheet, [x + 0.24, 0.15, 0.045, 0.06], Color::Highlight) > 0.10
        });
        let handle = |i: u8| {
            let x = 0.25 + i as f64 * 0.005;
            [0.737, 0.748, 0.760].into_iter().all(|y| {
                let (u, v) = sheet.uv(x, y);
                blue(s.frame.sample(u, v))
            })
        };
        let mut range = (0..=100).filter(|i| handle(*i));
        let level_percent = range.next().and_then(|left| {
            let right = range.next_back()?;
            (right - left <= 9).then_some((right + left) / 2)
        });
        Self {
            tab,
            selected_card,
            level_percent,
        }
    }
    fn version(self) -> u64 {
        u32::from_le_bytes([
            self.tab.map_or(255, |v| v as u8),
            self.selected_card.unwrap_or(255),
            self.level_percent.map_or(255, |v| (v + 2) / 5),
            0,
        ]) as u64
    }
}

pub(crate) fn read(
    s: &mut Scan<'_, '_>,
    sheet: Rect,
    covered: bool,
    out: &mut LayerObservation,
) -> bool {
    let button = sheet.relative(Rect::new(0.36, 0.83, 0.28, 0.11));
    let found = !covered
        && s.score(button, Color::Blue, 16) > 0.43
        && s.density(sheet, [0.025, 0.05, 0.95, 0.08], Color::Paper) > 0.22
        && s.density(sheet, [0.26, 0.73, 0.48, 0.04], Color::Green) > 0.17;
    out.search = found.then(|| SearchContent::read(s, sheet));
    let evidence = if let Some(content) = out.search {
        out.controls.search = s.button(button, Color::Blue, 0.43);
        Evidence::seen(1.).content(content.version())
    } else if covered {
        Evidence::Occluded
    } else {
        Evidence::Missing
    };
    out.set(LayerId::Search, sheet, evidence);
    found
}

use crate::automation::{Facts, Goal, World};
use sdk::prelude::*;

#[derive(Scene)]
#[scene(id = "lastwar.search")]
pub struct SearchScene;

#[derive(Intent)]
#[output(SearchContent)]
pub struct OpenSearch;
impl TypedIntent<Goal, Facts> for OpenSearch {
    fn goal(&self) -> Goal {
        Goal::OpenSearch
    }
    fn output(self, facts: &Facts) -> Result<SearchContent, Failure> {
        facts
            .content
            .filter(|_| facts.search)
            .ok_or(Failure::MissingTarget)
    }
}

#[derive(Default)]
pub struct SearchState {
    pub visits: u64,
    pub last_content: Option<SearchContent>,
}
#[on(Signal::Enter(LayerId::Search))]
fn entered(mut state: Write<'_, SearchState>) {
    state.visits += 1;
    state.last_content = None;
}
#[when(has_content,page=LayerId::Search)]
fn read_panel(facts: Observed<'_, Facts>, mut state: Write<'_, SearchState>) {
    state.last_content = facts.content;
}
fn has_content(facts: &Facts) -> bool {
    facts.content.is_some()
}
#[intent(Goal::OpenSearch,page=LayerId::World)]
fn activate_search(facts: Observed<'_, Facts>) -> Decision<Goal> {
    if facts.search {
        return Decision::Satisfied;
    }
    facts
        .search_button
        .map_or(Decision::Wait, |t| Decision::Plan(ActionPlan::activate(t)))
}
#[intent(Goal::OpenSearch)]
fn open_search(facts: Observed<'_, Facts>) -> Decision<Goal> {
    if facts.search {
        Decision::Satisfied
    } else if !facts.world {
        Decision::Require(Goal::EnterWorld)
    } else {
        Decision::Wait
    }
}
#[derive(GameModule, Default)]
#[module(id="search",page=LayerId,observation=Facts,goal=Goal,requires(World),handlers(entered,read_panel,activate_search,open_search))]
pub struct Search {
    pub state: SearchState,
    pub assets: (),
    pub config: (),
}
