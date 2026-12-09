# Go/Rust local performance matrix

Run: 2026-12-09T14:38:44.103670+00:00 to 2026-12-09T14:42:09.038580+00:00. 12 scenarios, 99 trials; 99 valid trials; 0 unexpected operation failures. Raw data: [results.json](results.json).

Rust source `822bd676a547533653c84253d5ed832148fe39dd` (dirty: False); Go Smokescreen `dfc1430b2d14ecbe2624d1805314ec34deaa320f`, goproxy `96784eea89f8aa308c0a95ad82959aa5aceca96c`. Binary SHA-256 and full environment are in the raw data.

## Protocol and measurement

Separate proxy, origin and correctness-checking load generator. Each trial: 200 warmup + 1,000 measured operations; 3 repetitions. Proxy workers 4, origin/driver workers 2/2. Matched profiles disable Go upstream pooling and close origin connections; native pooling is identified separately. Fresh HTTP includes server EOF; CONNECT reuse measures payload exchanges after admission. Direct rows diagnose harness limits and are in raw data.

This is a fixed-budget, closed-loop localhost screen. Short samples, co-located processes, macOS TCP churn and scheduling affect results. Min/max trial ranges are not confidence intervals. Do not combine different scenarios into one speedup, infer an offered-load SLO from p99, or use these results as sustained production capacity. Real DNS, TLS/mTLS/CRLs, large policies, slow peers, WAN, chaining and soak loads are not measured.

## Throughput and latency

RPS and p99 below are medians of per-trial values. Throughput ranges are min/max across all three trials. A failed trial invalidates that implementation/scenario for ranking; its raw metrics/logs remain available.

| Scenario | Go ops/s [range] | Rust ops/s [range] | Rust/Go | Go p99 µs | Rust p99 µs |
| --- | ---: | ---: | ---: | ---: | ---: |
| http-fresh-1k-c1 | 2,572 [2,571–2,582] | 5,350 [5,327–5,399] | 2.08× | 825 | 238 |
| http-fresh-1k-c32 | 5,111 [4,997–5,274] | 10,642 [9,938–11,313] | 2.08× | 12,190 | 4,816 |
| http-fresh-64k-c32 | 3,788 [2,387–3,839] | 6,039 [5,954–6,201] | 1.59× | 15,201 | 9,275 |
| http-fresh-1m-c8 | 785 [781–798] | 890 [882–898] | 1.13× | 15,632 | 14,323 |
| http-reuse-1k-c32 | 5,987 [5,783–6,146] | 15,726 [15,403–16,617] | 2.63× | 10,942 | 3,361 |
| http-reuse-native-pool-1k-c32 | 7,094 [6,955–7,199] | 16,123 [15,904–16,400] | 2.27× | 12,243 | 3,287 |
| http-upload-64k-c16 | 3,485 [3,453–3,560] | 6,141 [6,087–6,142] | 1.76× | 9,163 | 4,432 |
| http-info-logging-1k-c16 | 4,833 [4,809–4,994] | 10,057 [9,812–10,278] | 2.08× | 6,352 | 2,863 |
| connect-fresh-1k-c1 | 3,189 [3,105–3,236] | 5,643 [4,961–5,675] | 1.77× | 798 | 228 |
| connect-fresh-64k-c32 | 3,412 [3,311–3,466] | 4,507 [4,482–4,583] | 1.32× | 18,048 | 11,205 |
| connect-reuse-1k-c32 | 57,878 [55,994–58,257] | 64,980 [64,662–65,752] | 1.12× | 2,576 | 767 |
| acl-deny-http-c32 | 16,765 [15,777–17,012] | 25,362 [25,274–26,269] | 1.51× | 4,864 | 2,144 |

## Resource use

Peak RSS is the maximum executed-process VmHWM before shutdown across repetitions on Linux (wait4 on macOS). CPU is median lifetime user+system seconds; it includes startup, warmup and teardown, not just the measured window. Linux wait4 RSS retains an inherited launcher floor and is stored only as raw diagnostic evidence; it is not used for proxy memory comparisons. Origin and driver resources are retained in JSON. These are not allocation counts or steady-state footprints.

| Scenario | Go peak RSS MiB | Rust peak RSS MiB | Go CPU seconds | Rust CPU seconds |
| --- | ---: | ---: | ---: | ---: |
| http-fresh-1k-c1 | 19.1 | 6.2 | 0.473 | 0.167 |
| http-fresh-1k-c32 | 21.0 | 10.6 | 0.339 | 0.112 |
| http-fresh-64k-c32 | 23.5 | 10.7 | 0.387 | 0.177 |
| http-fresh-1m-c8 | 19.9 | 13.6 | 0.908 | 0.687 |
| http-reuse-1k-c32 | 20.9 | 9.6 | 0.309 | 0.087 |
| http-reuse-native-pool-1k-c32 | 20.9 | 9.4 | 0.263 | 0.083 |
| http-upload-64k-c16 | 20.6 | 9.5 | 0.447 | 0.187 |
| http-info-logging-1k-c16 | 19.7 | 8.4 | 0.358 | 0.130 |
| connect-fresh-1k-c1 | 19.0 | 6.2 | 0.391 | 0.165 |
| connect-fresh-64k-c32 | 24.2 | 8.7 | 0.400 | 0.243 |
| connect-reuse-1k-c32 | 16.2 | 7.1 | 0.034 | 0.021 |
| acl-deny-http-c32 | 20.1 | 7.0 | 0.089 | 0.042 |

## Interpretation and next measurements

Inspect overlapping ranges before interpreting a median ratio. Large fresh-connection tails can reflect localhost TCP resource pressure; a correct response alone does not prove a stable throughput sample. Native Go pooling and matched fresh-upstream profiles answer different questions. INFO logging uses each implementation's own log format/buffering to regular files, not equal-byte log workloads.

Next: diagnose any error phases, repeat unstable rows with isolated/time-based runs and host networking evidence, then use independent load/origin hosts with representative DNS, TLS, ACL sizes and sustained concurrency sweeps. Set regression budgets only after those measurements stabilize. The earlier aborted attempts remain in the artifact directory and are not merged into this run's summary.

## Environment

```text
Linux-7.0.0-1020-azure-x86_64-with-glibc2.43
Architecture:                            x86_64
CPU op-mode(s):                          32-bit, 64-bit
Address sizes:                           48 bits physical, 57 bits virtual
Byte Order:                              Little Endian
CPU(s):                                  2
On-line CPU(s) list:                     0,1
Vendor ID:                               GenuineIntel
Model name:                              INTEL(R) XEON(R) PLATINUM 8573C
CPU family:                              6
Model:                                   207
Thread(s) per core:                      2
Core(s) per socket:                      1
Socket(s):                               1
Stepping:                                2
CPU(s) scaling MHz:                      135%
CPU max MHz:                             2300.0000
CPU min MHz:                             800.0000
BogoMIPS:                                4599.99
Flags:                                   fpu vme de pse tsc msr pae mce cx8 apic sep mtrr pge mca cmov pat pse36 clflush mmx fxsr sse sse2 ss ht syscall nx pdpe1gb rdtscp lm constant_tsc rep_good nopl xtopology tsc_reliable nonstop_tsc cpuid aperfmperf tsc_known_freq pni pclmulqdq vmx ssse3 fma cx16 pcid sse4_1 sse4_2 x2apic movbe popcnt tsc_deadline_timer aes xsave avx f16c rdrand hypervisor lahf_lm abm 3dnowprefetch tpr_shadow ept vpid fsgsbase tsc_adjust bmi1 hle avx2 smep bmi2 erms invpcid rtm avx512f avx512dq rdseed adx smap avx512ifma clflushopt clwb avx512cd sha_ni avx512bw avx512vl xsaveopt xsavec xgetbv1 xsaves vnmi avx512vbmi umip avx512_vbmi2 gfni vaes vpclmulqdq avx512_vnni avx512_bitalg avx512_vpopcntdq la57 rdpid fsrm arch_capabilities
Virtualization:                          VT-x
Hypervisor vendor:                       Microsoft
Virtualization type:                     full
L1d cache:                               48 KiB (1 instance)
L1i cache:                               32 KiB (1 instance)
L2 cache:                                2 MiB (1 instance)
L3 cache:                                260 MiB (1 instance)
NUMA node(s):                            1
NUMA node0 CPU(s):                       0,1
Vulnerability Gather data sampling:      Not affected
Vulnerability Ghostwrite:                Not affected
Vulnerability Indirect target selection: Mitigation; Aligned branch/return thunks
Vulnerability Itlb multihit:             Not affected
Vulnerability L1tf:                      Not affected
Vulnerability Mds:                       Not affected
Vulnerability Meltdown:                  Not affected
Vulnerability Mmio stale data:           Not affected
Vulnerability Old microcode:             Not affected
Vulnerability Reg file data sampling:    Not affected
Vulnerability Retbleed:                  Vulnerable
Vulnerability Spec rstack overflow:      Not affected
Vulnerability Spec store bypass:         Vulnerable
Vulnerability Spectre v1:                Mitigation; usercopy/swapgs barriers and __user pointer sanitization
Vulnerability Spectre v2:                Mitigation; Retpolines; STIBP disabled; RSB filling; PBRSB-eIBRS Not affected; BHI Retpoline
Vulnerability Srbds:                     Not affected
Vulnerability Tsa:                       Not affected
Vulnerability Tsx async abort:           Vulnerable: Clear CPU buffers attempted, no microcode; SMT Host state unknown
Vulnerability Vmscape:                   Not affected

go version go1.26.0 linux/amd64
rustc 1.100.1 (20ddd0171 2026-11-25)
binary: rustc
commit-hash: 20ddd01716a87c0fcf06ae4752d85a4abc15bcdf
commit-date: 2026-11-25
host: x86_64-unknown-linux-gnu
release: 1.100.1
LLVM version: 23.1.5
```
