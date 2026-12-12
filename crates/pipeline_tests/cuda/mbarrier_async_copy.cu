// Asynchronous global-to-shared bulk copies synchronized through a shared mbarrier.

// Converts a generic pointer to a 32-bit `.shared::cta` byte offset.
static inline __attribute__((always_inline)) __device__ unsigned int cvta_to_shared_u32(
    const void *ptr
) {
    unsigned int saddr;
    asm("{ .reg .u64 %%s64; cvta.to.shared.u64 %%s64, %1; cvt.u32.u64 %0, %%s64; }"
        : "=r"(saddr)
        : "l"(ptr));
    return saddr;
}

static inline __attribute__((always_inline)) __device__ void mbarrier_init(
    unsigned long long *mbar,
    int count
) {
    unsigned int saddr = cvta_to_shared_u32(mbar);
    asm volatile("mbarrier.init.shared::cta.b64 [%0], %1;"
                 :
                 : "r"(saddr), "r"(count)
                 : "memory");
}

// Adds `tx_bytes` to the mbarrier's expected transaction byte count.
static inline __attribute__((always_inline)) __device__ void mbarrier_expect_tx(
    unsigned long long *mbar,
    int tx_bytes
) {
    unsigned int saddr = cvta_to_shared_u32(mbar);
    asm volatile("mbarrier.expect_tx.shared::cta.b64 [%0], %1;"
                 :
                 : "r"(saddr), "r"(tx_bytes)
                 : "memory");
}

// Decrements the mbarrier's arrival count by one.
static inline __attribute__((always_inline)) __device__ void mbarrier_arrive(
    unsigned long long *mbar
) {
    unsigned int saddr = cvta_to_shared_u32(mbar);
    asm volatile("mbarrier.arrive.shared::cta.b64 _, [%0];"
                 :
                 : "r"(saddr)
                 : "memory");
}

// Loops on `mbarrier.try_wait.parity` until the barrier finishes `phase_parity`.
static inline __attribute__((always_inline)) __device__ void mbarrier_wait_parity(
    unsigned long long *mbar,
    int phase_parity
) {
    unsigned int saddr = cvta_to_shared_u32(mbar);
    asm volatile(
        "{\n\t"
        ".reg .pred %%pw;\n\t"
        "$L_mbar_wait_%=:\n\t"
        "mbarrier.try_wait.parity.shared::cta.b64 %%pw, [%0], %1;\n\t"
        "@!%%pw bra $L_mbar_wait_%=;\n\t"
        "}"
        :
        : "r"(saddr), "r"(phase_parity)
        : "memory");
}

// Copies `copy_bytes` from global to shared memory and credits them to `mbar`.
static inline __attribute__((always_inline)) __device__ void cp_async_bulk_g2s(
    void *dst_shared,
    const void *src_global,
    int copy_bytes,
    unsigned long long *mbar
) {
    unsigned int dst_saddr = cvta_to_shared_u32(dst_shared);
    unsigned int mbar_saddr = cvta_to_shared_u32(mbar);
    asm volatile(
        "cp.async.bulk.shared::cta.global.mbarrier::complete_tx::bytes "
        "[%0], [%1], %2, [%3];"
        :
        : "r"(dst_saddr), "l"(src_global), "r"(copy_bytes), "r"(mbar_saddr)
        : "memory");
}

extern "C" __global__ void mbarrier_ordered_prefix(const float *src, float *out) {
    __shared__ __attribute__((aligned(16))) float buf[8];
    __shared__ __attribute__((aligned(8))) unsigned long long full;
    int tid = threadIdx.x;

    if (tid == 0) {
        mbarrier_init(&full, 1);
    }
    // Orders `mbarrier.init` before any `arrive` or `wait` on `full`.
    __syncthreads();

    if (tid == 0) {
        // Announces both 16-byte async copies before arriving so the barrier cannot complete early.
        mbarrier_expect_tx(&full, 16);
        cp_async_bulk_g2s(&buf[0], &src[0], 16, &full);
        mbarrier_expect_tx(&full, 16);
        cp_async_bulk_g2s(&buf[4], &src[4], 16, &full);
        mbarrier_arrive(&full);
    }

    // Waits for phase 0 to complete so every async copy finishes before `buf` is read.
    mbarrier_wait_parity(&full, 0);
    out[tid] = buf[4];
}

extern "C" __global__ void mbarrier_early_reset_racy(const float *src, float *out) {
    __shared__ __attribute__((aligned(16))) float buf[8];
    __shared__ __attribute__((aligned(8))) unsigned long long full;
    int tid = threadIdx.x;

    if (tid == 0) {
        mbarrier_init(&full, 1);
    }
    __syncthreads();

    if (tid == 0) {
        mbarrier_expect_tx(&full, 16);
        cp_async_bulk_g2s(&buf[0], &src[0], 16, &full);
        mbarrier_expect_tx(&full, 16);
        cp_async_bulk_g2s(&buf[4], &src[4], 16, &full);
    } else if (tid == 1) {
        // Arrives from thread 1 without ordering after thread 0's `expect_tx`, allowing early completion.
        mbarrier_arrive(&full);
    }

    mbarrier_wait_parity(&full, 0);
    out[tid] = buf[4];
}
