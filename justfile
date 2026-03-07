build:
    cargo build --workspace

test:
    cargo test --workspace

clippy:
    cargo clippy --workspace

fmt:
    cargo fmt --all

run-server:
    cargo run -p chevron_server

run-client:
    cargo run -p chevron_client

run-cli:
    cargo run -p chevron_ai --bin cli_sim

simulate *ARGS:
    cargo run -p chevron_ai --bin simulate -- {{ARGS}}
