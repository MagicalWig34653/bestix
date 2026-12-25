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
