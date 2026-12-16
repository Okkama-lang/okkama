# cranelift-codegen 0.137.0, patched for Okkama (#1532)

The crates.io release 0.137.0, with one change in `src/isa/aarch64/abi.rs`: `adjust_sp_once`, called at the end of the
saves in `gen_clobber_save` and at the end of `gen_clobber_restore`. The callee-saved registers were saved by one
pre-indexed push per pair and restored by one post-indexed pop per pair. Now the first save moves SP by the whole area
and the others store at offsets; the restores mirror it. The count of instructions, the layout of the frame and the
unwind notes stay the same. `CallConv::PreserveAll` is left as it was.

Why: on an Apple M2 Max a recursive function with three such saves took 20.2 ms instead of 8.0 ms, whatever its
alignment; `09-closures` of the ladder is 17% faster. Numbers and the assembly experiment are in the ticket.

**Removal:** drop this copy and the `[patch.crates-io]` entries in `okkama-rs/Cargo.toml` and `okkama-rs/fuzz/Cargo.toml`
when Cranelift moves SP once by itself. An update of Cranelift must carry the change over until then;
`jit/frame_tests.rs` of sparrow-core fails without it.
