//! `flora-contracts-schema` — contract-schema producer CLI (`next_architecture.md` §5).
//!
//! ```text
//! flora-contracts-schema check             # contract-schema: schema well-formedness + fixtures
//! flora-contracts-schema generate          # rewrite artifacts/contracts + checked-in Rust
//! flora-contracts-schema generate --check  # schema-diff: fail when checked-in bytes drifted
//! ```
//!
//! Both jobs are implemented here in P1-1 and wired into CI in P1-10
//! (`documents/plan/w0b_scaffold_plan.md` §1.4, §3).

use std::process::ExitCode;

use flora_contracts_schema::schema;

const USAGE: &str = "\
usage:
  flora-contracts-schema check             validate artifacts/contracts schemas and bridge fixtures
  flora-contracts-schema generate          rewrite artifacts/contracts and the checked-in Rust codegen
  flora-contracts-schema generate --check  fail when checked-in artifacts differ from generator output

check               -> `contract-schema` job
generate --check    -> `schema-diff` job (documents/plan/w0b_scaffold_plan.md 1.4)";

fn main() -> ExitCode {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let command = args.iter().map(String::as_str).collect::<Vec<_>>();

    let result = match command.as_slice() {
        ["check"] => schema::check(),
        ["generate"] => schema::generate(false),
        ["generate", "--check"] => schema::generate(true),
        ["help"] | ["--help"] | ["-h"] => {
            println!("{USAGE}");
            Ok(())
        }
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error:#}");
            ExitCode::FAILURE
        }
    }
}
