// Elementwise vector addition and subtraction over 1D float arrays.

extern "C" __global__ void vector_add(
    const float *a,
    const float *b,
    float *out,
    int n
) {
    int i = blockIdx.x * blockDim.x + threadIdx.x;
    // Concrete launch bounds keep the event graph static.
    if (i < n) {
        out[i] = a[i] + b[i];
    }
}

// Race-free subtraction kernel refuted against the addition spec by numeric testing.
extern "C" __global__ void vector_sub(
    const float *a,
    const float *b,
    float *out,
    int n
) {
    int i = blockIdx.x * blockDim.x + threadIdx.x;
    if (i < n) {
        out[i] = a[i] - b[i];
    }
}
