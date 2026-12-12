import revolta

spec = "dim N; array a[N]; array out[N]; out[i] = 1 / (1 + exp(-a[i]));"
size = 4096
config = {
    "block": 1024,  # One workgroup; each work-item computes four outputs.
    "arrays": [
        {"name": "a", "kind": "in", "dtype": "f32", "shape": [size]},
        {"name": "out", "kind": "out", "dtype": "f32", "shape": [size]},
    ],
    "params": [{"ptr": "a"}, {"ptr": "out"}],
}

result = revolta.prove_lean(
    "examples/lean/sigmoid_4096.s",
    config,
    spec=spec,
    dims={"N": size},
    tolerance="1/1000",
    output_dir="target/lean/sigmoid_amd_4096",
    verbose=True,  # Print each step, then the time and cost.
)

print(f"{result.isa}: {result.proved_statements} of {result.statements} statements proved")
print(f"Proof: {result.proof}")
