// Elementwise L1 distance computing `|a[i] - b[i]|` by clearing the FP32 sign bit.

// Clears the FP32 sign bit with an untyped `and.b32` so Clang does not fold it to `abs.f32`.
static inline __attribute__((always_inline)) __device__ float clear_fp32_sign_bit(
    float x
) {
    float out;
    asm("{\n\t"
        ".reg .b32 %%bits;\n\t"
        "mov.b32 %%bits, %1;\n\t"
        "and.b32 %%bits, %%bits, 0x7fffffff;\n\t"
        "mov.b32 %0, %%bits;\n\t"
        "}"
        : "=f"(out)
        : "f"(x));
    return out;
}

extern "C" __global__ void fp32_sign_bit_abs(
    const float *a,
    const float *b,
    float *out,
    int n
) {
    int i = blockIdx.x * blockDim.x + threadIdx.x;
    if (i < n) {
        // Clears the sign bit with `& 0x7fffffff`, which lifts to `abs` because `diff` is FP32.
        float diff = a[i] - b[i];
        out[i] = clear_fp32_sign_bit(diff);
    }
}
