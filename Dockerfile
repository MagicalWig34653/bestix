# syntax=docker/dockerfile:1
# Structure follows newsletter-rs (MIT, see NOTICE).

# 1) Interface (platform independent, built on the build platform)
FROM --platform=$BUILDPLATFORM node:24-bookworm-slim AS frontend
WORKDIR /src/frontend
COPY frontend/package.json frontend/package-lock.json ./
RUN npm ci --no-audit --no-fund
COPY frontend/ ./
RUN npm run build

# 2) Program: always on the build platform, cross compiled for the other one (no QEMU).
FROM --platform=$BUILDPLATFORM rust:1-bookworm AS build
ARG TARGETPLATFORM
ARG BUILDPLATFORM
ARG REVISION=local
ENV CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER=x86_64-linux-gnu-gcc \
    CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER=aarch64-linux-gnu-gcc \
    CC_x86_64_unknown_linux_gnu=x86_64-linux-gnu-gcc \
    CC_aarch64_unknown_linux_gnu=aarch64-linux-gnu-gcc
RUN set -eu; \
    case "$TARGETPLATFORM" in \
      linux/amd64) t=x86_64-unknown-linux-gnu; packages="gcc-x86-64-linux-gnu libc6-dev-amd64-cross" ;; \
      linux/arm64) t=aarch64-unknown-linux-gnu; packages="gcc-aarch64-linux-gnu libc6-dev-arm64-cross" ;; \
      *) echo "unsupported platform $TARGETPLATFORM" >&2; exit 1 ;; \
    esac; \
    if [ "$TARGETPLATFORM" != "$BUILDPLATFORM" ]; then \
      apt-get update && apt-get install -y --no-install-recommends $packages && rm -rf /var/lib/apt/lists/*; \
    fi; \
    rustup target add "$t"; \
    echo "$t" > /rust-target
WORKDIR /src
COPY Cargo.toml Cargo.lock build.rs ./
COPY src ./src
COPY migrations ./migrations
COPY --from=frontend /src/frontend/dist ./frontend/dist
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target,id=bestix-$TARGETPLATFORM \
    t=$(cat /rust-target) && BESTIX_REVISION="$REVISION" cargo build --release --locked --target "$t" && \
    cp "target/$t/release/bestix" /bestix

# 3) Small runtime image without root
FROM gcr.io/distroless/cc-debian12:nonroot
ARG REVISION=local
LABEL org.opencontainers.image.source="https://github.com/MagicalWig34653/bestix" \
      org.opencontainers.image.licenses="AGPL-3.0-only" \
      org.opencontainers.image.revision="$REVISION"
COPY --from=build /bestix /usr/local/bin/bestix
COPY LICENSE NOTICE /usr/share/bestix/
ENV BESTIX_LISTEN=0.0.0.0:8080
EXPOSE 8080
# The image has neither shell nor curl; the program checks /ready itself.
HEALTHCHECK --interval=30s --timeout=10s --start-period=20s --retries=3 \
  CMD ["/usr/local/bin/bestix", "healthcheck"]
USER nonroot:nonroot
ENTRYPOINT ["/usr/local/bin/bestix"]
