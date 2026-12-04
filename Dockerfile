# syntax=docker/dockerfile:1
# ------------------------------------------------------------------------------
# Stage 1: Build the headless release binary (Rust 1.88+ required for MSRV / Edition 2024)
# ------------------------------------------------------------------------------
FROM rust:1.88-bookworm AS builder

WORKDIR /usr/src/dvd-ripper

# Copy manifests first to optimize Docker layer caching
COPY Cargo.toml Cargo.lock ./

# Create dummy source tree to cache dependencies
RUN mkdir -p src/bin benches && \
    echo "" > src/lib.rs && \
    echo "fn main() {}" > src/main.rs && \
    echo "fn main() {}" > src/bin/installer.rs && \
    echo "fn main() {}" > benches/benchmarks.rs && \
    cargo build --release --no-default-features --features cli --bin dvd-ripper && \
    rm -rf src benches

# Copy real sources and compile final binary
COPY . .
RUN touch src/lib.rs src/main.rs && \
    cargo build --release --no-default-features --features cli --bin dvd-ripper

# ------------------------------------------------------------------------------
# Stage 2: Minimal unprivileged appliance runtime image
# ------------------------------------------------------------------------------
FROM debian:bookworm-slim

LABEL org.opencontainers.image.title="dvd-ripper" \
      org.opencontainers.image.description="Automated headless DVD ripper daemon & transcoding appliance" \
      org.opencontainers.image.source="https://github.com/clockworkengineer/dvd-ripper" \
      org.opencontainers.image.licenses="MIT OR Apache-2.0"

ENV DEBIAN_FRONTEND=noninteractive

RUN apt-get update && apt-get install -y --no-install-recommends \
    ffmpeg \
    libdvd-pkg \
    ca-certificates \
    curl \
    udev \
    && rm -rf /var/lib/apt/lists/*

COPY --from=builder /usr/src/dvd-ripper/target/release/dvd-ripper /usr/local/bin/dvd-ripper

RUN groupadd -f cdrom && \
    useradd --system --uid 1000 --gid cdrom --create-home --home-dir /home/dvdripper --shell /usr/sbin/nologin dvdripper && \
    mkdir -p /output /config && \
    chown -R dvdripper:cdrom /output /config

USER dvdripper

VOLUME ["/output", "/config"]

EXPOSE 8080

HEALTHCHECK --interval=30s --timeout=5s --start-period=10s --retries=3 \
    CMD curl -fsS http://127.0.0.1:8080/api/health || exit 1

ENTRYPOINT ["dvd-ripper"]
CMD ["--daemon", "/dev/sr0", "--out-dir", "/output"]
