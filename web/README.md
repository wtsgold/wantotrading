# wantotrading Web

A separate browser application with unified email/password accounts, a user
management page and isolated personal workspaces. Reuses the same Better Auth
and MongoDB account stack as the integrated OpenStock project. It does not reuse
the desktop integration's auto-login account or its private database.

Implemented: crypto/US/A-share candles, one/two/four independent charts, SMA/EMA/
Wilder RSI, symbol search, timezone settings, private watchlists, current research
metrics/news/books, Binance USDT heatmap, market-filtered news, a global USGS
earthquake globe, existing whale/X/Polymarket adapters and an admin workspace.
Admin operations include user search, disable/enable, session revocation, roles,
registration controls and audit history. Ordinary users cannot use admin APIs.

The browser talks to this server, not directly to the foreign market sources.
Public data and its cache are shared; account settings are keyed by the verified
session user ID. Password hashes/sessions use Better Auth. Cookies are separate
from desktop modules, HttpOnly, and Secure on HTTPS. All write APIs require the
configured origin. Role/status checks read the database; disabling, demoting or
revoking users invalidates their sessions. The owner cannot be disabled or
demoted through the web UI. First public signups never become administrators.

## Local preview (Node 24+, MongoDB executable, Rust toolchain)

```sh
cargo build --release --locked -p opentern-data --bin wanto-market-worker
cd web
npm ci --ignore-scripts
node local.mjs --data-dir /private/web-data --mongo /path/to/mongod --worker /path/to/wanto-market-worker --port 8787
```

Open the printed loopback URL. This launcher starts its **own** authenticated
Mongo instance and database, separate from all desktop data. Only in this
loopback-only mode, the first local signup becomes the owner. There is no
default password. Runtime secrets stay outside source control. Close with Ctrl+C;
an owned parent process may pass `--parent-stdio` for pipe-based shutdown.
Background instances can be stopped normally with
`node stop-local.mjs /private/web-data`; this does not force-kill any process.

## Deploy to a server

No server/domain has been selected yet. These files prepare deployment; no
public service has been launched. Install Docker/Compose on the target server:

```sh
node web/create-env.mjs
docker compose -f web/compose.yaml up -d --build
```

This default binds only server loopback. For public access, edit the private
`web/.env`: set `PUBLIC_URL=https://your-domain`, `WANTO_DOMAIN=your-domain`, and
`SOURCE_COMMIT` to the source commit being deployed. Point DNS to the server,
then start the included HTTPS proxy:

```sh
docker compose -f web/compose.yaml --profile public up -d --build
```

The application only accepts the configured Host/Origin. Mongo has no published
port. Caddy overwrites forwarded client IPs; only its dedicated internal address
is trusted. Change the network subnet/peer setting together if the default
subnet conflicts with the host. Public mode requires HTTPS.

Register the owner's normal account, then assign it using a server-local command:

```sh
docker compose -f web/compose.yaml exec app node manage.mjs owner@example.com
```

No public setup endpoint grants admin access. Additional administrators can be
assigned by the owner in User management. Back up Mongo volumes and the private
environment file together; regenerating secrets does not change existing DB
passwords and can invalidate sessions. Do not copy desktop `local-data`, Pine
folders, bot tokens, watchlists or account files into the deployment.

## Scope and verification

- Market sources and their real limitations are inherited from the desktop
  research worker. US search is Nasdaq/NYSE/AMEX; A-share directory is complete
  only when the source-count validation passes. Quote times are source times.
- Heatmap covers Binance USDT spot; it is not a whole global stock-cap heatmap.
- News uses representative stock/crypto/energy queries and original links.
- Whale data is partial public sampling; BTC gross unconfirmed outputs include
  change. Unknown addresses are not fabricated exchange inflow/outflow labels.
- X originals require the site's `WANTO_X_BEARER` server environment; without it,
  media references are labelled secondhand. Polymarket is monitoring only.
- Email verification and reset delivery are not configured. Password changes
  and user revocation work; no verification/reset email is silently promised.
- Desktop Python/Pine/local file execution, trading agents, alert-bot credentials,
  full strategy backtesting and all original desktop map layers are not exposed
  by this first web version. There are no trade/withdrawal/payment endpoints.

Run `npm test`. Set `WANTO_TEST_MONGO` to an existing MongoDB executable to run
the real isolated authentication/database tests (otherwise they are explicitly
skipped). The local preview is exercised on Windows. Docker definitions require
verification on the deployment server; no Docker engine is present on this host.

AGPL-3.0-only for this independent web module; retain the source/license links.
