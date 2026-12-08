set shell := ["bash", "-euo", "pipefail", "-c"]

# List available commands.
default:
    @just --list

# Fetch locked crate sources and advisory databases.
setup:
    cargo fetch --locked
    cargo deny --locked fetch all

# Check formatting, workflows, and dependencies.
check:
    just --fmt --check
    cargo fmt --all -- --check
    actionlint
    zizmor --offline --no-progress .github/workflows
    cargo deny --frozen check
    cargo shear --locked --offline --deny-warnings
    git diff --check

# Format recipes and Rust sources.
fix:
    just --fmt
    cargo fmt --all

# Lint and run unit, integration, and documentation tests.
test:
    cargo clippy --locked --workspace --all-features --all-targets -- -D warnings
    cargo nextest run --locked --workspace --all-features
    cargo test --locked --workspace --all-features --doc

# Build the full workspace in release mode.
build:
    cargo build --locked --release --workspace --all-features

# Check the workspace, build docs, and verify the crate package is under 1 MiB.
verify: check test build
    RUSTDOCFLAGS="--cfg docsrs -D warnings" cargo doc --locked --workspace --all-features --no-deps
    cargo package --locked --workspace
    test "$(wc -c < target/package/oxii18n-0.1.0.crate)" -lt 1048576
