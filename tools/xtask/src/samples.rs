use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    env,
    error::Error,
    fs,
    io::Read,
    path::{Path, PathBuf},
};

fn inventory(dir: &Path, paths: &mut BTreeSet<PathBuf>) -> Result<(), Box<dyn Error>> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        if kind.is_dir() {
            inventory(&entry.path(), paths)?;
        } else if kind.is_file() {
            paths.insert(entry.path());
        } else {
            return Err(format!("unexpected input {}", entry.path().display()).into());
        }
    }
    Ok(())
}

fn external(key: &str) -> Result<PathBuf, Box<dyn Error>> {
    let (variable, name) = key.split_once('/').unwrap_or((key, ""));
    let mut path =
        PathBuf::from(env::var_os(variable).ok_or_else(|| format!("missing {variable}"))?);
    if !name.is_empty() {
        path.push(name);
    }
    Ok(path)
}

pub fn verify(local_recordings: bool) -> Result<(), Box<dyn Error>> {
    let file = if local_recordings {
        "external"
    } else {
        "local"
    };
    let checks = fs::read_to_string(format!("tests/regression/{file}.sha256"))?;
    let mut files = BTreeSet::new();
    let mut digests = BTreeSet::new();
    if !local_recordings {
        inventory(test_data::data(), &mut files)?;
    }
    let mut count = 0;
    for line in checks.lines() {
        let (expected, name) = line.split_once("  ").ok_or("invalid manifest entry")?;
        let path = if local_recordings {
            external(name)?
        } else {
            let path = test_data::data().join(name);
            if !files.remove(&path) {
                return Err(format!("missing or repeated input {name}").into());
            }
            path
        };
        if !digests.insert(expected.to_ascii_lowercase()) {
            return Err(format!("duplicate input contents {name}").into());
        }
        let mut reader = fs::File::open(&path).map_err(|e| format!("{} {e}", path.display()))?;
        let mut hash = Sha256::new();
        let mut buf = [0u8; 65536];
        loop {
            let n = reader.read(&mut buf)?;
            if n == 0 {
                break;
            }
            hash.update(&buf[..n]);
        }
        if expected.len() != 64
            || !expected.is_ascii()
            || hash
                .finalize()
                .iter()
                .enumerate()
                .any(|(i, &b)| u8::from_str_radix(&expected[2 * i..2 * i + 2], 16) != Ok(b))
        {
            return Err(format!("changed input {name}").into());
        }
        count += 1;
    }
    if let Some(path) = files.first() {
        return Err(format!("unlisted input {}", path.display()).into());
    }
    if count == 0 {
        return Err("empty sample list".into());
    }
    println!("{file} verified {count} files");
    Ok(())
}
