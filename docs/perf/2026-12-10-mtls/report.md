# Go/Rust local performance matrix

Run: 2026-12-09T19:14:40.049517+00:00 to 2026-12-09T19:17:24.486076+00:00. 8 scenarios, 48 trials; 48 valid trials; 0 unexpected operation failures; 0 unmeasured operations. Raw data: [results.json](results.json).

Rust source `665d20c366211de226d7064078227207d46f28d7` (dirty: False); Go Smokescreen `dfc1430b2d14ecbe2624d1805314ec34deaa320f`, goproxy `96784eea89f8aa308c0a95ad82959aa5aceca96c`. Binary SHA-256 and full environment are in the raw data.

## Protocol and measurement

Separate proxy, origin and correctness-checking load generator. Each trial: 200 warmup + 1,000 measured operations; 3 repetitions. Proxy workers 4, origin/driver workers 2/2. Matched profiles disable Go upstream pooling and close origin connections; native pooling is identified separately. Fresh HTTP ends at the validated body; CONNECT reuse measures payload exchanges after admission. Direct rows diagnose harness limits and are in raw data.

This is a fixed-budget, closed-loop localhost screen. Short samples and shared-host scheduling limit generalization; p99 is not an offered-load SLO. This profile measures inbound mTLS and plaintext controls. Real DNS, CRLs, upstream TLS, WAN and sustained capacity remain unmeasured.

## Inbound mTLS boundaries

TLS 1.3, X25519, TLS_AES_128_GCM_SHA256, ECDSA P-256 certificates, HTTP/1.1 ALPN; session resumption disabled on client and both servers. The driver validates negotiated version/cipher/ALPN on every TLS connection. The same run-generated CA and client certificate are used for both proxies; hashes are in raw data. Identity comes from the verified client common name, payments, and selects an enforce service rule. Upstream traffic remains plaintext and test-local DNS/IP allowances remain explicit.

Fresh rows include TCP, full mTLS handshake, authorization and complete validated response/echo. HTTP latency stops after the full validated response body for both plaintext and mTLS controls; it excludes server EOF/close_notify. Older screens waited for HTTP server EOF and are separate measurement envelopes. Reused rows retain one authenticated connection per worker after warmup; reused CONNECT measures payload exchanges after admission. The shared driver uses the same boxed I/O interface on both transports.

Every mTLS trial runs authentication probes before timing: payments allowed; another trusted identity denied despite a spoofed role header; missing/untrusted certificates rejected before HTTP. Probe outcomes and actual/expected driver handshake counts are retained per trial. Proxy lifetime CPU/RSS include these probes and startup/warmup/teardown, so they are not TLS-only CPU or timed-window memory. CRL and resumption performance are outside this profile.

## Throughput and latency

RPS and p99 below are medians of per-trial values. Throughput ranges are min/max across all three trials. A failed trial invalidates that implementation/scenario for ranking; its raw metrics/logs remain available.

| Scenario | Go ops/s [range] | Rust ops/s [range] | Rust/Go | Go p99 µs | Rust p99 µs |
| --- | ---: | ---: | ---: | ---: | ---: |
| plain-http-fresh-c8 | 7,162 [6,764–7,307] | 15,051 [14,628–15,099] | 2.10× | 2,599 | 884 |
| mtls-http-fresh-c8 | 1,715 [1,710–1,732] | 2,353 [2,340–2,355] | 1.37× | 8,784 | 5,965 |
| plain-http-reuse-c8 | 8,802 [8,759–8,915] | 21,777 [21,558–22,092] | 2.47× | 2,581 | 698 |
| mtls-http-reuse-c8 | 9,556 [9,527–9,756] | 19,707 [19,590–20,270] | 2.06× | 2,245 | 822 |
| plain-echo-fresh-c8 | 4,633 [4,599–4,663] | 6,704 [6,692–6,754] | 1.45× | 3,467 | 2,061 |
| mtls-echo-fresh-c8 | 1,230 [1,218–1,240] | 1,815 [1,800–1,831] | 1.48× | 11,881 | 7,640 |
| plain-echo-reuse-c8 | 14,626 [14,423–14,723] | 12,616 [12,561–12,759] | 0.86× | 1,194 | 1,131 |
| mtls-echo-reuse-c8 | 9,163 [8,884–9,167] | 8,959 [8,915–9,029] | 0.98× | 1,736 | 1,808 |

## Resource use

Peak RSS is the maximum executed-process VmHWM before shutdown across repetitions on Linux (wait4 on macOS). CPU is median lifetime user+system seconds; it includes startup, warmup and teardown, not just the measured window. Linux wait4 RSS retains an inherited launcher floor and is stored only as raw diagnostic evidence; it is not used for proxy memory comparisons. Origin and driver resources are retained in JSON. These are not allocation counts or steady-state footprints.

| Scenario | Go peak RSS MiB | Rust peak RSS MiB | Go CPU seconds | Rust CPU seconds |
| --- | ---: | ---: | ---: | ---: |
| plain-http-fresh-c8 | 19.7 | 7.6 | 0.237 | 0.084 |
| mtls-http-fresh-c8 | 20.9 | 8.6 | 0.874 | 0.521 |
| plain-http-reuse-c8 | 20.0 | 7.4 | 0.208 | 0.062 |
| mtls-http-reuse-c8 | 20.6 | 8.4 | 0.189 | 0.071 |
| plain-echo-fresh-c8 | 19.6 | 7.1 | 0.311 | 0.177 |
| mtls-echo-fresh-c8 | 21.6 | 8.3 | 1.235 | 0.650 |
| plain-echo-reuse-c8 | 15.2 | 6.5 | 0.065 | 0.086 |
| mtls-echo-reuse-c8 | 18.0 | 7.6 | 0.131 | 0.128 |

## Interpretation and next measurements

Inspect overlapping ranges before interpreting a median ratio. Large fresh-connection tails can reflect localhost TCP resource pressure; a correct response alone does not prove a stable throughput sample. Native Go pooling and matched fresh-upstream profiles answer different questions. INFO logging uses each implementation's own log format/buffering to regular files, not equal-byte log workloads.

Next: diagnose any error phases, repeat unstable rows with isolated/time-based runs and host networking evidence, then use independent load/origin hosts with representative DNS, TLS, ACL sizes and sustained concurrency sweeps. Set regression budgets only after those measurements stabilize. The earlier aborted attempts remain in the artifact directory and are not merged into this run's summary.

## Environment

```text
Linux-7.0.0-1018-aws-x86_64-with-glibc2.43
Architecture:                            x86_64
CPU op-mode(s):                          32-bit, 64-bit
Address sizes:                           48 bits physical, 48 bits virtual
Byte Order:                              Little Endian
CPU(s):                                  2
On-line CPU(s) list:                     0,1
Vendor ID:                               GenuineIntel
Model name:                              Intel(R) Xeon(R) 6975P-C
CPU family:                              6
Model:                                   173
Thread(s) per core:                      2
Core(s) per socket:                      1
Socket(s):                               1
Stepping:                                1
BogoMIPS:                                5400.00
Flags:                                   fpu vme de pse tsc msr pae mce cx8 apic sep mtrr pge mca cmov pat pse36 clflush mmx fxsr sse sse2 ss ht syscall nx pdpe1gb rdtscp lm constant_tsc arch_perfmon rep_good nopl xtopology nonstop_tsc cpuid aperfmperf tsc_known_freq pni pclmulqdq monitor vmx ssse3 fma cx16 pdcm pcid sse4_1 sse4_2 x2apic movbe popcnt tsc_deadline_timer aes xsave avx f16c rdrand hypervisor lahf_lm abm 3dnowprefetch cpuid_fault ssbd ibrs ibpb stibp ibrs_enhanced tpr_shadow flexpriority ept vpid ept_ad fsgsbase tsc_adjust bmi1 avx2 smep bmi2 erms invpcid avx512f avx512dq rdseed adx smap avx512ifma clflushopt clwb avx512cd sha_ni avx512bw avx512vl xsaveopt xsavec xgetbv1 xsaves avx_vnni avx512_bf16 wbnoinvd ida arat vnmi avx512vbmi umip pku ospke waitpkg avx512_vbmi2 gfni vaes vpclmulqdq avx512_vnni avx512_bitalg tme avx512_vpopcntdq rdpid bus_lock_detect cldemote movdiri movdir64b md_clear serialize amx_bf16 avx512_fp16 amx_tile amx_int8 flush_l1d arch_capabilities
Virtualization:                          VT-x
Hypervisor vendor:                       KVM
Virtualization type:                     full
L1d cache:                               48 KiB (1 instance)
L1i cache:                               64 KiB (1 instance)
L2 cache:                                2 MiB (1 instance)
L3 cache:                                480 MiB (1 instance)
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
Vulnerability Spec rstack overflow:      Not affected
Vulnerability Spec store bypass:         Mitigation; Speculative Store Bypass disabled via prctl
Vulnerability Spectre v1:                Mitigation; usercopy/swapgs barriers and __user pointer sanitization
Vulnerability Spectre v2:                Mitigation; Enhanced / Automatic IBRS; IBPB conditional; PBRSB-eIBRS Not affected; BHI BHI_DIS_S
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
