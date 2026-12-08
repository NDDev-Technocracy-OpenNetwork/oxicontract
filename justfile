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
    cargo clippy --locked --workspace --no-default-features --all-targets -- -D warnings
    cargo nextest run --locked --workspace --no-default-features
    cargo test --locked --workspace --no-default-features --doc
    cargo clippy --locked --workspace --all-features --all-targets -- -D warnings
    cargo nextest run --locked --workspace --all-features
    cargo test --locked --workspace --all-features --doc

# Build the full workspace in release mode.
build:
    cargo build --locked --release --workspace --all-features

# Check the workspace, build docs, and verify each crate package is under 1 MiB.
verify: check test build
    RUSTDOCFLAGS="--cfg docsrs -D warnings" cargo doc --locked --workspace --all-features --no-deps
    # Cargo's staging registry requires the original source for unpublished workspace dependencies.
    cargo_home=$(printenv CARGO_HOME || printf '%s/.cargo' "$HOME"); \
        if grep -Eqs '^[[:space:]]*replace-with[[:space:]]*=' "$cargo_home/config" "$cargo_home/config.toml" .cargo/config .cargo/config.toml; then \
            workspace=$PWD; scratch=$(mktemp -d /tmp/oxicontract-package.XXXXXX); trap 'rmdir -- "$scratch"' EXIT; \
            if command -v rustup >/dev/null; then RUSTUP_TOOLCHAIN=$(rustup show active-toolchain | cut -d ' ' -f 1); export RUSTUP_TOOLCHAIN; fi; \
            cd "$scratch"; CARGO_HOME="$workspace/target/package-cargo" cargo package --locked --workspace --manifest-path "$workspace/Cargo.toml"; \
        else cargo package --locked --workspace; fi
    for crate in oxii18n oxipii oxicontract; do archives=(target/package/"$crate"-*.crate); (( ${#archives[@]} == 1 )) && [[ -f "${archives[0]}" ]] || { printf 'Expected one .crate archive for %s.\n' "$crate" >&2; exit 1; }; archive="${archives[0]}"; bytes=$(wc -c < "$archive"); printf '%s %s bytes\n' "$archive" "$bytes"; (( bytes < 1048576 )) || { printf '%s must be smaller than 1 MiB.\n' "$archive" >&2; exit 1; }; done
    cargo run --locked --release -p oxicontract --example throughput
