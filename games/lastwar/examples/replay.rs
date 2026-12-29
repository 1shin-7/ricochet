use lastwar::journal;
fn main() -> std::io::Result<()> {
    let mut paths = 0;
    let mut failed = 0;
    for path in std::env::args_os().skip(1) {
        let stats = journal::replay(path.as_ref(), false)?;
        println!(
            "{}: paths={}, encoded={}, mismatches={}, max error={:.3e}",
            path.to_string_lossy(),
            stats.paths,
            stats.encoded,
            stats.mismatches,
            stats.max_error
        );
        paths += stats.paths;
        failed += stats.mismatches;
    }
    println!("traces={paths} mismatches={failed}");
    assert!(paths > 0 && failed == 0);
    Ok(())
}
