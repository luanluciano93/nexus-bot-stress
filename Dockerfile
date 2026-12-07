# Compila o nexus-bot-stress a partir do código-fonte.
#   docker build -t nexus-bot-stress .
# A imagem oficial de cada release está em ghcr.io/luanluciano93/nexus-bot-stress.

FROM rust:1-bookworm AS build
RUN apt-get update \
    && apt-get install -y --no-install-recommends protobuf-compiler \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /src
COPY . .
RUN cargo build --release --locked \
    && cp target/release/nexus-bot-stress /nexus-bot-stress

FROM gcr.io/distroless/cc-debian12:nonroot
COPY --from=build /nexus-bot-stress /usr/local/bin/nexus-bot-stress
WORKDIR /data
ENTRYPOINT ["/usr/local/bin/nexus-bot-stress"]
