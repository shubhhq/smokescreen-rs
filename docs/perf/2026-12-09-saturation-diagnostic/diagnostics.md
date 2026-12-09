# Bounded-trial diagnostics

99 trials recorded; 14 invalid. This table includes all invalid trials; every trial's extracted counters are in diagnostics.json.

Counters cover the runner's network namespace, including background activity and effects of aborted requests. Missing interfaces remain unavailable. Deltas and correlations do not alone establish which process caused a drop or why a request timed out. CPU throttling is reported only when the cgroup exposes it.

| Case / implementation / trial | Errors / unmeasured | Retransmissions | Listen drops | TCP timeouts | Peak TIME_WAIT | Conntrack headroom min |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| http-fresh-1m-c8 / rust / 1 | 6 / 1799 | 115 | 0 | 56 | 32768 | 0 |
| http-fresh-1m-c8 / go / 2 | 8 / 3413 | 98 | 0 | 54 | 32768 | 0 |
| http-fresh-1m-c8 / rust / 2 | 0 / 5000 | 56 | 0 | 56 | 1523 | 0 |
| http-fresh-1m-c8 / direct / 2 | 0 / 5000 | 54 | 0 | 54 | 1525 | 0 |
| http-fresh-1m-c8 / direct / 3 | 0 / 5000 | 55 | 0 | 55 | 1526 | 0 |
| http-fresh-1m-c8 / go / 3 | 0 / 5000 | 58 | 0 | 58 | 1527 | 0 |
| connect-fresh-1k-c1 / go / 2 | 1 / 4463 | 19 | 0 | 19 | 32768 | 0 |
| connect-fresh-1k-c1 / rust / 2 | 0 / 5000 | 27 | 0 | 27 | 31929 | 0 |
| connect-fresh-1k-c1 / go / 3 | 1 / 2395 | 10 | 0 | 10 | 32768 | 0 |
| connect-fresh-1k-c1 / rust / 3 | 0 / 5000 | 10 | 0 | 10 | 12313 | 0 |
| connect-fresh-64k-c32 / go / 1 | 0 / 5000 | 196 | 0 | 196 | 12312 | 0 |
| connect-fresh-64k-c32 / direct / 1 | 0 / 5000 | 198 | 0 | 198 | 12311 | 0 |
| connect-fresh-64k-c32 / rust / 1 | 0 / 5000 | 206 | 0 | 206 | 12317 | 0 |
| connect-fresh-64k-c32 / go / 2 | 0 / 5000 | 238 | 0 | 226 | 12332 | 0 |
