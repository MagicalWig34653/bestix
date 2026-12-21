// New or changed migrations trigger a rebuild (sqlx::migrate! embeds them at build time).
fn main() {
    println!("cargo:rerun-if-changed=migrations");
}
