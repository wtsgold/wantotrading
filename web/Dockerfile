# syntax=docker/dockerfile:1
FROM rust:1.100-bookworm@sha256:e8e9a26557403bec5a37ba8b0c3f57ec0992f984ade7dee820071ab418a86b85 AS market-build
WORKDIR /src
COPY . .
RUN cargo build --release --locked -p opentern-data --bin wanto-market-worker -p opentern-pine --bin wanto-analysis-worker

FROM node:24-bookworm-slim@sha256:f3690d9da7fcdea20facb2f14f08cbd0f6e442164d8b4bae44f11e850597b48f
RUN apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends ca-certificates tzdata && rm -rf /var/lib/apt/lists/*
WORKDIR /app/web
COPY web/package*.json ./
RUN npm ci --omit=dev --ignore-scripts --no-audit --no-fund
COPY web/ ./
COPY integrations/stock-panels/market-client.mjs /app/integrations/stock-panels/market-client.mjs
COPY integrations/world-monitor/ /app/integrations/world-monitor/
COPY --from=market-build /src/target/release/wanto-market-worker /app/bin/wanto-market-worker
COPY --from=market-build /src/target/release/wanto-analysis-worker /app/bin/wanto-analysis-worker
RUN mkdir /data && chown node:node /data
USER node
ENV WANTO_HOST=0.0.0.0 PORT=8787 WANTO_WEB_DATA=/data WANTO_MARKET_BINARY=/app/bin/wanto-market-worker WANTO_ANALYSIS_BINARY=/app/bin/wanto-analysis-worker
EXPOSE 8787
CMD ["node","server.mjs"]
