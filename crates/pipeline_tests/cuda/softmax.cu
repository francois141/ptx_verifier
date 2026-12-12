// Warp-wide safe softmax using butterfly shuffles for row max and sum reductions.

extern "C" __global__ void warp_softmax(const float *x, float *y) {
    int lane = threadIdx.x;
    float val = x[lane];

    // Warp shuffles exchange registers without ordering shared memory.
    float max_val = val;
    for (int mask = 16; mask > 0; mask >>= 1) {
        float other = __shfl_xor_sync(0xffffffffu, max_val, mask);
        max_val = fmaxf(max_val, other);
    }

    // Lifts `ex2.approx` to `exp(val - max_val)` so the `exp(-max_val)` shift cancels in the ratio.
    float numer = __expf(val - max_val);
    float denom = numer;
    for (int mask = 16; mask > 0; mask >>= 1) {
        denom += __shfl_xor_sync(0xffffffffu, denom, mask);
    }

    y[lane] = numer / denom;
}
