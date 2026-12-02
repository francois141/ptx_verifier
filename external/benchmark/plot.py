"""Draw `benchmark.py`'s results as the solving-speed figure, one bar per ISA and K: the mean over
the runs of execution + canonical seconds with ±1 sample standard deviation, split into the
pipeline's stages (`STAGES`, from the `stages:` line `volta solve` prints), and under the axis the
largest peak memory of `volta solve` over the runs. A configuration with a failed run has no bar.
`--layout` picks one of three drawings, each written to its own `.pdf` and `.png`:

- `panels` (`solving-speed`, the default): the totals on a log axis, coloured by ISA, above each
  bar's split into the stages as shares of 100%;
- `stacked` (`solving-speed-stacked`): the stages' seconds stacked on a linear axis;
- `stacked-log` (`solving-speed-log`): the bars on a log axis, each split so every stage's share
  of the bar's height is its share of the time (the segment edges are not seconds on the axis).

`benchmark.py` draws `panels` at its end; to redraw from saved results:

    uv run --no-project --with matplotlib python external/benchmark/plot.py --layout all
"""

import argparse
import json
import math
import statistics
from dataclasses import dataclass
from pathlib import Path

import matplotlib

matplotlib.use("Agg")
import matplotlib.pyplot as plt
from matplotlib.patches import Patch

BENCHMARK_ROOT = Path(__file__).resolve().parent
RESULTS = BENCHMARK_ROOT.parent.parent / "target" / "benchmark" / "results.json"
FIGURE = BENCHMARK_ROOT / "solving-speed"
LAYOUTS = {"panels": "", "stacked": "-stacked", "stacked-log": "-log"}
# Each ISA's name, its letter under the bars, and its colour where bars are coloured by ISA: the
# palette's slots 7, 6 and 8, none of them a stage's colour, validated as a set of their own.
SERIES = {
    "ptx": ("PTX", "P", "#6a4ce2"),
    "amd": ("AMD", "A", "#008a17"),
    "trainium": ("NKI", "N", "#ec4647"),
}
# Each stage the figure shows, its colour, and the `volta solve` stages it sums. The colours are
# the first five validated categorical slots, in order; "Other" (the commands' glue between
# timed stages) is the remainder of the bar.
STAGES = {
    "Symbolic execution": ("#257de0", ("parse", "execute")),
    "Event-graph checks": ("#f47230", ("graph",)),
    "Lifting": ("#00b894", ("lift", "rewrite")),
    "Contract unfolding": ("#f2a600", ("unfold",)),
    "Canonical solver": ("#ee7fac", ("pair", "group", "decide")),
}
OTHER = ("Other", "#bdbdbd")
SURFACE = "#ffffff"
WIDTH = 0.27


@dataclass(frozen=True)
class Bar:
    totals: list[float]
    stages: dict[str, float]
    """Each `STAGES` entry's mean seconds over the runs; empty if a run lacks a `stages:` line."""
    peak_gib: float | None

    def mean(self) -> float:
        return statistics.mean(self.totals)

    def sd(self) -> float | None:
        return statistics.stdev(self.totals) if len(self.totals) > 1 else None

    def parts(self) -> list[tuple[str, float]]:
        """Each stage's colour and seconds, bottom to top, "Other" last, summing to the mean."""
        parts = [(STAGES[name][0], secs) for name, secs in self.stages.items()]
        return [*parts, (OTHER[1], max(self.mean() - sum(secs for _, secs in parts), 0.0))]


def measured(value: object) -> bool:
    return isinstance(value, (int, float)) and math.isfinite(value)


def stage_means(runs: list[dict]) -> dict[str, float]:
    if not runs or any(not run.get("stages") for run in runs):
        return {}
    return {
        stage: statistics.mean(sum(run["stages"].get(part, 0.0) for part in parts) for run in runs)
        for stage, (_, parts) in STAGES.items()
    }


def read_bars(path: Path) -> dict[tuple[str, int], Bar]:
    """Each configuration's per-run totals and stages (none if a run failed), and its largest
    peak memory."""
    bars = {}
    for row in json.loads(path.read_text()):
        runs = row.get("runs", [])
        complete = bool(runs) and all(measured(run["exec"]) and measured(run["canonical"]) for run in runs)
        totals = [run["exec"] + run["canonical"] for run in runs] if complete else []
        peaks = [run["peak_bytes"] for run in runs if run["peak_bytes"] > 0]
        stages = stage_means(runs) if complete else {}
        bars[(row["isa"], row["k"])] = Bar(totals, stages, max(peaks) / 2**30 if peaks else None)
    return bars


@dataclass(frozen=True)
class Placed:
    x: float
    isa: str
    bar: Bar


def place(bars: dict[tuple[str, int], Bar], isas: list[str], sizes: list[int]) -> list[Placed]:
    """The bars to draw, in ISA then K order, each at its x."""
    placed = []
    for index, isa in enumerate(isas):
        for k_position, k in enumerate(sizes):
            bar = bars.get((isa, k))
            if bar is not None and bar.totals:
                placed.append(Placed(k_position + (index - (len(isas) - 1) / 2) * WIDTH, isa, bar))
    return placed


def note(placed: list[Placed], isas: list[str], with_key: bool) -> str:
    spread = [p for p in placed if p.bar.sd() is not None]
    runs = sorted({len(p.bar.totals) for p in placed})
    if not spread:
        text = "one run per configuration"
    elif len(spread) == len(placed):
        text = f"mean of {' or '.join(str(n) for n in runs)} runs, error bars ±1 sample SD"
    else:
        text = "error bars ±1 SD where repeats exist"
    if not with_key:
        return text
    key = "   ".join(f"{SERIES[isa][1]}: {SERIES[isa][0]}" for isa in isas)
    return f"{key}  ·  {text}"


def start(figsize: tuple[float, float]):
    plt.rcParams.update(
        {
            "font.family": "serif",
            "font.size": 8,
            "axes.labelsize": 8,
            "xtick.labelsize": 7,
            "ytick.labelsize": 7,
            "pdf.fonttype": 42,
            "ps.fonttype": 42,
            "axes.linewidth": 0.6,
        }
    )
    return plt.figure(figsize=figsize)


def style(ax, sizes: list[int], x_labels: bool) -> None:
    ax.set_xlim(-0.55, len(sizes) - 0.45)
    ax.set_axisbelow(True)
    ax.grid(axis="y", color="#e5e5e5", linewidth=0.5)
    ax.tick_params(length=2.5, width=0.6, pad=2)
    ax.spines[["top", "right"]].set_visible(False)
    ax.set_xticks(range(len(sizes)), [str(k) for k in sizes] if x_labels else [])
    if x_labels:
        ax.tick_params(axis="x", length=0, pad=9)
        ax.set_xlabel("Reduction dimension K", labelpad=3)
    else:
        ax.tick_params(axis="x", length=0)


def letters(ax, isas: list[str], sizes: list[int]) -> None:
    for index, isa in enumerate(isas):
        for k_position in range(len(sizes)):
            x = k_position + (index - (len(isas) - 1) / 2) * WIDTH
            ax.annotate(
                SERIES[isa][1], (x, 0), xycoords=("data", "axes fraction"), xytext=(0, -2.5),
                textcoords="offset points", ha="center", va="top", fontsize=4.5, color="#555555",
            )  # fmt: skip


def segment(ax, x: float, bottom: float, top: float, colour: str) -> None:
    ax.bar(
        x, top - bottom, bottom=bottom, width=WIDTH * 0.88, color=colour,
        edgecolor=SURFACE, linewidth=0.4, zorder=3,
    )  # fmt: skip


def error_bar(ax, x: float, bar: Bar, log: bool) -> None:
    sd = bar.sd()
    if sd is None:
        return
    below = min(sd, bar.mean() * 0.99) if log else sd
    ax.errorbar(
        x, bar.mean(), yerr=[[below], [sd]], fmt="none", ecolor="#111111",
        elinewidth=0.6, capsize=1.4, capthick=0.6, zorder=4,
    )  # fmt: skip


def log_axis(ax, placed: list[Placed]) -> float:
    """A log axis from the decade below the shortest bar to the one above the tallest; its floor."""
    lows = [p.bar.mean() - (p.bar.sd() or 0) for p in placed]
    highs = [p.bar.mean() + (p.bar.sd() or 0) for p in placed]
    floor = 10.0 ** math.floor(math.log10(max(min(lows), 1e-3)))
    top = 10.0 ** math.ceil(math.log10(max(highs)))
    ax.set_yscale("log")
    ax.minorticks_off()
    ax.set_ylim(floor, top)
    ax.set_yticks([10.0**d for d in range(round(math.log10(floor)), round(math.log10(top)) + 1)])
    return floor


def stage_legend(fig, y: float) -> None:
    handles = [Patch(facecolor=colour, label=name) for name, (colour, _) in STAGES.items()]
    handles.append(Patch(facecolor=OTHER[1], label=OTHER[0]))
    fig.legend(
        handles=handles, loc="upper center", bbox_to_anchor=(0.56, y), ncol=3, frameon=False,
        fontsize=5.5, columnspacing=0.9, handlelength=1.2, handletextpad=0.4, labelspacing=0.3,
    )  # fmt: skip


def memory_table(fig, rect, xlim, bars, isas: list[str], sizes: list[int]) -> None:
    memory = fig.add_axes(rect)
    memory.set_xlim(xlim)
    memory.set_ylim(-0.6, 3.4)
    memory.axis("off")
    memory.text((len(sizes) - 1) / 2, 3, "Peak memory (GiB)", ha="center", va="center", fontsize=5.5)
    for index, isa in enumerate(isas):
        y = 2 - index
        memory.text(-0.62, y, SERIES[isa][0], ha="right", va="center", fontsize=5.5, color="#222222")
        for k_position, k in enumerate(sizes):
            bar = bars.get((isa, k))
            text = f"{bar.peak_gib:.3g}" if bar is not None and bar.peak_gib is not None else "\N{EM DASH}"
            memory.text(k_position, y, text, ha="center", va="center", fontsize=5.5, color="#222222")


def draw_stacked(bars, isas: list[str], sizes: list[int], log: bool):
    fig = start((3.4, 3.0))
    left, right = 0.14, 0.98
    ax = fig.add_axes((left, 0.42, right - left, 0.46))
    style(ax, sizes, x_labels=True)
    ax.set_ylabel("Time (s)", labelpad=4)
    letters(ax, isas, sizes)
    placed = place(bars, isas, sizes)
    if log:
        floor = log_axis(ax, placed)
    else:
        ax.set_ylim(0, max(p.bar.mean() + (p.bar.sd() or 0) for p in placed) * 1.05)
    for p in placed:
        if log:
            # Each stage's share of the bar's height above the floor is its share of the time.
            span = math.log10(p.bar.mean() / floor)
            share = 0.0
            for colour, secs in p.bar.parts():
                lower = floor * 10 ** (span * share)
                share += secs / p.bar.mean()
                segment(ax, p.x, lower, floor * 10 ** (span * share), colour)
        else:
            bottom = 0.0
            for colour, secs in p.bar.parts():
                segment(ax, p.x, bottom, bottom + secs, colour)
                bottom += secs
        error_bar(ax, p.x, p.bar, log)
    stage_legend(fig, 1.0)
    fig.text(0.56, 0.255, note(placed, isas, with_key=True), ha="center", va="center", fontsize=5, color="#555555")
    memory_table(fig, (left, 0.0, right - left, 0.2), ax.get_xlim(), bars, isas, sizes)
    return fig, placed


def draw_panels(bars, isas: list[str], sizes: list[int]):
    fig = start((3.4, 3.9))
    left, right = 0.17, 0.98
    total_ax = fig.add_axes((left, 0.64, right - left, 0.27))
    share_ax = fig.add_axes((left, 0.29, right - left, 0.27), sharex=total_ax)
    placed = place(bars, isas, sizes)

    style(total_ax, sizes, x_labels=False)
    total_ax.set_ylabel("Time (s)", labelpad=5)
    floor = log_axis(total_ax, placed)
    for p in placed:
        segment(total_ax, p.x, floor, p.bar.mean(), SERIES[p.isa][2])
        error_bar(total_ax, p.x, p.bar, log=True)
    isa_handles = [Patch(facecolor=SERIES[isa][2], label=SERIES[isa][0]) for isa in isas]
    fig.legend(
        handles=isa_handles, loc="upper center", bbox_to_anchor=(0.575, 0.995), ncol=len(isas),
        frameon=False, fontsize=6.5, columnspacing=1.2, handlelength=1.6,
    )  # fmt: skip
    total_ax.set_title(note(placed, isas, with_key=False), fontsize=5.5, color="#555555", pad=3)

    style(share_ax, sizes, x_labels=True)
    share_ax.set_ylim(0, 100)
    share_ax.set_yticks([0, 25, 50, 75, 100])
    share_ax.set_ylabel("Share of time (%)", labelpad=5)
    letters(share_ax, isas, sizes)
    for p in placed:
        bottom = 0.0
        for colour, secs in p.bar.parts():
            share = 100 * secs / p.bar.mean()
            segment(share_ax, p.x, bottom, bottom + share, colour)
            bottom += share
    stage_legend(fig, 0.205)
    memory_table(fig, (left, 0.005, right - left, 0.125), total_ax.get_xlim(), bars, isas, sizes)
    return fig, placed


def draw(bars: dict[tuple[str, int], Bar], isas: list[str], sizes: list[int], layout: str, output: Path) -> None:
    if layout == "panels":
        fig, placed = draw_panels(bars, isas, sizes)
    else:
        fig, placed = draw_stacked(bars, isas, sizes, log=layout == "stacked-log")
    path = output.with_name(output.name + LAYOUTS[layout])
    for suffix in (".pdf", ".png"):
        fig.savefig(path.with_suffix(suffix), dpi=240)
    plt.close(fig)
    print(f"Wrote {path.with_suffix('.pdf')} and .png: {len(placed)} bars ({layout})")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--results", type=Path, default=RESULTS)
    parser.add_argument("--output", type=Path, default=FIGURE, help="path without suffix")
    parser.add_argument("--isa", nargs="+", default=list(SERIES), choices=list(SERIES))
    parser.add_argument("--sizes", type=int, nargs="+", default=[128, 256, 512, 1024, 2048, 4096, 8192])
    parser.add_argument("--layout", default="panels", choices=[*LAYOUTS, "all"])
    args = parser.parse_args()
    bars = read_bars(args.results)
    for layout in LAYOUTS if args.layout == "all" else [args.layout]:
        draw(bars, args.isa, sorted(args.sizes), layout, args.output)


if __name__ == "__main__":
    main()
