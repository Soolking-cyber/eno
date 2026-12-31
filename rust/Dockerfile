# The eno.vn axum service. Built by .github/workflows/rust.yml only; the server pulls the result and never compiles.
#   docker build --build-arg ENO_BUILD_SHA=<commit> -t eno-rs:local rust/
# ⛔ The image is public: no secret, .env or private content may enter it.

# The official image lags a new Rust release by days, so it only brings rustup and the C linker.
# The compiler version comes from rust-toolchain.toml, the same file cargo reads everywhere else.
FROM rust:1.100.1-slim-trixie@sha256:ad7ede69a91f2774ba938f9beeb7971568f056854f269b7be7b27cfb4d72062e AS build
WORKDIR /src
# libvips with all its decoders in one file, from the npm package that sharp installs: the version of bun.lock, which the `photo` job of
# rust.yml compares.
ADD --checksum=sha256:608d489355053a22215a3f6cf0f5741f907c3b5ff38b7fb5c9f4e84e8298e008 \
    https://registry.npmjs.org/@img/sharp-libvips-linux-x64/-/sharp-libvips-linux-x64-1.3.5.tgz /libvips.tgz
RUN tar -xzf /libvips.tgz -C / && mv /package /libvips
# The logos of the brands, from the npm package of bun.lock: 4.6 MB that the repository does not hold.
ADD --checksum=sha256:8f67a6ef3e7917bdc9cc72e8552eec07ffb5aeb3403e54e27134d17167301171 \
    https://registry.npmjs.org/simple-icons/-/simple-icons-16.42.0.tgz /simple-icons.tgz
RUN tar -xzf /simple-icons.tgz -C / && mv /package /simple-icons
COPY rust-toolchain.toml ./
RUN rustup toolchain install
COPY . .
ARG ENO_BUILD_SHA
RUN test -n "$ENO_BUILD_SHA" || { echo "ENO_BUILD_SHA is required" >&2; exit 1; }
RUN ENO_BUILD_SHA="$ENO_BUILD_SHA" ENO_SIMPLE_ICONS=/simple-icons cargo build --release --locked --package eno-server
RUN ENO_LIBVIPS="$(ls /libvips/lib/libvips-cpp.so.*)" cargo build --release --locked --manifest-path photo-helper/Cargo.toml --target-dir /photo

# glibc and CA certificates, no shell and no package manager. Debian 13, like the build stage: the glibc must not be older.
FROM gcr.io/distroless/cc-debian13:nonroot@sha256:147226966a55b5d45e282d5c504872f2b0abcc2ef2a3a7eba44f8e175f872bdd
ARG ENO_BUILD_SHA
LABEL org.opencontainers.image.source="https://github.com/Soolking-cyber/eno" \
      org.opencontainers.image.revision="$ENO_BUILD_SHA"
COPY --from=build /src/target/release/eno-server /eno-server
# The photo process, which the server starts, and its library beside it (LGPL, with its notices).
COPY --from=build /photo/release/eno-photo /libvips/lib/libvips-cpp.so.* /
COPY --from=build /libvips/README.md /libvips/versions.json /licenses/libvips/
# Every address inside the container; the compose file publishes it on the host's loopback only.
ENV ENO_RS_ADDR=0.0.0.0:8080
EXPOSE 8080
USER 65532:65532
HEALTHCHECK --interval=30s --timeout=5s --retries=3 --start-period=20s --start-interval=1s CMD ["/eno-server", "healthcheck"]
ENTRYPOINT ["/eno-server"]
