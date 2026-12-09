# Sampled process memory

one-second process samples during driver lifetime, including warmup; exact measurement boundaries unavailable.

sampled maxima can miss short peaks; Linux VmRSS/VmHWM are approximate, and observed VmHWM can decrease; no leak or steady-state inference.

VmRSS describes sampled resident memory; VmHWM is retained separately in each point. Roles remain separate. Missing samples are counted, and missing files remain unavailable. Sampling gaps and sampler failures are retained in resources.json. No phase-aligned or steady-state claim is made.

Linux documents these RSS counters as inaccurate ([proc_pid_status](https://man7.org/linux/man-pages/man5/proc_pid_status.5.html)). resources.json records observed high-water decreases and flags final reported peaks below earlier sampled VmHWM without replacing either value.

| Case / path / repetition | Role | Samples / snapshots | Span s | VmRSS min / median / max MiB |
| --- | --- | ---: | ---: | ---: |
| plain-http-fresh-c8-200rps-60s / go / 1 | proxy | 65 / 65 | 64.10 | 12.83 / 19.02 / 19.34 |
| plain-http-fresh-c8-200rps-60s / go / 1 | origin | 65 / 65 | 64.10 | 3.33 / 3.62 / 3.62 |
| plain-http-fresh-c8-200rps-60s / go / 1 | driver | 65 / 65 | 64.10 | 3.57 / 4.23 / 4.33 |
| plain-http-fresh-c8-200rps-60s / rust / 1 | proxy | 65 / 65 | 64.10 | 5.73 / 6.54 / 6.55 |
| plain-http-fresh-c8-200rps-60s / rust / 1 | origin | 65 / 65 | 64.10 | 3.52 / 3.83 / 3.83 |
| plain-http-fresh-c8-200rps-60s / rust / 1 | driver | 65 / 65 | 64.10 | 3.54 / 4.14 / 4.23 |
| plain-http-fresh-c8-200rps-60s / go / 2 | proxy | 65 / 65 | 64.10 | 13.00 / 19.09 / 19.47 |
| plain-http-fresh-c8-200rps-60s / go / 2 | origin | 65 / 65 | 64.10 | 3.39 / 3.71 / 3.71 |
| plain-http-fresh-c8-200rps-60s / go / 2 | driver | 65 / 65 | 64.10 | 3.55 / 4.15 / 4.25 |
| plain-http-fresh-c8-200rps-60s / rust / 2 | proxy | 65 / 65 | 64.10 | 5.59 / 6.38 / 6.38 |
| plain-http-fresh-c8-200rps-60s / rust / 2 | origin | 65 / 65 | 64.10 | 3.50 / 3.81 / 3.81 |
| plain-http-fresh-c8-200rps-60s / rust / 2 | driver | 65 / 65 | 64.10 | 3.49 / 4.09 / 4.18 |
| plain-http-fresh-c8-200rps-60s / go / 3 | proxy | 65 / 65 | 64.10 | 12.89 / 18.93 / 19.33 |
| plain-http-fresh-c8-200rps-60s / go / 3 | origin | 65 / 65 | 64.10 | 3.36 / 3.67 / 3.67 |
| plain-http-fresh-c8-200rps-60s / go / 3 | driver | 65 / 65 | 64.10 | 3.54 / 4.14 / 4.23 |
| plain-http-fresh-c8-200rps-60s / rust / 3 | proxy | 65 / 65 | 64.10 | 5.61 / 6.36 / 6.39 |
| plain-http-fresh-c8-200rps-60s / rust / 3 | origin | 65 / 65 | 64.10 | 3.50 / 3.81 / 3.81 |
| plain-http-fresh-c8-200rps-60s / rust / 3 | driver | 65 / 65 | 64.10 | 3.40 / 4.00 / 4.10 |
| mtls-http-fresh-c8-200rps-60s / go / 1 | proxy | 65 / 65 | 64.11 | 14.95 / 19.88 / 20.50 |
| mtls-http-fresh-c8-200rps-60s / go / 1 | origin | 65 / 65 | 64.11 | 3.76 / 3.82 / 3.82 |
| mtls-http-fresh-c8-200rps-60s / go / 1 | driver | 65 / 65 | 64.11 | 4.28 / 5.10 / 5.22 |
| mtls-http-fresh-c8-200rps-60s / rust / 1 | proxy | 65 / 65 | 64.10 | 6.86 / 7.38 / 7.40 |
| mtls-http-fresh-c8-200rps-60s / rust / 1 | origin | 65 / 65 | 64.10 | 3.66 / 3.70 / 3.71 |
| mtls-http-fresh-c8-200rps-60s / rust / 1 | driver | 65 / 65 | 64.10 | 4.18 / 5.07 / 5.19 |
| mtls-http-fresh-c8-200rps-60s / go / 2 | proxy | 65 / 65 | 64.10 | 15.04 / 19.78 / 20.50 |
| mtls-http-fresh-c8-200rps-60s / go / 2 | origin | 65 / 65 | 64.10 | 3.54 / 3.60 / 3.60 |
| mtls-http-fresh-c8-200rps-60s / go / 2 | driver | 65 / 65 | 64.10 | 4.25 / 5.16 / 5.31 |
| mtls-http-fresh-c8-200rps-60s / rust / 2 | proxy | 65 / 65 | 64.10 | 6.78 / 7.27 / 7.33 |
| mtls-http-fresh-c8-200rps-60s / rust / 2 | origin | 65 / 65 | 64.10 | 3.59 / 3.64 / 3.64 |
| mtls-http-fresh-c8-200rps-60s / rust / 2 | driver | 65 / 65 | 64.10 | 4.21 / 5.09 / 5.25 |
| mtls-http-fresh-c8-200rps-60s / go / 3 | proxy | 65 / 65 | 64.11 | 14.92 / 20.01 / 20.85 |
| mtls-http-fresh-c8-200rps-60s / go / 3 | origin | 65 / 65 | 64.11 | 3.67 / 3.72 / 3.72 |
| mtls-http-fresh-c8-200rps-60s / go / 3 | driver | 65 / 65 | 64.11 | 4.20 / 5.19 / 5.29 |
| mtls-http-fresh-c8-200rps-60s / rust / 3 | proxy | 65 / 65 | 64.10 | 6.91 / 7.39 / 7.40 |
| mtls-http-fresh-c8-200rps-60s / rust / 3 | origin | 65 / 65 | 64.10 | 3.61 / 3.66 / 3.66 |
| mtls-http-fresh-c8-200rps-60s / rust / 3 | driver | 65 / 65 | 64.10 | 4.20 / 5.11 / 5.21 |
| plain-echo-fresh-c8-200rps-60s / go / 1 | proxy | 65 / 65 | 64.10 | 13.07 / 19.15 / 19.84 |
| plain-echo-fresh-c8-200rps-60s / go / 1 | origin | 65 / 65 | 64.10 | 3.43 / 3.75 / 3.75 |
| plain-echo-fresh-c8-200rps-60s / go / 1 | driver | 65 / 65 | 64.10 | 3.64 / 4.18 / 4.27 |
| plain-echo-fresh-c8-200rps-60s / rust / 1 | proxy | 65 / 65 | 64.10 | 5.46 / 6.20 / 6.20 |
| plain-echo-fresh-c8-200rps-60s / rust / 1 | origin | 65 / 65 | 64.10 | 3.40 / 3.78 / 3.78 |
| plain-echo-fresh-c8-200rps-60s / rust / 1 | driver | 65 / 65 | 64.10 | 3.67 / 4.24 / 4.34 |
| plain-echo-fresh-c8-200rps-60s / go / 2 | proxy | 65 / 65 | 64.11 | 12.98 / 19.28 / 19.68 |
| plain-echo-fresh-c8-200rps-60s / go / 2 | origin | 65 / 65 | 64.11 | 3.45 / 3.77 / 3.77 |
| plain-echo-fresh-c8-200rps-60s / go / 2 | driver | 65 / 65 | 64.11 | 3.59 / 4.13 / 4.23 |
| plain-echo-fresh-c8-200rps-60s / rust / 2 | proxy | 65 / 65 | 64.10 | 5.60 / 6.29 / 6.30 |
| plain-echo-fresh-c8-200rps-60s / rust / 2 | origin | 65 / 65 | 64.10 | 3.41 / 3.73 / 3.73 |
| plain-echo-fresh-c8-200rps-60s / rust / 2 | driver | 65 / 65 | 64.10 | 3.50 / 4.05 / 4.14 |
| plain-echo-fresh-c8-200rps-60s / go / 3 | proxy | 65 / 65 | 64.10 | 12.77 / 19.07 / 19.81 |
| plain-echo-fresh-c8-200rps-60s / go / 3 | origin | 65 / 65 | 64.10 | 3.34 / 3.64 / 3.64 |
| plain-echo-fresh-c8-200rps-60s / go / 3 | driver | 65 / 65 | 64.10 | 3.59 / 4.13 / 4.22 |
| plain-echo-fresh-c8-200rps-60s / rust / 3 | proxy | 65 / 65 | 64.10 | 5.66 / 6.29 / 6.30 |
| plain-echo-fresh-c8-200rps-60s / rust / 3 | origin | 65 / 65 | 64.10 | 3.54 / 3.84 / 3.84 |
| plain-echo-fresh-c8-200rps-60s / rust / 3 | driver | 65 / 65 | 64.10 | 3.64 / 4.18 / 4.28 |
| mtls-echo-fresh-c8-200rps-60s / go / 1 | proxy | 65 / 65 | 64.11 | 14.91 / 19.86 / 20.21 |
| mtls-echo-fresh-c8-200rps-60s / go / 1 | origin | 65 / 65 | 64.11 | 3.62 / 3.66 / 3.66 |
| mtls-echo-fresh-c8-200rps-60s / go / 1 | driver | 65 / 65 | 64.11 | 4.34 / 5.33 / 5.44 |
| mtls-echo-fresh-c8-200rps-60s / rust / 1 | proxy | 65 / 65 | 64.10 | 6.80 / 7.34 / 7.34 |
| mtls-echo-fresh-c8-200rps-60s / rust / 1 | origin | 65 / 65 | 64.10 | 3.59 / 3.63 / 3.63 |
| mtls-echo-fresh-c8-200rps-60s / rust / 1 | driver | 65 / 65 | 64.10 | 4.40 / 5.32 / 5.46 |
| mtls-echo-fresh-c8-200rps-60s / go / 2 | proxy | 65 / 65 | 64.12 | 15.09 / 19.90 / 20.31 |
| mtls-echo-fresh-c8-200rps-60s / go / 2 | origin | 65 / 65 | 64.12 | 3.62 / 3.66 / 3.70 |
| mtls-echo-fresh-c8-200rps-60s / go / 2 | driver | 65 / 65 | 64.12 | 4.39 / 5.32 / 5.47 |
| mtls-echo-fresh-c8-200rps-60s / rust / 2 | proxy | 65 / 65 | 64.10 | 6.86 / 7.39 / 7.39 |
| mtls-echo-fresh-c8-200rps-60s / rust / 2 | origin | 65 / 65 | 64.10 | 3.77 / 3.80 / 3.80 |
| mtls-echo-fresh-c8-200rps-60s / rust / 2 | driver | 65 / 65 | 64.10 | 4.30 / 5.26 / 5.37 |
| mtls-echo-fresh-c8-200rps-60s / go / 3 | proxy | 65 / 65 | 64.11 | 14.99 / 19.87 / 20.19 |
| mtls-echo-fresh-c8-200rps-60s / go / 3 | origin | 65 / 65 | 64.11 | 3.68 / 3.71 / 3.71 |
| mtls-echo-fresh-c8-200rps-60s / go / 3 | driver | 65 / 65 | 64.11 | 4.38 / 5.37 / 5.51 |
| mtls-echo-fresh-c8-200rps-60s / rust / 3 | proxy | 65 / 65 | 64.10 | 6.83 / 7.31 / 7.34 |
| mtls-echo-fresh-c8-200rps-60s / rust / 3 | origin | 65 / 65 | 64.10 | 3.78 / 3.82 / 3.82 |
| mtls-echo-fresh-c8-200rps-60s / rust / 3 | driver | 65 / 65 | 64.10 | 4.38 / 5.34 / 5.44 |
