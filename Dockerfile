# syntax=docker/dockerfile:1

FROM node:22-slim AS node-runtime

# ---- Development Target ----
FROM rust:1.100-trixie AS dev

COPY --from=node-runtime /usr/local/bin /usr/local/bin
COPY --from=node-runtime /usr/local/lib/node_modules /usr/local/lib/node_modules

RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates \
    curl \
    libpq-dev \
    libssl-dev \
    pkg-config \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /app

EXPOSE 8000

CMD ["cargo", "run", "--", "serve", "--host", "0.0.0.0", "--port", "8000"]

# ---- Production Builder Target ----
FROM dev AS builder

COPY package.json package-lock.json ./
RUN npm ci

COPY . .
ENV CARGO_BUILD_JOBS=2
RUN npm run build && cargo build --release

# ---- Production Runtime Target ----
# Matches rust:1.100-trixie base OS (Debian 13 trixie) for glibc compatibility
FROM debian:trixie-slim AS prod

RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates \
    curl \
    libpq5 \
    libssl3t64 \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --uid 1000 --create-home --shell /bin/bash appuser

WORKDIR /app

COPY --from=builder --chown=appuser:appuser /app/target/release/crypto-rust /app/crypto-rust
COPY --from=builder --chown=appuser:appuser /app/public /app/public
COPY --from=builder --chown=appuser:appuser /app/resources /app/resources

USER appuser

EXPOSE 8000

CMD ["/app/crypto-rust", "serve", "--host", "0.0.0.0", "--port", "8000"]
