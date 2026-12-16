//! #1532: the frame code of the vendored Cranelift on arm64: SP moves once for all callee-saved registers, and each gets
//! its value back.
use super::*;
use cranelift_codegen::ir::{Signature, UserFuncName};

/// `f(callee, n)`: `ints` and `floats` values derived from `n` live across a call of `callee`, then summed.
fn function(ints: usize, floats: usize) -> cranelift_codegen::ir::Function {
    let target = target("speed").unwrap();
    let mut signature = Signature::new(target.default_call_conv());
    signature.params.extend([AbiParam::new(types::I64), AbiParam::new(types::I64)]);
    signature.returns.push(AbiParam::new(types::I64));
    let mut func = cranelift_codegen::ir::Function::with_name_signature(UserFuncName::user(0, 0), signature);
    let mut context = FunctionBuilderContext::new();
    let mut builder = FunctionBuilder::new(&mut func, &mut context);
    let block = builder.create_block();
    builder.append_block_params_for_function_params(block);
    builder.switch_to_block(block);
    let (callee, n) = (builder.block_params(block)[0], builder.block_params(block)[1]);
    let whole: Vec<Value> = (0..ints).map(|i| builder.ins().imul_imm_u(n, i as i64 + 3)).collect();
    let real: Vec<Value> = (0..floats)
        .map(|i| {
            let value = builder.ins().imul_imm_u(n, i as i64 + 100);
            builder.ins().fcvt_from_sint(types::F64, value)
        })
        .collect();
    let empty = builder.import_signature(Signature::new(target.default_call_conv()));
    builder.ins().call_indirect(empty, callee, &[]);
    let mut sum = n;
    for value in whole {
        sum = builder.ins().iadd(sum, value);
    }
    for value in real {
        let value = builder.ins().fcvt_to_sint(types::I64, value);
        sum = builder.ins().iadd(sum, value);
    }
    builder.ins().return_(&[sum]);
    builder.seal_all_blocks();
    builder.finalize(target.frontend_config());
    func
}

fn listing(ints: usize, floats: usize) -> String {
    let mut context = cranelift_codegen::Context::for_function(function(ints, floats));
    context.set_disasm(true);
    let code = context.compile(target("speed").unwrap().as_ref(), &mut Default::default()).unwrap();
    code.vcode.clone().unwrap()
}

#[test]
fn the_callee_saved_registers_move_sp_once() {
    for (ints, floats) in [(1, 0), (2, 0), (3, 0), (5, 0), (9, 0), (0, 1), (0, 3), (0, 8), (4, 3), (9, 8)] {
        let text = listing(ints, floats);
        // One for the frame pointer and the return address, one for the rest.
        assert_eq!(text.matches("]!").count(), 2, "{ints} ints, {floats} floats:\n{text}");
        assert_eq!(text.matches("[sp], #").count(), 2, "{ints} ints, {floats} floats:\n{text}");
    }
}

/// Overwrites every callee-saved register it may, as Rust's and C's functions do after saving them.
extern "C" fn busy() {
    // SAFETY: the registers are declared as clobbered.
    unsafe {
        std::arch::asm!(
            "mov x20, #-1", "mov x21, #-1", "mov x22, #-1", "mov x23, #-1", "mov x24, #-1", "mov x25, #-1",
            "mov x26, #-1", "mov x27, #-1", "mov x28, #-1",
            "fmov d8, #1.0", "fmov d9, #1.0", "fmov d10, #1.0", "fmov d11, #1.0", "fmov d12, #1.0", "fmov d13, #1.0",
            "fmov d14, #1.0", "fmov d15, #1.0",
            out("x20") _, out("x21") _, out("x22") _, out("x23") _, out("x24") _, out("x25") _, out("x26") _,
            out("x27") _, out("x28") _, out("d8") _, out("d9") _, out("d10") _, out("d11") _, out("d12") _,
            out("d13") _, out("d14") _, out("d15") _,
        );
    }
}

#[test]
fn every_callee_saved_register_is_restored() {
    for (ints, floats) in [(1, 0), (2, 1), (3, 0), (4, 3), (5, 2), (8, 7), (9, 8), (14, 12)] {
        let mut module = JITModule::new(JITBuilder::with_isa(target("speed").unwrap(), cranelift_module::default_libcall_names()));
        let mut context = module.make_context();
        context.func = function(ints, floats);
        let id = module.declare_function("f", Linkage::Local, &context.func.signature).unwrap();
        module.define_function(id, &mut context).unwrap();
        module.finalize_definitions().unwrap();
        let code = module.get_finalized_function(id);
        let expected: i64 = 7 * (1 + (0..ints as i64).map(|i| i + 3).sum::<i64>() + (0..floats as i64).map(|i| i + 100).sum::<i64>());
        let (mut a, mut b, mut c, mut d, mut e) = (20i64, 21i64, 22i64, 27i64, 28i64);
        let (mut p, mut q, mut r, mut s) = (8.5f64, 9.5f64, 14.5f64, 15.5f64);
        let result: i64;
        // SAFETY: `f` follows the platform's calling convention: the registers it must keep are inputs here, read back.
        unsafe {
            std::arch::asm!(
                "blr {code}", code = in(reg) code,
                inlateout("x0") busy as extern "C" fn() as usize as i64 => result, in("x1") 7i64,
                inlateout("x20") a, inlateout("x21") b, inlateout("x22") c, inlateout("x27") d, inlateout("x28") e,
                inlateout("d8") p, inlateout("d9") q, inlateout("d14") r, inlateout("d15") s,
                clobber_abi("C"),
            );
        }
        assert_eq!(result, expected, "{ints} ints, {floats} floats");
        assert_eq!((a, b, c, d, e), (20, 21, 22, 27, 28), "{ints} ints, {floats} floats");
        assert_eq!((p, q, r, s), (8.5, 9.5, 14.5, 15.5), "{ints} ints, {floats} floats");
        // SAFETY: nothing runs the module's code any more.
        unsafe { module.free_memory() };
    }
}
