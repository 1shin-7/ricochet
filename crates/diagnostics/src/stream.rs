//! A block is the unit of recovery. Emission order is preserved even when
//! an asynchronous result refers back to an older source frame.
use super::{BlockFormat, Reader, invalid};
use std::{
    collections::BTreeMap,
    io::{self, Read, Write},
    sync::mpsc::{self, SyncSender, TrySendError},
    thread::{self, JoinHandle},
};

const FORMAT: BlockFormat = BlockFormat {
    magic: *b"EVT",
    versions: 1..=1,
};
const BATCH: usize = 128;
const BYTE_LIMIT: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Envelope {
    pub instance: u64,
    pub generation: u64,
    pub sequence: u64,
    pub frame: Option<u64>,
    pub us: u64,
    pub request: Option<u64>,
    pub module: String,
    pub kind: String,
    pub schema: u16,
    pub payload: Vec<u8>,
}

#[derive(Default)]
struct Order(BTreeMap<(u64, u64), u64>);

impl Order {
    fn accept(&mut self, e: &Envelope) -> io::Result<()> {
        if self
            .0
            .insert((e.instance, e.generation), e.sequence)
            .is_some_and(|seq| seq >= e.sequence)
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "duplicate or stale event sequence",
            ));
        }
        Ok(())
    }
}

fn integer(r: &mut Reader) -> io::Result<u64> {
    Ok(u64::from_be_bytes(r.bytes(8)?.try_into().unwrap()))
}
fn label(r: &mut Reader) -> io::Result<String> {
    String::from_utf8(r.short_bytes()?.to_vec()).map_err(|_| invalid())
}
impl Envelope {
    fn append(&self, buf: &mut Vec<u8>) -> io::Result<()> {
        for n in [self.instance, self.generation, self.sequence, self.us] {
            buf.extend(n.to_be_bytes())
        }
        for id in [self.frame, self.request] {
            buf.push(id.is_some() as u8);
            if let Some(n) = id {
                buf.extend(n.to_be_bytes())
            }
        }
        for name in [&self.module, &self.kind] {
            let length = u16::try_from(name.len()).map_err(|_| invalid())?;
            buf.extend(length.to_be_bytes());
            buf.extend_from_slice(name.as_bytes())
        }
        buf.extend(self.schema.to_be_bytes());
        let length = u32::try_from(self.payload.len()).map_err(|_| invalid())?;
        buf.extend(length.to_be_bytes());
        buf.extend_from_slice(&self.payload);
        Ok(())
    }
    fn read(r: &mut Reader) -> io::Result<Self> {
        Ok(Self {
            instance: integer(r)?,
            generation: integer(r)?,
            sequence: integer(r)?,
            us: integer(r)?,
            frame: r.flag()?.then(|| integer(r)).transpose()?,
            request: r.flag()?.then(|| integer(r)).transpose()?,
            module: label(r)?,
            kind: label(r)?,
            schema: u16::from_be_bytes(r.bytes(2)?.try_into().unwrap()),
            payload: {
                let len = r.u32()? as usize;
                r.bytes(len)?.to_vec()
            },
        })
    }
}

fn write_batch(output: &mut impl Write, events: &[Envelope], order: &mut Order) -> io::Result<()> {
    let mut raw = Vec::new();
    let mut count = 0;
    for e in events {
        let length = 60 + e.module.len() + e.kind.len() + e.payload.len();
        if length > BYTE_LIMIT {
            return Err(invalid());
        }
        if raw.len() + length > BYTE_LIMIT {
            output.write_all(&FORMAT.encode(&raw, count)?)?;
            count = 0;
            raw.clear();
        }
        order.accept(e)?;
        e.append(&mut raw)?;
        count += 1;
    }
    if count != 0 {
        output.write_all(&FORMAT.encode(&raw, count)?)?
    }
    Ok(())
}

pub fn encode_events(events: &[Envelope]) -> io::Result<Vec<u8>> {
    let mut output = Vec::new();
    let mut order = Order::default();
    for chunk in events.chunks(BATCH) {
        write_batch(&mut output, chunk, &mut order)?
    }
    Ok(output)
}

/// A malformed block never publishes a partial batch. Earlier complete
/// blocks remain usable if capture was interrupted before the last flush.
pub fn visit_events(
    src: impl Read,
    mut visit: impl FnMut(Envelope) -> io::Result<()>,
) -> io::Result<()> {
    let mut order = Order::default();
    FORMAT.read_blocks(src, |_, n, raw| {
        if n > BATCH {
            return Err(invalid());
        }
        let mut r = Reader(raw);
        let mut batch = Vec::with_capacity(n);
        for _ in 0..n {
            let e = Envelope::read(&mut r)?;
            order.accept(&e)?;
            batch.push(e);
        }
        if !r.0.is_empty() {
            return Err(invalid());
        }
        for e in batch {
            visit(e)?;
        }
        Ok(())
    })
}

pub fn decode_events(bytes: &[u8]) -> io::Result<Vec<Envelope>> {
    let mut events = Vec::new();
    visit_events(bytes, |e| {
        events.push(e);
        Ok(())
    })?;
    Ok(events)
}

#[derive(Debug, Default)]
pub struct ReplayClock(BTreeMap<(u64, u64), u64>);
impl ReplayClock {
    pub fn now(&self, instance: u64, generation: u64) -> Option<u64> {
        self.0.get(&(instance, generation)).copied()
    }
}

/// Per-instance virtual time advances in commit order. Source time is
/// retained verbatim in the envelope for late results and skipped frames.
pub fn replay_events(
    src: impl Read,
    mut consume: impl FnMut(&ReplayClock, Envelope) -> io::Result<()>,
) -> io::Result<()> {
    let mut clock = ReplayClock::default();
    visit_events(src, |e| {
        let now = clock.0.entry((e.instance, e.generation)).or_default();
        *now = (*now).max(e.us);
        consume(&clock, e)
    })
}

/// Backpressure and worker shutdown are explicit. A rejected envelope is
/// returned to the caller so critical actions can be withheld or retried.
pub struct EventWriter<W> {
    sender: SyncSender<Envelope>,
    writer: JoinHandle<io::Result<W>>,
}
impl<W: Write + Send + 'static> EventWriter<W> {
    pub fn new(mut output: W, capacity: usize) -> io::Result<Self> {
        if capacity == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "empty event queue",
            ));
        }
        let (sender, receiver) = mpsc::sync_channel(capacity);
        let writer = thread::Builder::new()
            .name("diagnostic-writer".into())
            .spawn(move || {
                let mut order = Order::default();
                let mut events = Vec::with_capacity(BATCH);
                while let Ok(first) = receiver.recv() {
                    events.clear();
                    events.push(first);
                    events.extend(receiver.try_iter().take(BATCH - 1));
                    write_batch(&mut output, &events, &mut order)?;
                }
                output.flush()?;
                Ok(output)
            })?;
        Ok(Self { sender, writer })
    }
    #[expect(
        clippy::result_large_err,
        reason = "Return the exact rejected event without allocating while the queue is saturated"
    )]
    pub fn try_record(&self, event: Envelope) -> Result<(), TrySendError<Envelope>> {
        self.sender.try_send(event)
    }
    pub fn finish(self) -> io::Result<W> {
        drop(self.sender);
        self.writer
            .join()
            .map_err(|_| io::Error::other("diagnostic writer panicked"))?
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn event(sequence: u64) -> Envelope {
        Envelope {
            instance: 4,
            generation: 1,
            sequence,
            frame: Some(sequence),
            us: sequence * 5,
            request: Some(98),
            module: "scene".into(),
            kind: "entered".into(),
            schema: 2,
            payload: vec![0, 8, 42],
        }
    }
    #[test]
    fn replay_preserves_order_and_isolates_clocks() {
        let events = [
            event(10),
            Envelope {
                instance: 5,
                ..event(1)
            },
            Envelope {
                us: 42,
                ..event(11)
            },
            Envelope {
                generation: 2,
                ..event(2)
            },
        ];
        let bytes = encode_events(&events).unwrap();
        let mut times = Vec::new();
        replay_events(&bytes[..], |clock, e| {
            times.push(clock.now(e.instance, e.generation).unwrap());
            Ok(())
        })
        .unwrap();
        assert_eq!(times, [50, 5, 50, 10]);
        assert_eq!(decode_events(&bytes).unwrap(), events);
        assert!(encode_events(&[event(4), event(4)]).is_err());
        let mut duplicate = bytes.clone();
        duplicate.extend(bytes);
        assert!(decode_events(&duplicate).is_err());
    }
    #[test]
    fn damaged_event_tail_only_loses_its_block() {
        let mut bytes =
            encode_events(&(0..BATCH as u64 + 1).map(event).collect::<Vec<_>>()).unwrap();
        *bytes.last_mut().unwrap() ^= 1;
        let mut last = None;
        let r = visit_events(&bytes[..], |e| {
            last = Some(e.sequence);
            Ok(())
        });
        assert!(r.is_err());
        assert_eq!(last, Some(BATCH as u64 - 1));
    }
    #[test]
    fn pressure_returns_unsent_event_and_drain_preserves_accepted_records() {
        struct PausedOutput {
            data: Vec<u8>,
            entered: Option<mpsc::Sender<()>>,
            resume: mpsc::Receiver<()>,
        }
        impl Write for PausedOutput {
            fn write(&mut self, data: &[u8]) -> io::Result<usize> {
                if let Some(tx) = self.entered.take() {
                    tx.send(()).unwrap();
                    self.resume.recv().unwrap()
                }
                self.data.write(data)
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let (tx, rx) = mpsc::channel();
        let (resume, wait) = mpsc::channel();
        let writer = EventWriter::new(
            PausedOutput {
                data: vec![],
                entered: Some(tx),
                resume: wait,
            },
            1,
        )
        .unwrap();
        writer.try_record(event(1)).unwrap();
        rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
        writer.try_record(event(2)).unwrap();
        assert!(matches!(writer.try_record(event(3)),Err(TrySendError::Full(e)) if e.sequence==3));
        resume.send(()).unwrap();
        let output = writer.finish().unwrap();
        assert_eq!(decode_events(&output.data).unwrap(), [event(1), event(2)]);
    }
}
