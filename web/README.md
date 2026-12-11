# wantotrading Web

The default homepage is the current PC trading interface, including its toolbar,
drawing tools and right-hand icon rail. It works before login; personal features
use the unified account. Only the four integrated workspaces have a first Load
action. The same interface is used by phone browsers and the small Windows
online client. See [online edition](../docs/online-edition.md).

Loopback previews run native scripts under the local computer owner's account.
An ordinary registered test account therefore needs a separate local execution
grant; making the account an administrator is unnecessary. With the preview
running, use its registered user ID (shown in account management):

```powershell
node web/local-access.mjs D:\path\to\preview-data grant <user-id>
```

Restart the preview to apply. Replace `grant` with `revoke` to remove access.
The private `local-runtime-users.json` file grants both the original PC workspace
and configured integrated modules, without changing account roles or sharing
personal settings. It is never editable through the website. These grants do
not enable native execution in a public deployment: public accounts require
the isolated terminal/module images documented below.

A separate browser application with unified email/password accounts, a user
management page and isolated personal workspaces. Reuses the same Better Auth
and MongoDB account stack as the integrated OpenStock project. It does not reuse
the desktop integration's auto-login account or its private database.

The browser now offers both the original complete egui trading workspace and
browser-native charts, a private Pine folder/editor, all 102 built-ins, native
strategy reports, multi-timeframe closed-bar scans, persistent alerts/messages
and the four complete integrated applications. The chart and drawing homepage
works for guests; personal features use the same verified account. Integrated
pages are retained when switching sections. The PC client uses this same account
for portable workspace sync; see [account and device sync](../docs/account-sync.md).
See [coverage and verification](../docs/web-coverage.md) for exact boundaries.

After login, the original desktop trading shell fills the browser viewport. Its
toolbar, drawing tools, bottom tabs and right-hand icon rail are the navigation.
Integrated applications occupy the same content rectangle as their desktop
webviews, retaining the original rail and cached pages. The browser adds account
access at the bottom of that rail; account administration and supplementary cloud
tools live there. Old chart/heatmap links open the corresponding desktop views.

The browser talks to this server, not directly to the foreign market sources.
Public data and its cache are shared; account settings are keyed by the verified
session user ID. Password hashes/sessions use Better Auth. Cookies are separate
from desktop modules, HttpOnly, and Secure on HTTPS. All write APIs require the
configured origin. Role/status checks read the database; disabling, demoting or
revoking users invalidates their sessions. The owner cannot be disabled or
demoted through the web UI. First public signups never become administrators.

## Local preview (Node 24+, MongoDB executable, Rust toolchain)

```sh
cargo build --release --locked -p opentern-data --bin wanto-market-worker -p opentern-pine --bin wanto-analysis-worker -p opentern --bin opentern
cd web
npm ci --ignore-scripts
node local.mjs --data-dir /private/web-data --mongo /path/to/mongod --worker /path/to/wanto-market-worker --port 8787 --analysis /path/to/wanto-analysis-worker --terminal /path/to/opentern
```

Open the printed loopback URL. This launcher starts its **own** authenticated
Mongo instance and database, separate from all desktop data. Only in this
loopback-only mode, the first local signup becomes the owner. There is no
default password. Runtime secrets stay outside source control. Close with Ctrl+C;
an owned parent process may pass `--parent-stdio` for pipe-based shutdown.
On Windows, keep `WebView2Loader.dll` beside the complete trading executable;
copying only that executable can cause the Windows loader to reject it before
the browser worker starts. The data and analysis workers do not need this DLL.
Background instances can be stopped normally with
`node stop-local.mjs /private/web-data`; this does not force-kill any process.

## Deploy to a server

No server/domain has been selected yet. The desktop-matching default UI requires
the complete per-user terminal runtime. Configure the dedicated Linux gateway and
isolated terminal/module images described under **Full integrated workspaces and
isolated runtimes** before opening the site to other users. Images have not been
built or verified on this Windows host.

The smaller Compose definition below provides the account/data services and
browser-native APIs; it does not provision complete per-user trading runtimes:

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
- The complete trading workspace runs the original engine under an account-specific
  working directory. Python and CLI agents require an isolated runtime for public
  users, plus the user's own libraries/CLI installation and provider authorization.
  Raw local trading and integrated-module runtimes are available only to a site
  administrator on loopback; other accounts require isolated containers.
- Local desktop data is never automatically imported. File/folder selection becomes
  a browser upload into the user's virtual workspace; exports and screenshots become
  authenticated downloads. Original import preview/backup and Python trust rules stay.
- Central browser price/Pine alerts run after the page closes. The complete trading
  workspace retains its original alert editor, conditions and frequencies. Its enabled
  background monitoring continues on the server and resumes after service restart;
  occurrences and delivery receipts also appear in the unified message list. Original
  monitoring-off and once-only settings are respected. Native credentials use a
  separately keyed, account-specific encrypted file, without host keychain access.
  There are no live trade/withdrawal/payment endpoints.

Run `npm test`. Set `WANTO_TEST_MONGO` to an existing MongoDB executable to run
the real isolated authentication/database tests (otherwise they are explicitly
skipped). The local preview is exercised on Windows. Docker definitions require
verification on the deployment server; no Docker engine is present on this host.

AGPL-3.0-only for this independent web module; retain the source/license links.

## Full integrated workspaces and isolated runtimes

`WANTO_WORKSPACES_FILE` points to a private server-owned JSON descriptor (example:
`workspaces.example.json`). The local launcher reads `workspaces.json` in its own
web data directory. Local descriptors use an existing adapted `root`, optional
`python`/`mongo`, public `archive`, and a free loopback `port`. These are build
paths, never a desktop user's state directory. User state is assigned separately.

Public descriptors require `image` per module and HTTPS `publicUrl` on subdomains
of the same site. Set `WANTO_TERMINAL_IMAGE` to the isolated trading image. The
public runtime manager refuses unisolated module and trading processes. It starts
an unprivileged container per user/workspace with CPU, memory and process limits;
only that user's data directory is mounted. Control files stay outside writable
user mounts. Host provider credentials and the authentication database URI are
never passed into user runtimes.

The full runtime manager is intended to run as a dedicated host service on Linux
with access to its Docker engine, behind HTTPS. Do not mount a Docker socket into
an application or user container. The simpler `compose.yaml` runs the browser-native
edition without granting its app access to Docker. For full workspaces, run the
Node gateway as that dedicated service and route the module domains through the
HTTPS proxy to its loopback gateway ports. Mongo remains authenticated/private.

Create clean build contexts only after committing the reviewed source:

```sh
node web/prepare-runtime.mjs --output /private/terminal-context
docker build -f /private/terminal-context/web/full-runtime.Dockerfile --target terminal -t wantotrading-terminal:reviewed /private/terminal-context
node web/prepare-runtime.mjs --output /private/world-context --application world-monitor --source /build/worldmonitor --archive /build/worldmonitor-source.zip
docker build -f /private/world-context/web/full-runtime.Dockerfile --target module -t wantotrading-world:reviewed /private/world-context
```

Repeat the module command for `osiris`, `tick-stock-panel`, `openstock`, using the
adapted build and actual corresponding source archive from the existing installers.
The context exporter copies tracked adapted sources and built assets; it excludes
host dependencies, environments, databases, logs and user state. Images install
Linux dependencies from their lockfiles. Match `RUNTIME_UID` to the dedicated
service user's UID and keep its state directories private. Reference a reviewed
image digest when deploying. Module domains need DNS/TLS and loopback proxy rules;
no public domain has been configured here. Container image builds and live isolated
Python/CLI execution still need verification on the actual Linux deployment host.

Before enabling hosted execution, run `web/configure-runtime-network.sh` as a
root-owned boot service on the Linux host. It creates a dedicated IPv4 network,
blocks worker-to-worker traffic and new connections to private/link-local ranges
(including cloud metadata), then records readiness under `/run/wantotrading`.
Set `WANTO_EGRESS_READY_FILE=/run/wantotrading/egress.json` for the unprivileged
manager. The manager refuses to start containers without the matching network
and readiness record. Reapply the rules before the gateway on every boot; verify
this host policy on the actual Docker/firewall backend before public use.
