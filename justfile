set default-list := true

alias c := check
alias t := test

msrv-toolchain := "1.88.0"

[group('dev')]
check:
    @echo ">> fmt"
    @just fmt
    @echo ">> clippy"
    @just clippy
    @echo ">> test"
    @just test

[group('dev')]
fmt:
    @cargo fmt --package rmcp-codemode -- --check

[group('dev')]
clippy:
    @cargo clippy --locked --package rmcp-codemode --all-targets --all-features -- -D warnings

[group('dev')]
test package="rmcp-codemode":
    @RUST_BACKTRACE=1 cargo test --locked --package {{ package }} --all-features

[group('ci')]
test-features features="":
    @RUST_BACKTRACE=1 cargo test --locked --package rmcp-codemode --no-default-features --lib --tests {{ if features == "" { "" } else { "--features " + features } }}

[group('ci')]
msrv-update:
    @cargo +{{ msrv-toolchain }} generate-lockfile --manifest-path ci/msrv/Cargo.toml

[group('ci')]
msrv-check:
    @just msrv-update
    @cargo +{{ msrv-toolchain }} check --locked --manifest-path ci/msrv/Cargo.toml --all-features
    @cargo +{{ msrv-toolchain }} check --locked --manifest-path ci/msrv/Cargo.toml --no-default-features

[group('ci')]
test-search:
    @RUST_BACKTRACE=1 cargo test --locked --package rmcp-codemode --no-default-features --features search --lib --test search_bm25f

[group('ci')]
test-search-zh:
    @RUST_BACKTRACE=1 cargo test --locked --package rmcp-codemode --no-default-features --features search-zh --lib --test search_bm25f --test search_zh
