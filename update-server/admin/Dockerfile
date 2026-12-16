# Layanan admin "Aplikasi lain" (Rust + SQLite). Build dari folder ini (Base Directory di Coolify:
# /update-server/admin). Data (database + logo) ada di /data: pasang volume persisten di sana.
FROM rust:1-bookworm AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY src ./src
RUN cargo build --release --locked

FROM debian:bookworm-slim
RUN useradd --system --uid 10001 --no-create-home sapaku && mkdir /data && chown sapaku /data
COPY --from=build /src/target/release/sapaku_discover_admin /usr/local/bin/sapaku_discover_admin
USER sapaku
ENV DATA_DIR=/data PORT=8080
VOLUME /data
EXPOSE 8080
CMD ["sapaku_discover_admin"]
