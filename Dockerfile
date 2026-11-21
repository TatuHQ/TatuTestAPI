# syntax=docker/dockerfile:1.7

# Tag `rust:1.98.0-slim-trixie` resolved to its manifest-list digest, matching the
# runtime stage below, so the audited image is the image this revision builds.
FROM rust:1.98.0-slim-trixie@sha256:17d1ba895198f9934c6314ec5346a0d5115372f3243390c3d731e242f35c2f27 AS builder

ARG BUILD_NUMBER=local
# build.rs forwards this into the binary via `cargo:rustc-env`, which is the
# one channel that rebuilds when it changes (#418).
ENV BUILD_NUMBER=${BUILD_NUMBER}

WORKDIR /build
COPY Cargo.toml Cargo.lock build.rs ./
COPY src ./src
COPY benches ./benches
COPY openapi.json swagger.html ./
# Registry and target dir live in BuildKit cache mounts: a rebuild after a
# source edit recompiles only the changed crates instead of the whole graph.
# The target dir is a cache mount, which is never part of the resulting stage:
# copy the binary out to a normal path for the runtime stage to pick up.
RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,target=/build/target,sharing=locked \
    cargo build --release \
 && cp /build/target/release/tatu-test /build/tatu-test

# The base image is pulled by digest rather than by tag so the cache key is the
# published image instead of whatever happens to be cached locally.
FROM debian:trixie-slim@sha256:a99cfc517144bc59b1978475ec53b46ecabec7e43635402ee5b77cc54cd1b20a

ARG BUILD_NUMBER=local

# CACHE_BUSTER is deliberately bumped whenever the scan reports a fixed CVE.
# The apt index is fetched inside this layer, so without a change to this
# argument Docker reuses the cached layer, `apt-get upgrade` never sees patch
# releases published after the layer was written, and the image keeps reporting
# fixes it cannot reach. Changing it guarantees a fresh index, which is what
# makes "rebuild to pick up security updates" actually work.
ARG CACHE_BUSTER=2026-09-30

RUN apt-get update \
    && apt-get upgrade --yes \
    && apt-get install --no-install-recommends --yes ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --create-home --shell /usr/sbin/nologin tatu \
    && mkdir -p /data \
    && chown tatu:tatu /data

COPY --from=builder /build/tatu-test /usr/local/bin/tatu-test

LABEL org.opencontainers.image.version="${BUILD_NUMBER}"

ENV TATU_DATA_DIR=/data
ENV PORT=3000
EXPOSE 3000
VOLUME ["/data"]
USER tatu
ENTRYPOINT ["/usr/local/bin/tatu-test"]
