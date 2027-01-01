//! Where a debugger stops in a program's functions (#1866). Not part of the program: the compiler works it out for a build for a
//! debugger, and the machine takes it with the run.

/// A statement a debugger can stop before.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    /// The instruction it begins with, which does nothing.
    pub pc: u32,
    /// The line it begins on.
    pub line: u32,
    /// Whether the line begins with it. A step by line passes a place that only goes on with a line.
    pub first: bool,
    /// How many bodies of collection actions it is inside: they run in the function and have no frame.
    pub inlined: u32,
}

/// The places of one function, in the order of their instructions. A function without any is not shown: a step passes it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stops {
    pub places: Vec<Place>,
    /// The instructions a call comes back to in the middle of a statement that has something left to do, each with the
    /// index of the statement in `places`. A step that leaves the callee stops there.
    pub returns: Vec<(u32, u32)>,
}
