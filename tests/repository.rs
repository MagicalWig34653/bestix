//! What the public repository must not contain.

use std::path::Path;

#[test]
fn no_maintenance_reports_in_the_repository() {
    let reports = Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/pflege");
    assert!(
        !reports.exists(),
        "maintenance reports belong on the task card, not in this public repository"
    );
}

#[test]
fn the_decision_log_names_no_person() {
    let log = include_str!("../docs/entscheidungen.md");
    let named = log
        .split(|c: char| !c.is_alphanumeric())
        .any(|word| word == "Lino" || word == "Linos");
    assert!(!named, "name the role, not the person");
}
