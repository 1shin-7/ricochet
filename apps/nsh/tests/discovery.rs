//! No operating-system discovery or recording is available to this fake.
use ricochet::application::{Client, Command, Event, Target, WindowBackend};
use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

fn target() -> Target {
    Target {
        id: (17 << 32) | 494,
        pid: 17,
        title: "test".to_owned(),
        width: 624,
        height: 1100,
        minimized: false,
    }
}

#[derive(Default)]
struct Calls {
    probes: AtomicUsize,
    scans: AtomicUsize,
    opened: Mutex<Vec<Target>>,
}
struct Fake {
    calls: Arc<Calls>,
    pids: Mutex<VecDeque<Result<Vec<u32>, String>>>,
    windows: Mutex<VecDeque<Result<Vec<Target>, String>>>,
}
impl WindowBackend for Fake {
    fn processes(&self) -> Result<Vec<u32>, String> {
        self.calls.probes.fetch_add(1, Ordering::SeqCst);
        let mut pids = self.pids.lock().unwrap();
        if pids.len() > 1 {
            pids.pop_front().unwrap()
        } else {
            pids[0].clone()
        }
    }
    fn scan(&self, _: &[u32]) -> Result<Vec<Target>, String> {
        self.calls.scans.fetch_add(1, Ordering::SeqCst);
        self.windows
            .lock()
            .unwrap()
            .pop_front()
            .expect("unsolicited enumeration")
    }
    fn placement(&self, _: u64) -> Result<ricochet_platform::Placement, &'static str> {
        panic!("discovery queried a window outside a presentation")
    }
    fn open_target(&self, t: &Target) -> Result<Box<dyn ricochet_platform::FrameSource>, String> {
        self.calls.opened.lock().unwrap().push(t.clone());
        Err("stale".into())
    }
}

fn until(client: &Client, ready: impl Fn(&[Event]) -> bool) -> Vec<Event> {
    let deadline = Instant::now() + Duration::from_secs(4);
    let mut received = vec![];
    loop {
        received.extend(client.poll());
        if ready(&received) {
            return received;
        }
        assert!(Instant::now() < deadline, "missing event");
        std::thread::sleep(Duration::from_millis(3));
    }
}

#[test]
fn process_changes_never_enumerate_or_attach() {
    let calls = Arc::new(Calls::default());
    let backend = Fake {
        calls: calls.clone(),
        pids: Mutex::new(VecDeque::from([
            Ok(vec![]),
            Ok(vec![17, 32]),
            Ok(vec![32, 17]),
            Err("unavailable".into()),
            Err("unavailable".into()),
            Ok(vec![17]),
            Ok(vec![]),
        ])),
        windows: Mutex::default(),
    };
    let client = Client::with_backend(backend, Duration::from_millis(10));
    let received = until(&client, |events| {
        calls.probes.load(Ordering::SeqCst) >= 8 && events.len() >= 5
    });
    assert!(matches!(received.as_slice(),[
        Event::Processes(Ok(a)),Event::Processes(Ok(b)),Event::Processes(Err(_)),Event::Processes(Ok(c)),Event::Processes(Ok(d))
    ] if a.is_empty() && b==&[17,32] && c==&[17] && d.is_empty()));
    assert_eq!(calls.scans.load(Ordering::SeqCst), 0);
    assert!(calls.opened.lock().unwrap().is_empty());
}
#[test]
fn explicit_scans_are_correlated_and_start_revalidates_without_rescanning() {
    let calls = Arc::new(Calls::default());
    let backend = Fake {
        calls: calls.clone(),
        pids: Mutex::new(VecDeque::from([Ok(vec![17])])),
        windows: Mutex::new(VecDeque::from([
            Ok(vec![]),
            Err("denied".into()),
            Ok(vec![target()]),
        ])),
    };
    let client = Client::with_backend(backend, Duration::from_secs(2));
    let startup = until(&client, |e| !e.is_empty());
    assert!(matches!(startup.as_slice(),[Event::Processes(Ok(ids))] if ids==&[17]));
    assert_eq!(calls.scans.load(Ordering::SeqCst), 0);
    for request in [10, 20, 30] {
        client.send(Command::Scan(request))
    }
    let received = until(&client, |e| e.len() >= 3);
    assert!(matches!(received.as_slice(),[
        Event::Scanned(10,Ok(a)),Event::Scanned(20,Err(_)),Event::Scanned(30,Ok(b))
    ] if a.windows.is_empty() && b.windows == [target()] && b.processes == [17]));
    assert!(calls.opened.lock().unwrap().is_empty());
    let chosen = target();
    client.send(Command::Start(chosen.clone()));
    let events = until(&client, |e| {
        e.iter()
            .any(|v| matches!(v,Event::Status(id,s) if *id==chosen.id && s.closed))
    });
    assert!(
        events
            .iter()
            .any(|e| matches!(e,Event::Error(id,_) if *id==chosen.id))
    );
    assert_eq!(*calls.opened.lock().unwrap(), [chosen]);
    assert_eq!(calls.scans.load(Ordering::SeqCst), 3);
}
#[test]
fn offline_rejects_live_commands_before_session_creation() {
    let client = Client::offline();
    client.send(Command::Scan(7));
    client.send(Command::Start(target()));
    assert!(
        matches!(client.poll().as_slice(),[Event::Scanned(7,Err(_)),Event::Error(id,_)] if *id==target().id)
    );
}
