//! Supersedable advice jobs. Only a compact model crosses the worker boundary.
//! Live rays always use the current frame, including when no advice is ready.
use super::{Board, targeting::*};
use geometry::{Body, Ray, Trace};
use runtime::{
    Stamp,
    host::InstanceId,
    jobs::{TaskStamp, Versions, Worker},
};

const VALID_US: u64 = 100_000;
const PLAN_VALID_US: u64 = 750_000;

#[derive(Clone, Copy)]
pub(super) struct Query<'a> {
    pub board: &'a Board,
    pub pivot: Ray,
    pub other: Option<Body>,
    pub source: Stamp,
    pub model: usize,
    pub policy: Policy,
    pub positions: bool,
}
struct Job {
    board: Board,
    pivot: Ray,
    other: Option<Body>,
    source: Stamp,
    policy: Policy,
    probe: Option<u64>,
}
pub(super) struct ResultSet {
    pub routes: Vec<Candidate>,
    pub window: Option<Window>,
}
fn solve(job: Job) -> ResultSet {
    let field = moving_field(&job.board, job.board.body, job.other);
    let routes = candidates(&field, job.pivot.origin, job.policy.limit);
    let window = job
        .probe
        .and_then(|slot| release(&job.board, job.pivot, job.policy, job.source.us, slot));
    ResultSet { routes, window }
}

impl Query<'_> {
    /// Target order and moving faces can change inside a valid model revision.
    /// Check the real path and the same angular guard band as the initial sweep.
    pub fn validate(&self, route: &Candidate, trace: &mut Trace) -> bool {
        let field = moving_field(self.board, self.board.body, self.other);
        [0., -0.15_f64, 0.15].into_iter().all(|angle| {
            let ray = Ray {
                direction: route.dir.rotated(angle.to_radians()),
                ..self.pivot
            };
            field.trace(ray, self.policy.limit, trace);
            route.matches(trace)
        })
    }
}

pub(super) struct Search {
    instance: InstanceId,
    worker: Worker<Job, ResultSet>,
    versions: Versions,
    settings: Option<(Policy, bool)>,
    submitted: Option<Stamp>,
    planning: Option<Stamp>,
    valid_until: Option<u64>,
    scratch: Trace,
}
impl Search {
    pub fn new(instance: InstanceId) -> Self {
        Self {
            instance,
            worker: Worker::start(solve),
            versions: Versions::default(),
            settings: None,
            submitted: None,
            planning: None,
            valid_until: None,
            scratch: Trace::default(),
        }
    }
    pub fn invalidate(&mut self) {
        self.versions.scene = self.versions.scene.saturating_add(1);
        self.submitted = None;
        self.planning = None;
        self.valid_until = None;
    }
    fn sync(&mut self, q: Query) {
        let config = (q.policy, q.positions);
        let layout = q.source.revision.saturating_add(1);
        let model = (q.model as u64).saturating_add(1);
        if self.settings != Some(config) {
            self.versions.config = self.versions.config.saturating_add(1);
            self.settings = Some(config);
            self.invalidate();
        }
        if self.versions.model != model || self.versions.layout != layout {
            self.versions.model = model;
            self.versions.layout = layout;
            self.invalidate();
        }
    }
    pub fn keep(&mut self, q: Query, route: &Candidate) -> bool {
        let valid = self.valid_until.is_some_and(|t| q.source.us <= t)
            && q.validate(route, &mut self.scratch);
        if !valid {
            self.submitted = None;
            self.valid_until = None;
        }
        valid
    }
    pub fn poll(&mut self, q: Query, probe: Option<u64>) -> Option<ResultSet> {
        self.sync(q);
        let ready = self.worker.take(self.instance, self.versions, q.source.us);
        // The first complete period can be observed between two sweep ticks.
        // Give it one queue slot until completion or expiry, even when a
        // short-lived live route goes stale during that sweep.
        if self.planning.is_some_and(|source| {
            ready.as_ref().is_some_and(|(s, _)| s.source == source)
                || q.source.us.saturating_sub(source.us) > PLAN_VALID_US
        }) {
            self.planning = None;
        }
        let due = self
            .submitted
            .is_none_or(|s| s != q.source && q.source.us.saturating_sub(s.us) >= 40_000);
        if self.planning.is_none()
            && (due || probe.is_some())
            && !ready.as_ref().is_some_and(|(_, r)| r.window.is_some())
        {
            let stamp = TaskStamp {
                instance: self.instance,
                source: q.source,
                depends: self.versions,
                deadline_us: q.source.us.saturating_add(if probe.is_some() {
                    PLAN_VALID_US
                } else {
                    VALID_US
                }),
            };
            self.worker.submit(
                stamp,
                Job {
                    board: q.board.clone(),
                    pivot: q.pivot,
                    other: q.other,
                    source: q.source,
                    policy: q.policy,
                    probe,
                },
            );
            self.submitted = Some(q.source);
            self.planning = probe.map(|_| q.source);
        }
        let (stamp, mut result) = ready?;
        self.valid_until = Some(stamp.source.us.saturating_add(VALID_US));
        if self.valid_until.is_some_and(|v| q.source.us > v) {
            result.routes.clear();
        }
        result
            .routes
            .retain(|route| q.validate(route, &mut self.scratch));
        if result.window.as_mut().is_some_and(|w| {
            !q.positions
                || q.other.is_some()
                || !w.assess(q.board, None, q.source.us, q.policy.limit)
        }) {
            result.window = None
        }
        Some(result)
    }
}
