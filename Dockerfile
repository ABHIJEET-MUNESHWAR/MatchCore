# syntax=docker/dockerfile:1

# ---- Build stage ----
FROM rust:1.89-slim AS builder
WORKDIR /app

# Cache dependencies first.
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
RUN cargo build --release --bin matchcore-node

# ---- Runtime stage ----
FROM debian:bookworm-slim AS runtime
RUN groupadd --gid 10001 matchcore \
    && useradd --uid 10001 --gid 10001 --no-create-home --shell /usr/sbin/nologin matchcore
COPY --from=builder /app/target/release/matchcore-node /usr/local/bin/matchcore-node
USER 10001:10001
EXPOSE 8080
ENV MATCHCORE_ADDR=0.0.0.0:8080
ENTRYPOINT ["/usr/local/bin/matchcore-node"]
CMD ["serve"]
