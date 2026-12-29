use std::{path::PathBuf, time::SystemTime};

pub struct TempDump(pub PathBuf);
impl TempDump {
    pub fn new() -> Self {
        let nonce = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        Self(std::env::temp_dir().join(format!(
            "ricochet-client-{}-{nonce}.zip",
            std::process::id()
        )))
    }
}
impl Drop for TempDump {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}
