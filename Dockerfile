FROM rust:1-bookworm AS build
WORKDIR /src
COPY . .
RUN cargo build --release

FROM debian:bookworm-slim
RUN useradd -u 10001 -r app && mkdir /data && chown app /data
COPY --from=build /src/target/release/awankita /usr/local/bin/
USER app
EXPOSE 8080
CMD ["awankita"]
