# Web runtime sizing: local measurements

The current web edition runs the native chart engine for each active account
and transfers drawing meshes to the browser. Each optional workspace also starts
an independent per-user process tree. A registered but inactive account does not
by itself start these workers. Enabled background alerts can keep a chart worker
alive after the page closes; optional workspaces stop after 20 minutes without
requests. Cached iframes can continue issuing requests while hidden.

## Measurement boundary

December 2026, Windows loopback preview, native worker, default BTC chart,
1440 x 950 browser viewport, real public market data, synthetic accounts. One
run opened all four modules and retained them while returning to the chart.
A separate run opened two independent authenticated browser contexts. Measurements
exclude the Edge client processes and include the Node preview, its MongoDB and
the worker descendants. Working sets are summed, so shared pages can be counted
more than once. CPU is total process CPU seconds divided by elapsed wall time
over short steady five-second samples, not a peak or a capacity guarantee.

| Workload | Summed resident working set | Private committed memory | Steady CPU core equivalents |
| --- | ---: | ---: | ---: |
| Shared backend before chart | 341 MiB | 448 MiB | 0.006 |
| One default chart | 372 MiB | 387 MiB | 0.136 |
| Chart + global dashboard | 514 MiB | 556 MiB | 0.101 |
| Chart + dashboard + intelligence | 792 MiB | 831 MiB | 0.485 |
| Above + stock research | 1194 MiB | 1598 MiB | 0.443 |
| Above + market heatmap (all four) | 1519 MiB | 1949 MiB | 0.197 |

A second default chart increased resident memory from 361 to 462 MiB in the
two-account run. A repeat that also collected frame bodies increased it from
404 to 566 MiB. Garbage collection and startup timing affect these short
measurements; they are not independent module benchmarks or a linear per-user
RAM commitment. Custom Pine, many symbols, scans and backtests were not loaded.

The repeat measured 2639 KiB/s of uncompressed frame response bodies at about
9.8 frames/s for one visible default chart, and 4084 KiB/s at 19.9 total frames/s
for two. HTTP/TLS overhead and production reverse-proxy compression are excluded.
This is a material public bandwidth cost: the current mesh transport is not
ready to assume cheap large-scale hosting. Client-side rendering and incremental
market/state delivery, or at least measured compression/delta transport, need
evaluation before public sizing. Moving native desktop charts to the client
avoids the server's chart-rendering and frame-transfer costs.

Public container configuration currently caps a terminal at 1536 MiB / 2 CPUs
and each optional module at 2048 MiB / 2 CPUs. These are limits, not reservations
or measured usage. Shared service/database, container overhead, page caches,
storage, network egress and headroom are additional. See
[Docker resource constraints](https://docs.docker.com/engine/containers/resource_constraints/).
No Linux container deployment, peak workload, 100-user load test or production
capacity verification was performed. Size from tests on the intended host,
active workload and provider limits rather than registered account count.

The local chart core installer opens the existing native PC homepage without a
server URL or account. It includes no optional workspace backends. Live market
data still needs internet/provider access; cloud sync and server-side alerts
still require a configured deployment.
