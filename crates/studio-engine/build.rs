//! Sets the Windows/macOS executable stack size required by Horizon's guest stack policy
//! (`vendor/horizon/packaging/executable_link.rs`).
#[path = "../../vendor/horizon/packaging/executable_link.rs"]
mod executable_link;

fn main() {
    println!("cargo:rerun-if-changed=../../vendor/horizon/packaging/executable_link.rs");
    println!("cargo:rerun-if-changed=../../vendor/horizon/crates/horizon-guest-stack/src/guest_stack_constants.rs");
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    for arg in executable_link::arguments(&target_os, &target_env) {
        println!("cargo:rustc-link-arg-bin=studio-engine={arg}");
    }
}
