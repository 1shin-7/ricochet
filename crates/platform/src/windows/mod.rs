//! Windows process metadata, target selection and capture.
#[cfg(windows)]
mod capture;
#[cfg(any(test, windows))]
mod discovery;

#[cfg(windows)]
use crate::{FrameSource, Monitor, Placement, Target, WindowBackend};

#[cfg(windows)]
pub struct Windows {
    executable: String,
}

#[cfg(windows)]
impl Windows {
    pub fn for_executable(executable: impl Into<String>) -> Self {
        Self {
            executable: executable.into(),
        }
    }
}

#[cfg(windows)]
impl WindowBackend for Windows {
    fn processes(&self) -> Result<Vec<u32>, String> {
        discovery::processes(&self.executable)
    }

    fn scan(&self, pids: &[u32]) -> Result<Vec<Target>, String> {
        discovery::discover(&self.executable, pids)
    }

    fn open_target(&self, target: &Target) -> Result<Box<dyn FrameSource>, String> {
        let stream =
            capture::Live::open_target(target, &self.executable).map_err(|e| e.to_string())?;
        Ok(Box::new(stream))
    }

    fn placement(&self, id: u64) -> Result<Placement, &'static str> {
        discovery::placement(id)
    }

    fn monitor(&self, id: u64) -> Option<Monitor> {
        discovery::monitor(id)
    }
}

#[cfg(test)]
mod tests {
    use super::discovery::{Candidate, catalog};

    #[test]
    fn discovery_excludes_impostors_and_rejects_reused_handles() {
        let windows = [
            Candidate::test(17, 7, "Client"),
            Candidate::test(18, 7, "Client"),
            Candidate::test(19, 9, "Client"),
            Candidate::test(20, 10, "Client"),
        ];
        let good = [7, 10];
        let matches = catalog(&good, &windows);
        assert_eq!(matches.len(), 3);
        assert_ne!(matches[0].id, matches[1].id);
        let recycled = catalog(&[8], &[Candidate::test(17, 8, "Client")]);
        assert!(!recycled.iter().any(|new| new.id == matches[0].id));
        assert!(catalog(&[], &windows).is_empty());
    }
}
