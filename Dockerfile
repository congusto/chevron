# Build stage
FROM rust:slim AS builder
WORKDIR /app
COPY . .
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/local/cargo/git \
    --mount=type=cache,target=/app/target \
    cargo build --release -p chevron_server && \
    cp /app/target/release/chevron_server /chevron_server

# Runtime stage — minimal image, no Rust toolchain
FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y ca-certificates && rm -rf /var/lib/apt/lists/*
COPY --from=builder /chevron_server /usr/local/bin/chevron_server
EXPOSE 8080
CMD ["chevron_server"]
