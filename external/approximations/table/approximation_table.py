"""Fill the paper's table of verification times for approximated activations (Table 4).

    uv run --reinstall-package volta --package volta python \
        external/approximations/table/approximation_table.py [--jobs N] [--no-lean] [--force] [CASE...]

Eight kernels: four elementwise Triton activations (`../../triton_polynomial_approximation/`)
and four 64 x 256 GEMM tiles fused with an activation (`../`). Each is verified two ways:

- With the transformation pass: `volta.solve` with its rewrites, which read each library
  approximation (libdevice's `tanhf`, `erff` and `logf`, Abramowitz and Stegun's `erf`, the tanh
  GELU's constants, LLVM's denormal guard of `exp`) as the function it approximates. The time is
  the call's, end to end: parsing, symbolic execution, the graph checks and the solver.
- With Lean instead: `volta.prove_lean`, whose claim sees no rewrite and no folded constant: each
  output within `epsilon` of the spec over the reals, `2^y` as `exp(y log 2)`. A Claude Code agent
  writes the proof. Prep is the run, the statement and compiling it; Verify is the agent's
  `check_proof` calls (their count in parentheses); Write is the rest of its session. Total is
  Prep + Write + Verify, without the independent recheck after the session.

`epsilon` is the smallest tolerance that was proved: `approximation_error.py` finds each
statement's largest error over the claimed domain (no smaller `epsilon` is true), the first
attempt claims it rounded up to one significant digit after a 20% margin, and each failed attempt
is retried at ten times its tolerance, up to 1/1000. Everything goes to `approximation_table/`
beside this script: `results.json` (every measurement and attempt), `results.md` (the table), and
`lean/<case>/` (the proved `challenge.lean` and `proof.lean`, and `attempts.json`). A later run
reuses `results.json` and measures only what it lacks, unless `--force`. Lean needs Claude Code
and `$VOLTA_LEAN_PROJECT` (or the repository's `.env`).
"""

import argparse
import datetime
import importlib.util
import json
import math
import os
import shutil
import statistics
import sys
import threading
import time
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass
from decimal import Decimal
from fractions import Fraction
from pathlib import Path

import volta

HERE = Path(__file__).resolve().parent
REPO_ROOT = HERE.parents[2]
OUT = HERE / "approximation_table"
# A second run at once (another set of cases) keeps its own file, merged afterwards.
RESULTS = OUT / os.environ.get("APPROXIMATION_TABLE_RESULTS", "results.json")
WORK = REPO_ROOT / "target" / "lean" / "approximation-table"
MARGIN = Decimal("1.2")
LADDER = 10
LARGEST = Fraction(1, 1000)


def load(name: str, path: Path):
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    sys.modules[name] = module
    spec.loader.exec_module(module)
    return module


sys.path.insert(0, str(HERE))
import approximation_error  # noqa: E402

TABLE = load("approximations_table", HERE / "table.py")
ELEMENTWISE = load("triton_polynomial_prove",
                   REPO_ROOT / "external" / "triton_polynomial_approximation" / "prove.py")


@dataclass(frozen=True)
class Case:
    key: str
    label: str
    group: str  # "elementwise" or "gemm"

    def launch(self):
        """(path, config, kernel name, spec text, dims, input bound)."""
        if self.group == "elementwise":
            config, launch = ELEMENTWISE.load_launch(self.key)
            spec = (ELEMENTWISE.ROOT / launch["spec"]).read_text()
            return (ELEMENTWISE.ROOT / f"{self.key}.ptx", config, launch["kernel"], spec,
                    launch["dims"], ELEMENTWISE.INPUT_BOUNDS.get(self.key))
        folder, name = self.key.split("/")
        framework = next(f for f in TABLE.FRAMEWORKS if f.folder == folder)
        kernel = TABLE.Kernel(framework, name)
        launch = TABLE.load_launch(kernel)
        return (kernel.path, launch.config, launch.kernel, launch.spec, launch.dims,
                TABLE.INPUT_BOUNDS.get(self.key))


CASES = (
    Case("tanh", "tanh", "elementwise"),
    Case("softplus", "softplus", "elementwise"),
    Case("gelu_erf_as", "gelu_erf_as", "elementwise"),
    Case("gelu_erf", "gelu_erf", "elementwise"),
    Case("cutlass/gelu_tanh", "CUTLASS GELU (tanh)", "gemm"),
    Case("composable_kernel/sigmoid", "AMD sigmoid", "gemm"),
    Case("opencl/silu", "OpenCL SiLU", "gemm"),
    Case("triton/gelu_tanh", "Triton GELU (tanh)", "gemm"),
)


def with_pass(case: Case, repeats: int) -> dict:
    path, config, kernel, spec, dims, _ = case.launch()
    seconds, verdict, evidence = [], None, ""
    for _ in range(repeats):
        start = time.monotonic()
        result = volta.solve(path, config, kernel=kernel, spec=spec, dims=dims, rewrites=True)
        seconds.append(time.monotonic() - start)
        verdict, evidence = result.verdict, (result.evidence[0] if result.evidence else "")
    return {"verdict": verdict, "evidence": evidence, "seconds": statistics.median(seconds),
            "runs": seconds}


def first_tolerance(error: Decimal) -> Fraction:
    """`error * MARGIN` rounded up to one significant digit."""
    target = error * MARGIN
    exponent = math.floor(math.log10(target))
    digit = math.ceil(target / Decimal(10) ** exponent)
    return Fraction(digit) * Fraction(10) ** exponent


def tolerances(error: Decimal) -> list[Fraction]:
    ladder = [first_tolerance(error)]
    while ladder[-1] * LADDER <= LARGEST:
        ladder.append(ladder[-1] * LADDER)
    return ladder


def text(tolerance: Fraction) -> str:
    return f"{tolerance.numerator}/{tolerance.denominator}"


def scientific(tolerance: Fraction) -> str:
    exponent = math.floor(math.log10(tolerance))
    mantissa = tolerance / Fraction(10) ** exponent
    return (f"{mantissa}" if mantissa.denominator == 1 else f"{float(mantissa):g}") + f"e{exponent}"


def prove(case: Case, tolerance: Fraction, max_turns: int) -> dict:
    path, config, kernel, spec, dims, bound = case.launch()
    directory = WORK / case.key / text(tolerance).replace("/", "_")
    shutil.rmtree(directory, ignore_errors=True)
    start = time.monotonic()
    try:
        result = volta.prove_lean(path, config, kernel=kernel, spec=spec, dims=dims,
                                  tolerance=text(tolerance), input_bound=bound,
                                  equivalence=False, output_dir=directory, max_turns=max_turns)
    except volta.VoltaError as error:
        return {"tolerance": text(tolerance), "proved": False, "error": str(error),
                "wall_seconds": time.monotonic() - start}
    prep, verify = result.preparation_seconds, result.checking_seconds
    write = result.duration_seconds - verify
    attempt = {
        "date": datetime.date.today().isoformat(),
        "tolerance": text(tolerance),
        "input_bound": bound,
        "proved": result.proved,
        "statements": result.statements,
        "proved_statements": result.proved_statements,
        "prep_seconds": prep,
        "write_seconds": write,
        "verify_seconds": verify,
        "verify_calls": len(result.check_seconds),
        "check_seconds": result.check_seconds,
        "total_seconds": prep + result.duration_seconds,
        "final_check_seconds": result.final_check_seconds,
        "turns": result.turns,
        "cost_usd": result.cost_usd,
        "summary": result.summary[-2000:],
        "directory": str(directory),
    }
    if result.proved:
        saved = OUT / "lean" / case.key
        saved.mkdir(parents=True, exist_ok=True)
        for name in ("challenge.lean", "proof.lean"):
            shutil.copyfile(directory / name, saved / name)
    return attempt


def record_attempt(case: Case, attempt: dict) -> None:
    path = OUT / "lean" / case.key / "attempts.json"
    path.parent.mkdir(parents=True, exist_ok=True)
    attempts = json.loads(path.read_text()) if path.exists() else []
    path.write_text(json.dumps(attempts + [attempt], indent=2) + "\n")


def lean(case: Case, entry: dict, save, max_turns: int, start: Fraction | None = None) -> None:
    """Attempts from the tightest true tolerance (or `start`) upward until one is proved."""
    error = Decimal(entry["error"]["max"])
    ladder = tolerances(error) if start is None else [start]
    for tolerance in ladder:
        attempts = entry.setdefault("attempts", [])
        if any(a["tolerance"] == text(tolerance) for a in attempts):
            if any(a["tolerance"] == text(tolerance) and a["proved"] for a in attempts):
                return
            continue
        print(f"[{case.key}] Lean within {scientific(tolerance)} ...", flush=True)
        attempt = prove(case, tolerance, max_turns)
        record_attempt(case, attempt)
        save(lambda: attempts.append(attempt))
        status = "proved" if attempt["proved"] else "not proved"
        detail = attempt.get("error") or f"{attempt['total_seconds']:.0f} s, {attempt['turns']} turns"
        print(f"[{case.key}] {status} within {scientific(tolerance)} ({detail[:300]})", flush=True)
        if attempt["proved"]:
            return


def proved_attempt(entry: dict) -> dict | None:
    proved = [a for a in entry.get("attempts", []) if a["proved"]]
    return min(proved, key=lambda a: Fraction(a["tolerance"])) if proved else None


def seconds(value: float) -> str:
    if value < 0.1:
        return f"{value:.2g}"
    return f"{value:.2f}" if value < 10 else f"{value:.1f}"


def ratio(value: float) -> str:
    return f"{value:,.0f}x" if value >= 100 else f"{value:.1f}x"


def write_markdown(results: dict) -> None:
    lines = [
        "# Verification times for approximated activations",
        "",
        "Written by `approximation_table.py`. **With pass**: `volta.solve` with the transformation "
        "pass, end to end (median of its runs). **Lean**: the claim each output is within "
        "epsilon of the spec over the reals, with no rewrite and no folded constant, proved by a "
        "Claude Code agent and checked by Lean and `leanchecker`. Prep: running the kernel, "
        "stating the claim and compiling it. Write: the agent's session minus its `check_proof` "
        "calls. Verify: those calls (their number in parentheses). Total excludes the "
        "independent recheck. Speedup: Lean total over the time with the pass. Cost: Claude "
        "Code's estimate at API prices of the proving attempt, and of every attempt at the "
        "kernel, failed tighter tolerances included. Max error: the "
        "statement's largest error over its domain in 80-digit arithmetic, so no smaller "
        "epsilon holds.",
        "",
        "| Group | Kernel | With pass (s) | Max error | epsilon | Prep (s) | Write (s) "
        "| Verify (s) | Total (s) | Speedup | Cost (USD) | All attempts (USD) |",
        "|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|",
    ]
    for case in CASES:
        entry = results.get(case.key, {})
        passed = entry.get("pass", {})
        pass_cell = (seconds(passed["seconds"]) if passed.get("verdict") == "ACCEPT"
                     else passed.get("verdict", "-"))
        error = entry.get("error", {})
        error_cell = f"{float(error['max']):.2e}" if error else "-"
        best = proved_attempt(entry)
        if best:
            bound = f" (\\|x\\| <= {best['input_bound']})" if best.get("input_bound") else ""
            speedup = (ratio(best["total_seconds"] / passed["seconds"])
                       if passed.get("verdict") == "ACCEPT" else "-")
            cost = best.get("cost_usd")
            cells = [scientific(Fraction(best["tolerance"])) + bound,
                     f"{best['prep_seconds']:.0f}", f"{best['write_seconds']:.0f}",
                     f"{best['verify_seconds']:.0f} ({best['verify_calls']})",
                     f"{best['total_seconds']:.0f}", speedup,
                     "-" if cost is None else f"{cost:.2f}"]
        else:
            tried = ", ".join(scientific(Fraction(a["tolerance"])) for a in entry.get("attempts", []))
            cells = [f"not proved ({tried})" if tried else "-"] + ["-"] * 6
        attempts = entry.get("attempts", [])
        spent = sum(a.get("cost_usd") or 0 for a in attempts)
        unknown = any(a.get("cost_usd") is None for a in attempts)
        cells.append((f"{spent:.2f}" + (" + n/a" if unknown else "")) if attempts else "-")
        group = "Elementwise Triton" if case.group == "elementwise" else "GEMM + activation"
        lines.append(f"| {group} | {case.label} | {pass_cell} | {error_cell} | "
                     + " | ".join(cells) + " |")
    lines += ["", "## Every Lean attempt", "",
              "| Kernel | epsilon | Proved | Prep (s) | Write (s) | Verify (s) | Total (s) "
              "| Turns | Cost (USD) | Note |",
              "|---|---:|---|---:|---:|---:|---:|---:|---:|---|"]
    for case in CASES:
        for a in results.get(case.key, {}).get("attempts", []):
            if "error" in a:
                note = " ".join(a["error"].split())[:200].replace("|", "/")
                lines.append(f"| {case.label} | {scientific(Fraction(a['tolerance']))} | stopped "
                             f"| | | | | | n/a | {note} |")
                continue
            cost = a.get("cost_usd")
            note = "" if a["proved"] else (a.get("summary") or "")[-300:]
            lines.append(
                f"| {case.label} | {scientific(Fraction(a['tolerance']))} "
                f"| {'yes' if a['proved'] else 'no'} | {a['prep_seconds']:.0f} "
                f"| {a['write_seconds']:.0f} | {a['verify_seconds']:.0f} ({a['verify_calls']}) "
                f"| {a['total_seconds']:.0f} | {a['turns']} "
                f"| {'-' if cost is None else f'{cost:.2f}'} "
                f"| {' '.join(note.split()).replace('|', '/')} |")
    lines += ["", "## Where each maximum error is", ""]
    for case in CASES:
        error = results.get(case.key, {}).get("error")
        if error:
            lines.append(f"- {case.label}: {float(error['max']):.4e} at x = "
                         f"{float(error['at']):.6g}" + (f", over |x| <= {error['bound']}"
                                                        if error.get("bound") else ", over all reals"))
    (OUT / "results.md").write_text("\n".join(lines) + "\n", encoding="utf-8")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("cases", nargs="*", help="cases to run (default: all eight)")
    parser.add_argument("--force", action="store_true", help="measure again what results.json holds")
    parser.add_argument("--no-lean", action="store_true", help="the pass and the errors only")
    parser.add_argument("--remeasure-pass", action="store_true",
                        help="time the pass again (on an otherwise idle machine), nothing else")
    parser.add_argument("--repeats", type=int, default=3, help="runs with the pass per kernel")
    parser.add_argument("--jobs", type=int, default=2, help="Lean proofs at once")
    parser.add_argument("--max-turns", type=int, default=150)
    parser.add_argument("--epsilon", action="append", default=[], metavar="CASE=TOLERANCE",
                        help="prove CASE at this tolerance only, such as gelu_erf=1/10000000")
    args = parser.parse_args()
    keys = {c.key for c in CASES}
    if set(args.cases) - keys:
        parser.error(f"unknown case(s) {sorted(set(args.cases) - keys)}; cases: {sorted(keys)}")
    chosen = [c for c in CASES if not args.cases or c.key in args.cases]
    ELEMENTWISE.load_dotenv(REPO_ROOT / ".env")

    OUT.mkdir(parents=True, exist_ok=True)
    results = json.loads(RESULTS.read_text()) if RESULTS.exists() else {}
    lock = threading.Lock()

    def save(update=lambda: None) -> None:
        with lock:
            update()
            RESULTS.write_text(json.dumps(results, indent=2) + "\n")
            write_markdown(results)

    # One kernel run at a time: a GEMM's run takes several GB, so overlapping runs swap.
    for case in chosen:
        entry = results.setdefault(case.key, {})
        if args.force or args.remeasure_pass or entry.get("pass", {}).get("verdict") != "ACCEPT":
            entry["pass"] = with_pass(case, args.repeats)
            save()
        print(f"[{case.key}] with the pass: {entry['pass']['verdict']} in "
              f"{seconds(entry['pass']['seconds'])} s", flush=True)
        if args.force or "error" not in entry:
            model = approximation_error.MODELS[case.key]
            largest, at = approximation_error.max_error(case.key)
            entry["error"] = {"max": str(largest), "at": str(at),
                              "bound": model.claim_bound}
            if args.force:
                entry.pop("attempts", None)
            save()
        print(f"[{case.key}] largest error {float(entry['error']['max']):.3e}; tolerances "
              + ", ".join(scientific(t) for t in tolerances(Decimal(entry["error"]["max"]))),
              flush=True)

    if not (args.no_lean or args.remeasure_pass):
        with ThreadPoolExecutor(max(1, args.jobs)) as pool:
            starts = dict(item.split("=", 1) for item in args.epsilon)
            futures = [pool.submit(lean, c, results[c.key], save, args.max_turns,
                                   Fraction(starts[c.key]) if c.key in starts else None)
                       for c in chosen]
        for future in futures:
            future.result()
    save()
    print(f"wrote {OUT / 'results.md'}", flush=True)
    return 0


if __name__ == "__main__":
    sys.exit(main())
