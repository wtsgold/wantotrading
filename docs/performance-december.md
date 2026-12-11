# December performance checks

The native chart/Pine engine is already Rust. `fast-anything` 0.9.0 was used
against the web account sync workload (30 Pine scripts, 800 watchlist entries,
independent device changes). It identified `mergeValue` and `cleanSync` as CPU
work. Forty actual `mergeValue` calls were recorded from that synthetic workload.
No Rust port was enabled: the generated serde_json-by-value interface loses
`undefined` versus missing fields and mutations to the caller's `conflicts`
array. Recorded return values alone cannot prove those semantics. Keep private
recordings and `.fast` outside source/deployments. There is no claimed global
Rust speedup from this scan.

Changes with measured results:

| Workload | Before | After |
|---|---:|---:|
| Chromium decoding one 1MiB frame, 20 samples, median | 43.3ms | 0.5ms |
| Same frame on fallback decoder, median | 43.3ms | 2.8ms |
| Text nodes visited for ten appended feed rows in a 12,000-node dashboard | 120,075 | 12 |

Frame tests compare every output byte, including all byte values and UTF-8
Chinese/emoji. Translation checks cover newly inserted text, character-data
updates, language changes, and excluded user content/code. Translation work
yields after 6ms or 500 nodes; full walks happen on initial render/language
changes. Exact timing varies by device. These are component measurements,
not a claim of end-to-end speedup or production server capacity.

The intelligence host also reads the production Next configuration instead of
compiling `next.config.ts` on startup. A fresh restricted-PATH launch showed the
old path attempting an SWC/npm download; the new launch succeeds using only
shipped runtimes, with no compiler dependency.

Public web scaling still requires load testing of authenticated users, background
alerts and each isolated runtime. Per-user native/Next/Python processes consume
memory even if pure function execution is accelerated; share only public market
fetch/cache services and preserve account/process isolation. Do not infer safe
concurrency or choose server specifications from these microbenchmarks.

The new basic homepage renders charts in the browser and makes bounded public
market requests through the shared cache. Its UI test confirms zero native
terminal opens and zero module launches before an explicit load action. It also
avoids downloading a complete symbol catalog on initial render. This reduces
per-visitor work before advanced tools are requested; it is not a measured
production concurrency claim.
