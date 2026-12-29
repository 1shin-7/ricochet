//! One resolver per instance. A missing observation is not negative evidence.
use std::collections::BTreeMap;
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Presence {
    #[default]
    Unknown,
    Absent,
    Present,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Visibility {
    #[default]
    Unknown,
    Hidden,
    Partial,
    Visible,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Interaction {
    #[default]
    Unknown,
    Blocked,
    Available,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Layer {
    pub presence: Presence,
    pub visibility: Visibility,
    pub interaction: Interaction,
    pub confidence: f32,
    pub revision: u64,
    pub content: Option<u64>,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Evidence {
    #[default]
    Unknown,
    Missing,
    Occluded,
    Veto,
    Seen {
        score: f32,
        content: Option<u64>,
        partial: bool,
    },
}
impl Evidence {
    pub fn seen(score: f32) -> Self {
        if score.is_finite() {
            Self::Seen {
                score: score.clamp(0., 1.),
                content: None,
                partial: false,
            }
        } else {
            Self::Unknown
        }
    }
    pub fn content(mut self, value: u64) -> Self {
        if let Self::Seen { content, .. } = &mut self {
            *content = Some(value)
        }
        self
    }
    pub fn partial(mut self) -> Self {
        if let Self::Seen { partial, .. } = &mut self {
            *partial = true
        }
        self
    }
}
#[derive(Clone, Debug)]
pub struct Rule<K> {
    key: K,
    parent: Option<K>,
    blocks: Vec<K>,
    group: Option<u16>,
    enter: u64,
    exit: u64,
    ttl: u64,
    threshold: f32,
    stay: f32,
}
impl<K> Rule<K> {
    pub fn new(key: K) -> Self {
        Self {
            key,
            parent: None,
            blocks: vec![],
            group: None,
            enter: 32_000,
            exit: 32_000,
            ttl: 350_000,
            threshold: 0.75,
            stay: 0.55,
        }
    }
    pub fn parent(mut self, k: K) -> Self {
        self.parent = Some(k);
        self
    }
    pub fn blocks(mut self, k: K) -> Self {
        self.blocks.push(k);
        self
    }
    pub fn exclusive(mut self, group: u16) -> Self {
        self.group = Some(group);
        self
    }
    pub fn timing(mut self, enter_us: u64, exit_us: u64, ttl_us: u64) -> Self {
        self.enter = enter_us;
        self.exit = exit_us;
        self.ttl = ttl_us;
        self
    }
    pub fn thresholds(mut self, enter: f32, stay: f32) -> Self {
        self.threshold = enter;
        self.stay = stay;
        self
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SceneEvent<K> {
    Enter(K),
    Exit(K),
    Changed(K),
}
#[derive(Clone, Default)]
struct State {
    layer: Layer,
    positive: Option<u64>,
    negative: Option<u64>,
    last_seen: u64,
    active: bool,
}
impl State {
    fn advance<K: Copy>(&mut self, rule: &Rule<K>, value: Evidence, now: u64) {
        let l = &mut self.layer;
        l.interaction = Interaction::Blocked;
        let threshold = if self.active {
            rule.stay
        } else {
            rule.threshold
        };
        if let Evidence::Seen {
            score,
            content,
            partial,
        } = value
            && score >= threshold
        {
            self.negative = None;
            l.confidence = score;
            self.last_seen = now;
            if self.active || now - *self.positive.get_or_insert(now) >= rule.enter {
                self.active = true;
                l.presence = Presence::Present;
                l.visibility = if partial {
                    Visibility::Partial
                } else {
                    Visibility::Visible
                };
                if !partial {
                    l.interaction = Interaction::Available
                }
                if content.is_some() {
                    l.content = content
                }
            } else {
                l.presence = Presence::Unknown;
                l.visibility = Visibility::Unknown
            }
            return;
        }
        self.positive = None;
        l.confidence = 0.;
        let expired = now.saturating_sub(self.last_seen) > rule.ttl;
        match value {
            Evidence::Veto => {
                self.active = false;
                l.presence = Presence::Absent;
                l.visibility = Visibility::Hidden;
            }
            Evidence::Missing | Evidence::Seen { .. } => {
                l.visibility = Visibility::Hidden;
                if now - *self.negative.get_or_insert(now) >= rule.exit || (self.active && expired)
                {
                    self.active = false;
                    l.presence = Presence::Absent;
                }
            }
            _ => {
                self.negative = None;
                l.visibility = if value == Evidence::Occluded {
                    Visibility::Hidden
                } else {
                    Visibility::Unknown
                };
                if !self.active || expired {
                    self.active = false;
                    l.presence = Presence::Unknown;
                    l.interaction = Interaction::Unknown;
                }
            }
        }
        if !self.active {
            l.content = None
        }
    }
}
/// Different layers can coexist. Exclusive groups select at most one winner.
/// Ordering is declaration order. Enter and exit are emitted only on transitions.
pub struct Resolver<K> {
    rules: Vec<Rule<K>>,
    index: BTreeMap<K, usize>,
    states: Vec<State>,
    input: Vec<Evidence>,
    old: Vec<Layer>,
    groups: Vec<Vec<usize>>,
    last: Option<u64>,
}
impl<K: Copy + Ord> Resolver<K> {
    pub fn new(rules: Vec<Rule<K>>) -> Result<Self, String> {
        let mut index = BTreeMap::new();
        let mut groups = BTreeMap::<u16, Vec<usize>>::new();
        for (i, r) in rules.iter().enumerate() {
            if index.insert(r.key, i).is_some() {
                return Err("duplicate scene rule".into());
            }
            if !(0.0..=1.0).contains(&r.threshold)
                || !(0.0..=r.threshold).contains(&r.stay)
                || r.ttl == 0
            {
                return Err("invalid thresholds or TTL".into());
            }
            if let Some(g) = r.group {
                groups.entry(g).or_default().push(i)
            }
        }
        for r in &rules {
            if r.blocks
                .iter()
                .any(|k| !index.contains_key(k) || *k == r.key)
            {
                return Err("invalid blocked layer".into());
            }
            let mut next = r.parent;
            let mut depth = 0;
            while let Some(p) = next {
                depth += 1;
                if depth >= rules.len() {
                    return Err("cyclic scene hierarchy".into());
                }
                next = rules[*index.get(&p).ok_or("unknown parent")?].parent;
            }
        }
        let n = rules.len();
        Ok(Self {
            rules,
            index,
            groups: groups.into_values().collect(),
            states: vec![State::default(); n],
            input: vec![Evidence::Unknown; n],
            old: vec![Layer::default(); n],
            last: None,
        })
    }
    pub fn get(&self, key: K) -> Option<&Layer> {
        Some(&self.states[*self.index.get(&key)?].layer)
    }
    pub fn reset(&mut self) {
        self.states.fill(State::default());
        self.last = None
    }
    pub fn update(
        &mut self,
        now: u64,
        observations: impl IntoIterator<Item = (K, Evidence)>,
    ) -> Vec<SceneEvent<K>> {
        if self.last.is_some_and(|last| now < last) {
            return vec![];
        }
        self.input.fill(Evidence::Unknown);
        for (k, e) in observations {
            if let Some(&i) = self.index.get(&k) {
                self.input[i] = e
            }
        }
        for (i, s) in self.states.iter_mut().enumerate() {
            self.old[i] = s.layer;
            if self.last.is_some_and(|last| now - last > self.rules[i].ttl) {
                *s = State::default();
                s.layer.revision = self.old[i].revision;
            }
        }
        self.last = Some(now);
        for group in &self.groups {
            let mut winner = None;
            let mut high = -1.;
            for &i in group {
                if let Evidence::Seen { score, .. } = self.input[i]
                    && score
                        >= if self.states[i].active {
                            self.rules[i].stay
                        } else {
                            self.rules[i].threshold
                        }
                {
                    if score > high {
                        winner = Some(i);
                        high = score
                    } else if score == high {
                        winner = None
                    }
                }
            }
            if high >= 0. {
                for &i in group {
                    if winner != Some(i) {
                        self.input[i] = if winner.is_none() {
                            Evidence::Unknown
                        } else {
                            Evidence::Veto
                        };
                    }
                }
            }
        }
        for (i, s) in self.states.iter_mut().enumerate() {
            s.advance(&self.rules[i], self.input[i], now)
        }
        // A modal can block interaction with its parent without being disabled itself.
        for (i, r) in self.rules.iter().enumerate() {
            let mut parent = r.parent;
            while let Some(key) = parent {
                let j = self.index[&key];
                if self.states[j].layer.presence != Presence::Present {
                    self.states[i].layer.interaction = Interaction::Blocked;
                    break;
                }
                parent = self.rules[j].parent;
            }
        }
        // Block on first credible modal evidence, even before enter confirmation.
        for (i, r) in self.rules.iter().enumerate() {
            if self.states[i].active
                || matches!(self.input[i],Evidence::Seen{score,..} if score>=r.threshold)
            {
                for k in &r.blocks {
                    self.states[self.index[k]].layer.interaction = Interaction::Blocked
                }
            }
        }
        let mut events = vec![];
        for (i, s) in self.states.iter_mut().enumerate() {
            let before = self.old[i];
            let l = &mut s.layer;
            let was = before.presence == Presence::Present;
            if (
                before.presence,
                before.visibility,
                before.interaction,
                before.content,
            ) != (l.presence, l.visibility, l.interaction, l.content)
            {
                l.revision = before.revision + 1;
                let k = self.rules[i].key;
                match (was, s.active) {
                    (true, false) => events.push(SceneEvent::Exit(k)),
                    (false, true) => events.push(SceneEvent::Enter(k)),
                    (true, true) => events.push(SceneEvent::Changed(k)),
                    _ => {}
                }
            }
        }
        events
    }
}
