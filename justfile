default:
    @just --list

build:
    cargo build --locked --release --target wasm32-unknown-unknown
    wasm-bindgen --target web --out-dir dist --out-name checker target/wasm32-unknown-unknown/release/gowave_checker.wasm
    cp xray.schema.json dist/

check: build
    cargo fmt --check
    cargo clippy --locked --all-targets -- -D warnings
    cargo clippy --locked --target wasm32-unknown-unknown --all-targets -- -D warnings
    just --fmt --check

test: build
    cargo test --locked
    cargo test --locked --target wasm32-unknown-unknown --tests

fix:
    cargo fmt
    just --fmt
