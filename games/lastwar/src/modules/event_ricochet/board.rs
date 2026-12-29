use super::{
    asset::{brick, sky},
    *,
};
use std::collections::{BTreeMap, BTreeSet};
const PROBES: [V; 4] = [V(0., -0.32), V(0.32, 0.), V(0., 0.32), V(-0.32, 0.)];
const COLS: usize = 20;
const ROWS: usize = 42;
const TILES: usize = COLS * ROWS;
const ROOF_ROWS: usize = 4;
const UNKNOWN: u8 = 0xff;

/// The top four rows of brick belong to the board. The desktop title
/// covers part of the playable space below them. Infer that strip only from
/// the visible top faces and continuous 45-degree edges, never from HUD colour.
fn under_title(row: &mut [u8; COLS], first: &[u8; COLS], second: &[u8; COLS]) {
    for (cell, mask) in row.iter_mut().zip(first) {
        *cell = if mask & 1 != 0 { 15 } else { 0 };
    }
    for x in 1..COLS - 1 {
        let mask = first[x];
        let (up, down) = match mask {
            9 | 6 => (x + 1, x - 1),
            3 | 12 => (x - 1, x + 1),
            _ => continue,
        };
        let backing = if mask & 1 != 0 { 15 } else { 0 };
        if second[down] == mask && first[down] == backing && first[up] == 15 - backing {
            row[up] = mask;
        }
    }
}

#[derive(Default)]
pub(super) struct GridEvidence {
    votes: Vec<(u8, u8)>,
    phase: usize,
    pub samples: usize,
}

/// Confirm topology changes with separate appearances of the same reliable
/// mask. Animated actors, dim overlays and a bright guide cast no votes.
impl GridEvidence {
    pub(super) fn read(
        &mut self,
        f: Frame,
        t: Transform,
        targets: &[Target],
        bodies: [Option<Body>; 2],
        top: f64,
        prior: Option<&Board>,
    ) -> Vec<u8> {
        let cache = prior.filter(|b| b.cells.len() == TILES);
        if cache.is_none() || self.votes.len() != TILES {
            self.votes.clear();
            self.votes.resize(TILES, (UNKNOWN, 0));
            self.phase = 0;
        }
        self.samples = 0;
        let mut out = cache.map_or_else(|| vec![0; TILES], |b| b.cells.clone());
        let visible = t.logical(V(t.left, top)).1.round().clamp(0., ROWS as f64) as usize;
        let solid = if top > 0. {
            visible.min(ROOF_ROWS)
        } else {
            visible
        };
        out[..solid * COLS].fill(15);
        let sample = |q: V| {
            let p = t.screen(q);
            f.sample(p.0, p.1)
        };
        for (i, cell) in out.iter_mut().enumerate().skip(visible * COLS) {
            let pending = &mut self.votes[i];
            if cache.is_some() && pending.1 == 0 && i % 4 != self.phase {
                continue;
            }
            let p = V((i % COLS) as f64 + 0.5, (i / COLS) as f64 + 0.5);
            if bodies
                .iter()
                .flatten()
                .any(|b| (p.0 - b.center.0).abs() <= 2.25 && (p.1 - b.center.1).abs() <= 0.88)
            {
                *cell = 0;
                continue;
            }
            let actor = targets
                .iter()
                .any(|e| (e.center.0 - p.0).abs() < 1.75 && (e.center.1 - p.1).abs() < 2.6)
                || bodies[0].is_some_and(|b| {
                    (b.center.0 - p.0).abs() < 1.95
                        && (p.1 - b.center.1).abs() < 5.65
                        && p.1 < b.center.1
                });
            if cache.is_some() {
                if actor {
                    continue;
                }
                let difference = PROBES.iter().enumerate().any(|(k, &offset)| {
                    let color = sample(p + offset);
                    if *cell & (1 << k) == 0 {
                        brick(color)
                    } else {
                        sky(color)
                    }
                });
                if !difference {
                    *pending = (UNKNOWN, 0);
                    continue;
                }
            }
            self.samples += 1;
            let mut sectors = [0; 4];
            let mut background = 0;
            let mut occlusion = 0;
            for y in 0..12 {
                for x in 0..12 {
                    let a = x * 2 - 11i32;
                    let b = y * 2 - 11i32;
                    if a.abs() == b.abs() {
                        continue;
                    }
                    let q = p + V(a as f64, b as f64) * (1. / 24.);
                    let color = sample(q);
                    if brick(color) {
                        let k = if a.abs() > b.abs() {
                            if a > 0 { 1 } else { 3 }
                        } else if b > 0 {
                            2
                        } else {
                            0
                        };
                        sectors[k] += 1
                    } else if sky(color) {
                        background += 1
                    } else if color[0] > 170
                        && color[1] > 105
                        && color[0].saturating_sub(color[2]) > 65
                    {
                        occlusion += 1;
                    }
                }
            }
            let total: i32 = sectors.iter().sum();
            let covered = total + background;
            // A pale backdrop can miss the sky palette entirely. Two adjacent
            // solid sectors with two clear opposites still resolve a bevel.
            let bevel = sectors
                .iter()
                .enumerate()
                .fold(0, |mask, (k, &n)| mask | if n >= 15 { 1 << k } else { 0 });
            let diagonal = !actor && matches!(bevel, 3 | 6 | 9 | 12);
            let clear_bevel =
                diagonal && occlusion <= 7 && sectors.iter().all(|&n| n <= 4 || n >= 24);
            let observed = if total > 81
                || (i < ROOF_ROWS * COLS && background < 18 && covered < 83)
                || (!actor && background < 5 && total > 39 && !clear_bevel)
            {
                15
            } else if total > 32 && diagonal {
                bevel
            } else {
                0
            };
            if cache.is_none() {
                *cell = observed
            } else if observed == *cell || covered < 85 || occlusion > 7 {
                *pending = (UNKNOWN, 0);
            } else {
                if pending.0 != observed {
                    *pending = (observed, 0);
                }
                pending.1 += 1;
                if pending.1 >= 3 {
                    *cell = observed;
                    *pending = (UNKNOWN, 0);
                }
            }
        }
        let rows = out.as_chunks_mut::<COLS>().0;
        for y in (solid..visible).rev() {
            if let [hidden, first, second, ..] = &mut rows[y..] {
                under_title(hidden, first, second);
            }
        }
        self.phase = (self.phase + 1) % 4;
        out
    }
}

pub fn geometry(cells: &[u8]) -> Scene {
    type P = (i32, i32);
    let mut segments = BTreeSet::new();
    let mut add = |a: P, b: P| {
        if !segments.remove(&(b, a)) {
            segments.insert((a, b));
        }
    };
    for (i, &mask) in cells.iter().enumerate() {
        let x = (i % 20) as i32 * 2;
        let y = (i / 20) as i32 * 2;
        let c = (x + 1, y + 1);
        let corners = [(x, y), (x + 2, y), (x + 2, y + 2), (x, y + 2)];
        for k in 0..4 {
            if mask & (1 << k) == 0 {
                let a = corners[k];
                let b = corners[(k + 1) % 4];
                add(b, a);
                add(a, c);
                add(c, b);
            }
        }
    }
    let mut forward = BTreeMap::<P, Vec<P>>::new();
    let mut backward = BTreeMap::<P, Vec<P>>::new();
    for &(a, b) in &segments {
        forward.entry(a).or_default().push(b);
        backward.entry(b).or_default().push(a)
    }
    let direction = |a: P, b: P| ((b.0 - a.0).signum(), (b.1 - a.1).signum());
    let pos = |a: P| V(a.0 as f64 * 0.5, a.1 as f64 * 0.5);
    let mut edges = vec![];
    let mut seen = BTreeSet::new();
    for &(a, b) in &segments {
        let dir = direction(a, b);
        if backward[&a].len() == 1 && forward[&a].len() == 1 && direction(backward[&a][0], a) == dir
        {
            continue;
        }
        let mut end = b;
        seen.insert((a, b));
        while forward[&end].len() == 1 && backward[&end].len() == 1 {
            let next = forward[&end][0];
            if direction(end, next) != dir || !seen.insert((end, next)) {
                break;
            }
            end = next
        }
        edges.push(Edge::new(pos(a), pos(end)))
    }
    Scene {
        size: V(20., cells.len() as f64 / 20.),
        edges,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event_ricochet::physics::Field;

    #[test]
    fn single_bevel_does_not_turn_a_rectangular_step_into_a_longer_ramp() {
        let mut rows = [[15; COLS], [0; COLS], [0; COLS], [0; COLS]];
        let [hidden, first, second, ..] = &mut rows;
        first[0..2].fill(15);
        first[2] = 9;
        second[0..2].fill(15);
        first[8..11].fill(15);
        under_title(hidden, first, second);
        let scene = geometry(rows.as_flattened());
        let field = Field::new(&scene, None, None, &[], 1.);
        let up = |x| {
            field
                .solve(
                    Ray {
                        origin: V(x, 3.5),
                        direction: V(0., -1.),
                    },
                    0,
                )
                .points[1]
                .1
        };
        // Extrapolating a single bevel would put a false hit at (3.5, 0.5).
        assert!(up(3.5).abs() < 1e-8);
        assert!((up(2.5) - 1.5).abs() < 1e-8);
        assert!((up(9.5) - 2.).abs() < 1e-8);
    }
}
