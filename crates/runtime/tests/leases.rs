use runtime::host::{Host, HostError, Lease};

#[test]
fn retained_callbacks_lose_access_after_detach_reconnect_and_drop() {
    let mut host = Host::default();
    let first = host.mount(Some(9), "a", Some).unwrap();
    let task: Lease = host.get(first).unwrap().clone();
    let other = host.mount(None, "a", Some).unwrap();
    let independent = host.get(other).unwrap().clone();
    let retired = host.detach(first).unwrap();
    let replacement = host.mount(Some(9), "a", Some).unwrap();
    assert_ne!(first, replacement);
    assert!(!task.active() && !retired.active());
    assert!(host.get(replacement).unwrap().active() && independent.active());
    drop(host);
    assert!(!independent.active());
}

#[test]
fn failed_registration_also_revokes_captured_work() {
    let mut host = Host::<()>::default();
    let mut job = None;
    let result = host.mount(None, "a", |lease| {
        job = Some(lease);
        None
    });
    assert_eq!(result, Err(HostError::Initialization));
    let old = job.unwrap();
    let next = host.mount(None, "b", |_| Some(())).unwrap();
    assert!(!old.active() && old.id().slot != next.slot && host.current(old.id().slot).is_none());
}
