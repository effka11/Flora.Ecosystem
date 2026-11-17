//! Checked-in codegen discipline: the generator is deterministic and its bytes are what the
//! repository contains (`schema-diff`, `documents/plan/w0b-scaffold-plan.md` §1.2, §1.4).

use flora_contracts_schema::schema;

#[test]
fn generation_is_deterministic() {
    let first = schema::render_outputs().expect("first render");
    let second = schema::render_outputs().expect("second render");

    assert_eq!(first.len(), second.len());
    for (left, right) in first.iter().zip(&second) {
        assert_eq!(left.path, right.path);
        assert_eq!(left.contents, right.contents, "{} is not stable", left.path);
    }
}

#[test]
fn checked_in_codegen_matches_the_generator() {
    schema::generate(true).expect("schema-diff: checked-in artifacts must match the generator");
}
