# revolta_cli

The `revolta` binary parses command-line flags into an `AnalysisConfig`, drives
`revolta_pipeline`, and prints results with exit codes. It holds no verification
logic of its own.

`src/main.rs` handles startup, logging, and dispatch. `src/cli.rs` defines the
command tree and global options, while `src/commands/` groups each command's
arguments and handler (with `solve` and `extract lean` sharing `kernel.rs`).
Shared helpers live in `config.rs` (launch configuration), `spec.rs` (specification
loading), and `output.rs` (reports, exit codes, and expression output).

| command | does | exit |
|---------|------|------|
| `revolta solve <file> [--spec SPEC --dim N=..]` | PTX, AMD or Trainium kernel through its frontend and the graph checks; with a spec, its outputs checked by the canonical solver and `decide` (`VERDICT: ACCEPT \| REJECT \| UNKNOWN`), else `GRAPH VERIFICATION: VERIFIED \| REJECTED \| UNKNOWN` | 0 / 1 / 2 |
| `revolta extract lean <file> --spec SPEC --dim N=.. -o challenge.lean` | graph checks followed by Lean proof obligations; requires a spec, including one supplied by `--config` | 0 / 1 |

## Flow of a command

Lean extraction uses `revolta extract lean`, replacing `solve --solver lean`.
`--tolerance 1/1000` states an absolute error bound instead of exact equality.
The output defaults to the kernel file's stem with a `.lean` extension;
`--output FILE` (`-o`, also `--lean-out`) selects another destination.
Detected races, deadlocks, incomplete PTX checks or extraction failures return
exit code 1 before creating or overwriting the Lean output. AMD and Trainium
currently extract without race checks. Exit code 0 means the module was written;
the propositions still require proofs.

```
clap args ──► LaunchArgs (shared, flattened) ──► AnalysisConfig
                                                      │
       Isa::of_path(file).frontend().analyze ─────────┤
       (+ the spec against the outputs, by the solver) ┴──► decide ──► print + exit code
```

- **Launch flags** (shared by `solve`/`extract lean` via the flattened
  `LaunchArgs`): `-b/--block`, `-g/--grid`,
  `--array name:base:elem_width:len:in|out|inout|index`,
  `--param int:N|float:X|sym:name|ptr:array` (in declaration order), globals,
  dynamic shared size. `--config FILE` replaces them all with a JSON launch
  file (`revolta_ptx_analysis`'s `launch_file` format), whose `"kernel"` is the
  default `--kernel` and whose `"spec"` the default `--spec`.
- **Equivalence flags**: `--sample N`, `--verify-numeric`,
  `--recycle-terms N`, `--iterations N`, `--no-rewrites`.
- **Artifacts**: `solve --emit-exprs FILE` writes the outputs as `.vexpr` text.
- **Logs**: every run writes a `revolta_common::run_log` file (`--log-dir`,
  `--no-log-file`). Build with `--features logging` and pass
  `--log-level info` to narrate the stages. `solve --spec` prints each stage's seconds on
  one `stages:` line after `VC check:` (parse, execute, graph, lift, unfold, rewrite, pair,
  group, decide), the timings `revolta_tests`'s `benchmark/` plots.

```sh
cargo run --release -p revolta_cli -- solve relu.ptx -k relu -b 128 \
  --array x:0x10000:4:128:in --array out:0x20000:4:128:out \
  --param ptr:x --param ptr:out

cargo run --release -p revolta_cli -- solve relu.ptx --config relu.json
```

See the top-level `README.md` for the full flag reference.
