# Conntrack-headroom control

The captured Linux failure sequence is explained by host conntrack exhaustion. The [unguarded diagnostic](https://github.com/shubhhq/smokescreen-rs/actions/runs/48329142338) reached its 262,144-entry limit in every invalid trial, including direct-origin failures. The [headroom control](https://github.com/shubhhq/smokescreen-rs/actions/runs/48331353098) completed the same 99 trials with zero errors by waiting for measured flow-table space between trials.

The Go proxy, Rust proxy and load-generator SHA-256 hashes match exactly. Both runs used the same workload, repetitions, worker counts, Linux kernel version, 2-vCPU runner shape and conntrack/TIME_WAIT limits. No kernel settings or proxy policies were changed. The control altered inter-trial pacing and added an optional raw conntrack-stat observation; it did not retry measurements.

| Observation | Unguarded diagnostic | Measured-headroom control |
| --- | ---: | ---: |
| Trials recorded | 99 | 99 |
| Valid trials | 85 | 99 |
| Unexpected measured-operation errors | 16 | 0 |
| Unmeasured/skipped operations | 62,070 | 0 |
| Maximum recorded conntrack entries | 262,144 | 258,779 |
| Configured conntrack limit | 262,144 | 262,144 |
| TCP TIME_WAIT overflows during trials | 558,243 | 684,615 |
| Explicit headroom waits | 0 s | 205.08 s |

The zero-error control still had TIME_WAIT overflows, so eliminating that separate limit was not necessary to remove the reproduced failures. TCP retransmissions also remained; the result does not establish a packet-loss-free network. The principal difference is that the control retained conntrack headroom instead of filling the table.

## Evidence

- [Comparison and binary hashes](comparison.json).
- [Extracted control counters](diagnostics.json) and [control validity summary](diagnostics.md).
- [Complete compressed raw control results](results.json.gz), byte-for-byte verified against the downloaded CI artifact. The linked CI run retains all per-second samples and process logs.
- [Unguarded saturation evidence](../2026-12-09-saturation-diagnostic/README.md).

All 99 control rows were checked for 5,000 successes, zero errors, zero skipped operations and sufficient recorded pre-trial headroom. Matching binary hashes, workload inputs and unchanged kernel limits were checked independently. The 205-second pacing is recorded per trial, not included in the within-trial throughput denominator. This experiment diagnoses the test environment; it is not a sustained capacity measurement and must not replace the earlier performance screen silently.

## Remaining qualification

Earlier Mac failures remain unclassified by this Linux experiment. Time-based/open-loop runs, independent origin/load hosts, real DNS, TLS/mTLS/CRLs, larger ACLs, slow peers and sustained regression budgets remain pending. No Go/Rust correctness defect was demonstrated by the saturated Linux workload. Production DNS/IP checks, identity isolation, streaming and capacity controls remain intact.

Reproduce with `gh workflow run perf.yml --ref main -f requests=5000 -f guard_conntrack=true`. `--guard-conntrack` is a benchmark-only pacing control; it is not a production configuration option.
