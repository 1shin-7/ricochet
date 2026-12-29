//! A scan belongs to the user action that requested it. Process telemetry
//! never opens a window, and a dismissed request cannot start a session.
use super::{Command, Id, Target};

pub struct Catalog {
    pub processes: Vec<u32>,
    pub windows: Vec<Target>,
}

#[derive(Clone, Default, PartialEq)]
pub struct Picker {
    generation: u64,
    pub phase: Phase,
}

#[derive(Clone, Default, PartialEq)]
pub enum Phase {
    #[default]
    Idle,
    Scanning,
    Choice {
        rows: Vec<Target>,
        selected: Id,
    },
    Unavailable(String),
}

pub fn eligible(window: &Target) -> bool {
    !window.minimized && window.width > 0 && window.height > 0
}

impl Picker {
    pub fn request(&mut self) -> Option<Command> {
        if matches!(self.phase, Phase::Scanning) {
            return None;
        }
        self.generation = self.generation.wrapping_add(1);
        self.phase = Phase::Scanning;
        Some(Command::Scan(self.generation))
    }

    pub fn cancel(&mut self) {
        self.phase = Phase::Idle;
    }

    pub fn resolve(
        &mut self,
        request: u64,
        result: Result<Catalog, String>,
        attached: impl Fn(Id) -> bool,
    ) -> Option<Target> {
        if request != self.generation || self.phase != Phase::Scanning {
            return None;
        }
        let Catalog {
            processes,
            windows: mut rows,
        } = match result {
            Ok(rows) => rows,
            Err(reason) => {
                self.phase = Phase::Unavailable(reason);
                return None;
            }
        };
        rows.retain(|t| processes.contains(&t.pid));
        rows.sort_by_key(|t| !eligible(t));
        let Some(first) = rows.first().filter(|t| eligible(t)) else {
            let reason = if rows.is_empty() {
                i18n::no_game_window_found()
            } else {
                i18n::restore_the_game_window_first()
            };
            self.phase = Phase::Unavailable(reason.into());
            return None;
        };
        if processes.len() == 1 {
            self.phase = Phase::Idle;
            return rows.into_iter().filter(eligible).max_by_key(|t| {
                (
                    attached(t.id),
                    u64::from(t.width) * u64::from(t.height),
                    std::cmp::Reverse(t.id),
                )
            });
        }
        self.phase = Phase::Choice {
            selected: first.id,
            rows,
        };
        None
    }

    pub fn select(&mut self, id: Id) {
        if let Phase::Choice { rows, selected } = &mut self.phase
            && rows.iter().any(|t| t.id == id && eligible(t))
        {
            *selected = id;
        }
    }

    pub fn selection(&self) -> Option<Id> {
        match &self.phase {
            Phase::Choice { selected, .. } => Some(*selected),
            _ => None,
        }
    }

    pub fn confirm(&mut self) -> Option<Target> {
        let id = self.selection()?;
        let Phase::Choice { rows, .. } = std::mem::take(&mut self.phase) else {
            return None;
        };
        rows.into_iter().find(|t| t.id == id && eligible(t))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(pid: u32, id: Id, width: u32) -> Target {
        Target {
            id,
            pid,
            width,
            height: 800,
            minimized: false,
            title: String::new(),
        }
    }

    fn scan(picker: &mut Picker) -> u64 {
        let Some(Command::Scan(n)) = picker.request() else {
            panic!()
        };
        n
    }

    #[test]
    fn single_process_prefers_attached_then_largest_visible_client() {
        let mut picker = Picker::default();
        let windows = vec![window(1, 11, 400), window(1, 12, 900), window(1, 13, 0)];
        let n = scan(&mut picker);
        assert_eq!(
            picker
                .resolve(
                    n,
                    Ok(Catalog {
                        processes: vec![1],
                        windows: windows.clone()
                    }),
                    |_| false
                )
                .unwrap()
                .id,
            12
        );
        let n = scan(&mut picker);
        assert_eq!(
            picker
                .resolve(
                    n,
                    Ok(Catalog {
                        processes: vec![1],
                        windows
                    }),
                    |id| id == 11
                )
                .unwrap()
                .id,
            11
        );
        assert!(picker.confirm().is_none());
    }

    #[test]
    fn stale_scan_cannot_capture_or_replace_a_keyboard_choice() {
        let mut picker = Picker::default();
        let stale = scan(&mut picker);
        assert!(picker.request().is_none());
        picker.cancel();
        let next = scan(&mut picker);
        let mut hidden = window(1, 10, 700);
        hidden.minimized = true;
        assert!(
            picker
                .resolve(
                    stale,
                    Ok(Catalog {
                        processes: vec![1],
                        windows: vec![window(1, 10, 640)]
                    }),
                    |_| false
                )
                .is_none()
        );
        assert!(
            picker
                .resolve(
                    next,
                    Ok(Catalog {
                        processes: vec![1, 2, 3],
                        windows: vec![hidden, window(2, 11, 600), window(3, 12, 500)]
                    }),
                    |_| false
                )
                .is_none()
        );
        picker.select(10);
        assert_eq!(picker.selection(), Some(11));
        picker.select(12);
        assert!(
            picker
                .resolve(stale, Err(String::new()), |_| false)
                .is_none()
        );
        assert_eq!(picker.confirm().unwrap().pid, 3);
    }
}
