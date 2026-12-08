# wantotrading Web

This independent web application is AGPL-3.0-only. Corresponding source is in
`web/` and `integrations/` of the wantotrading repository; the data-worker source
is in `crates/data` and `crates/core` (MIT). The interface links to the actual
source revision and this module's license.

- Account framework: Better Auth (MIT), also used by OpenStock. This web service
  has an independent database, cookie prefix and per-user data; it does not
  import desktop accounts or share a desktop password.
- Intelligence adapters: reused from the AGPL World Monitor integration.
  Upstream project: https://github.com/koala73/worldmonitor . See its pinned
  revision and attribution in `integrations/world-monitor/upstream.json`.
- Map: Natural Earth, public domain. The pinned source URL and checksum are in
  `public/world.json`; processing is reproducible with `vendor-map.mjs`.
  https://www.naturalearthdata.com/about/terms-of-use/
- MongoDB is an external service supplied by its official distribution. Its
  separate license applies; no MongoDB executable is redistributed here.

Public data can be delayed, rate-limited or unavailable by region. Code being
open source does not supply proprietary data or grant source redistribution
rights. Current coverage and missing capabilities are documented in README.md.
