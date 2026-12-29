//! Bounded staging slots in submission order. A successful read retires
//! its predecessors, which can never improve the most recent observation.
use super::{ClientFrame, Error, Placement, Stamp, Stream};
use crate::ReadbackStats;
use image::RgbaImage;
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

pub(super) const SLOTS: usize = 3;
const STALL: Duration = Duration::from_secs(2);

#[derive(Clone, Copy)]
pub(super) struct Ticket {
    pub stamp: Stamp,
    pub bounds: Placement,
    pub epoch: u64,
    pub arrived: Instant,
    pub captured: Instant,
}

pub(super) enum Status {
    Busy,
    Discarded,
    Ready { pic: RgbaImage, mapped: Instant },
}

pub(super) struct Queue {
    pending: VecDeque<(usize, Ticket)>,
    next: usize,
    skipped: u64,
}

impl Queue {
    pub fn new() -> Self {
        Self {
            pending: VecDeque::with_capacity(SLOTS),
            next: 0,
            skipped: 0,
        }
    }

    pub fn idle(&self) -> bool {
        self.pending.is_empty()
    }

    pub fn enqueue(
        &mut self,
        ticket: Ticket,
        submit: impl FnOnce(usize) -> Result<bool, Error>,
    ) -> Result<(), Error> {
        if self.pending.len() == SLOTS || !submit(self.next)? {
            self.skipped += 1;
            return Ok(());
        }
        self.pending.push_back((self.next, ticket));
        self.next = (self.next + 1) % SLOTS;
        Ok(())
    }

    pub fn poll(
        &mut self,
        stream: &Stream,
        mut read: impl FnMut(usize, bool) -> Result<Status, Error>,
    ) -> Result<(), Error> {
        for index in (0..self.pending.len()).rev() {
            let (slot, ticket) = self.pending[index];
            let current = stream.current(ticket.epoch, ticket.stamp, ticket.captured);
            let status = read(slot, current)?;
            if matches!(status, Status::Busy) {
                if ticket.arrived.elapsed() >= STALL {
                    return Err(i18n::gpu_readback_timed_out().into());
                }
                continue;
            }
            self.pending.drain(..=index);
            self.skipped += index as u64;
            if let Status::Ready { pic, mapped } = status {
                let stats = ReadbackStats {
                    arrival_us: ticket
                        .arrived
                        .saturating_duration_since(ticket.captured)
                        .as_micros() as u64,
                    queued_us: mapped.saturating_duration_since(ticket.arrived).as_micros() as u64,
                    copy_us: mapped.elapsed().as_micros() as u64,
                    skipped: self.skipped,
                    pending: self.pending.len() as u64,
                };
                stream.publish(ClientFrame {
                    stamp: ticket.stamp,
                    bounds: ticket.bounds,
                    epoch: ticket.epoch,
                    captured: ticket.captured,
                    pool: stream.pool.clone(),
                    readback: stats,
                    pic,
                });
            } else {
                self.skipped += 1;
            }
            break;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::CapturedFrame;
    use std::sync::atomic::Ordering;

    fn ticket(id: u64) -> Ticket {
        let arrived = Instant::now();
        Ticket {
            stamp: Stamp {
                id,
                us: id * 11_111,
                revision: 0,
            },
            bounds: Placement {
                left: -41,
                top: 8,
                width: 1,
                height: 1,
                dpi: 120,
            },
            epoch: 0,
            arrived,
            captured: arrived,
        }
    }

    fn ready(value: u8) -> Status {
        Status::Ready {
            mapped: Instant::now(),
            pic: RgbaImage::from_pixel(1, 1, image::Rgba([value, 0, 0, 255])),
        }
    }

    #[test]
    fn queue_delay_excludes_time_spent_between_composition_and_capture_callback() {
        let stream = Stream::new(0, 0);
        let mut queue = Queue::new();
        let mut item = ticket(1);
        let mapped = item.captured;
        item.captured -= Duration::from_millis(40);
        queue.enqueue(item, |_| Ok(true)).unwrap();
        queue
            .poll(&stream, |_, _| {
                Ok(Status::Ready {
                    mapped,
                    pic: RgbaImage::new(1, 1),
                })
            })
            .unwrap();
        let frame = stream.take().unwrap();
        assert_eq!(
            mapped.duration_since(frame.captured()),
            Duration::from_millis(40)
        );
        assert_eq!(frame.readback().unwrap().queued_us, 0);
        assert_eq!(frame.readback().unwrap().arrival_us, 40_000);
    }

    #[test]
    fn newest_available_preserves_its_timestamp_and_tail_completes_without_more_submits() {
        let stream = Stream::new(0, 0);
        let mut queue = Queue::new();
        for id in 1..=3 {
            queue.enqueue(ticket(id), |_| Ok(true)).unwrap();
        }
        let mut visited = vec![];
        queue
            .poll(&stream, |slot, needed| {
                assert!(needed);
                visited.push(slot);
                Ok(if slot == 2 {
                    Status::Busy
                } else {
                    ready((slot + 1) as u8)
                })
            })
            .unwrap();
        let frame = stream.take().unwrap();
        assert_eq!(visited, [2, 1]);
        assert_eq!(frame.stamp().us, 22_222);
        assert_eq!(frame.pic().as_raw()[0], 2);
        let stats = frame.readback().unwrap();
        assert_eq!((stats.skipped, stats.pending), (1, 1));

        queue.poll(&stream, |_, _| Ok(Status::Busy)).unwrap();
        assert!(!queue.idle() && stream.take().is_none());
        queue
            .poll(&stream, |slot, _| Ok(ready((slot + 1) as u8)))
            .unwrap();
        let tail = stream.take().unwrap();
        assert_eq!(tail.pic().as_raw()[0], 3);
        assert_eq!(tail.stamp().us, 33_333);
        assert_eq!(tail.readback().unwrap().pending, 0);
        assert!(queue.idle());
    }

    #[test]
    fn saturation_does_not_submit_or_reuse_unfinished_slots() {
        let stream = Stream::new(0, 0);
        let mut queue = Queue::new();
        let mut writes = vec![];
        for id in 1..=12 {
            queue
                .enqueue(ticket(id), |slot| {
                    writes.push(slot);
                    Ok(true)
                })
                .unwrap();
            queue.poll(&stream, |_, _| Ok(Status::Busy)).unwrap();
        }
        assert_eq!(writes, [0, 1, 2]);
        queue
            .poll(&stream, |slot, _| {
                Ok(if slot == 0 { ready(1) } else { Status::Busy })
            })
            .unwrap();
        let stats = stream.take().unwrap().readback().unwrap();
        assert_eq!((stats.skipped, stats.pending), (9, 2));
        queue
            .enqueue(ticket(13), |slot| {
                writes.push(slot);
                Ok(true)
            })
            .unwrap();
        assert_eq!(writes, [0, 1, 2, 0]);
        queue.poll(&stream, |_, _| Ok(ready(13))).unwrap();
        let newest = stream.take().unwrap();
        assert_eq!(newest.stamp().id, 13);
        assert_eq!(newest.readback().unwrap().skipped, 11);
        assert!(queue.idle());
    }

    #[test]
    fn paused_or_superseded_layout_returns_the_slot_without_copying_pixels() {
        let stream = Stream::new(0, 0);
        let mut queue = Queue::new();
        let old = ticket(1);
        queue.enqueue(old, |_| Ok(true)).unwrap();
        stream.pause();
        let epoch = stream.resume();
        queue
            .poll(&stream, |_, needed| {
                assert!(!needed);
                Ok(Status::Discarded)
            })
            .unwrap();
        assert!(queue.idle() && stream.take().is_none());
        queue
            .enqueue(Ticket { epoch, ..ticket(2) }, |_| Ok(true))
            .unwrap();
        stream.revision.store(2, Ordering::Release);
        queue
            .poll(&stream, |_, needed| {
                assert!(!needed);
                Ok(Status::Discarded)
            })
            .unwrap();
        assert!(queue.idle() && stream.take().is_none());
        let mut fresh = Ticket { epoch, ..ticket(3) };
        fresh.stamp.revision = 2;
        queue.enqueue(fresh, |_| Ok(true)).unwrap();
        queue
            .poll(&stream, |_, needed| {
                assert!(needed);
                Ok(ready(3))
            })
            .unwrap();
        let frame = stream.take().unwrap();
        assert_eq!(frame.stamp(), fresh.stamp);
        assert_eq!(frame.readback().unwrap().skipped, 2);
    }

    #[test]
    fn device_failure_and_stalled_tail_do_not_publish_frames() {
        let stream = Stream::new(0, 0);
        let mut queue = Queue::new();
        let mut stalled = ticket(1);
        stalled.arrived -= STALL;
        stalled.captured -= STALL;
        queue.enqueue(stalled, |_| Ok(true)).unwrap();
        assert!(queue.poll(&stream, |_, _| Ok(Status::Busy)).is_err());
        assert!(
            queue
                .poll(&stream, |_, _| Err("device removed".into()))
                .is_err()
        );
        assert!(stream.take().is_none());
    }
}
