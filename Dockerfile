FROM rust:1-bookworm AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock rust-toolchain.toml ./
COPY src ./src
RUN cargo build --release --locked

FROM cloudron/base:5.0.0
RUN mkdir -p /app/code
WORKDIR /app/code
COPY --from=build /src/target/release/bigcartel-labeler /app/code/bigcartel-labeler
COPY start.sh /app/code/start.sh
RUN chmod +x /app/code/start.sh /app/code/bigcartel-labeler
CMD [ "/app/code/start.sh" ]
