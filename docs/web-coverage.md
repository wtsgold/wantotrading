# Browser workspace coverage

Guest chart/drawing routes use a separate expiring workspace. Personal browser
routes, native computation and integrated applications use the unified account.
The PC uses the same account for portable workspace sync; see
[account sync and guest behavior](account-sync.md).

The unified account is the authority for personal browser routes, native computation
and integrated application. A module's internal account is a private implementation
detail, created for the verified identity; there is no second user-facing login.
Ordinary users cannot access administration. Disabled users and revoked sessions
cannot reuse a module claim/cookie. An account never selects another account's data
directory or database through an HTTP argument.

The normal browser entry uses the original desktop shell edge-to-edge: original
top toolbar, drawing tools, chart panes, bottom tabs and right rail. There is no
additional left navigation or browser dashboard header. Full integrated pages use
the original content rectangle while the rail remains available. Browser account
and administration pages open from the extra account icon near the rail's bottom.

| Area | Browser entry and implementation | Verification / conditions |
|---|---|---|
| Original trading UI | Complete trading workspace: live original egui app, meshes/textures rendered in WebGL, pointer/keyboard/IME forwarded | Live Windows browser frames and interaction tested; original chart/drawing/replay/lab/paper code is reused |
| Browser-native charts | One/two/four charts, independent symbols/periods, public crypto/US/A-share data | Actual three-market histories, Chinese search, quotes, axes and timezone tested |
| Indicators | Private Pine folder upload/editor, native 102 built-ins, inputs, plots, shapes/Chinese text, drawings, chart attachment | Native SMA result and Chinese plotshape metadata tested; original renderer remains available in complete workspace |
| Other script languages | Original Python/Luau/JS/TS hosts in complete workspace; browser folder picker uploads files into that user's working directory | Public execution requires isolated runtime; external Python libraries remain user-configured |
| Strategy reports / quant | Native Pine broker/report in direct editor; original Strategy Report/Lab/optimizer/walk-forward/Monte Carlo/portfolio UI in complete workspace | A real native one-trade report tested; original quant tests retained, not a replacement simplified simulator |
| Paper trading, replay, drawings | Original code in complete workspace | Same account-specific SQLite store; no live brokerage-order route added |
| Market scans | Whole selected spot-exchange catalog, selected latest closed periods, same signal intersection, progress/errors/cancel, provider cooldown | Synthetic 3m/5m/15m closed-bar overlap tested; long jobs explicitly report interruption on service restart |
| Alerts / messages | Persistent server price/Pine alerts plus original native conditions/frequencies, unified per-occurrence receipts/unread/all-read | Bar dedup and failed occurrences tested with injected delivery; native receipt retries/read-state/account isolation tested. Enabled native background monitoring survives page closure and resumes on server restart; no real test messages sent |
| Global dynamics | Full adapted World Monitor: financial default, news filtering/translation, map layers, shipping/airports/dwell, whale/voices/Polymarket readers | Real original page loaded; coverage, provider-key requirements and stale/unknown states stay as documented by the integration |
| Intelligence | Full adapted OSIRIS, original globe/layers/tools/language control | Real map/entities loaded; reconnaissance/webhook/MCP routes remain outside the integrated product's scope |
| Stock research | Full adapted Tick Stock Panel with public native-data provider and original strategies/backtests/factors/data/settings | New-account setup wizard remains; its own state/database belongs to the unified identity |
| Market heatmaps | Full adapted OpenStock with own market data and private per-user shadow account | Whole original page loaded; sponsor popup suppressed, Chinese locale supplied, no shared desktop auto-login account |
| Account / admin | Main registration/login/password/profile/timezone, isolated settings, user search/roles/disable/revoke, registration switch/audit | Real Mongo authentication and cross-user isolation tested. Verification/reset email delivery is not configured |
| Files / portability | Browser upload, native import review/backup, exports/snapshots as authenticated downloads | Original secret exclusions and held-Python import rules retained; do not silently import a desktop workspace |
| Trading agents | Original per-user CLI panel in isolated complete runtime | Requires installed CLI and that user's provider authorization. Host CLI credentials are not inherited; no real agent-account test performed |

## Deployment boundaries

Local Windows preview is loopback only. Its unrestricted complete engine and
integrated module runtimes are administrator-only because they can run user code. Ordinary public
users require a separate unprivileged container per user/workspace; public mode
refuses raw host processes. Module control configuration is not placed in writable
user mounts, and uploads into a running container go through the container API.

Public data sources are not licenses for redistribution or complete global coverage.
The application retains source timestamps, provenance, quotas and missing-data
states; data requiring independent authorization does not become available merely
because the user logged in. No public server/domain is deployed. Container recipes
must be built and verified on the chosen Linux host before opening registration.

The traditional offline desktop entry retains its existing behavior and private
workspace. This change makes its original UI available behind web authentication;
it does not convert existing offline desktop folders into cloud accounts.
