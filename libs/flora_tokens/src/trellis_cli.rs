//! `flora-tokens-trellis`: validates the placement SoT, compares
//! frame-relative conformance measurements and checks generated drift.
//!
//! Subcommands:
//!
//! - `validate --root <path>` prints `surface: box: CODE: message` for every
//!   edge-law violation and exits `1` when any exist, `2` on read/schema errors;
//! - `conformance --root <path> --measurements <file>` resolves the measured
//!   surface and prints `MISSING`/`UNEXPECTED`/`EDGE` mismatches with zero
//!   tolerance, exiting `1` on mismatches and `2` when the layout or file is
//!   missing;
//! - `drift --root <path>` compares the in-memory artifacts with
//!   `libs/flora_tokens/generated/trellis.*`, exiting `1` on the first stale
//!   file and `2` on read/schema errors.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use flora_tokens::{
    MeasurementsDoc, TrellisError, generate_trellis_css, generate_trellis_kotlin,
    generate_trellis_swift, load_trellis,
};
use flora_trellis::{Mismatch, MismatchKind, Rect, compare_conformance, resolve};

const USAGE: &str = "usage: flora-tokens-trellis validate --root <path>\n       flora-tokens-trellis conformance --root <path> --measurements <file>\n       flora-tokens-trellis drift --root <path>";

/// Parsed command line.
enum Command {
    /// Validate every authored layout.
    Validate {
        /// Repository root that contains `design/`.
        root: PathBuf,
    },
    /// Compare a measurements file with the resolved layout.
    Conformance {
        /// Repository root that contains `design/`.
        root: PathBuf,
        /// Measurements JSON file.
        measurements: PathBuf,
    },
    /// Compare generated artifacts with the checked-in files.
    Drift {
        /// Repository root that contains `design/`.
        root: PathBuf,
    },
}

fn main() -> ExitCode {
    match parse_args(std::env::args().skip(1)) {
        Ok(Command::Validate { root }) => validate(&root),
        Ok(Command::Conformance { root, measurements }) => conformance(&root, &measurements),
        Ok(Command::Drift { root }) => drift(&root),
        Err(message) => {
            eprintln!("{message}");
            ExitCode::from(2)
        }
    }
}

fn validate(root: &Path) -> ExitCode {
    match load_trellis(root) {
        Ok(sources) => {
            println!(
                "trellis validate: {} layout(s), 0 violation(s)",
                sources.layouts.len()
            );
            ExitCode::SUCCESS
        }
        Err(TrellisError::Violations {
            layouts,
            violations,
        }) => {
            for violation in &violations {
                println!("{violation}");
            }
            println!(
                "trellis validate: {layouts} layout(s), {} violation(s)",
                violations.len()
            );
            ExitCode::from(1)
        }
        Err(error) => {
            eprintln!("trellis validate: {error}");
            ExitCode::from(2)
        }
    }
}

fn conformance(root: &Path, measurements_path: &Path) -> ExitCode {
    let measurements = match read_measurements(measurements_path) {
        Ok(measurements) => measurements,
        Err(error) => {
            eprintln!("trellis conformance: {error}");
            return ExitCode::from(2);
        }
    };
    let sources = match load_trellis(root) {
        Ok(sources) => sources,
        Err(error) => {
            eprintln!("trellis conformance: {error}");
            return ExitCode::from(2);
        }
    };
    let platform = measurements.platform();
    let Some(layout) = sources.layout(platform, &measurements.surface) else {
        eprintln!(
            "trellis conformance: no layout for {platform:?} / {}",
            measurements.surface
        );
        return ExitCode::from(2);
    };
    let resolved = match resolve(layout, measurements.k) {
        Ok(resolved) => resolved,
        Err(violations) => {
            for violation in &violations {
                let box_id = violation.box_id.as_deref().unwrap_or("-");
                println!(
                    "{}: {box_id}: {:?}: {}",
                    layout.surface, violation.code, violation.message
                );
            }
            eprintln!(
                "trellis conformance: {platform:?} / {} does not resolve at k={}",
                measurements.surface, measurements.k
            );
            return ExitCode::from(2);
        }
    };

    let mismatches = compare_conformance(&resolved, &measurements.measured_boxes());
    for mismatch in &mismatches {
        println!("{}", format_mismatch(mismatch));
    }
    println!(
        "trellis conformance: {} / {} k={}: {} mismatch(es)",
        measurements.platform,
        measurements.surface,
        measurements.k,
        mismatches.len()
    );
    if mismatches.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}

fn drift(root: &Path) -> ExitCode {
    let sources = match load_trellis(root) {
        Ok(sources) => sources,
        Err(error) => {
            eprintln!("trellis drift: {error}");
            return ExitCode::from(2);
        }
    };
    let artifacts = [
        (
            "libs/flora_tokens/generated/trellis.css",
            generate_trellis_css(&sources),
        ),
        (
            "libs/flora_tokens/generated/trellis.kt",
            generate_trellis_kotlin(&sources),
        ),
        (
            "libs/flora_tokens/generated/trellis.swift",
            generate_trellis_swift(&sources),
        ),
    ];
    for (path, expected) in artifacts {
        // EOL is not part of the artifact: a Windows checkout may show CRLF
        // where the generator always writes LF (the parity test normalizes too).
        let checked_in = match std::fs::read_to_string(root.join(path)) {
            Ok(text) => text.replace("\r\n", "\n"),
            Err(error) => {
                eprintln!("trellis drift: {path}: {error}");
                return ExitCode::from(2);
            }
        };
        if checked_in != expected {
            println!(
                "trellis drift: {path} is stale; run `cargo run -p flora-tokens --bin flora-tokens-generate`"
            );
            return ExitCode::from(1);
        }
    }
    println!("trellis drift ok");
    ExitCode::SUCCESS
}

fn read_measurements(path: &Path) -> Result<MeasurementsDoc, String> {
    let text =
        std::fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
    serde_json::from_str(&text).map_err(|error| format!("{}: {error}", path.display()))
}

fn format_mismatch(mismatch: &Mismatch) -> String {
    match mismatch.kind {
        MismatchKind::MissingMeasurement => format!(
            "{}: MISSING expected={}",
            mismatch.box_id,
            format_rect(mismatch.expected)
        ),
        MismatchKind::UnexpectedMeasurement => format!(
            "{}: UNEXPECTED actual={}",
            mismatch.box_id,
            format_rect(mismatch.actual)
        ),
        MismatchKind::EdgeMismatch => format!(
            "{}: EDGE expected={} actual={}",
            mismatch.box_id,
            format_rect(mismatch.expected),
            format_rect(mismatch.actual)
        ),
    }
}

fn format_rect(rect: Option<Rect>) -> String {
    match rect {
        Some(rect) => format!(
            "({},{},{},{})",
            rect.left, rect.top, rect.right, rect.bottom
        ),
        None => "none".to_owned(),
    }
}

fn parse_args(args: impl Iterator<Item = String>) -> Result<Command, String> {
    let mut args = args;
    let Some(command) = args.next() else {
        return Err(USAGE.to_owned());
    };
    match command.as_str() {
        "validate" => {
            let root = parse_path_option(args, "--root")?.unwrap_or_else(|| PathBuf::from("."));
            Ok(Command::Validate { root })
        }
        "conformance" => {
            let mut root = None;
            let mut measurements = None;
            let mut args = args.peekable();
            while let Some(argument) = args.next() {
                match argument.as_str() {
                    "--root" => root = Some(PathBuf::from(next_value(&mut args, "--root")?)),
                    "--measurements" => {
                        measurements =
                            Some(PathBuf::from(next_value(&mut args, "--measurements")?));
                    }
                    other => return Err(format!("unknown argument `{other}`\n{USAGE}")),
                }
            }
            let measurements =
                measurements.ok_or_else(|| format!("missing --measurements\n{USAGE}"))?;
            Ok(Command::Conformance {
                root: root.unwrap_or_else(|| PathBuf::from(".")),
                measurements,
            })
        }
        "drift" => {
            let root = parse_path_option(args, "--root")?.unwrap_or_else(|| PathBuf::from("."));
            Ok(Command::Drift { root })
        }
        other => Err(format!("unknown command `{other}`\n{USAGE}")),
    }
}

fn parse_path_option(
    args: impl Iterator<Item = String>,
    option: &str,
) -> Result<Option<PathBuf>, String> {
    let mut value = None;
    let mut args = args.peekable();
    while let Some(argument) = args.next() {
        match argument.as_str() {
            name if name == option => value = Some(PathBuf::from(next_value(&mut args, option)?)),
            other => return Err(format!("unknown argument `{other}`\n{USAGE}")),
        }
    }
    Ok(value)
}

fn next_value(
    args: &mut std::iter::Peekable<impl Iterator<Item = String>>,
    option: &str,
) -> Result<String, String> {
    args.next()
        .ok_or_else(|| format!("missing value for {option}\n{USAGE}"))
}
