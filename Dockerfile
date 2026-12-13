FROM rust:1-bookworm AS builder
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
RUN cargo build --locked --release -p smokescreen-rs --bin smokescreen-rs \
    && strip target/release/smokescreen-rs

FROM debian:bookworm-slim
COPY --from=builder /src/target/release/smokescreen-rs /usr/local/bin/smokescreen-rs
WORKDIR /etc/smokescreen
USER 65532:65532
EXPOSE 4750
ENTRYPOINT ["/usr/local/bin/smokescreen-rs"]
CMD ["--config", "config.toml"]
