# Okkama application design (v0.8)

**This guide is 44 KB, more than many tools show of one command.** Read it in
steps, one command per tool call and no filter: start with
`okkama agents design 0-4`, each step ends with the command of the next one.
`okkama agents design --index` lists the steps and every section with its size;
`okkama agents design 3` prints one section alone.

Apply this guide when you design, change or review an application in Okkama. The
task itself is given separately. Derive the architecture from the required
behaviour and the contracts in force. Decide by yourself which objects there
are, what they are called and where they live in the project.

This guide is about collaborations and guarantees. `okkama agents style` is
about single constructs, `okkama agents layout` about where the code lives.
The syntax is in `okkama agents language`.

Keep three kinds of statement apart:

- **A rule of the language** is checked by the compiler: `okkama check` rejects the code that breaks it.
- **An accepted idiom** (`OI-NNN`) is a decision of the Okkama project on how to design, with a definition of its own. `okkama agents idioms` prints the definitions; this guide only points to them.
- **A recommendation of this guide** is a way to look for a problem or to choose between solutions. The questions of the checklists AD-01 to AD-09 belong here.

Idioms and recommendations take judgement: nothing in this guide is enforced by
`okkama check` or `okkama lint` unless the text says so. `okkama lint` reports a
few symptoms and then names the idiom; a clean run of both commands does not
show that a design follows the idioms.

## Five questions to the object model

Follow a significant operation from the client's intention to the observable
result. At each step, find out the following.

1. **Who knows?** Which fact is available to the participant, where did it come from and until when is it reliable?
2. **Who decides?** Who owns the rule by which an action or a transition is chosen?
3. **Who acts?** Who has the means and the authority to carry out the action?
4. **Who may state that the action happened?** On which observation, or on which agreement with the one who acts, does the answer rest?
5. **Who answers for keeping the promise?** Whom does the client turn to, and what must that object ensure in every permitted outcome?

One object may answer several of these questions at once. If several
participants do the work, follow how knowledge and obligations pass between
them. Keep a simple solution for as long as it keeps the promise to the client.

## How to use the idioms

Start with `okkama agents`. For a task of substance, read all 18 short
definitions with `okkama agents idioms`. For the decisions where an idiom
applies or is in dispute, open its full definition by ID, for example
`okkama agents idioms OI-013`. If the installed okkama has no `idioms` section
and you cannot read the [catalogue of accepted
idioms](https://github.com/Okkama-lang/okkama-idioms/blob/main/idioms/README.md)
either, report as a limitation that the definitions were not available, and do
not reconstruct a definition from its title: a title is not enough to conclude
that code follows an idiom.

Each numbered section begins with its related idioms. Use them as an index.
Before you deliver, go through `okkama agents idioms --checklist`, if it is
available, and through the matching AD checklists. Check questions of physical
organisation against `okkama agents layout` as well. When you work with source
code, check syntax, style and commands against the installed version of the
toolchain.

## How to apply the checklists

Before you edit, find out which guarantees and boundaries the task touches. Go
through the matching checklists as you work. Before you deliver, go through them
again against the actual diff. If the task is a review only, check the current
implementation and change nothing. In read-only mode, skip the steps that change
files and respect the task's limits on running commands: `okkama agents workflow 0`
says which commands only read.

Tick an item only when you have grounds for it. For structure, a path and a
concrete dependency will do. For behaviour, give an observable result or the
exact place that provides the guarantee. Tell apart reading the code, a thought
experiment and a test that was run. An item that does not apply needs a reason.
Missing information means "not checked".

If the task includes changes, fix the problems you find within it and repeat the
affected checks. List the other findings separately. Do not count points. No
number of other ticks makes up for a missed guarantee.

Use the checklists to check yourself, without editing the text of this guide.
Report only the decisions, fixes and gaps that matter. For each, state the
observation, the decision and what confirms it. When you apply both guides
(design and layout), give one report. Do not create new report files unless the
task asks for them.

## 1. Start with the promise to the client

Related idioms: OI-001, OI-002, OI-036.

Read the repository's instructions, the version of the language in use, the
entry points and the ways to build and check. Follow real scenarios from the
first call to the observable result. Tell apart requirements, actual behaviour
and your own assumptions.

Establish what the promise means from the client's side.

1. How does the client express what it wants?
2. What may it take to be true after a successful call?
3. At which moment does that become true, and how does the client learn of it?
4. What can the client find out after a refusal or an interruption?

First write the client code in your head. If the client has to know the inner
structure of an object, the order of housekeeping calls or how something is
stored, find out whose responsibility has landed on it. Design from that place.

### Checklist AD-01 · The client's view

- [ ] What does the client take to have happened after success? Name the observation that can confirm it.
- [ ] Which stages does the client tell apart? Could it take the start of the work for its completion?
- [ ] Can the same scenario be expressed from another entry point without copying a domain decision? What does the client have to know about the inner sequence of actions?

## 2. Divide responsibility between objects

Related idioms: OI-001, OI-002, OI-003, OI-004, OI-014.

**An object owns the meaning of its state.** Put a rule where it can be
explained in the language of the domain and enforced on every path of the call.
A consumer asks for an action or for the answer to a meaningful question. If it
assembles a decision from other objects' data, check whose decision it is.

**Autonomy allows collaboration.** An object may hand work to other objects. It
answers for its own promises and respects the right of each participant to
fulfil its own.

**A public operation expresses a complete intention.** Remove duplicate ways to
do the same thing. Keep concepts that stand on their own, even while their
implementations happen to coincide. A simple implementation or the number of
actions says nothing by itself about the quality of an abstraction.

**An object is valid from the moment it is created.** A constructor takes what
is needed to create a meaningful object. Check its intrinsic invariants before
construction completes. Conditions that depend on a particular operation or a
changing environment are checked when the result depends on them. Check every
way of creating the object, including restoring it from an external source.

**Check the relations between arguments.** That each value is acceptable on its
own does not yet make them compatible. For example, a confirmation may be
genuine and belong to another request. Name the required relation and who
establishes it. Try to put together an incompatible pair through every way of
creation you can reach. If the relation is already guaranteed by a type or by a
closed way of assembly, showing that guarantee is enough. Otherwise consider a
more precise input, a check or restricted access to the constructor.

**A successor expresses a transition that happened.** Use `^Type` when the
result continues the meaning of the original value. Keep the original value and
ensure the invariants of the result. Do not make the client assemble one
transition from a series of field replacements. Account for how the successor is
used on every path of execution, including early exit.

**Choose when to establish each fact.** If a request starts with many
checks, trace each fact back to the change that established it. Could the
owner of that change keep an answer ready for later requests? Weigh the
work saved against the cost of keeping the answer current.
A direct check may be simpler.

A vending machine can update its menu when a slot is stocked, emptied or
disabled. The keypad then asks whether the menu offers A5. The amount paid
belongs to this purchase. The menu alone cannot settle whether the machine
may dispense the item (AD-04).

**The test of a changed rule.** In your head, change one domain rule and keep the
external requirements as they are. Which clients have to reorder their calls,
change their conditions or repeat a check? If the mandatory order expresses one
transition, check whether its owner can express it as one complete action. When
the steps have a meaning of their own and the client may choose between them,
keep that choice.

### Checklist AD-02 · The owner of a rule

- [ ] Which rule does the task change? Who enforces it at creation, at restoration and at a transition? Follow every affected path.
- [ ] Which checks belong to the change that establishes a fact? Which still depend on this request? Who would keep an earlier answer current?
- [ ] Which relation is required between arguments that are each acceptable? Can its check be bypassed? Can you get public answers that contradict each other, or tie a value to someone else's resource?
- [ ] Change one rule in your head. Which clients are forced to change the order of their calls, and why does that knowledge belong to them?
- [ ] Is the original value preserved after a transition? Follow the successor to every exit, including a failure after it was created.

## 3. Choose the smallest sufficient contract

Related idioms: OI-009, OI-013, OI-028, OI-029, OI-033.

Design the constructor, the behaviour and the representation independently. A
change to the private arrangement should not by itself force consumers to be
rewritten.

| What the client needs | Solution |
|---|---|
| To ask for behaviour | Pass the object. Declare a `role` if it helps to narrow the available actions or to make implementations interchangeable |
| To receive a representation | Pass a view limited by the meaning of that interaction. Computed information without external effects is fine |
| To tell apart a closed set of meaningful outcomes | Use an enum with payloads (a variant). Put the `match` with the owner of the interpretation |
| To choose one of several implementations of behaviour | Use polymorphism through a role. Spare the client from dispatching on the implementation's type |
| To express an acceptable absence | Use `Maybe<T>`. When omission, explicit clearing and passing a value differ, keep all three meanings (`Presence<T>`) |

Keep a plain value when it expresses the contract completely. Do not create a
role for every object or a view for every field. Do not move domain decisions
into a consumer through a wide view, a universal data structure or a set of
getters.

Tell apart equality of whole values, domain equivalence and the identity of a
resource. That one observation coincides proves only that this observation
coincides.

### Check both sides of the contract

**On the client's side**, establish which actions and information it needs to do
its own task. Check the authority it actually has, including the right to send
events. One queue can keep the common order of messages while each sender gets
only the right to report its own events.

**On the producer's side** (the object that carries out the request), list the
results, refusals and events it may declare. For each, find the observation, the
guarantee of another participant or the conclusion from the contract that is
available by the moment of the answer. Tell the right to pass on a confirmed
fact from the right to declare it true on one's own authority.

For example, the one who performs the first step knows that the request was
accepted. The result of the later write is learned by the participant that
performs the write. If the answer of the first step allows it to state that the
write failed, check the boundary between the step and the whole operation. One
result type is fine when its variants have a common meaning and the contract
says which of them are open to each side. A difference in the abilities of
particular implementations does not by itself call for separate types.

**Trace the authority to its source.** Name the consumer, the promise and the
path through an input, result or successor. A reader given a view of a draft
cannot withdraw it through that view. If the result also offers withdrawal,
the extra action is available even when unused. Constructing a different draft
is a separate path. Examine it when the promise reserves creation or withdrawal
across the application. A role alone establishes no such authorisation rule.
Do not charge the code for a defect that requires rewriting the provider.

### Representation independence of views

For each view, name its consumers and what they may rely on as stable. Two
consumers may share a view if they understand its information in the same way and
require the same guarantees when it changes. Matching names and types of fields
are not enough.

**The same criterion holds inside one module.** Several views may rest on a
common fact or computation of the owner while meaning, units, precision and the
moment of observation coincide. Even an unformatted number may express a
decision for one consumer. For example, a rounded duration is good enough to
estimate a waiting time but may change the decision whether a deadline has
passed. If rounding is part of a shared rule, fix it with the owner of the rule.

When a consumer needs information from another consumer's view, establish what
exactly it needs.

- If it makes a decision that belongs to the source object, ask that object for an action or a meaningful answer.
- If the consumer is responsible for the decision, give it the smallest sufficient information with the needed units, precision and meaning. Do not recover it from formatted text, a localized value or a display order when those properties are not part of its contract.
- If several representations need a common computation, leave it with the owner of the meaning. Do not make one public view a necessary intermediary of another to reuse a computation.

**Test of independence.** In your head, change what may be changed for one
consumer, keeping the meaning of the source value. Check that the independent
consumers keep their selection, order, comparison and external actions. A
particularly useful case is one where different source values look the same
after formatting. If a result changed, find the hidden dependency and remove it,
or state explicitly why the contract is shared. Check the `fake`
implementations too.

**Before you split a view**, name the concrete independent need, the piece of
information disclosed in excess, or the permitted change of one representation
that would break the promise to another consumer. If both receive one exact fact
on the same conditions and each chooses its outward form itself, the shared view
may stay. Compare the benefit of the split with the price of keeping two
descriptions of one fact in step.

A value may use a peer's view to answer a question it owns. Two weights can
compare exact quantities in a shared unit. Keep the comparison in the weight
object. A rounded shipping label has a different contract.

### Checklist AD-03 · The authority of client and producer

- [ ] Through which path does this client obtain the extra action or fact? Does the promise cover an independent path? What would narrowing actually prevent?
- [ ] Which events may each participant declare? Can it declare, in its own name, that someone else's work is complete?
- [ ] What can the producer base each permitted outcome on at the moment of the answer? Which fact appears only at the next step?
- [ ] In a thought experiment, change the permitted format or precision of another consumer's representation. Do order, selection, equality and the decisions of independent consumers hold, `fake` included?
- [ ] For a shared value, name the guarantee both consumers rely on. If one may change it on its own, where does the other get the original fact? Check the views of one module too. Which concrete dependency or excess authority would a split remove?

## 4. Define the meaning of state and effects

Related idioms: OI-007, OI-014, OI-055.

An immutable object may stand for a changing external resource. For each
significant call, establish what the client is dealing with.

- **A value** keeps its meaning whatever happens to the environment later. Building a successor by itself changes nothing in the outside world.
- **A resource** has an identity. An object may keep that identity and the dependencies that let it observe the resource and act on it.
- **A snapshot** records a consistent observation. Using a snapshot again must not read the current state of the resource again.

### Why the resource is needed, for how long and by which means

Tell three decisions apart. The domain rule determines why access is needed. The
owner of the operation sets which actions must run within one period of
ownership. The owner of the mechanism answers for acquiring and releasing the
resource. These duties may coincide in one object.

For example, a client needs an exclusive right until several actions are
complete. It may set the bounds of that period and leave the choice of the name,
the opening mode and the way of acquiring to the implementation. If the right is
needed only inside one action, check whether it is enough to hand the whole
action to the owner of the resource. If the right is passed on, follow who
answers for its release, also on early exit and when `destroy` does the
releasing.

### Who answers for committing a change

If the client asks to change an existing resource and may take the change to be
applied after success, consider an object that encapsulates the whole protocol
needed. It may keep a narrow role of access, fetch the current value, ask it for
a transition and make sure the result is committed. A transition has one owner,
however it is stored.

If the new value has a meaning of its own before it is committed, or the moment
of commit is set by a wider operation, keep the value usable on its own. Give
the decision to commit to whoever answers for the success of the whole
operation.

When a transition depends on the current state of a resource, separate the right
to define the transition from the duty to apply it consistently. One way is to
pass the transition itself to the owner of the atomic operation. Establish on
which state it runs, whether it may be repeated and what happens on failure. If
the transition may be computed again, keep effects that must not repeat out of
it. If the client agreed on a particular previous state, check whether its
decision may be applied to a newer one at all.

### What exactly is guaranteed

Establish the moment of observation and the point after which the effect can be
taken as done. For a composite result, check that all its parts could have
existed at the same time. If the client is promised one snapshot, find the
mechanism that ties all the reads together. Check what happens if the resource
changes between them. For writes, justify the boundary of atomicity in the same
way.

Find repeated accesses to resources, especially inside walks and while building
representations. Defer computations that are not needed yet. Remember a result
only when it is justifiably stable for as long as it is used.

**Try to invalidate an earlier answer.** Suppose A5 stays on the menu after
the last bar sells or expires. Time alone can change the answer.
What keeps each condition true until the machine acts? A reservation may
secure the last bar while its expiry still matters. For each condition left
open, have the owner enforce it as part of the operation that depends on it.
A second read followed by an unprotected action leaves the same gap.

### Checklist AD-04 · The moment of observation and commit

- [ ] Where does the computation of a value end and the external effect begin? Can the representation be obtained without reaching the live resource again?
- [ ] Who determines the need for access, the period of ownership and the mechanism of acquiring the resource? Who answers for the release on every exit?
- [ ] If the resource changes between two observations, is the composite answer still acceptable? For a promised snapshot, name what ties its parts together.
- [ ] Change a fact or advance the clock after selection. What protects the decision until the effect, and what does the client learn if the condition lapses?
- [ ] If two clients act on the same state, which outcomes are acceptable? Say where, and against which version, the client's decision is protected.
- [ ] If you found an unacceptable outcome, does it reproduce on the original version? Check the limits of the task against AD-09 before changing behaviour.

## 5. Build the application from collaborating objects

Related idioms: OI-002, OI-060, OI-065.

Keep the direct interaction while it expresses the intention completely. Make
the composition more complex when a new rule appears.

- If parts form one whole, the whole owns the common invariants. The parts keep their own rules.
- If independent participants perform an operation together, decide who owns the order of actions and the conditions of continuing, completing and recovering. When those rules have a meaning of their own, express them as a separate object.
- If several observations together give a new conclusion, a separate object may own their joint interpretation without any change of state.

Introduce own state, identity and storage only when they are needed to keep a
promise. Taking part in an operation together does not by itself mean a shared
transaction.

**Try removal first.** Can the disputed step disappear without moving a duty
or losing a guarantee? Before adding a role, callback or wrapper, compare the
simpler collaboration with the proposed one on the same client.
For a new object, role, view, result variant or intermediary, name at least one
concrete gain. Which rule gets an owner, which authority disappears, which
guarantee can now be expressed or which dependency can be isolated? Count the
price in new names, places of assembly, conversions and duties of the client. If
on the same example the simpler solution gives the same guarantees at a lower
cost, keep it.

**Separate coordination from the participants' rules.** A coordinator may set the
order of the joint work and the conditions of continuing and recovering. If it
has to reproduce the conditions under which one inner transition of a
participant is allowed, apply the test of a changed rule from AD-02. Even a
single client can take an object's decision away from it.

**One object may speak for a group (OI-060).** A client can ask a book to
revise a sentence on page 58. The book may delegate every action and still
own the promise to return a revised book with the other pages intact. Try
replacing individual pages with chapters that locate the text internally.
Can the client make the same request without learning how to find the text
or rebuild the book?

Now put a second object in front of the book. It forwards the same request
to the same public contract, with the same authority and guarantees. If the
client can use the book directly without learning anything new or taking on
a duty, remove that extra object. Calling it a proxy adds no justification.

**The two-pass removal test.** First remove the whole object in your head and
connect its participants directly. Which promise disappears? Which rule,
conversion or mandatory sequence moves to the wrong owner? If clients would have
to coordinate the actions of several participants themselves, the object has a
responsibility of its own.

Then check each delegating action. Direct delegation through `by` is right
when it expresses part of the object's promise, keeps access narrow or spares
the client from knowing about an inner participant. If an action opens another
object's operation for no reason, remove it within the permitted changes of the
API. A short action that replaces an inner value with its successor can preserve
the identity and remaining state of the whole. Removing it may force the client
to rebuild the whole. Check each action on its own merits.

### Checklist AD-05 · Objects too many and too few

- [ ] Can you remove the step before adding a boundary? Which decision, transition or guarantee would the client then have to preserve?
- [ ] What does the client lose if the whole object is removed? What changes if the object is kept and only one delegating action is removed? Compare the knowledge and authority the client needs in each case.
- [ ] If every action delegates, what promise does the group make through this object? Change how the work is divided inside. Which detail would reach the client if it called the participants directly?
- [ ] Do the reverse check. Do independent clients repeat the same sequence with the same conditions of stopping and recovery? Establish whether that sequence has a meaning of its own.
- [ ] If one object makes decisions for several participants, whom does each decision belong to? Check that the coordination leaves the participants their own rules.

## 6. Draw the application's boundaries

Related idioms: OI-013, OI-055, OI-061, OI-064.

An input adapter turns an external protocol into the client's intention and
formats the result by that protocol's rules. Keep the domain behaviour available
however it is called.

State the contract of an external dependency from the consumer's side. An
implementation may stand for the resource directly behind a domain contract.
Separate the access mechanism when replacing it would otherwise duplicate rules.
Gather the choice of concrete implementations and the wiring of dependencies at
the composition points.

Check the replacement of a mechanism while the domain promise stays the same. If
several clients have to change resource names, the way of acquiring or the order
of preparation in step, find the owner of that protocol. Leave the client the
choice that has a meaning in its task. Move the formatting of an answer for a
particular interface to where that interface is known.

### Behaviour of an implementation and conditions of a scenario: fake and fixture

A **fixture** sets the conditions of a particular scenario. It chooses the
initial state, the input values, the environment and the sequence of external
events. A **fake** implements the behaviour of a role in a simplified
environment. It reproduces the rules, transitions and refusals that matter to
the client, within guarantees that are stated explicitly.

**Is a fake needed?** Name the behaviour of the dependency that the client needs
in this check. If a given answer is enough, use a simple local implementation.
If the next answer must depend on earlier actions by the role's rules, consider
a `fake`. Reuse in independent scenarios helps to judge the value of a shared
implementation. The number of tests prescribes nothing by itself. If an
available real implementation gives the needed conditions at an acceptable price
and in isolation, use it.

**How to set the initial conditions in Okkama**

- The built-in implementation is created by `Role.fake()` without arguments. Give the fields of a `fake` initial values that are valid for the role and independent of any particular test.
- If the state can be reached by the ordinary operations of the role, let the fixture call them and check the result of the preparation. Create a new instance for every independent scenario.
- If the role only reads, or its operations cannot express the needed initial state, use a local `hidden object` with a constructor that implements the role. Pass the conditions through the constructor. Do not widen a working role to prepare a test.
- The ability to reproduce a failure may belong to the implementation. The scenario decides which failure to play and when. Do not tie answers to special values from one test unless the contract has such a rule.
- Change the data of a scenario without editing the implementation's algorithm. Share state between participants only as the scenario requires. Do not replace a failed mandatory dependency with an imitation.

**Test of interchangeability.** Change one axis at a time. First check one
implementation on different sets of conditions. Then run one scenario on
interchangeable implementations with an equivalent initial state. The ways of
preparing may differ. Compare observable behaviour with common expectations
derived from the contract. Do not compute the expected answer with the same
algorithm that you are checking.

Choose conditions under which different plausible readings of the rule give
different results. State the limits of the model. If an applicable guarantee
goes beyond what the `fake` can do, check it on an implementation that is bound
to provide it.

### Checklist AD-06 · Boundaries, fake and fixture

- [ ] Can the implementation be replaced at the wiring point, keeping the client's behaviour within the promised guarantees? Where are the limits of the replacement visible?
- [ ] When the mechanism is replaced, who has to change code? Which parts of the protocol are repeated by the clients, and what stays under their control after the move?
- [ ] Which part of the behaviour requires a `fake`? Is a given answer or a real isolated implementation enough? Who sets the initial conditions, and how is the success of the preparation checked?
- [ ] Change the set of conditions without editing the algorithm. Does a simplified fixture keep the differences the check exists for? Are special values whose meaning only the fixture knows built into the substitute?
- [ ] If interchangeability is claimed, check the same conditions on different implementations. Choose a case that separates two plausible readings. Where does the expected answer come from independently?

## 7. Keep the result truthful

Related idioms: OI-028, OI-029, OI-036, OI-038.

Check known preconditions before the effects that depend on them. Tell apart an
acceptable absence, a domain refusal, an inability to obtain information and an
unknown outcome of an action that was started. For a violation of the contract,
use a typed error. Keep the cause and the significant context.

**Give grounds for every strengthening of a claim.** When you convert an answer,
start from the facts already established. A stronger conclusion needs an extra
observation, or a guarantee that ties the original fact to the conclusion. This
holds for success, for refusal and for an event. Check the opposite direction
too. Which differences does the next participant still need to choose its action?

| Established | Reported | What has to be checked |
|---|---|---|
| The request was accepted | The work is complete | Does the accepting side promise to finish the work before it confirms? |
| No answer was received | The producer refused | Is there independent evidence of a refusal in particular? Without it, keep the uncertainty |
| The change was committed | The request was accepted | Does the commit imply acceptance, and is the weaker claim enough for the client? |

Follow the conversions from the original observation to the consumer. If
different causes call for different decisions, keep the outcomes
distinguishable up to the owner of the decision. Format the text where the
addressee and the format are known. When one common answer is enough for the
client, state the grounds for merging.

Catch an error where there is the knowledge and the authority to decide on the
consequences. After partial success, establish what already happened, what is
still required and how a repeat can find that out. Repeating or compensating is
acceptable when its meaning and safety follow from the contract.

### Checklist AD-07 · Truth of the answer and interruption of an operation

- [ ] What does the client see when a value is absent, when the operation is refused and when the result cannot be known? If these cases are merged, who has the right to treat them as the same?
- [ ] At which step did the answer become stronger than the original observation? Find the extra fact or guarantee that allows that conclusion.
- [ ] Where is the difference between two outcomes lost? Does it reach the last participant that has to choose different actions?
- [ ] Stop the scenario right after the effect, before the confirmation arrives. What has happened, which obligations remain and what prevents the effect from being repeated? If a safe repeat is not promised, how is that expressed?

## 8. Lay the code out into files as you work

Related idioms: OI-002, OI-060, OI-065.

The physical organisation of the code is part of the task. If a split helps to
change rules independently or isolates dependencies, put the code into real
files and add them to the normal build. Keep the original structure if a new
boundary gives no verifiable gain. Section headings and a plan of a future split
do not do this job. Check the actual tree and a build from a clean state. If a
tool blocks the split, show a minimal reproduction of the limitation and say
what is left to do. `okkama agents layout` is the full guide to this.

### From responsibility to file

1. Group closely related declarations around a concept or a rule. For each group, finish the sentence "I will go here if ... changes". If the endings are independent, consider a split.
2. Separate independent concepts, different reasons to change and dependencies that can be isolated. Keep next to each other the small helper types, errors and implementation details whose meaning is limited to one concept. Do not break up a coherent rule for a line limit or a "one type per file" principle.
3. Name a file after its main concept or responsibility, in the style the project uses. The name should tell where to look for a change. Avoid collections of unrelated declarations with general names.
4. Create a directory when several files form a recognisable area and living together makes navigation easier. Do not create empty levels or mirror trees by category of type.
5. Leave in the entry point the choice of environment, the wiring of objects and the start. Put rules that stand on their own with their owners.

### From file to module

Keep decisions about navigation apart from decisions about visibility. Several
files may serve one contract. Separate a module when you can name its consumer,
its public promise and the details that must stay inside.

When several files of one module are built together, give them the same `module`
declaration, version and list of sources. The imports of each file are local. A
top-level declaration marked `hidden` is visible inside the module as built. It
is not reachable through an import of the module from another one. Before
splitting, find out what the actual build supports. On a cycle, reconsider who
owns the shared concept and which way the dependency points.

### Inside a file

Follow the order the project uses. Without a convention, after the module
declaration and the imports, show the main contract or the main concept and put
related declarations nearby. In an object, arrange dependencies and state,
constructors, public actions, representations and inner details so that a reader
can understand the promise before studying the mechanism. Keep helper
declarations hidden where the language allows. Keep checks next to the
behaviour they check, by the project's rules.

Check the result from both sides. Can one guess from the tree where to change a
particular rule? Can one read that rule without going through a chain of files
that only pass a call on?

### Checklist AD-08 · Physical organisation

- [ ] Does every rule still have a clear point of change? Check that one decision did not have to be spread over several files, or inner details opened, only for the sake of the layout. Did the move open a way to create an object that bypasses its invariant?
- [ ] Can another developer build and check the new structure with the normal command? If the layout guide applies, use the results of PL-06 to PL-08.

## 9. Check the result and show the grounds for your decisions

Related idioms: OI-061, OI-064.

### What to preserve when refactoring

Before the work starts, record the observable behaviour, the data, the public
contracts and the way the program is operated. For important scenarios, write
down the initial conditions, the action and the result that can be checked.
Where there are gaps, add minimal checks through the public contracts. Change
behaviour only within the task as stated.

| What was found | What to do |
|---|---|
| The changes introduced a regression | Fix it in the current work. Show the check that reveals it |
| A defect reproduces on the original version | Describe the conditions and consequences separately. Fix it if the task includes that. Keep the fix apart from structural edits so that each can be checked on its own |
| The original behaviour could not be established | State the uncertainty. Keep the known contract and do not attribute an origin to the problem without confirmation |

AD-04 helps to find the risk of a decision made on stale state. The task sets
how much may be fixed. If an old defect stands in the way of a required
guarantee, show the conflict and the decision needed. Do not lock a defect in as
the desired behaviour.

### Check that a test separates the right outcome from the wrong one

For each significant guarantee, name a plausible mistake. Pick data on which it
changes the observable result. For the choice of a particular object, provide at
least two distinguishable alternatives and check which object came out. For a
boundary, check the acceptable case on one side and the refusal on the other.
When simplifying a fixture, keep the conditions that make the mistake visible.
Check the content of the answer itself as well: counts, totals and statuses can
match while the result is wrong.

**Check by deliberate breakage.** For the riskiest guarantee, when the task
allows the experiment, run the original test on a working implementation. In an
isolated copy, introduce one plausible mistake. Make sure the right test fails,
and fails because the guarantee is broken. A build error or a failed preparation
does not count. Remove the experimental edit and repeat the check on the version
you deliver. If the test stayed green, find out which difference was lost in the
conditions or the expectations. In a review without edits, keep a counterexample
in your head apart from an experiment that was run.

**Order of events.** Name the point the first participant must reach, the action
of the second and the condition on which the first continues. Set that order by
a signal, a barrier, a controlled clock or a test implementation of a
dependency. A timeout is acceptable to limit how long you wait. The expiry of
time does not prove that another participant reached the needed point. When the
actual state of waiting cannot be observed, a check that infers it from a
timeout is probabilistic: say so explicitly as a limitation of the result.
Repeat the scenario with different delays. With a set order, the faulty version
must be revealed every time. If the order cannot be controlled, mark the check
as probabilistic and state the limit of its conclusions.

Check the final diff, the build, the start and the applicable tests with the
project's normal means. Make sure no experimental changes got into the delivery.
Do not widen a public contract for the sake of testing.

In Okkama, `okkama run -t FILE.ok` runs only the tests of the files named on the
command line. Tests of imported modules need a run of their own; `okkama agents
workflow` shows the project-wide loop.

**Match the evidence to the claim.** Rejection of one call proves that this
call is unavailable through this type in this build. Another path may exist.
An accepted call shows what a client can request. An execution trace can show
that it ran. A receipt for a queued write proves acceptance. To claim a durable
change, identify the commit guarantee or a check after reopening the resource.
In a read-only review, cite existing evidence and mark any proposed check as
unrun.

### Checklist AD-09 · Checking your own conclusions

- [ ] Which concrete wrong result could pass the check before? Which data and which assertion now tell it apart from the right one?
- [ ] Which significant answer would stay wrong while totals and statuses are right? What checks its content?
- [ ] For every new boundary, find in the final code the gain promised under AD-05. Which duty was taken off the client, and what had to be added?
- [ ] After a fixture changed or tests moved, which check still detects each significant earlier breakage?
- [ ] If the order of events matters, what confirms that each point was reached? How does the test behave when one participant is slow to start? If a wait is seen only through a timeout, is the check declared probabilistic?
- [ ] Which call was rejected or permitted, which action actually ran, and which outcome was confirmed? State what remains an assumption.

### When to end the review

After the last significant edit, repeat the affected checks and reread the final
diff. Stop when the task is done, the significant guarantees have confirmation,
and the last pass found no new counterexample and no part that could be removed
with a concrete gain and without loss of behaviour, clarity or verifiability. An
equivalent way of writing something is not by itself a reason for another pass.

If you found a problem within the task, fix it and check the affected scenario
again. If confirmation is not available, say what exactly stayed unchecked and
which conclusion that limits. Separate findings outside the task do not widen
it.

### A short report

In your final answer, show how the behaviour or its implementation changed. In a
review without edits, state the decision in force, its consequences and the
grounds for your conclusion. Do not describe a proposed change as done.

- A tree of the affected files with the purpose of each, and the entry points.
- One real scenario before and after the change, with the owner of the key decision and the place of the effect, if there is one.
- One significant decision that had a reasonable alternative, and the concrete reason for the choice.
- The commands run, their results, the counterexample checked if any, and the remaining limitations. Name the defects of the original version separately.

If a principle can be read in different ways, say where that affected the code.
Do not add abstractions to make the report look complete.

---

The guide rests on the accepted idioms of Okkama (`okkama agents idioms`), on
experiments with the encapsulation of effects and the collaboration of objects,
and on Romain Rochegude's article [Rethinking Hexagonal Architecture with Elegant
Objects](https://dev.to/roroche/rethinking-hexagonal-architecture-with-elegant-objects-278j).
Independence of views and the separation of fake and fixture develop OI-009,
OI-064 and OI-061 as recommendations for design and review.

The vending machine and book examples adapt David West's *Object Thinking*,
chapter 4. The checks for stale state and the immutable revision are applications
to Okkama.
