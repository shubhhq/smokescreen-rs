# Bounded-trial diagnostics

99 trials recorded; 0 invalid. This table includes all invalid trials; every trial's extracted counters are in diagnostics.json.

Counters cover the runner's network namespace, including background activity and effects of aborted requests. Missing interfaces remain unavailable. Deltas and correlations do not alone establish which process caused a drop or why a request timed out. CPU throttling is reported only when the cgroup exposes it.

| Case / implementation / trial | Errors / unmeasured | Retransmissions | Listen drops | TCP timeouts | Peak TIME_WAIT | Conntrack headroom min |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |

No failure reproduced in this run. Earlier failures remain open; this is not proof that they are fixed.
