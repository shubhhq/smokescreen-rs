# Bounded-trial diagnostics

48 trials recorded; 2 invalid. This table includes all invalid trials; every trial's extracted counters are in diagnostics.json.

Counters cover the runner's network namespace, including background activity and effects of aborted requests. Missing interfaces remain unavailable. Deltas and correlations do not alone establish which process caused a drop or why a request timed out. CPU throttling is reported only when the cgroup exposes it.

| Case / implementation / trial | Errors / unmeasured | Retransmissions | Listen drops | TCP timeouts | Peak TIME_WAIT | Conntrack headroom min |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| mtls-upload-0ms-8m-2rps / rust / 3 | 1 / 0 | 0 | 0 | 0 | 182 | 261341 |
| mtls-upload-1ms-8m-2rps / go / 1 | 0 / 20 | 2 | 0 | 0 | 258 | 261626 |
