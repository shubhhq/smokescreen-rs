# Captured Linux flow-table saturation

[Instrumented 5,000-operation run](https://github.com/shubhhq/smokescreen-rs/actions/runs/48329142338), source `5801388`: all 99 trials recorded; 14 invalid. Unlike the earlier screen, this run stops issuing work after the first measured failure and records skipped operations. It is diagnostic evidence, not a replacement speed ranking.

The runner's `nf_conntrack_max` was 262,144. Every invalid trial reached that count in at least one recorded snapshot. Three direct-origin trials failed as well. At the first failing 1 MiB HTTP trial, entries started at 255,305; subsequent Go, Rust and direct-origin trials began at or near the cap and timed out during connection setup. TCP retransmissions rose, while listen-drop counters remained zero. TIME_WAIT also reached its separate 32,768 limit; the captured counters alone do not isolate the contribution of each limit.

The proposed control keeps the same proxies, workload and kernel limits, but explicitly waits between trials until conntrack has measured headroom for the worst-case flow budget. It does not change settings or retry failed measurements. The [completed control](../2026-12-09-conntrack-control/README.md) passed all 99 trials with identical binaries and unchanged limits, supporting conntrack exhaustion as the cause of this Linux failure sequence. It waited 205 seconds in total; this is a paced diagnostic result. Earlier Mac failures are not diagnosed by Linux-only telemetry.

- [All extracted per-trial counters](diagnostics.json).
- [Invalid-trial summary](diagnostics.md).
- [Complete compressed raw results](results.json.gz), including before/after/cleanup snapshots.
- The linked CI artifact retains the per-second telemetry and process logs.

Namespace-wide counters include runner background activity and effects of aborting failed requests. Missing interfaces are preserved as unavailable. CPU/memory evidence, kernel settings, binary hashes and exact source/toolchains are recorded in the raw artifact. Production IP filtering, DNS validation, identity isolation and kernel settings were unchanged.
