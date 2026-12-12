// Elementwise FastGELU using FP32-rounded constants and `tanh.approx.f32`.

static inline __attribute__((always_inline)) __device__ float tanh_approx_f32(float x) {
    float out;
    asm("tanh.approx.f32 %0, %1;" : "=f"(out) : "f"(x));
    return out;
}

extern "C" __global__ void fast_gelu_tanh(const float *x, float *y, int n) {
    int i = blockIdx.x * blockDim.x + threadIdx.x;
    if (i < n) {
        float z = x[i];
        float z3 = z * z * z;
        // Uses the FP32-rounded `sqrt(2 / pi)` constant and `tanh.approx.f32` to match `Gelu` under rewrites.
        float inner = 0.79788456f * (z + 0.044715f * z3);
        float t = tanh_approx_f32(inner);
        y[i] = 0.5f * z * (1.0f + t);
    }
}
