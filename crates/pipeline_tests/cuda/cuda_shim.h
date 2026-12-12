// Minimal CUDA device declarations for compiling standalone `.cu` kernels with Clang without a CUDA SDK.

#ifndef REVOLTA_CUDA_SHIM_H
#define REVOLTA_CUDA_SHIM_H

#define __global__ __attribute__((global))
#define __device__ __attribute__((device))
#define __shared__ __attribute__((shared))

// Map thread/block coordinates directly to PTX special registers.
#define REVOLTA_BUILTIN_DIM(FIELD, INTRINSIC)                                  \
    __declspec(property(get = __get_##FIELD)) unsigned int FIELD;              \
    static inline __attribute__((always_inline)) __device__ unsigned int       \
    __get_##FIELD(void) {                                                      \
        return INTRINSIC;                                                      \
    }

struct __revolta_thread_idx_t {
    REVOLTA_BUILTIN_DIM(x, __nvvm_read_ptx_sreg_tid_x())
    REVOLTA_BUILTIN_DIM(y, __nvvm_read_ptx_sreg_tid_y())
    REVOLTA_BUILTIN_DIM(z, __nvvm_read_ptx_sreg_tid_z())
};

struct __revolta_block_idx_t {
    REVOLTA_BUILTIN_DIM(x, __nvvm_read_ptx_sreg_ctaid_x())
    REVOLTA_BUILTIN_DIM(y, __nvvm_read_ptx_sreg_ctaid_y())
    REVOLTA_BUILTIN_DIM(z, __nvvm_read_ptx_sreg_ctaid_z())
};

struct __revolta_block_dim_t {
    REVOLTA_BUILTIN_DIM(x, __nvvm_read_ptx_sreg_ntid_x())
    REVOLTA_BUILTIN_DIM(y, __nvvm_read_ptx_sreg_ntid_y())
    REVOLTA_BUILTIN_DIM(z, __nvvm_read_ptx_sreg_ntid_z())
};

struct __revolta_grid_dim_t {
    REVOLTA_BUILTIN_DIM(x, __nvvm_read_ptx_sreg_nctaid_x())
    REVOLTA_BUILTIN_DIM(y, __nvvm_read_ptx_sreg_nctaid_y())
    REVOLTA_BUILTIN_DIM(z, __nvvm_read_ptx_sreg_nctaid_z())
};

#undef REVOLTA_BUILTIN_DIM

extern const __device__ __attribute__((weak)) __revolta_thread_idx_t threadIdx;
extern const __device__ __attribute__((weak)) __revolta_block_idx_t blockIdx;
extern const __device__ __attribute__((weak)) __revolta_block_dim_t blockDim;
extern const __device__ __attribute__((weak)) __revolta_grid_dim_t gridDim;

// CTA-wide release barrier (`bar.sync 0`).
#if !__has_builtin(__syncthreads)
static inline __attribute__((always_inline)) __device__ void __syncthreads(void) {
    __nvvm_bar0();
}
#endif

static inline __attribute__((always_inline)) __device__ float fmaxf(float a, float b) {
    return __nvvm_fmax_f(a, b);
}

// Fast base-2 exponential (`ex2.approx(a * f32(log2 e))`).
static inline __attribute__((always_inline)) __device__ float __expf(float a) {
    return __nvvm_ex2_approx_f(a * 0x1.715476p+0f);
}

// Warp butterfly shuffle (`shfl.sync.bfly`), exchanging registers without memory ordering.
static inline __attribute__((always_inline)) __device__ float __shfl_xor_sync(
    unsigned int mask,
    float val,
    int lane_mask,
    int width = 32
) {
    return __nvvm_shfl_sync_bfly_f32(mask, val, lane_mask, ((32 - width) << 8) | 0x1f);
}

#endif
