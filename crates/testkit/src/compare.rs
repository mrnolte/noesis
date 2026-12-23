//! The regression check of the nightly run: the benchmarks of the commit of the last green
//! run are measured with `--save-baseline <name>`, then those of the current commit with `--baseline-lenient
//! <name>`, on the same runner. Criterion then holds for each benchmark the folders `<name>/` (old commit), `new/`
//! (current commit) and `change/` (the relative change). [`collect`] reads them; a benchmark has regressed when its
//! median is more than the threshold slower **and** the whole confidence interval of the change lies above it
//! ([`is_regression`]). The binary `bench-compare` prints the table and fails on a regression.
//!
//! Before the current commit is measured, the `new/` folders of the old commit are removed (`ci/bench-ab.sh`), so
//! that `new/` holds only what the current commit measured.

use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::Value;

/// A regression is a change of the median by more than this fraction (10 %).
pub const THRESHOLD: f64 = 0.10;

/// A relative change with its confidence interval, as fractions (`0.1` is 10 % slower).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Change {
    /// The estimate.
    pub point: f64,
    /// Lower bound of the confidence interval.
    pub lower: f64,
    /// Upper bound of the confidence interval.
    pub upper: f64,
    /// The confidence level, e.g. `0.95`.
    pub level: f64,
}

/// What the check found for one benchmark.
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// Measured in both commits.
    Compared {
        /// The median time of the current commit in nanoseconds.
        median_ns: f64,
        /// The change of the median against the old commit.
        change: Change,
    },
    /// Only in the current commit (new, or skipped in the old one): reported, not compared.
    New {
        /// The median time in nanoseconds.
        median_ns: f64,
    },
    /// Only in the old commit (removed, renamed, or skipped now, e.g. GO not fetched): reported. A measurement of the
    /// current commit that began and has no values is [`Outcome::Unreadable`], not this.
    Missing,
    /// Measured in both commits, but criterion wrote no comparison.
    NotCompared {
        /// The median time of the current commit in nanoseconds.
        median_ns: f64,
    },
    /// A file of the benchmark cannot be read, or a measurement that began, of either commit, has no values.
    Unreadable {
        /// What went wrong.
        reason: String,
    },
}

/// One benchmark and its outcome.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// The benchmark id, e.g. `load/parse/pizza.ttl`.
    pub id: String,
    /// What the check found.
    pub outcome: Outcome,
}

impl Row {
    /// Whether the benchmark regressed beyond `threshold`.
    pub fn regressed(&self, threshold: f64) -> bool {
        match &self.outcome {
            Outcome::Compared { change, .. } => is_regression(change, threshold),
            _ => false,
        }
    }
}

/// Whether `change` is a regression: the median is more than `threshold` slower and so is the lower bound of its
/// confidence interval, so that noise of the shared runner does not fail the run.
pub fn is_regression(change: &Change, threshold: f64) -> bool {
    change.point > threshold && change.lower > threshold
}

/// The baseline name of the confirmation round: the regressed benchmarks are measured again in the other order, the
/// current commit first (saved under this name), then the old one against it. A runner that grows slower or faster
/// during the run shifts the two rounds in opposite directions; a regression that holds in both is the code's.
pub const AGAIN: &str = "again";

/// `change`, the change of one commit against another, as the change of the other against the one.
pub fn inverted(change: &Change) -> Change {
    let other = |c: f64| 1.0 / (1.0 + c) - 1.0;
    Change {
        point: other(change.point),
        lower: other(change.upper),
        upper: other(change.lower),
        level: change.level,
    }
}

/// The change of the current commit against the old one in the confirmation round `again`, if it was compared.
fn again_change(id: &str, again: &[Row]) -> Option<Change> {
    match &again.iter().find(|a| a.id == id)?.outcome {
        Outcome::Compared { change, .. } => Some(inverted(change)),
        _ => None,
    }
}

/// Whether `row` regressed beyond `threshold` and so it did in the confirmation round `again` ([`AGAIN`]); a
/// benchmark that was not compared again stays a regression.
pub fn confirmed(row: &Row, again: &[Row], threshold: f64) -> bool {
    row.regressed(threshold)
        && again_change(&row.id, again).is_none_or(|change| is_regression(&change, threshold))
}

/// The criterion filter (a regular expression over benchmark ids) that selects the benchmarks of `rows` that
/// regressed beyond `threshold`; `None` if none did.
pub fn regressed_filter(rows: &[Row], threshold: f64) -> Option<String> {
    let ids: Vec<String> = rows
        .iter()
        .filter(|row| row.regressed(threshold))
        .map(|row| {
            row.id.chars().fold(String::new(), |mut out, c| {
                if r"\.+*?()|[]{}^$".contains(c) {
                    out.push('\\');
                }
                out.push(c);
                out
            })
        })
        .collect();
    (!ids.is_empty()).then(|| format!("^({})$", ids.join("|")))
}

/// The regressed benchmarks of `rows` with their change in the confirmation round `again`, as a Markdown table.
pub fn confirmation_markdown(rows: &[Row], again: &[Row], threshold: f64) -> String {
    let mut out = String::from(
        "| Benchmark | Change | Change, current commit measured first | Result |\n| --- | --- | --- | --- |\n",
    );
    for row in rows.iter().filter(|row| row.regressed(threshold)) {
        let Outcome::Compared { change, .. } = &row.outcome else {
            continue;
        };
        let second = again_change(&row.id, again);
        let result = if confirmed(row, again, threshold) {
            "**regression**"
        } else {
            "drift"
        };
        let _ = writeln!(
            out,
            "| `{}` | {} | {} | {result} |",
            row.id,
            percent(change.point),
            second.map_or_else(|| "not measured".to_owned(), |c| percent(c.point)),
        );
    }
    out
}

/// Reads every benchmark below `dir` (criterion's output folder) that has results of the current commit (`new/`)
/// or of the old commit (`baseline/`), sorted by id.
pub fn collect(dir: &Path, baseline: &str) -> io::Result<Vec<Row>> {
    let mut found = Vec::new();
    walk(dir, baseline, &mut found)?;
    let mut rows: Vec<Row> = found.iter().map(|d| row(d, baseline)).collect();
    rows.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(rows)
}

/// The folders below `dir` that hold the results of one benchmark.
fn walk(dir: &Path, baseline: &str, found: &mut Vec<PathBuf>) -> io::Result<()> {
    if began(&dir.join("new"))? || began(&dir.join(baseline))? {
        found.push(dir.to_owned());
        return Ok(());
    }
    let mut children: Vec<PathBuf> = fs::read_dir(dir)?
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.path())
        .collect();
    children.sort();
    for child in children {
        if child.file_name().is_some_and(|n| n == "report") {
            continue;
        }
        walk(&child, baseline, found)?;
    }
    Ok(())
}

/// Whether `dir` holds a measurement, whole or not: criterion makes the folder first and then writes its files, no
/// folders. One with folders is a benchmark or a group that is called like that.
fn began(dir: &Path) -> io::Result<bool> {
    if !dir.is_dir() {
        return Ok(false);
    }
    for entry in fs::read_dir(dir)? {
        if entry?.file_type()?.is_dir() {
            return Ok(false);
        }
    }
    Ok(true)
}

/// The median time in nanoseconds of the measurement in `dir`; `None` if none began there.
fn measured(dir: &Path) -> Result<Option<f64>, String> {
    if !began(dir).map_err(|e| format!("{}: {e}", dir.display()))? {
        return Ok(None);
    }
    let median = estimate(&read(&dir.join("estimates.json"))?, "median")?;
    Ok(Some(median.point))
}

fn row(dir: &Path, baseline: &str) -> Row {
    let new = dir.join("new");
    let old = dir.join(baseline);
    let id = benchmark_id(&new)
        .or_else(|| benchmark_id(&old))
        .unwrap_or_else(|| dir.display().to_string());
    let outcome = match outcome(dir, &new, &old) {
        Ok(outcome) => outcome,
        Err(reason) => Outcome::Unreadable { reason },
    };
    Row { id, outcome }
}

fn outcome(dir: &Path, new: &Path, old: &Path) -> Result<Outcome, String> {
    // Both first: a broken baseline is no removed or new benchmark either.
    let (new, old) = (measured(new)?, measured(old)?);
    let Some(median_ns) = new else {
        return Ok(Outcome::Missing);
    };
    let change = dir.join("change");
    if began(&change).map_err(|e| format!("{}: {e}", change.display()))? {
        let change = estimate(&read(&change.join("estimates.json"))?, "median")?;
        return Ok(Outcome::Compared { median_ns, change });
    }
    Ok(match old {
        Some(_) => Outcome::NotCompared { median_ns },
        None => Outcome::New { median_ns },
    })
}

/// The `full_id` of the `benchmark.json` in `dir`.
fn benchmark_id(dir: &Path) -> Option<String> {
    let value = read(&dir.join("benchmark.json")).ok()?;
    value.get("full_id")?.as_str().map(str::to_owned)
}

fn read(file: &Path) -> Result<Value, String> {
    let text = fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("{}: {e}", file.display()))
}

/// The estimate `statistic` (`median`, `mean`) of a criterion `estimates.json`.
fn estimate(value: &Value, statistic: &str) -> Result<Change, String> {
    let number = |v: &Value, key: &str| {
        v.get(key)
            .and_then(Value::as_f64)
            .ok_or_else(|| format!("`{statistic}.{key}` missing"))
    };
    let estimate = value
        .get(statistic)
        .ok_or_else(|| format!("`{statistic}` missing"))?;
    let interval = estimate
        .get("confidence_interval")
        .ok_or_else(|| format!("`{statistic}.confidence_interval` missing"))?;
    Ok(Change {
        point: number(estimate, "point_estimate")?,
        lower: number(interval, "lower_bound")?,
        upper: number(interval, "upper_bound")?,
        level: number(interval, "confidence_level")?,
    })
}

/// A time in nanoseconds with a fitting unit.
pub fn format_ns(ns: f64) -> String {
    if ns >= 1e9 {
        format!("{:.2} s", ns / 1e9)
    } else if ns >= 1e6 {
        format!("{:.2} ms", ns / 1e6)
    } else if ns >= 1e3 {
        format!("{:.2} µs", ns / 1e3)
    } else {
        format!("{ns:.0} ns")
    }
}

fn percent(fraction: f64) -> String {
    format!("{:+.1} %", fraction * 100.0)
}

/// The rows as a Markdown table (for the job summary), regressions first.
pub fn markdown(rows: &[Row], threshold: f64) -> String {
    let mut sorted: Vec<&Row> = rows.iter().collect();
    sorted.sort_by_key(|row| !row.regressed(threshold));
    let mut out = String::from("| Benchmark | Median | Change | Confidence interval | Result |\n");
    out.push_str("| --- | --- | --- | --- | --- |\n");
    for row in sorted {
        let (median, change, interval, result) = match &row.outcome {
            Outcome::Compared { median_ns, change } => (
                format_ns(*median_ns),
                percent(change.point),
                format!(
                    "{} … {} ({:.0} %)",
                    percent(change.lower),
                    percent(change.upper),
                    change.level * 100.0
                ),
                if is_regression(change, threshold) {
                    "**regression**".to_owned()
                } else {
                    "ok".to_owned()
                },
            ),
            Outcome::New { median_ns } => (
                format_ns(*median_ns),
                String::new(),
                String::new(),
                "new, not compared".to_owned(),
            ),
            Outcome::NotCompared { median_ns } => (
                format_ns(*median_ns),
                String::new(),
                String::new(),
                "no comparison written".to_owned(),
            ),
            Outcome::Missing => (
                String::new(),
                String::new(),
                String::new(),
                "only in the old commit".to_owned(),
            ),
            Outcome::Unreadable { reason } => (
                String::new(),
                String::new(),
                String::new(),
                format!("**unreadable**: {reason}"),
            ),
        };
        let _ = writeln!(
            out,
            "| `{}` | {median} | {change} | {interval} | {result} |",
            row.id
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A temporary folder for one test, removed when dropped.
    struct Dir(PathBuf);

    impl Dir {
        fn new(name: &str) -> Dir {
            let dir =
                std::env::temp_dir().join(format!("noesis-compare-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Dir(dir)
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn estimates(point: f64, lower: f64, upper: f64) -> String {
        let estimate = format!(
            r#"{{"confidence_interval":{{"confidence_level":0.95,"lower_bound":{lower},"upper_bound":{upper}}},"point_estimate":{point},"standard_error":0.01}}"#
        );
        format!(r#"{{"mean":{estimate},"median":{estimate}}}"#)
    }

    /// Writes the results of benchmark `id` into `root` as criterion does: `which` is `new` or `base`.
    fn result(root: &Path, id: &str, which: &str, median_ns: f64) {
        let dir = root.join(id).join(which);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("benchmark.json"),
            format!(r#"{{"group_id":"g","full_id":"{id}","directory_name":"{id}"}}"#),
        )
        .unwrap();
        fs::write(
            dir.join("estimates.json"),
            estimates(median_ns, median_ns * 0.9, median_ns * 1.1),
        )
        .unwrap();
    }

    fn change(root: &Path, id: &str, point: f64, lower: f64, upper: f64) {
        let dir = root.join(id).join("change");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("estimates.json"), estimates(point, lower, upper)).unwrap();
    }

    fn compared(root: &Path, id: &str, point: f64, lower: f64, upper: f64) {
        result(root, id, "base", 1e6);
        result(root, id, "new", 1e6 * (1.0 + point));
        change(root, id, point, lower, upper);
    }

    #[test]
    fn nfr_ci_regression_fails() {
        let dir = Dir::new("regression");
        compared(&dir.0, "command/add/pizza.ttl", 0.25, 0.15, 0.35);
        let rows = collect(&dir.0, "base").unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "command/add/pizza.ttl");
        assert!(rows[0].regressed(THRESHOLD));
        assert!(markdown(&rows, THRESHOLD).contains("**regression**"));
    }

    #[test]
    fn nfr_ci_noise_passes() {
        let dir = Dir::new("noise");
        // The median is 12 % slower, but the interval reaches below 10 %: noise of the shared runner.
        compared(&dir.0, "load/parse/ro.owl", 0.12, 0.04, 0.20);
        // Faster.
        compared(&dir.0, "load/parse/pizza.ttl", -0.3, -0.4, -0.2);
        let rows = collect(&dir.0, "base").unwrap();
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|row| !row.regressed(THRESHOLD)));
        assert!(!markdown(&rows, THRESHOLD).contains("regression"));
    }

    #[test]
    fn nfr_ci_new_benchmark_is_reported_not_compared() {
        let dir = Dir::new("new");
        result(&dir.0, "input/keystroke/mfg.ttl", "new", 2.5e6);
        let rows = collect(&dir.0, "base").unwrap();
        assert_eq!(
            rows,
            vec![Row {
                id: "input/keystroke/mfg.ttl".to_owned(),
                outcome: Outcome::New { median_ns: 2.5e6 },
            }]
        );
        let table = markdown(&rows, THRESHOLD);
        assert!(table.contains("2.50 ms") && table.contains("new, not compared"));
    }

    #[test]
    fn nfr_ci_missing_benchmark_is_reported() {
        let dir = Dir::new("missing");
        result(&dir.0, "open/go-closure", "base", 3.3e10);
        compared(&dir.0, "open/acme-mfg", 0.01, -0.02, 0.04);
        let rows = collect(&dir.0, "base").unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1].id, "open/go-closure");
        assert_eq!(rows[1].outcome, Outcome::Missing);
        assert!(rows.iter().all(|row| !row.regressed(THRESHOLD)));
        assert!(markdown(&rows, THRESHOLD).contains("only in the old commit"));
    }

    /// The only row of `root` is `diff/pizza` and unreadable.
    fn unreadable(root: &Path, what: &str) {
        let rows = collect(root, "base").unwrap();
        assert_eq!(rows.len(), 1, "{what}");
        assert_eq!(rows[0].id, "diff/pizza", "{what}");
        assert!(
            matches!(rows[0].outcome, Outcome::Unreadable { .. }),
            "{what}: {:?}",
            rows[0].outcome
        );
    }

    #[test]
    fn incomplete_current_measurement_is_unreadable() {
        for with_old in [false, true] {
            let dir = Dir::new("incomplete-current");
            result(&dir.0, "diff/pizza", "new", 1e6);
            if with_old {
                result(&dir.0, "diff/pizza", "base", 1e6);
            }
            let values = dir.0.join("diff/pizza/new/estimates.json");
            fs::write(&values, "{").unwrap();
            unreadable(&dir.0, "damaged values");
            fs::remove_file(&values).unwrap();
            unreadable(&dir.0, "no values");
        }
    }

    #[test]
    fn incomplete_baseline_measurement_is_unreadable() {
        for with_new in [false, true] {
            let dir = Dir::new("incomplete-baseline");
            result(&dir.0, "diff/pizza", "base", 1e6);
            if with_new {
                result(&dir.0, "diff/pizza", "new", 1e6);
            }
            let values = dir.0.join("diff/pizza/base/estimates.json");
            fs::write(&values, r#"{"mean":{}}"#).unwrap();
            unreadable(&dir.0, "damaged values");
            fs::remove_file(&values).unwrap();
            unreadable(&dir.0, "no values");
        }
    }

    #[test]
    fn a_measurement_that_only_began_is_not_dropped() {
        for which in ["new", "base"] {
            let dir = Dir::new("began");
            let folder = dir.0.join("diff").join("pizza").join(which);
            fs::create_dir_all(&folder).unwrap();
            for sample in [false, true] {
                if sample {
                    fs::write(folder.join("sample.json"), "{}").unwrap();
                }
                let rows = collect(&dir.0, "base").unwrap();
                assert_eq!(rows.len(), 1, "{which}");
                assert!(matches!(rows[0].outcome, Outcome::Unreadable { .. }));
            }
        }
        // A comparison that began and has no values is none.
        let dir = Dir::new("began-change");
        compared(&dir.0, "diff/pizza", 0.0, -0.01, 0.01);
        fs::remove_file(dir.0.join("diff/pizza/change/estimates.json")).unwrap();
        unreadable(&dir.0, "change");
    }

    #[test]
    fn a_benchmark_called_like_a_result_folder_is_found() {
        let dir = Dir::new("called-new");
        result(&dir.0, "tab/new/empty", "new", 1e6);
        let rows = collect(&dir.0, "base").unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "tab/new/empty");
        assert_eq!(rows[0].outcome, Outcome::New { median_ns: 1e6 });
    }

    #[test]
    fn nfr_ci_unreadable_estimates_are_reported() {
        let dir = Dir::new("unreadable");
        compared(&dir.0, "diff/pizza", 0.0, -0.01, 0.01);
        fs::write(dir.0.join("diff/pizza/change/estimates.json"), "{").unwrap();
        let rows = collect(&dir.0, "base").unwrap();
        assert!(matches!(rows[0].outcome, Outcome::Unreadable { .. }));
    }

    /// Writes the confirmation round of benchmark `id` into `root` as criterion does: the current commit saved as
    /// [`AGAIN`] first, the old one measured after it, and the change of the old one against the current one.
    fn again(root: &Path, id: &str, point: f64, lower: f64, upper: f64) {
        result(root, id, AGAIN, 1e6);
        result(root, id, "new", 1e6 * (1.0 + point));
        change(root, id, point, lower, upper);
    }

    #[test]
    fn a_regression_that_goes_away_with_the_order_of_the_runs_passes() {
        let (first, second) = (Dir::new("order-first"), Dir::new("order-again"));
        compared(&first.0, "reparse/map_spans/go-base.owl", 0.35, 0.27, 0.48);
        compared(&first.0, "command/add/pizza.ttl", 0.30, 0.25, 0.35);
        compared(&first.0, "load/parse/ro.owl", 0.01, -0.02, 0.04);
        // The current commit measured first: as fast as the old one in the first; in the second the old one is
        // 23 % faster, so the current one is 30 % slower again.
        again(
            &second.0,
            "reparse/map_spans/go-base.owl",
            0.02,
            -0.03,
            0.06,
        );
        again(&second.0, "command/add/pizza.ttl", -0.23, -0.26, -0.20);
        let rows = collect(&first.0, "base").unwrap();
        let again = collect(&second.0, AGAIN).unwrap();
        let held: Vec<&str> = rows
            .iter()
            .filter(|row| confirmed(row, &again, THRESHOLD))
            .map(|row| row.id.as_str())
            .collect();
        assert_eq!(held, ["command/add/pizza.ttl"]);
        let table = confirmation_markdown(&rows, &again, THRESHOLD);
        assert!(
            table.contains("`command/add/pizza.ttl` | +30.0 % | +29.9 % | **regression** |"),
            "{table}"
        );
        assert!(
            table.contains("`reparse/map_spans/go-base.owl` | +35.0 % | -2.0 % | drift |"),
            "{table}"
        );
        assert!(!table.contains("ro.owl"), "{table}");
    }

    #[test]
    fn a_regression_not_measured_again_stays_one() {
        let dir = Dir::new("not-again");
        compared(&dir.0, "command/add/pizza.ttl", 0.30, 0.25, 0.35);
        let rows = collect(&dir.0, "base").unwrap();
        assert!(confirmed(&rows[0], &[], THRESHOLD));
    }

    #[test]
    fn the_filter_selects_exactly_the_regressed_benchmarks() {
        let dir = Dir::new("filter");
        compared(&dir.0, "input/plan/turtle-1.2mb", 0.30, 0.25, 0.35);
        compared(&dir.0, "open/go-closure (x)", 0.40, 0.30, 0.50);
        compared(&dir.0, "load/parse/ro.owl", 0.12, 0.04, 0.20);
        let rows = collect(&dir.0, "base").unwrap();
        assert_eq!(
            regressed_filter(&rows, THRESHOLD).as_deref(),
            Some(r"^(input/plan/turtle-1\.2mb|open/go-closure \(x\))$")
        );
        let dir = Dir::new("filter-none");
        compared(&dir.0, "load/parse/ro.owl", 0.12, 0.04, 0.20);
        assert_eq!(
            regressed_filter(&collect(&dir.0, "base").unwrap(), THRESHOLD),
            None
        );
    }

    #[test]
    fn an_inverted_change_is_the_change_seen_from_the_other_commit() {
        let change = inverted(&Change {
            point: 0.25,
            lower: 0.2,
            upper: 0.3,
            level: 0.95,
        });
        let near = |a: f64, b: f64| (a - b).abs() < 1e-9;
        assert!(near(change.point, -0.2), "{change:?}");
        assert!(near(change.lower, 1.0 / 1.3 - 1.0), "{change:?}");
        assert!(near(change.upper, 1.0 / 1.2 - 1.0), "{change:?}");
        assert!(near(change.level, 0.95));
    }

    #[test]
    fn nfr_ci_format_ns() {
        assert_eq!(format_ns(512.0), "512 ns");
        assert_eq!(format_ns(29_000.0), "29.00 µs");
        assert_eq!(format_ns(27e6), "27.00 ms");
        assert_eq!(format_ns(1.25e10), "12.50 s");
    }
}
