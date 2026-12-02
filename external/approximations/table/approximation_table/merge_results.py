"""Merge the per-run results files of approximation_table.py into results.final.json: each
case's errors and Lean attempts from the run that proved it (the most attempts), its pass time
from results.final.json when that already holds a remeasured one."""
import json
from pathlib import Path

HERE = Path(__file__).resolve().parent
final_path = HERE / "results.final.json"
final = json.loads(final_path.read_text()) if final_path.exists() else {}
sources = [json.loads((HERE / name).read_text())
           for name in ("results.json", "results.gemm.json", "results.gemm2.json")
           if (HERE / name).exists()]
for case in {key for source in sources for key in source}:
    best = max((s[case] for s in sources if case in s),
               key=lambda e: (len(e.get("attempts", [])), "error" in e))
    merged = dict(best)
    if "pass" in final.get(case, {}):
        merged["pass"] = final[case]["pass"]
    final[case] = merged
final_path.write_text(json.dumps(final, indent=2) + "\n")
print("merged", sorted(final))
