//! Prediction requests expressed in the source coordinate system (screen pixels).
use super::{Transform, physics::Field, targeting::speed};
use geometry::{Body, Edge, Ray, Scene, Target, Trace, V};

pub struct Request<'a> {
    pub scene: &'a Scene,
    pub player: Option<Body>,
    pub other: Option<Body>,
    pub targets: &'a [Target],
    pub ray: Ray,
    pub limit: usize,
}

impl Request<'_> {
    pub fn legacy(&self) -> Trace {
        let mut scene = self.scene.clone();
        if let Some(body) = self.player {
            scene.edges.extend(body.edges())
        }
        let ray = self
            .player
            .map_or(self.ray, |body| super::physics::launch(body, self.ray, 1.));
        Field::new(&scene, None, None, &[], 1.).solve(ray, self.limit)
    }
    pub fn replay(&self, transform: Option<Transform>, timed: bool) -> Trace {
        if !timed {
            return self.legacy();
        }
        let Some(t) = transform else {
            return Field::new(
                self.scene,
                self.player,
                self.other,
                self.targets,
                speed(self.scene.size.0),
            )
            .solve(self.ray, self.limit);
        };
        // Preserve the same playable bounds, corner tolerances, movement
        // thresholds and range as the original logical simulation.
        let k = 1. / t.pitch;
        let body = |b: Body| Body {
            center: t.logical(b.center),
            size: b.size * k,
            velocity: b.velocity * k,
            low: (b.low - t.left) * k,
            high: (b.high - t.left) * k,
        };
        let scene = Scene {
            size: V(20., 42.),
            edges: self
                .scene
                .edges
                .iter()
                .map(|e| Edge::new(t.logical(e.a), t.logical(e.a + e.d)))
                .collect(),
        };
        let targets: Vec<_> = self
            .targets
            .iter()
            .map(|p| Target {
                center: t.logical(p.center),
                radius: p.radius * k,
                velocity: p.velocity * k,
            })
            .collect();
        let mut trace = super::targeting::scene_field(
            &scene,
            self.player.map(body),
            self.other.map(body),
            &targets,
        )
        .solve(
            Ray {
                origin: t.logical(self.ray.origin),
                direction: self.ray.direction,
            },
            self.limit,
        );
        for p in &mut trace.points {
            *p = t.screen(*p)
        }
        trace
    }
}
