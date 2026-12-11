from pathlib import Path

import revolta

# Every add kernel below must compute this formula.
add_spec = "dim N; array a[N]; array b[N]; array out[N]; out[i] = a[i] + b[i];"

# NVIDIA PTX: 128 threads, each adding one f32 element.
ptx = revolta.Config(block=(128, 1, 1))
ptx.add_array(revolta.ArrayDef("a", base=0x10000, elem_width=4, len=128, kind=revolta.ArrayKind.Input))
ptx.add_array(revolta.ArrayDef("b", base=0x20000, elem_width=4, len=128, kind=revolta.ArrayKind.Input))
ptx.add_array(revolta.ArrayDef("out", base=0x30000, elem_width=4, len=128, kind=revolta.ArrayKind.Output))
ptx.add_param(revolta.Param.array_ptr("a"))
ptx.add_param(revolta.Param.array_ptr("b"))
ptx.add_param(revolta.Param.array_ptr("out"))

result = revolta.solve("examples/quickstart/add.ptx", ptx, spec=add_spec, dims={"N": 128})
print("PTX add:", result.verdict)

# AMD gfx950: one wave of 64 work-items, each adding one f32 element.
amd = revolta.Config(block=(64, 1, 1))
amd.add_array(revolta.ArrayDef("a", base=0x10000, elem_width=4, len=64, kind=revolta.ArrayKind.Input))
amd.add_array(revolta.ArrayDef("b", base=0x20000, elem_width=4, len=64, kind=revolta.ArrayKind.Input))
amd.add_array(revolta.ArrayDef("out", base=0x30000, elem_width=4, len=64, kind=revolta.ArrayKind.Output))
amd.add_param(revolta.Param.array_ptr("a"))
amd.add_param(revolta.Param.array_ptr("b"))
amd.add_param(revolta.Param.array_ptr("out"))

result = revolta.solve("crates/revolta_pipeline/tests/amd/success/add.s", amd, spec=add_spec, dims={"N": 64})
print("AMD add:", result.verdict)

# AWS Trainium NKI: the kernel's asserts give its 16 x 16 shapes, so it needs no config.
result = revolta.solve("crates/revolta_pipeline/tests/trainium/success/add.py", spec=add_spec, dims={"N": 256})
print("NKI add:", result.verdict)

# AMD sigmoid: each output within 1/1000 of the formula, as Lean propositions to prove.
sigmoid_spec = "dim N; array a[N]; array out[N]; out[i] = 1 / (1 + exp(-a[i]));"

sigmoid = revolta.Config(block=(64, 1, 1))
sigmoid.add_array(revolta.ArrayDef("a", base=0x10000, elem_width=4, len=64, kind=revolta.ArrayKind.Input))
sigmoid.add_array(revolta.ArrayDef("out", base=0x20000, elem_width=4, len=64, kind=revolta.ArrayKind.Output))
sigmoid.add_param(revolta.Param.array_ptr("a"))
sigmoid.add_param(revolta.Param.array_ptr("out"))

result = revolta.extract_lean(
    "crates/revolta_pipeline/tests/amd/success/sigmoid.s",
    sigmoid,
    spec=sigmoid_spec,
    dims={"N": 64},
    tolerance="1/1000",
)
lean_file = Path("sigmoid.lean")
lean_file.write_text(result.lean)
print(f"AMD sigmoid: wrote {result.statements} proof obligations to {lean_file.resolve()}")
