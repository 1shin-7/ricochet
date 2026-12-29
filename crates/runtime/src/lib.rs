pub mod behavior;
pub mod driver;
pub mod feedback;
pub mod host;
pub mod intent;
pub mod jobs;
pub mod scene;
pub use layout::Rect;
use std::sync::Mutex;
pub use vision::{Format, Frame};
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Stamp {
    pub id: u64,
    pub us: u64,
    pub revision: u64,
}
pub trait Session {
    type Output;
    fn reset(&mut self);
    fn process(&mut self, frame: Frame<'_>, time: Stamp, client: Rect) -> Option<Self::Output>;
}
pub trait Surface {
    fn line(&mut self, from: (f64, f64), to: (f64, f64), argb: u32, width: f32);
    fn circle(&mut self, at: (f64, f64), radius: f32, argb: u32);
}
/// A single slot. A delayed callback can never restore an older transform.
pub struct Latest<T>(Mutex<(Option<Stamp>, Option<T>)>);
impl<T> Default for Latest<T> {
    fn default() -> Self {
        Self(Mutex::new((None, None)))
    }
}
impl<T> Latest<T> {
    pub fn publish(&self, s: Stamp, item: Option<T>) -> bool {
        let mut state = self.0.lock().unwrap();
        if state
            .0
            .is_some_and(|previous| (s.revision, s.id) <= (previous.revision, previous.id))
        {
            return false;
        }
        *state = (Some(s), item);
        true
    }
    pub fn take(&self) -> Option<T> {
        self.0.lock().unwrap().1.take()
    }
}
#[test]
fn stale_callback() {
    let latest = Latest::default();
    let s = Stamp {
        id: 3,
        us: 25,
        revision: 1,
    };
    latest.publish(s, Some(2));
    latest.publish(Stamp { revision: 2, ..s }, None);
    assert!(!latest.publish(Stamp { id: 4, ..s }, Some(3)));
    assert_eq!(latest.take(), None);
}

#[test]
fn duplicate_zero_timestamp_cannot_resurrect_a_consumed_frame() {
    let slot = Latest::default();
    assert!(slot.publish(Stamp::default(), Some(9)));
    assert_eq!(slot.take(), Some(9));
    assert!(!slot.publish(Stamp::default(), Some(7)));
    assert_eq!(slot.take(), None);
}
