// Block-wide shared-memory kernels with synced reversal, a read-write race, and a write-write race.

extern "C" __global__ void shared_reverse_synced(const float *x, float *y) {
    __shared__ float tile[32];
    int tid = threadIdx.x;
    tile[tid] = x[tid];
    // Orders every lane's write before its cross-thread read (`W <_exec R`).
    __syncthreads();
    y[tid] = tile[31 - tid];
}

extern "C" __global__ void shared_reverse_racy(const float *x, float *y) {
    __shared__ float tile[32];
    int tid = threadIdx.x;
    tile[tid] = x[tid];
    // Missing barrier leaves cross-thread writes and reads on `tile` unordered.
    y[tid] = tile[31 - tid];
}

extern "C" __global__ void shared_write_write_racy(const float *x, float *y) {
    __shared__ float tile[32];
    int tid = threadIdx.x;
    if (tid < 2) {
        tile[0] = x[tid];
    }
    // Orders writes before reads, but leaves lane 0's and lane 1's writes to `tile[0]` unordered.
    __syncthreads();
    y[tid] = tile[0];
}
