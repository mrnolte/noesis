//! The exit status of `bench-compare`, which decides whether the nightly run fails.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// A temporary folder for one test, removed when dropped.
struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Dir {
        let dir = std::env::temp_dir().join(format!(
            "noesis-bench-compare-{name}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("{e}"));
        Dir(dir)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Writes a whole measurement of `diff/pizza` into `root`, as criterion does: `which` is `new` or `base`.
fn measurement(root: &Path, which: &str) -> PathBuf {
    let dir = root.join("diff").join("pizza").join(which);
    fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("{e}"));
    fs::write(dir.join("benchmark.json"), r#"{"full_id":"diff/pizza"}"#)
        .unwrap_or_else(|e| panic!("{e}"));
    fs::write(
        dir.join("estimates.json"),
        r#"{"median":{"point_estimate":1e6,"confidence_interval":{"confidence_level":0.95,"lower_bound":9e5,"upper_bound":1.1e6}}}"#,
    )
    .unwrap_or_else(|e| panic!("{e}"));
    dir
}

fn compare(root: &Path, options: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_bench-compare"))
        .arg(root)
        .args(options)
        .output()
        .unwrap_or_else(|e| panic!("{e}"))
}

#[test]
fn a_benchmark_of_one_commit_alone_passes() {
    for (which, result) in [
        ("new", "new, not compared"),
        ("base", "only in the old commit"),
    ] {
        let dir = Dir::new(&format!("alone-{which}"));
        measurement(&dir.0, which);
        let output = compare(&dir.0, &[]);
        let text = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success(), "{text}");
        assert!(text.contains(result), "{text}");
    }
}

#[test]
fn a_measurement_without_its_values_fails_the_comparison() {
    for which in ["new", "base"] {
        for damaged in [false, true] {
            let dir = Dir::new(&format!("broken-{which}-{damaged}"));
            let values = measurement(&dir.0, which).join("estimates.json");
            if damaged {
                fs::write(&values, "{").unwrap();
            } else {
                fs::remove_file(&values).unwrap();
            }
            let output = compare(&dir.0, &[]);
            let text = String::from_utf8_lossy(&output.stdout);
            assert_eq!(output.status.code(), Some(1), "{which}: {text}");
            assert!(text.contains("**unreadable**"), "{which}: {text}");
        }
    }
}

#[test]
fn a_comparison_that_compared_nothing_fails_where_one_is_expected() {
    let dir = Dir::new("nothing");
    measurement(&dir.0, "new");
    let output = compare(&dir.0, &["--expect-comparison"]);
    let text = String::from_utf8_lossy(&output.stdout);
    assert_eq!(output.status.code(), Some(1), "{text}");
    assert!(text.contains("Nothing was compared with `base`"), "{text}");

    measurement(&dir.0, "base");
    let change = dir.0.join("diff").join("pizza").join("change");
    fs::create_dir_all(&change).unwrap();
    fs::write(
        change.join("estimates.json"),
        r#"{"median":{"point_estimate":0.01,"confidence_interval":{"confidence_level":0.95,"lower_bound":0.0,"upper_bound":0.02}}}"#,
    )
    .unwrap();
    let output = compare(&dir.0, &["--expect-comparison"]);
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "{text}");
    assert!(text.contains("1 compared with `base`"), "{text}");
}
