import revolta

spec = "dim N; array a[N]; array b[N]; array out[N]; out[i] = a[i] + b[i];"
size = 128
config = {
    "block": size,
    "arrays": [
        {"name": name, "kind": kind, "dtype": "f32", "shape": [size]}
        for name, kind in (("a", "in"), ("b", "in"), ("out", "out"))
    ],
    "params": [{"ptr": "a"}, {"ptr": "b"}, {"ptr": "out"}],
}

result = revolta.solve("examples/quickstart/add.ptx", config, spec=spec, dims={"N": size})

print(f"{result.isa}: {result.verdict}; race checks: {result.race_verified}")
