//! A worker has one queued job and one completed result. Only supersedable work belongs here.
use crate::{Stamp, host::InstanceId};
use std::{
    sync::{Arc, Condvar, Mutex},
    thread::{self, JoinHandle},
};
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Versions {
    pub layout: u64,
    pub model: u64,
    pub scene: u64,
    pub config: u64,
}
#[derive(Clone, Copy, Debug)]
pub struct TaskStamp {
    pub instance: InstanceId,
    pub source: Stamp,
    pub depends: Versions,
    pub deadline_us: u64,
}
impl TaskStamp {
    /// A zero dependency is deliberately unbound.
    pub fn valid(self, id: InstanceId, current: Versions, now: u64) -> bool {
        let check = |a, b| a == 0 || a == b;
        self.instance == id
            && self.source.us <= now
            && now <= self.deadline_us
            && check(self.depends.model, current.model)
            && check(self.depends.config, current.config)
            && check(self.depends.scene, current.scene)
            && check(self.depends.layout, current.layout)
    }
}
struct Queue<I, O> {
    pending: Option<(TaskStamp, I)>,
    completed: Option<(TaskStamp, O)>,
    closed: bool,
}
type Shared<I, O> = Arc<(Mutex<Queue<I, O>>, Condvar)>;
pub struct Worker<I, O> {
    queue: Shared<I, O>,
    join: Option<JoinHandle<()>>,
}
impl<I: Send + 'static, O: Send + 'static> Worker<I, O> {
    pub fn start(mut compute: impl FnMut(I) -> O + Send + 'static) -> Self {
        let queue = Arc::new((
            Mutex::new(Queue::<I, O> {
                pending: None,
                completed: None,
                closed: false,
            }),
            Condvar::new(),
        ));
        let input = queue.clone();
        let join = thread::spawn(move || {
            loop {
                let (stamp, value) = {
                    let (lock, wake) = &*input;
                    let q = lock.lock().unwrap();
                    let mut q = wake
                        .wait_while(q, |q| !q.closed && q.pending.is_none())
                        .unwrap();
                    if q.closed {
                        return;
                    }
                    q.pending.take().unwrap()
                };
                let result = compute(value);
                // Completion order is submission order on a single worker. A config refresh
                // can reuse a source frame, and replay can seek back to an earlier one.
                let replaced = input.0.lock().unwrap().completed.replace((stamp, result));
                drop(replaced);
            }
        });
        Self {
            queue,
            join: Some(join),
        }
    }
    pub fn submit(&self, stamp: TaskStamp, value: I) -> bool {
        let (lock, wake) = &*self.queue;
        let mut q = lock.lock().unwrap();
        let replaced = q.pending.replace((stamp, value));
        drop(q);
        wake.notify_one();
        replaced.is_some()
    }
    pub fn take(&self, id: InstanceId, current: Versions, now: u64) -> Option<(TaskStamp, O)> {
        let completed = self.queue.0.lock().unwrap().completed.take();
        completed.filter(|(stamp, _)| stamp.valid(id, current, now))
    }
}
impl<I, O> Drop for Worker<I, O> {
    fn drop(&mut self) {
        let (lock, wake) = &*self.queue;
        let pending = {
            let mut q = lock.lock().unwrap();
            q.closed = true;
            q.pending.take()
        };
        drop(pending);
        wake.notify_one();
        if let Some(t) = self.join.take() {
            let _ = t.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn task(id: u64, config: u64) -> TaskStamp {
        TaskStamp {
            instance: InstanceId {
                slot: 1,
                generation: 2,
            },
            source: Stamp {
                id,
                revision: 1,
                us: id * 10,
            },
            depends: Versions {
                config,
                ..Default::default()
            },
            deadline_us: 100,
        }
    }

    #[test]
    fn source_can_repeat_or_rewind_after_reconfiguration() {
        let worker = Worker::start(|v: u64| v * v);
        for (source, config, value) in [(5, 1, 8), (5, 2, 10), (3, 3, 12)] {
            let job = task(source, config);
            worker.submit(job, value);
            let deadline = Instant::now() + Duration::from_secs(3);
            loop {
                if let Some((stamp, result)) = worker.take(job.instance, job.depends, 55) {
                    assert_eq!(result, value * value);
                    assert_eq!(stamp.source.id, source);
                    break;
                }
                assert!(
                    Instant::now() < deadline,
                    "missing result for config {config}"
                );
                thread::yield_now();
            }
        }
    }

    #[test]
    fn queued_work_is_superseded_but_running_work_is_bounded() {
        use std::sync::mpsc;
        let (started, notice) = mpsc::channel();
        let (resume, gate) = mpsc::channel();
        let timeout = Duration::from_secs(3);
        let worker = Worker::start(move |i| {
            started.send(i).unwrap();
            if i == 1 {
                gate.recv_timeout(timeout).unwrap();
            }
            i
        });
        worker.submit(task(1, 1), 1);
        assert_eq!(notice.recv_timeout(timeout).unwrap(), 1);
        assert!(!worker.submit(task(2, 1), 2));
        assert!(worker.submit(task(3, 1), 3));
        resume.send(()).unwrap();
        assert_eq!(notice.recv_timeout(timeout).unwrap(), 3);
    }
}
