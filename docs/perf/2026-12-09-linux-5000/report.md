# Go/Rust local performance matrix

Run: 2026-12-09T14:28:11.851084+00:00 to 2026-12-09T14:35:16.477454+00:00. 12 scenarios, 99 trials; 93 valid trials; 47 unexpected operation failures. Raw data: [results.json](results.json).

Rust source `3f369aeb4b03b34e77b32236a06f2080a26fdfde` (dirty: False); Go Smokescreen `dfc1430b2d14ecbe2624d1805314ec34deaa320f`, goproxy `96784eea89f8aa308c0a95ad82959aa5aceca96c`. Binary SHA-256 and full environment are in the raw data.

## Protocol and measurement

Separate proxy, origin and correctness-checking load generator. Each trial: 1,000 warmup + 5,000 measured operations; 3 repetitions. Proxy workers 4, origin/driver workers 2/2. Matched profiles disable Go upstream pooling and close origin connections; native pooling is identified separately. Fresh HTTP includes server EOF; CONNECT reuse measures payload exchanges after admission. Direct rows diagnose harness limits and are in raw data.

This is a fixed-budget, closed-loop localhost screen. Short samples, co-located processes, macOS TCP churn and scheduling affect results. Min/max trial ranges are not confidence intervals. Do not combine different scenarios into one speedup, infer an offered-load SLO from p99, or use these results as sustained production capacity. Real DNS, TLS/mTLS/CRLs, large policies, slow peers, WAN, chaining and soak loads are not measured.

## Throughput and latency

RPS and p99 below are medians of per-trial values. Throughput ranges are min/max across all three trials. A failed trial invalidates that implementation/scenario for ranking; its raw metrics/logs remain available.

| Scenario | Go ops/s [range] | Rust ops/s [range] | Rust/Go | Go p99 µs | Rust p99 µs |
| --- | ---: | ---: | ---: | ---: | ---: |
| http-fresh-1k-c1 | 2,527 [2,423–2,608] | 4,307 [4,204–4,370] | 1.70× | 872 | 289 |
| http-fresh-1k-c32 | 5,090 [5,040–5,523] | 9,489 [9,024–9,641] | 1.86× | 12,670 | 6,222 |
| http-fresh-64k-c32 | 4,032 [3,630–4,133] | 6,182 [5,745–6,352] | 1.53× | 15,824 | 8,771 |
| http-fresh-1m-c8 | INVALID (2/3 valid trials, 0 errors) | INVALID (1/3 valid trials, 38 errors) | — | — | — |
| http-reuse-1k-c32 | 6,754 [6,646–6,856] | 13,440 [13,429–14,282] | 1.99× | 11,171 | 4,819 |
| http-reuse-native-pool-1k-c32 | 7,906 [7,840–8,212] | 14,083 [13,546–14,167] | 1.78× | 9,871 | 4,653 |
| http-upload-64k-c16 | 3,786 [3,692–3,827] | 6,195 [5,903–6,364] | 1.64× | 9,275 | 5,075 |
| http-info-logging-1k-c16 | 4,931 [4,819–5,064] | 8,847 [8,694–9,009] | 1.79× | 7,147 | 3,391 |
| connect-fresh-1k-c1 | INVALID (2/3 valid trials, 3 errors) | INVALID (2/3 valid trials, 6 errors) | — | — | — |
| connect-fresh-64k-c32 | 3,698 [3,630–3,805] | 4,237 [4,200–4,252] | 1.15× | 17,405 | 12,503 |
| connect-reuse-1k-c32 | 48,724 [47,740–49,086] | 55,321 [52,624–55,400] | 1.14× | 1,732 | 1,118 |
| acl-deny-http-c32 | 15,802 [15,599–16,423] | 20,218 [19,880–20,856] | 1.28× | 4,706 | 2,746 |

## Resource use

Peak RSS is the maximum executed-process VmHWM before shutdown across repetitions on Linux (wait4 on macOS). CPU is median lifetime user+system seconds; it includes startup, warmup and teardown, not just the measured window. Linux wait4 RSS retains an inherited launcher floor and is stored only as raw diagnostic evidence; it is not used for proxy memory comparisons. Origin and driver resources are retained in JSON. These are not allocation counts or steady-state footprints.

| Scenario | Go peak RSS MiB | Rust peak RSS MiB | Go CPU seconds | Rust CPU seconds |
| --- | ---: | ---: | ---: | ---: |
| http-fresh-1k-c1 | unavailable | unavailable | 2.182 | 1.008 |
| http-fresh-1k-c32 | unavailable | unavailable | 1.518 | 0.601 |
| http-fresh-64k-c32 | unavailable | unavailable | 1.793 | 0.907 |
| http-fresh-1m-c8 | unavailable | unavailable | 4.307 | 3.479 |
| http-reuse-1k-c32 | unavailable | unavailable | 1.236 | 0.461 |
| http-reuse-native-pool-1k-c32 | unavailable | unavailable | 1.004 | 0.414 |
| http-upload-64k-c16 | unavailable | unavailable | 1.933 | 0.936 |
| http-info-logging-1k-c16 | unavailable | unavailable | 1.480 | 0.665 |
| connect-fresh-1k-c1 | unavailable | unavailable | 1.829 | 1.008 |
| connect-fresh-64k-c32 | unavailable | unavailable | 1.723 | 1.421 |
| connect-reuse-1k-c32 | unavailable | unavailable | 0.138 | 0.108 |
| acl-deny-http-c32 | unavailable | unavailable | 0.384 | 0.232 |

RSS measurements in this older run are unusable: wait4 retained the launcher's pre-exec memory floor. Raw values are preserved for diagnosis, excluded from all memory comparisons.


## Interpretation and next measurements

Inspect overlapping ranges before interpreting a median ratio. Large fresh-connection tails can reflect localhost TCP resource pressure; a correct response alone does not prove a stable throughput sample. Native Go pooling and matched fresh-upstream profiles answer different questions. INFO logging uses each implementation's own log format/buffering to regular files, not equal-byte log workloads.

Next: diagnose any error phases, repeat unstable rows with isolated/time-based runs and host networking evidence, then use independent load/origin hosts with representative DNS, TLS, ACL sizes and sustained concurrency sweeps. Set regression budgets only after those measurements stabilize. The earlier aborted attempts remain in the artifact directory and are not merged into this run's summary.

## Environment

```text
Linux-7.0.0-1020-azure-x86_64-with-glibc2.43
Architecture:                            x86_64
CPU op-mode(s):                          32-bit, 64-bit
Address sizes:                           48 bits physical, 48 bits virtual
Byte Order:                              Little Endian
CPU(s):                                  2
On-line CPU(s) list:                     0,1
Vendor ID:                               AuthenticAMD
Model name:                              AMD EPYC 9V45 96-Core Processor
CPU family:                              26
Model:                                   2
Thread(s) per core:                      2
Core(s) per socket:                      1
Socket(s):                               1
Stepping:                                1
BogoMIPS:                                5192.24
Flags:                                   fpu vme de pse tsc msr pae mce cx8 apic sep mtrr pge mca cmov pat pse36 clflush mmx fxsr sse sse2 ht syscall nx mmxext fxsr_opt pdpe1gb rdtscp lm constant_tsc rep_good nopl xtopology tsc_reliable nonstop_tsc cpuid extd_apicid aperfmperf tsc_known_freq pni pclmulqdq ssse3 fma cx16 pcid sse4_1 sse4_2 x2apic movbe popcnt aes xsave avx f16c rdrand hypervisor lahf_lm cmp_legacy svm cr8_legacy abm sse4a misalignsse 3dnowprefetch osvw topoext vmmcall fsgsbase bmi1 avx2 smep bmi2 erms invpcid avx512f avx512dq rdseed adx smap avx512ifma clflushopt clwb avx512cd sha_ni avx512bw avx512vl xsaveopt xsavec xgetbv1 xsaves user_shstk avx_vnni avx512_bf16 clzero xsaveerptr rdpru arat npt nrip_save tsc_scale vmcb_clean flushbyasid decodeassists pausefilter pfthreshold v_vmsave_vmload avx512vbmi umip avx512_vbmi2 gfni vaes vpclmulqdq avx512_vnni avx512_bitalg avx512_vpopcntdq rdpid fsrm avx512_vp2intersect
Virtualization:                          AMD-V
Hypervisor vendor:                       Microsoft
Virtualization type:                     full
L1d cache:                               48 KiB (1 instance)
L1i cache:                               32 KiB (1 instance)
L2 cache:                                1 MiB (1 instance)
L3 cache:                                32 MiB (1 instance)
NUMA node(s):                            1
NUMA node0 CPU(s):                       0,1
Vulnerability Gather data sampling:      Not affected
Vulnerability Ghostwrite:                Not affected
Vulnerability Indirect target selection: Not affected
Vulnerability Itlb multihit:             Not affected
Vulnerability L1tf:                      Not affected
Vulnerability Mds:                       Not affected
Vulnerability Meltdown:                  Not affected
Vulnerability Mmio stale data:           Not affected
Vulnerability Old microcode:             Not affected
Vulnerability Reg file data sampling:    Not affected
Vulnerability Retbleed:                  Not affected
Vulnerability Spec rstack overflow:      Vulnerable: Safe RET, no microcode
Vulnerability Spec store bypass:         Vulnerable
Vulnerability Spectre v1:                Mitigation; usercopy/swapgs barriers and __user pointer sanitization
Vulnerability Spectre v2:                Mitigation; Retpolines; STIBP disabled; RSB filling; PBRSB-eIBRS Not affected; BHI Not affected
Vulnerability Srbds:                     Not affected
Vulnerability Tsa:                       Not affected
Vulnerability Tsx async abort:           Not affected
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
