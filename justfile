set default-list := true

alias c := check
alias t := test

[group('dev')]
check:
    @echo ">> fmt"
    @cargo fmt --all -- --check
    @echo ">> clippy"
    @cargo clippy --workspace --all-targets --all-features -- -D warnings
    @echo ">> test"
    @just test

[group('dev')]
test package="":
    @RUST_BACKTRACE=1 cargo test {{ if package == "" { "--workspace" } else { "-p " + package } }} --all-features
