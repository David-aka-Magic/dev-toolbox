# toolkit-server's image. Built from the repository root, because the server
# shares the workspace's Cargo.lock and the toolkit-sync crate:
#   docker compose -f server/docker-compose.yml up --build

FROM rust:1.92-bookworm AS build
WORKDIR /build

# The workspace lists the app's crates too, and Cargo needs every member's
# Cargo.toml to read the workspace. Empty source files stand in for the app's
# code, which this image never builds.
COPY Cargo.toml Cargo.lock ./
COPY src-tauri/Cargo.toml src-tauri/Cargo.toml
COPY src-tauri/sound-levels/Cargo.toml src-tauri/sound-levels/Cargo.toml
RUN mkdir -p src-tauri/src src-tauri/sound-levels/src \
 && touch src-tauri/src/lib.rs src-tauri/sound-levels/src/lib.rs
COPY crates crates
COPY server server

# The app's release builds keep debug info; the server doesn't need it.
ENV CARGO_PROFILE_RELEASE_DEBUG=false CARGO_PROFILE_RELEASE_STRIP=true
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/build/target \
    cargo build --release --locked -p toolkit-server \
 && cp target/release/toolkit-server /usr/local/bin/toolkit-server

FROM debian:bookworm-slim
RUN useradd --system --uid 10001 toolkit
COPY --from=build /usr/local/bin/toolkit-server /usr/local/bin/toolkit-server
USER toolkit
ENV BIND_ADDR=0.0.0.0:8787
EXPOSE 8787
CMD ["toolkit-server"]
