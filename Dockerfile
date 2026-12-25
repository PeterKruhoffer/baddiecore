FROM node:26.15.1-bookworm-slim AS web
WORKDIR /build/web
# pnpm's documented way to add it to another image: copy it from the official image at the
# version web/package.json's packageManager names. scripts/check keeps the two in step.
COPY --from=ghcr.io/pnpm/pnpm:12.25.0 /opt/pnpm /opt/pnpm
RUN for bin in pnpm pn pnpx pnx; do ln -s "/opt/pnpm/$bin" "/usr/local/bin/$bin"; done
COPY web/package.json web/pnpm-lock.yaml web/pnpm-workspace.yaml ./
RUN pnpm install --frozen-lockfile
COPY web/ ./
RUN pnpm run build

FROM rust:1.100.1-bookworm AS backend
WORKDIR /build
COPY Cargo.toml Cargo.lock ./
COPY vendor/ vendor/
# Compile dependencies in their own layer, which a change to src/ alone reuses.
RUN mkdir src && echo 'fn main() {}' > src/main.rs && touch src/lib.rs \
    && cargo build --locked --release && rm -rf src
COPY src/ src/
# COPY keeps the files' old timestamps; touch them so Cargo rebuilds over the stub.
RUN touch src/main.rs src/lib.rs && cargo build --locked --release
# License texts of what the binary links: the crates and Rust's standard library.
COPY LICENSE licenses/
COPY scripts/crate-licenses scripts/
RUN scripts/crate-licenses > licenses/crates.txt \
    && cp "$(rustc --print sysroot)/share/doc/rust/COPYRIGHT-library.html" licenses/rust-library.html

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --uid 10001 --create-home cms \
    && mkdir -p /app/media && chown cms:cms /app/media
COPY --from=backend /build/target/release/baddiecore /usr/local/bin/baddiecore
COPY --from=web /build/web/dist /app/web
COPY --from=backend /build/licenses /app/licenses
ENV PORT=3000 BADDIE_STATIC=/app/web
# Uploaded images go to /app/media unless BADDIE_MEDIA_STORE names a bucket; mount a volume there.
USER cms
WORKDIR /app
EXPOSE 3000
HEALTHCHECK --interval=30s --timeout=3s CMD curl --fail --silent "http://127.0.0.1:${PORT}/health" || exit 1
CMD ["baddiecore"]
