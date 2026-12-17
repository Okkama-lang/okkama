//! #1182 (design Fable, architecture note §10): blocks are sealed as soon as their last predecessor is emitted
//! (the default, #1529), instead of all at the end of emission (`SPARROW_CORE_SEAL=late`).
//!
//! Cranelift's frontend (Braun's construction) gives a block parameter to a variable used in an unsealed block and
//! resolves it when the block is sealed, but it never looks again at a parameter it kept. Sealed in creation order at
//! the end, a loop header is resolved before its body: the value coming round the back edge is still a body block's
//! open parameter, so the header keeps a parameter for every loop-invariant variable, and for a variable with a stack
//! map that parameter is a definition, stored to its slot on every turn (#1151's `shapes` in `Report.score`).
//!
//! The schedule, in a synchronous function (async bodies stay late; their resume dispatch reaches every leader):
//! - an instruction's own blocks after it, in topological order of their edges (the block a cycle is entered from
//!   outside goes last, as a loop header after its latch);
//! - a leader on arrival when nothing at or after its pc jumps to it, otherwise after the instruction of its last
//!   jump (leaders that share it by descending pc: an inner header before the outer one);
//! - in `inline_call`: the callee's exits, `fail`, the blocks of `fail`'s body, then `ok`;
//! - open to the end (`seal_all_blocks`): the shared failure exits, the shared `return 0`, the small-int restart and
//!   the handler targets.
//!
//! The contract is checked in release builds too: a jump to a sealed leader is refused where it is emitted, and a
//! pass at the end of emission refuses any branch made after its destination was sealed.
use super::*;
use cranelift_codegen::entity::{EntitySet, SecondaryMap};
use cranelift_codegen::ir::{Function, Opcode};

/// When blocks are sealed (`SPARROW_CORE_SEAL`), read once by the first JIT.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SealPolicy {
    Late,
    Early,
}

pub(super) static SEAL: std::sync::OnceLock<SealPolicy> = std::sync::OnceLock::new();

/// Reads `SPARROW_CORE_SEAL` (`early` or `late`; a value it cannot read is an error, not the default) once per process;
/// each JIT keeps it (tests set theirs).
pub(super) fn read_policy() -> Result<SealPolicy, Error> {
    if let Some(policy) = SEAL.get() {
        return Ok(*policy);
    }
    let policy = match crate::env_switch::choice("SPARROW_CORE_SEAL", &["early", "late"]).map_err(Error)? {
        Some(1) => SealPolicy::Late,
        _ => SealPolicy::Early,
    };
    let _ = SEAL.set(policy);
    Ok(policy)
}

/// A leader that stays open to the end of emission (a handler target: any failure in its range may reach it).
const HELD: usize = usize::MAX;

/// When each leader of one function is sealed.
#[derive(Default)]
pub(super) struct SealPlan {
    /// Per pc: the largest pc of an instruction that names it as a target ([`HELD`] for a handler target).
    last_jump: Vec<Option<usize>>,
    /// Per pc: the leaders whose last jump is this instruction, at or before it (loop headers), by descending pc.
    after: Vec<Vec<usize>>,
    /// Per loop header: the registers live into it, looked up there on arrival (see [`Emitter::touch_header`]).
    live_in: Vec<(usize, Vec<u32>)>,
}

impl SealPlan {
    /// `mapped`: the registers with stack maps, the only ones looked up at loop headers (any other parameter the
    /// frontend keeps is no store, and codegen's constant-phi pass removes a trivial one).
    /// `repeats`: a small-int version, whose back edges repeat the loop's test (#1526): they jump where the test does,
    /// into the body or out of the loop, and not to the header.
    pub(super) fn new(source: &okkama_sparrow::Function, leaders: &[bool], mapped: &[bool], repeats: bool) -> Self {
        let mut last_jump = vec![None; source.code.len()];
        let mut jump = |pc: usize, target: usize| {
            debug_assert!(leaders.get(target).copied().unwrap_or(false), "@{target} is a target but not a leader");
            if let Some(last) = last_jump.get_mut(target) {
                *last = Some(last.map_or(pc, |last: usize| last.max(pc)));
            }
        };
        for (pc, instruction) in source.code.iter().enumerate() {
            instruction.visit(&mut |access| {
                if let okkama_sparrow::Access::Target(target) = access {
                    let target = target.pc as usize;
                    let leader = |pc: usize| leaders.get(pc).copied().unwrap_or(false);
                    match (repeats && target <= pc).then(|| repeated_test(&source.code, leader, target)).flatten() {
                        Some(end) => source.code[end].visit(&mut |access| {
                            if let okkama_sparrow::Access::Target(target) = access {
                                jump(pc, target.pc as usize);
                            }
                        }),
                        None => jump(pc, target),
                    }
                }
            });
        }
        for handler in &source.handlers {
            if let Some(last) = last_jump.get_mut(handler.target.pc as usize) {
                *last = Some(HELD);
            }
        }
        let mut after = vec![Vec::new(); source.code.len()];
        for (target, last) in last_jump.iter().enumerate().rev() {
            if let Some(last) = *last
                && last != HELD
                && last >= target
            {
                after[last].push(target);
            }
        }
        let headers: Vec<usize> = after.iter().flatten().copied().collect();
        let live_in = match headers.is_empty() || !mapped.contains(&true) {
            true => Vec::new(),
            // Without liveness (`live_sets` refuses a function too large for its slab) no header is looked up on
            // arrival: the plain schedule applies, still correct, keeping more parameters. The pass is an emission
            // cost of every function with a loop (#1404's count in state.md).
            false => okkama_sparrow::live_sets(source).map_or_else(Vec::new, |live| {
                let mut live_in: Vec<(usize, Vec<u32>)> = headers
                    .into_iter()
                    .map(|pc| {
                        let words = &live[pc];
                        let registers = (0..source.registers.len() as u32)
                            .filter(|&r| mapped.get(r as usize).copied().unwrap_or(false))
                            .filter(|&r| words[r as usize / 64] >> (r % 64) & 1 != 0)
                            .collect();
                        (pc, registers)
                    })
                    .collect();
                live_in.sort_unstable_by_key(|(pc, _)| *pc);
                live_in
            }),
        };
        Self { last_jump, after, live_in }
    }

    /// Is the leader at `pc` complete when emission arrives at it (no jump to it from `pc` on, not held)?
    pub(super) fn on_arrival(&self, pc: usize) -> bool {
        self.last_jump.get(pc).copied().flatten().is_none_or(|last| last < pc)
    }

    pub(super) fn held(&self, pc: usize) -> bool {
        self.last_jump.get(pc).copied().flatten() == Some(HELD)
    }

    #[cfg(test)]
    pub(super) fn headers_after(&self, pc: usize) -> &[usize] {
        &self.after[pc]
    }
}

/// What emission recorded for the end-of-emission check.
#[derive(Default)]
pub(super) struct Seals {
    /// Per block: 1 + the number of instructions when it was sealed (0: not sealed early).
    pub(super) sealed_at: SecondaryMap<Block, u32>,
    /// The first CLIF instruction of each emitted Sparrow instruction: (instruction number, function, pc).
    pub(super) starts: Vec<(u32, usize, usize)>,
}

/// Test-only faults that break the schedule on purpose, so the guards are seen to refuse it.
#[cfg(test)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Fault {
    None,
    /// Every leader is sealed on arrival, loop headers too: the back edge meets the jump-time guard.
    LeadersOnArrival,
    /// A shared failure exit is recorded as sealed when it is made (the frontend is not told, so its debug assertion
    /// stays quiet): the next jump to it meets the end-of-emission check.
    ExitsAtBirth,
    /// Headers are sealed before the latch's own blocks (the order mutation of the proof).
    HeadersBeforeOwnBlocks,
    /// Loop headers are not looked up on arrival ([`Emitter::touch_header`]).
    NoHeaderLookup,
    /// An inlined callee's unreachable `fail` gets the caller's check all the same.
    EmitDeadInlineFail,
}

#[cfg(test)]
thread_local! {
    pub(super) static FAULT: std::cell::Cell<Fault> = const { std::cell::Cell::new(Fault::None) };
}

#[cfg(test)]
fn fault() -> Fault {
    FAULT.with(std::cell::Cell::get)
}

/// Is an inlined callee's `fail` that nothing reaches left out (always, but under its test fault)?
pub(super) fn skip_dead_fail() -> bool {
    let skip = true;
    #[cfg(test)]
    let skip = skip && fault() != Fault::EmitDeadInlineFail;
    skip
}

impl Emitter<'_, '_> {
    /// Seal `block` now (once; later calls do nothing).
    pub(super) fn seal(&mut self, block: Block) {
        if self.seals.sealed_at[block] != 0 {
            return;
        }
        self.seals.sealed_at[block] = self.builder.func.dfg.num_insts() as u32 + 1;
        self.builder.seal_block(block);
    }

    /// Keep `block` open until the end of emission (it may gain predecessors from later instructions).
    pub(super) fn hold(&mut self, block: Block) {
        if self.seal_early {
            self.open.insert(block);
        }
    }

    /// A shared failure exit was just made.
    pub(super) fn hold_exit(&mut self, exit: Block) {
        self.hold(exit);
        #[cfg(test)]
        if self.seal_early && fault() == Fault::ExitsAtBirth {
            self.seals.sealed_at[exit] = self.builder.func.dfg.num_insts() as u32 + 1;
        }
    }

    /// The leaders of the function being emitted (the compiled one or an inlined callee) were made: they stay open
    /// until the schedule seals them.
    pub(super) fn plan_leaders(&mut self, source: &okkama_sparrow::Function, leaders: &[bool], mapped: &[bool]) -> SealPlan {
        if !self.seal_early {
            return SealPlan::default();
        }
        for block in self.blocks.iter().flatten().copied().collect::<Vec<_>>() {
            self.open.insert(block);
        }
        SealPlan::new(source, leaders, mapped, self.small.is_some())
    }

    /// Emission arrived at the leader at `pc`, after the fall-through jump into it.
    pub(super) fn seal_on_arrival(&mut self, pc: usize, block: Block) {
        if !self.seal_early || self.seal_plan.held(pc) {
            return;
        }
        #[cfg(test)]
        if fault() == Fault::LeadersOnArrival {
            self.seal(block);
            return;
        }
        if self.seal_plan.on_arrival(pc) {
            self.seal(block);
        }
    }

    /// Emission arrived at the loop header at `pc` (still open): look up every register live into it here, before
    /// anything in the loop does. Braun's construction then resolves each at the header when it is sealed, so a
    /// loop-invariant one loses its parameter. Without this, a register first used after the loop is looked up from
    /// there: the lookup enters the loop at a join inside it, whose parameter is still unresolved when the header's
    /// is decided, and the frontend keeps the header's (a trivial phi it never revisits; a stack-map store per turn).
    pub(super) fn touch_header(&mut self, pc: usize) {
        if !self.seal_early {
            return;
        }
        #[cfg(test)]
        if fault() == Fault::NoHeaderLookup {
            return;
        }
        let Ok(at) = self.seal_plan.live_in.binary_search_by_key(&pc, |(header, _)| *header) else { return };
        for index in 0..self.seal_plan.live_in[at].1.len() {
            let register = self.seal_plan.live_in[at].1[index] as usize;
            if let Some(&var) = self.vars.get(register) {
                self.builder.use_var(var);
            }
        }
    }

    /// Instruction `pc` was emitted from its block `start`, and made the blocks numbered `from` on: seal them, then
    /// the loop headers whose last jump it was.
    pub(super) fn seal_instruction(&mut self, pc: usize, start: Option<Block>, from: usize) {
        if !self.seal_early {
            return;
        }
        #[cfg(test)]
        if fault() == Fault::HeadersBeforeOwnBlocks {
            self.seal_headers(pc);
            self.seal_since(start, from);
            return;
        }
        self.seal_since(start, from);
        self.seal_headers(pc);
    }

    fn seal_headers(&mut self, pc: usize) {
        for index in 0..self.seal_plan.after.get(pc).map_or(0, Vec::len) {
            let target = self.seal_plan.after[pc][index];
            if let Some(block) = self.blocks[target] {
                self.seal(block);
            }
        }
    }

    /// Seal the blocks numbered `from` on that are neither sealed nor held open, each after its predecessors among
    /// them; `start` is the block code was emitted into before the first of them.
    pub(super) fn seal_since(&mut self, start: Option<Block>, from: usize) {
        if !self.seal_early {
            return;
        }
        let to = self.builder.func.dfg.num_blocks();
        let fresh: Vec<Block> = (from..to)
            .map(|index| Block::from_u32(index as u32))
            .filter(|&block| self.seals.sealed_at[block] == 0 && !self.open.contains(block))
            .collect();
        match fresh.len() {
            0 => return,
            1 => return self.seal(fresh[0]),
            _ => {}
        }
        // `fresh` ascends by block number.
        let slot = |block: Block| fresh.binary_search(&block).ok();
        // Edges among the fresh blocks. Most instructions have none (each block entered from the start block only):
        // creation order then is as good as any.
        let mut edges: Vec<(usize, usize)> = Vec::new();
        for source in (from..to).map(|index| Block::from_u32(index as u32)) {
            if let Some(at) = slot(source) {
                edges.extend(branch_destinations(self.builder.func, source).filter_map(|to| slot(to).map(|to| (at, to))));
            }
        }
        if edges.is_empty() {
            for block in fresh {
                self.seal(block);
            }
            return;
        }
        // Every edge into them, also from the blocks this instruction emitted into before them.
        let mut entered = vec![0usize; fresh.len()];
        let sources = start.into_iter().chain((from..to).map(|index| Block::from_u32(index as u32)));
        for source in sources.filter(|&source| slot(source).is_none()) {
            for to in branch_destinations(self.builder.func, source).filter_map(slot) {
                entered[to] += 1;
            }
        }
        for &(_, to) in &edges {
            entered[to] += 1;
        }
        let mut successors: Vec<Vec<usize>> = vec![Vec::new(); fresh.len()];
        for (at, to) in edges {
            successors[at].push(to);
        }
        for next in seal_order(&successors, &entered) {
            self.seal(fresh[next]);
        }
    }

    /// The jump-time guard: a jump to the leader at `target`, already sealed, is refused (a trap in its place) and
    /// the compile fails after this instruction. True when refused.
    pub(super) fn refuse_sealed_leader(&mut self, target: usize, block: Block) -> bool {
        if self.seals.sealed_at[block] == 0 {
            return false;
        }
        if self.seal_refused.is_none() {
            let symbol = &self.loaded.program.functions[self.function].symbol;
            self.seal_refused = Some(format!(
                "{symbol}:{}: a jump to @{target}, whose block is already sealed (#1182; SPARROW_CORE_SEAL=late compiles it)",
                self.pc
            ));
        }
        self.builder.ins().trap(TrapCode::unwrap_user(SEALED_JUMP));
        true
    }
}

/// The order to seal blocks `0..n` in, given each one's successors among them and its number of incoming edges
/// (from them and from outside): each after its predecessors; in a cycle, the blocks it is entered at from outside
/// it last (inner cycles' entries before outer ones'), as a loop header after its latch.
pub(super) fn seal_order(successors: &[Vec<usize>], entered: &[usize]) -> Vec<usize> {
    let n = successors.len();
    let mut waiting = vec![0usize; n];
    for &to in successors.iter().flatten() {
        waiting[to] += 1;
    }
    let mut done = vec![false; n];
    let (mut order, mut deferred) = (Vec::with_capacity(n), Vec::new());
    let release = |at: usize, waiting: &mut [usize], done: &mut [bool]| {
        done[at] = true;
        for &to in &successors[at] {
            waiting[to] -= 1;
        }
    };
    while order.len() + deferred.len() < n {
        if let Some(next) = (0..n).find(|&i| !done[i] && waiting[i] == 0) {
            release(next, &mut waiting, &mut done);
            order.push(next);
            continue;
        }
        // A cycle: the blocks it is entered at from outside it wait for the rest.
        let mut entries: Vec<usize> = (0..n).filter(|&i| !done[i] && entered[i] > waiting[i]).collect();
        if entries.is_empty() {
            // Unreachable from outside: any one of them.
            entries = (0..n).filter(|&i| !done[i]).take(1).collect();
        }
        for entry in entries {
            release(entry, &mut waiting, &mut done);
            deferred.push(entry);
        }
    }
    order.extend(deferred.into_iter().rev());
    order
}

/// The user trap in place of a refused jump; never executed, since the compile fails.
const SEALED_JUMP: u8 = 3;

/// The blocks `block`'s terminator branches to (none while it is open or not in the layout).
fn branch_destinations(func: &Function, block: Block) -> impl Iterator<Item = Block> + '_ {
    let last = func.layout.is_block_inserted(block).then(|| func.layout.last_inst(block)).flatten();
    let dfg = &func.dfg;
    last.into_iter()
        .flat_map(move |last| dfg.insts[last].branch_destination(&dfg.jump_tables, &dfg.exception_tables))
        .map(move |call| call.block(&dfg.value_lists))
}

/// The end-of-emission check: no branch was made into a block after that block was sealed.
pub(super) fn check(func: &Function, seals: &Seals, program: &okkama_sparrow::Program) -> Result<(), Error> {
    for block in func.layout.blocks() {
        let Some(last) = func.layout.last_inst(block) else { continue };
        for destination in branch_destinations(func, block) {
            let sealed = seals.sealed_at[destination];
            if sealed != 0 && last.as_u32() + 1 >= sealed {
                let at = seals.starts.partition_point(|(first, _, _)| *first <= last.as_u32());
                let (function, pc) = at.checked_sub(1).map_or((None, 0), |at| (Some(seals.starts[at].1), seals.starts[at].2));
                let symbol = function.map_or("?", |function| program.functions[function].symbol.as_str());
                return Err(Error(format!(
                    "{symbol}:{pc}: a branch into {destination}, made after that block was sealed (#1182; \
                     SPARROW_CORE_SEAL=late compiles it)"
                )));
            }
        }
    }
    Ok(())
}

/// Block parameters of `func` (its entry's excepted), and those stored to a stack slot in their own block: the
/// stack-map definitions #1182 removes.
pub(super) fn block_params(func: &Function) -> (u64, u64) {
    let (mut params, mut stored) = (0u64, 0u64);
    let entry = func.layout.entry_block();
    for block in func.layout.blocks().filter(|&block| Some(block) != entry) {
        let own = func.dfg.block_params(block);
        params += own.len() as u64;
        if own.is_empty() {
            continue;
        }
        let mut spilled = EntitySet::new();
        for inst in func.layout.block_insts(block) {
            let data = &func.dfg.insts[inst];
            let args = func.dfg.inst_args(inst);
            // The spiller stores a definition through a `stack_addr` of its slot.
            let to_stack = data.opcode() == Opcode::Store
                && func.dfg.value_def(args[1]).inst().is_some_and(|at| func.dfg.insts[at].opcode() == Opcode::StackAddr);
            if to_stack && own.contains(&args[0]) {
                spilled.insert(args[0]);
            }
        }
        stored += own.iter().filter(|&&value| spilled.contains(value)).count() as u64;
    }
    (params, stored)
}
