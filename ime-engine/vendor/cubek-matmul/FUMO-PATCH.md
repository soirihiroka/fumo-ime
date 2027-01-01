# Local Cubek 0.2.0 patch

Source: crates.io cubek-matmul 0.2.0, upstream commit `6b19493ee423554b263fb0c1ad7b7b5a0d96168e`.
Licensed MIT OR Apache-2.0; both original license files are included.

`src/routines/selector/unit.rs` now budgets both staged inputs and the unit writer
scratch against device shared-memory limits, reducing the General kernel plane
count and then oversized partition dimensions as needed. It also respects maximum
workgroup invocation count. Regression coverage includes 16/32/64 KiB budgets,
32/64/128-lane subgroups, and row-major/transposed right-hand inputs.
`src/routines/simple_unit.rs` rejects blueprints whose raw footprint already
exceeds the device limit. The accounting matches default unswizzled f32 kernels;
arbitrary forced swizzle padding is still checked by the runtime, and the caller
must observe deferred launch errors through Backend::sync.

Reproduction: Adreno 740 with 32 KiB workgroup shared memory. Original f32 General
matmul selected 8 planes and allocated 45,056 bytes. The runtime rejected the
kernel asynchronously; readback returned unwritten output. Four planes require
24,576 bytes and fit. The speech engine separately checks Backend::sync after
readback to propagate deferred launch errors.

Remove this patch when an upstream release fixes resource-aware selection and
validation. Keep the budget formula aligned with the unit stage/writer allocation.
