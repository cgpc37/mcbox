# Contributing to MCBOX

Thank you for your interest in contributing to **MCBOX**! Whether you are fixing a bug, adding a Blockbench rigging feature, improving a studio panel, or extending the ACP/MCP bridge, your contributions are welcome.

## Ground Rules

1. **Zero Mojang or Third-Party Mod Assets/Code (Strict Clean-Room)**: Never commit `.jar` files, Minecraft textures, vanilla sounds, `.local/prepared-*` directories, Mojang code/assets, or third-party mod code, decompiled bytecode, textures, models, or sounds. All mod compatibility features must be clean-room runtime adapters requiring the user to supply the original base mod `.jar` downloaded from its official source. All assets bundled in `assets/` must be original or permissively licensed.
2. **Safe Rust Only**: Crates in this workspace use `#![forbid(unsafe_code)]` where applicable. Keep changes idiomatic and free of warnings.
3. **Separate `vendor/horizon` Submodule History**: `vendor/horizon` is linked as an LGPL-3.0 Git submodule ([`cgpc37/mcbox-horizon`](https://github.com/cgpc37/mcbox-horizon)). Keep MCBOX studio changes in the root repository and Horizon bridge patches cleanly isolated in `vendor/horizon`.

## Development Workflow

```bash
# Fast incremental build (recommended during development)
cargo build --profile fast --ignore-rust-version -p studio-engine --bin studio-engine

# Lint affected crates with zero warnings
cargo clippy --ignore-rust-version --no-deps -p studio-rigging -p studio-timeline -p studio-editor -p studio-engine --all-targets -- -D warnings

# Run workspace unit tests
cargo test --ignore-rust-version -p studio-rigging -p studio-timeline -p studio-editor -p studio-world -p studio-gameplay -p studio-logic
```

> **Tip:** Prefer `--profile fast` over default debug builds when iterating on `studio-engine` to keep link times fast and avoid large `.pdb` artifacts in `target/debug/`.

## Pull Request Checklist

- [ ] Code compiles cleanly with `--profile fast --ignore-rust-version`.
- [ ] `cargo clippy -- -D warnings` passes on modified crates.
- [ ] Unit tests pass (and new behavior includes targeted unit or headless UI tests).
- [ ] Visual/UI changes have been verified in the live GPU viewport or via `studio.capture_viewport`.
- [ ] No `.local/`, `target/`, `.jar`, or temporary debug files are staged.
