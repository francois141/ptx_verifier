import revolta

spec = "dim N; array a[N]; array b[N]; array out[N]; out[i] = a[i] + b[i];"
size = 64
config = revolta.Config(block=(size, 1, 1))
for name, base, kind in (
    ("a", 0x10000, revolta.ArrayKind.Input),
    ("b", 0x20000, revolta.ArrayKind.Input),
    ("out", 0x30000, revolta.ArrayKind.Output),
):
    config.add_array(revolta.ArrayDef(name, base, 4, size, kind))
    config.add_param(revolta.Param.array_ptr(name))

result = revolta.solve(
    "crates/revolta_pipeline/tests/amd/success/add.s",
    config,
    spec=spec,
    dims={"N": size},
)

print(f"{result.isa}: {result.verdict}; race checks: {result.race_verified}")
