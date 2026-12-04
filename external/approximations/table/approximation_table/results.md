# Verification times for approximated activations

Written by `approximation_table.py`. **With pass**: `volta.solve` with the transformation pass, end to end (median of its runs). **Lean**: the claim each output is within epsilon of the spec over the reals, with no rewrite and no folded constant, proved by a Claude Code agent and checked by Lean and `leanchecker`. Prep: running the kernel, stating the claim and compiling it. Write: the agent's session minus its `check_proof` calls. Verify: those calls (their number in parentheses). Total excludes the independent recheck. Speedup: Lean total over the time with the pass. Cost: Claude Code's estimate at API prices of the proving attempt, and of every attempt at the kernel, failed tighter tolerances included. Max error: the statement's largest error over its domain in 80-digit arithmetic, so no smaller epsilon holds.

| Group | Kernel | With pass (s) | Max error | epsilon | Prep (s) | Write (s) | Verify (s) | Total (s) | Speedup | Cost (USD) | All attempts (USD) |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| Elementwise Triton | tanh | 0.0019 | 7.29e-08 | 9e-8 | 37 | 826 | 133 (3) | 996 | 519,954x | 3.12 | 3.12 |
| Elementwise Triton | softplus | 0.0022 | 9.33e-07 | 2e-6 (\|x\| <= 88) | 37 | 554 | 253 (4) | 844 | 390,175x | 1.95 | 1.95 |
| Elementwise Triton | gelu_erf_as | 0.0017 | 2.12e-07 | 3e-7 | 13 | 2384 | 4439 (18) | 6836 | 4,009,583x | 8.91 | 8.91 |
| Elementwise Triton | gelu_erf | 0.0027 | 6.61e-09 | 1e-5 | 148 | 2934 | 741 (4) | 3823 | 1,419,836x | 11.73 | 11.73 + n/a |
| GEMM + activation | CUTLASS GELU (tanh) | 12.4 | 6.15e-09 | 8e-9 | 40 | 872 | 133 (3) | 1045 | 84.4x | 3.51 | 3.51 |
| GEMM + activation | AMD sigmoid | 9.72 | 2.99e-09 | 4e-9 | 226 | 632 | 587 (2) | 1444 | 149x | 2.32 | 2.32 |
| GEMM + activation | OpenCL SiLU | 11.5 | 5.86e-09 | 8e-9 | 43 | 591 | 518 (1) | 1152 | 99.9x | 2.11 | 2.11 |
| GEMM + activation | Triton GELU (tanh) | 21.2 | 6.61e-09 | 8e-9 | 265 | 655 | 294 (3) | 1214 | 57.4x | 2.81 | 2.81 |

## Every Lean attempt

| Kernel | epsilon | Proved | Prep (s) | Write (s) | Verify (s) | Total (s) | Turns | Cost (USD) | Note |
|---|---:|---|---:|---:|---:|---:|---:|---:|---|
| tanh | 9e-8 | yes | 37 | 826 | 133 (3) | 996 | 16 | 3.12 |  |
| softplus | 2e-6 | yes | 37 | 554 | 253 (4) | 844 | 18 | 1.95 |  |
| gelu_erf_as | 3e-7 | yes | 13 | 2384 | 4439 (18) | 6836 | 62 | 8.91 |  |
| gelu_erf | 8e-9 | stopped | | | | | | n/a | Lean proof failed: Lean prover: Claude Code exited (exit status: 143) without a result: |
| gelu_erf | 1e-7 | stopped | | | | | | n/a | Lean proof failed: Lean prover: Claude Code exited (exit status: 143) without a result: |
| gelu_erf | 1e-6 | stopped | | | | | | n/a | Lean proof failed: Lean prover: Claude Code exited (exit status: 143) without a result: |
| gelu_erf | 1e-5 | yes | 148 | 2934 | 741 (4) | 3823 | 39 | 11.73 |  |
| CUTLASS GELU (tanh) | 8e-9 | yes | 40 | 872 | 133 (3) | 1045 | 15 | 3.51 |  |
| AMD sigmoid | 4e-9 | yes | 226 | 632 | 587 (2) | 1444 | 10 | 2.32 |  |
| OpenCL SiLU | 8e-9 | yes | 43 | 591 | 518 (1) | 1152 | 6 | 2.11 |  |
| Triton GELU (tanh) | 8e-9 | yes | 265 | 655 | 294 (3) | 1214 | 15 | 2.81 |  |

## Where each maximum error is

- tanh: 7.2946e-08 at x = 0.6, over all reals
- softplus: 9.3285e-07 at x = 88, over |x| <= 88
- gelu_erf_as: 2.1200e-07 at x = 3.08111, over all reals
- gelu_erf: 6.6071e-09 at x = -1.4184, over all reals
- CUTLASS GELU (tanh): 6.1550e-09 at x = -1.22438, over all reals
- AMD sigmoid: 2.9886e-09 at x = 1.5434, over all reals
- OpenCL SiLU: 5.8636e-09 at x = 2.39936, over all reals
- Triton GELU (tanh): 6.6063e-09 at x = -1.27234, over all reals
