// Tiled shared-memory matrix multiplication (C = A @ B) within one 2D thread block.

#define TILE 2

extern "C" __global__ void tiled_matmul(
    const float *a,
    const float *b,
    float *c,
    int m,
    int n,
    int k
) {
    __shared__ float tile_a[4][TILE];
    __shared__ float tile_b[TILE][4];

    int row = threadIdx.y;
    int col = threadIdx.x;
    float acc = 0.0f;

    for (int t = 0; t < k; t += TILE) {
        if (col < TILE) {
            tile_a[row][col] = a[row * k + (t + col)];
        }
        if (row < TILE) {
            tile_b[row][col] = b[(t + row) * n + col];
        }
        // Orders tile writes before inner-product reads (`W_t <_exec R_t`).
        __syncthreads();

        for (int p = 0; p < TILE; ++p) {
            acc += tile_a[row][p] * tile_b[p][col];
        }
        // Orders tile reads before the next iteration overwrites them (`R_t <_exec W_{t+1}`).
        __syncthreads();
    }

    if (row < m && col < n) {
        c[row * n + col] = acc;
    }
}
