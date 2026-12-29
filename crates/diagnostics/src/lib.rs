//! CRC framed data and versioned, instance-scoped event streams.
mod stream;
pub use stream::{
    Envelope, EventWriter, ReplayClock, decode_events, encode_events, replay_events, visit_events,
};

use flate2::read::ZlibDecoder;
use std::{
    fs::File,
    io::{self, Read},
    path::Path,
};
/// Read a named, independently framed trace without extracting the archive.
pub fn visit_trace(
    path: &Path,
    member: &str,
    consume: impl FnMut(Envelope) -> io::Result<()>,
) -> io::Result<()> {
    let mut archive = zip::ZipArchive::new(File::open(path)?)?;
    visit_events(archive.by_name(member)?, consume)
}

pub fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid recording")
}
/// Framing metadata belongs to each producer. The newest accepted version is written.
#[derive(Clone, Debug)]
pub struct BlockFormat {
    pub magic: [u8; 3],
    pub versions: std::ops::RangeInclusive<u8>,
}
impl BlockFormat {
    pub fn read_blocks(
        &self,
        mut src: impl Read,
        mut consume: impl FnMut(u8, usize, &[u8]) -> io::Result<()>,
    ) -> io::Result<()> {
        let mut head = [0; 16];
        while src.read(&mut head[..1])? != 0 {
            src.read_exact(&mut head[1..])?;
            let u = |i| u32::from_be_bytes(head[i..i + 4].try_into().unwrap());
            let (len, n) = (u(4) as usize, u(8) as usize);
            if head[..3] != self.magic
                || !self.versions.contains(&head[3])
                || !(1..=8388608).contains(&len)
                || !(1..=100000).contains(&n)
            {
                return Err(invalid());
            }
            let mut buf = vec![0; len];
            src.read_exact(&mut buf)?;
            if crc32fast::hash(&buf) != u(12) {
                return Err(invalid());
            }
            let mut raw = Vec::new();
            ZlibDecoder::new(buf.as_slice())
                .take(8388609)
                .read_to_end(&mut raw)?;
            if raw.len() > 8388608 {
                return Err(invalid());
            }
            consume(head[3], n, &raw)?
        }
        Ok(())
    }
    pub fn read_recording(
        &self,
        path: &Path,
        files: &[&str],
        mut consume: impl FnMut(u8, usize, &[u8]) -> io::Result<()>,
    ) -> io::Result<()> {
        if path.is_dir() {
            for &name in files {
                self.read_blocks(File::open(path.join(name))?, &mut consume)?
            }
        } else {
            let mut archive = zip::ZipArchive::new(File::open(path)?)?;
            for &name in files {
                self.read_blocks(archive.by_name(name)?, &mut consume)?
            }
        }
        Ok(())
    }
}
pub struct Reader<'a>(pub &'a [u8]);
impl<'a> Reader<'a> {
    pub fn bytes(&mut self, n: usize) -> io::Result<&'a [u8]> {
        let (a, b) = self.0.split_at_checked(n).ok_or_else(invalid)?;
        self.0 = b;
        Ok(a)
    }
    pub fn byte(&mut self) -> io::Result<u8> {
        Ok(self.bytes(1)?[0])
    }
    pub fn flag(&mut self) -> io::Result<bool> {
        match self.byte()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(invalid()),
        }
    }
    pub fn u32(&mut self) -> io::Result<u32> {
        Ok(u32::from_be_bytes(self.bytes(4)?.try_into().unwrap()))
    }
    pub fn short_bytes(&mut self) -> io::Result<&'a [u8]> {
        let n = u16::from_be_bytes(self.bytes(2)?.try_into().unwrap());
        self.bytes(n as usize)
    }
    pub fn double(&mut self) -> io::Result<f64> {
        Ok(f64::from_be_bytes(self.bytes(8)?.try_into().unwrap()))
    }
    pub fn delta(&mut self) -> io::Result<i64> {
        let mut n = 0u64;
        for shift in (0..64).step_by(7) {
            let b = self.byte()?;
            if shift == 63 && b > 1 {
                return Err(invalid());
            }
            n |= ((b & 127) as u64) << shift;
            if b < 128 {
                return Ok((n >> 1) as i64 ^ -((n & 1) as i64));
            }
        }
        Err(invalid())
    }
}
#[cfg(test)]
const TEST: BlockFormat = BlockFormat {
    magic: *b"TST",
    versions: 1..=3,
};
#[test]
fn damaged_data() {
    assert!(Reader(&[128; 10]).delta().is_err());
    assert!(
        TEST.read_blocks(&b"TST\x01\0"[..], |_, _, _| Ok(()))
            .is_err()
    );
}

impl BlockFormat {
    pub fn encode(&self, raw: &[u8], count: u32) -> io::Result<Vec<u8>> {
        use std::io::Write;
        if !(1..=100000).contains(&count) || raw.len() > 8388608 || self.versions.is_empty() {
            return Err(invalid());
        }
        let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
        encoder.write_all(raw)?;
        let packed = encoder.finish()?;
        if packed.len() > 8388608 {
            return Err(invalid());
        }
        let mut bytes = Vec::with_capacity(16 + packed.len());
        bytes.extend(self.magic);
        bytes.push(*self.versions.end());
        for field in [packed.len() as u32, count, crc32fast::hash(&packed)] {
            bytes.extend(field.to_be_bytes())
        }
        bytes.extend(packed);
        Ok(bytes)
    }
}
pub fn archive(mut target: impl io::Write + io::Seek, files: &[(&str, &[u8])]) -> io::Result<()> {
    use std::io::Write;
    let mut out = zip::ZipWriter::new(&mut target);
    for &(name, data) in files {
        out.start_file(
            name,
            zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Stored),
        )?;
        out.write_all(data)?;
    }
    out.finish()?;
    Ok(())
}
#[test]
fn does_not_write_unreadable_blocks() {
    assert!(TEST.encode(&[1], 0).is_err());
    assert!(TEST.encode(&[1], 100001).is_err());
}

#[test]
fn survives_a_torn_tail() {
    let mut bytes = TEST.encode(b"valid", 1).unwrap();
    bytes.extend_from_slice(b"TST\x03");
    let mut count = 0;
    let result = TEST.read_blocks(bytes.as_slice(), |_, _, raw| {
        count += 1;
        assert_eq!(raw.len(), 5);
        Ok(())
    });
    assert!(result.is_err() && count == 1)
}
