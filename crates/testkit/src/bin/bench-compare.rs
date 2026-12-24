//! The regression check of the nightly run: compares criterion's results of the current commit with
//! the baseline of an older one and fails on a regression (see `testkit::compare`).
//!
//! `bench-compare <criterion-folder> [--baseline <name>] [--threshold <fraction>] [--expect-comparison]
//! [--regressed-filter | --confirm <folder>]`; the defaults are `base` and 0.10. Prints a Markdown table; exits with 1
//! on a regression or an unreadable result, with 2 on a usage error. With `--expect-comparison` it also exits with 1 if
//! not one benchmark was compared: then the baseline shows nothing. `--regressed-filter` prints only the criterion filter that selects
//! the regressed benchmarks (nothing if none). `--confirm` reads the confirmation round from its folder (baseline
//! `again`): a regression counts only if it holds there too.

use std::path::PathBuf;
use std::process::ExitCode;

use testkit::compare::{
    AGAIN, Outcome, THRESHOLD, collect, confirmation_markdown, confirmed, markdown,
    regressed_filter,
};

fn main() -> ExitCode {
    let mut dir = None;
    let mut baseline = "base".to_owned();
    let mut threshold = THRESHOLD;
    let mut filter = false;
    let mut confirm: Option<PathBuf> = None;
    let mut expect_comparison = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--baseline" => match args.next() {
                Some(name) => baseline = name,
                None => return usage("--baseline needs a name"),
            },
            "--threshold" => match args.next().map(|t| t.parse::<f64>()) {
                Some(Ok(t)) => threshold = t,
                _ => return usage("--threshold needs a fraction, e.g. 0.1"),
            },
            "--regressed-filter" => filter = true,
            "--expect-comparison" => expect_comparison = true,
            "--confirm" => match args.next() {
                Some(folder) => confirm = Some(PathBuf::from(folder)),
                None => return usage("--confirm needs the folder of the confirmation round"),
            },
            _ if dir.is_none() => dir = Some(PathBuf::from(arg)),
            _ => return usage(&format!("unexpected argument `{arg}`")),
        }
    }
    let Some(dir) = dir else {
        return usage("give criterion's output folder");
    };
    let rows = match collect(&dir, &baseline) {
        Ok(rows) => rows,
        Err(err) => {
            eprintln!("cannot read {}: {err}", dir.display());
            return ExitCode::FAILURE;
        }
    };
    if filter {
        if let Some(filter) = regressed_filter(&rows, threshold) {
            println!("{filter}");
        }
        return ExitCode::SUCCESS;
    }
    let again = match &confirm {
        Some(folder) => match collect(folder, AGAIN) {
            Ok(again) => Some(again),
            Err(err) => {
                eprintln!("cannot read {}: {err}", folder.display());
                return ExitCode::FAILURE;
            }
        },
        None => None,
    };
    print!("{}", markdown(&rows, threshold));
    if let Some(again) = &again {
        print!(
            "\nMeasured again in the other order:\n\n{}",
            confirmation_markdown(&rows, again, threshold)
        );
    }
    let regressions = rows
        .iter()
        .filter(|row| match &again {
            Some(again) => confirmed(row, again, threshold),
            None => row.regressed(threshold),
        })
        .count();
    let unreadable = rows
        .iter()
        .filter(|row| matches!(row.outcome, Outcome::Unreadable { .. }))
        .count();
    let compared = rows
        .iter()
        .filter(|row| matches!(row.outcome, Outcome::Compared { .. }))
        .count();
    println!(
        "\n{} benchmarks, {compared} compared with `{baseline}`, {regressions} regressed by more than {:.0} %, \
         {unreadable} unreadable.",
        rows.len(),
        threshold * 100.0
    );
    let nothing = expect_comparison && compared == 0;
    if nothing {
        println!(
            "\nNothing was compared with `{baseline}`: this run shows no regression and rules none out."
        );
    }
    if regressions + unreadable > 0 || nothing {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

fn usage(message: &str) -> ExitCode {
    eprintln!(
        "{message}\nusage: bench-compare <criterion-folder> [--baseline <name>] [--threshold <fraction>] \
         [--expect-comparison] [--regressed-filter | --confirm <folder>]"
    );
    ExitCode::from(2)
}
