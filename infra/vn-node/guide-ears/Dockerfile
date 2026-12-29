# eno · the voice guide's own ears (README.md). TinyASR is GPL-3.0: it runs here, on eno's server, and this image is never published.
FROM oven/bun:1.5.0-slim@sha256:87bb0c95059d336a4f0eeb75385e4035a6027e7323ac0d91587c2fa83e44123d AS files
COPY fetch.ts SHA256SUMS /f/
RUN bun /f/fetch.ts /t

FROM rust:1.100.1-slim-trixie@sha256:ad7ede69a91f2774ba938f9beeb7971568f056854f269b7be7b27cfb4d72062e AS lib
COPY --from=files /t/Cargo.toml /t/LICENSE /b/
COPY --from=files /t/src /b/src
WORKDIR /b
RUN cargo rustc --release --offline -j 3 --features c-api --crate-type cdylib && cp target/release/libtinyasr.so /libtinyasr.so

FROM oven/bun:1.5.0-slim@sha256:87bb0c95059d336a4f0eeb75385e4035a6027e7323ac0d91587c2fa83e44123d
COPY --from=files /t/models /t/LICENSE /t/LICENSE-EXCEPTION.md /models/
COPY --from=lib /libtinyasr.so /app/libtinyasr.so
COPY packs.ts ears.ts admit.ts reader.ts server.ts bench.ts /app/
ENV PORT=8095 THREADS=3 LIB=/app/libtinyasr.so MODELS=/models
USER bun
EXPOSE 8095
HEALTHCHECK --interval=30s --timeout=5s --start-period=60s --retries=3 CMD ["bun", "-e", "process.exit((await fetch('http://127.0.0.1:8095/health')).status === 200 ? 0 : 1)"]
CMD ["bun", "/app/server.ts"]
