# syntax=docker/dockerfile:1
# Build with a clean context from prepare-runtime.mjs. The terminal target does
# not require an upstream module; the module target also needs prepared-module/.
FROM rust:1.100-bookworm@sha256:e8e9a26557403bec5a37ba8b0c3f57ec0992f984ade7dee820071ab418a86b85 AS engine
RUN apt-get update && apt-get install -y --no-install-recommends libxkbcommon-dev libssl-dev libxcb-shape0-dev libxcb-xfixes0-dev && rm -rf /var/lib/apt/lists/*
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates/ crates/
COPY python/ python/
COPY README.md THIRD-PARTY-LICENSES.txt ./
RUN cargo build --release --locked -p opentern --bin opentern -p opentern-pine --bin wanto-analysis-worker -p opentern-data --bin wanto-market-worker

FROM node:24-bookworm-slim@sha256:f3690d9da7fcdea20facb2f14f08cbd0f6e442164d8b4bae44f11e850597b48f AS node
FROM mongo:8.2.12@sha256:e0ce8c35124d4a9f9785532d1f268f39e9728ffa1cb38f46fa482436424c4bd3 AS base
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates tzdata git openssh-client libxkbcommon0 libx11-6 libxcb-shape0 libxcb-xfixes0 libgl1 libegl1 libfontconfig1 libgomp1 libcurl4t64 libssl3t64 python3 python3-venv python3-pip libsasl2-2 libsnappy1v5 liblzma5 libzstd1 fonts-noto-cjk && rm -rf /var/lib/apt/lists/*
COPY --from=node /usr/local/bin/node /usr/local/bin/node
COPY --from=node /usr/local/lib/node_modules/npm /usr/local/lib/node_modules/npm
RUN ln -s /usr/local/lib/node_modules/npm/bin/npm-cli.js /usr/local/bin/npm && python3 -m venv /opt/uv && /opt/uv/bin/pip install --no-cache-dir uv==0.13.13 numpy==2.4.6 pandas==3.0.3 && ln -s /opt/uv/bin/uv /usr/local/bin/uv
COPY --from=engine /src/target/release/opentern /app/bin/wanto-terminal-worker
COPY --from=engine /src/target/release/wanto-analysis-worker /app/bin/wanto-analysis-worker
COPY --from=engine /src/target/release/wanto-market-worker /app/bin/wanto-market-worker
COPY integrations/ /app/integrations/
COPY web/module-worker.mjs /app/web/module-worker.mjs
ARG RUNTIME_UID=1000
RUN useradd --non-unique --uid ${RUNTIME_UID} --create-home wanto && mkdir /data && chown wanto:wanto /data
ENV HOME=/data XDG_CONFIG_HOME=/data/config XDG_DATA_HOME=/data/share XDG_CACHE_HOME=/data/cache PYTHONUTF8=1 PYTHONDONTWRITEBYTECODE=1 OPENTERN_PYTHON=/opt/uv/bin/python PIP_TARGET=/data/python-packages PYTHONPATH=/data/python-packages CODEX_HOME=/data/codex-home CLAUDE_CONFIG_DIR=/data/claude-home NPM_CONFIG_PREFIX=/data/tools NEXT_TELEMETRY_DISABLED=1
ENV PATH=/data/tools/bin:$PATH

FROM base AS terminal
USER wanto
WORKDIR /data
ENTRYPOINT ["/app/bin/wanto-terminal-worker"]

FROM base AS module
COPY prepared-module/ /module/
COPY prepared-source.zip /opt/wanto-source.zip
WORKDIR /module
RUN if [ -f backend/uv.lock ]; then cd backend && UV_PROJECT_ENVIRONMENT=/module/backend/.venv uv sync --frozen --no-dev && cd ../frontend && npm install -g pnpm@9.10.0 --ignore-scripts && pnpm install --frozen-lockfile --ignore-scripts; else npm ci --ignore-scripts --omit=dev --no-audit --no-fund; fi
RUN chown -R wanto:wanto /module
USER wanto
CMD ["node","/app/web/module-worker.mjs","/run/wanto-runtime.json"]
