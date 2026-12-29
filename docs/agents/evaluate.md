# Okkama design evaluation (v0.3)

**This guide is 84 KB, more than many tools show of one command.** Read it in
steps, one command per tool call and no filter: start with
`okkama agents evaluate 0-2`, each step ends with the command of the next one.
`okkama agents evaluate --index` lists the steps and every section with its size;
`okkama agents evaluate 4` prints one section alone.

A method for an independent evaluation of object design in Okkama. Use it when
the task explicitly asks to evaluate a design or to compare designs. Ordinary
coding and refactoring need no numerical report: for those,
`okkama agents design` and `okkama agents layout` with their checklists are
enough.

The reviewer's task is to establish which decisions about behaviour the code
fixes, who owns them and what clients have to know. Every score must be open to
verification against the sources. Another reviewer must be able to name the fact
or the interpretation with which they disagree.

`okkama agents evaluate` only prints this text. You read the code, check the
evidence and assign the scores. The command does not scan a project, run tests
or compute a score.

**Status.** This edition sets the rules of evaluation and a way to check how
consistent reviewers are. The methodology awaits independent validation:
empirical validation on an independent corpus is still to come. The scores
describe the code that was checked, within the stated limits. Do not infer
readiness for release or the author's qualification from them.

| Parameter | Value |
|---|---|
| Revision | 0.3.0, evidence for authority and file boundaries (see History) |
| Object of evaluation | One fixed version of an application, a library or an explicitly bounded part of a system |
| Grounds | The 18 accepted Okkama idioms (`okkama agents idioms`), Application Design v0.8 (`okkama agents design`), Project Layout v0.5 (`okkama agents layout`) |
| Two results | A profile of adherence to the idioms, OI, and an independent evaluation of ten design properties, D |
| Default mode | A static, read-only review: reading the sources, the contracts, the build description and the behavioural tests |
| Purpose | Self-check, blind review, comparison of implementations and analysis of design changes |

The IDs D-01 to D-10 and both scales belong to this methodology. OI identifiers
point to accepted idioms, AD and PL to related questions of design and code
organisation. Items of the AD and PL checklists give no points. This edition was
written against the
[catalogue of accepted idioms](https://github.com/Okkama-lang/okkama-idioms/blob/def8999ff293188b3502cf0826d7185a6bbb0fe5/idioms/README.md)
at commit `def8999`.

## History

- **0.3.0** (2026-12-27). Requires a named path for a claim about authority and a concrete edit for a claim about dispersed maintenance. The criteria, scales and denominators are unchanged. Preserve earlier observations with their original revision. Compare wording on the same code before attributing a difference to the guide.

- **0.2.1** (2026-12-26). Clarifies how to choose a mark, and changes no criterion, anchor, scale or denominator. The OI scale states the order of the decision and what to do when two neighbouring marks fit the same facts: the lower one, as the D scale already had it. D-08 has a worked example of a project in one file. The protocol says that a request for an evaluation is no permission to edit or to run the project.
- **0.2.** The first edition in the toolchain.

Name the version and the revision in the results. Scores of 0.2 and 0.2.1 are on
the same scale; when a row differs between them, check first whether one of
these clarifications explains it.

## Short route

1. Fix the scope and the promises.
2. Collect observations.
3. Check the strongest explanation in favour of the code.
4. Judge the applicability of each OI and the adherence to it.
5. Determine the levels of D.
6. Check the nearest alternatives.
7. Publish the two profiles.

For an ordinary review, sections 1 to 5 and 7 are enough; finish with the
checklist of section 8. Section 6 holds worked examples and a separate procedure
for the organiser of a comparison.

## Index

| Section | Command that prints it alone |
|---|---|
| 1. Review protocol | `okkama agents evaluate protocol` |
| 2. Grounds and disputed cases | `okkama agents evaluate evidence` |
| 3. The scale of the 18 idioms | `okkama agents evaluate idioms`, one card: `okkama agents evaluate OI-013` |
| 4. Ten design properties | `okkama agents evaluate design`, one card: `okkama agents evaluate D-04` |
| 5. Scoring and comparison | `okkama agents evaluate scoring` |
| 6. Calibrating reviewers | `okkama agents evaluate calibration` |
| 7. Report template | `okkama agents evaluate report` |
| 8. Checklist before delivery | `okkama agents evaluate --checklist` |

`okkama agents evaluate --index` lists these with their sizes and the steps that
read the whole guide in order; `okkama agents evaluate 4` and the name `design`
print the same section. Every command also takes `--format json`.

An ID means two different things in two commands: `okkama agents idioms OI-NNN`
prints the definition of an idiom, `okkama agents evaluate OI-NNN` prints how to
assess adherence to it. Read the definition first.

## 1. Review protocol

### Before reading the code

1. Fix the identifier of the snapshot, the scope of the review, the excluded parts, the available information about contracts and the versions of the guides. In blind mode, use an anonymised identifier. Do not find out who the author is, and do not read other people's evaluations before you deliver your own report.
2. Determine the main scenarios in advance, from the public promises of the system. For a comparative review, set the same client intentions for all implementations. If the choice is yours, take two characteristic scenarios with different decisions. If there is only one scenario of substance, say so.
3. Start with `okkama agents`. Read the overview of all 18 idioms with `okkama agents idioms`. For every principle you evaluate, check its full definition, for example `okkama agents idioms OI-013`. Then read `okkama agents design` and `okkama agents layout`. For disputed semantics use `okkama agents language` and `okkama agents style`.
4. Check the actual versions. If a section is missing, use the texts you were given or a snapshot of the catalogue that is available within the task. Note the definitions that were unavailable and the differences between versions. A link or a title alone does not confirm knowledge of a principle. If the gap affects a verdict, record insufficient evidence.
5. In a joint comparison, fix the same source materials for everyone. Before evaluating, do not look at the answers of other participants, the keys of reference examples or information about authorship. Keep the primary report separate from any later reconciliation.

### While reading

1. Build a map of the actual build. Find out which files form a module, what is visible through an import and where implementations are chosen. Separate the project's own code from dependencies and generated code.
2. Reconstruct each scenario from the intention to the result. Who knows the initial facts? Who decides? Who acts? Who may report the outcome, and on what grounds? Who answers to the client for the promise as a whole? One participant may carry several duties.
3. Check the other places where the contracts you found are used. To evaluate an idiom over the whole declared scope, also check the places relevant to it outside the two scenarios. If you checked a sample, name its limits and restrict your conclusions to that sample.
4. Write down the strong decisions and the disputed places before you assign scores. Check the most convincing explanation in favour of each disputed decision. Remove remarks that rest on personal taste alone.
5. Fill in the OI profile first, then evaluate D on the same evidence. Check the extreme scores, the grounds for exclusions and the arithmetic. Finish when every row has its grounds and rereading the disputed places does not change the conclusions. Leave unresolvable questions explicitly open.

Work without changing the project: a request for an evaluation is no permission
to edit or to run it. By default do not run the application, the tests, the
build or tools that write files; `blade check` and `blade test` run the
project's generators, which may write. If the task permits tools, `okkama check`,
`okkama lint` and `okkama fmt --check` are static and leave the sources as they
are (`okkama agents workflow 0` has the whole table). Read test code to understand the
observable contract and how substitutes are built. Do not evaluate the
completeness of functional coverage, speed, operations or the number of defects
found. Analyse a failure or an effect only where it reveals how responsibility
is distributed.

## 2. Grounds and disputed cases

### The unit of observation

One observation links **a promise → a decision in the code → the consequences
for a specific client**. Keep a reference to the declaration and to the use. For
an exported library with no clients available, use the declared contract and the
available examples. Mark assumptions about unknown consumers explicitly.

| Field | What to record |
|---|---|
| ID and place | A stable number such as F-01, the relative path, the symbol and the place of use in this snapshot |
| Promise and participants | What the client needs, who owns the decision by contract (the expected owner) and who actually makes it (the actual owner) |
| Fact | Which type, call, transition, available action or link between declarations shows this |
| Consequence | What knowledge, duty or authority the client receives, and what distinction it loses |
| Counterargument | The strongest explanation of the current decision, and the evidence that could change the conclusion |
| Alternative | What would move if the contract were narrowed, or the participant removed, merged or split, and what price the client would pay |
| Qualification | Scope, impact and confidence by the rules below. For a strong decision, describe the guarantee it protects |
| Verdict | Keep, justified trade-off, confirmed shortcoming or insufficient evidence |
| Mapping | The main idiom, the related AD and PL, and a separate consequence for every affected property D |

Tell apart **a fact read in the code**, **a conclusion from a contract** and **a
thought experiment**. Do not present the result of a thought experiment as a
check that was carried out. To prove that a path does not exist, analyse the
available entry points and dependencies. One successful call that you found does
not prove consistency across the whole project.

**Use the smallest witness.** For a claimed excess, give the existing client
type, the call it permits, the action or result in question and the promise
that rules it out. A possible call can establish exposure. Claims of actual
use or commitment need their own evidence. If the example works only after
changing the provider, explain which defect already exists in the submitted
code or drop the finding. Prefer removal when it preserves the promise without
moving a duty to the client.

### Scope, impact and confidence

Describe every disputed decision by three independent attributes. Do not
multiply them, and do not subtract fixed penalties.

| Attribute | Level | Grounds |
|---|---|---|
| Scope | Local | One boundary or one path. The fix stays with one owner. |
| Scope | Recurring | Several independent clients reproduce the same knowledge, or the violation arises on independent paths. |
| Scope | Systemic | The construction of the main contract makes the problem inevitable for the main scenario. One call is enough. |
| Impact | Minor | An extra step, local duplication or a technical detail makes reading harder without handing over a decision. |
| Impact | Substantial | The client receives excess authority, reproduces someone else's decision or loses an important distinction. |
| Impact | Fundamental | A participant is unable to guarantee the main promise under permitted use. |
| Confidence | Confirmed | The visible code and contract are sufficient for the conclusion. Name the places that confirm it. |
| Confidence | Conditional | The conclusion depends on an unestablished meaning of the promise. Show both readings and what distinguishes them. |
| Confidence | Insufficient evidence | A decisive declaration, client, build description or other source is missing. State which one. |

For example, a separate recovery path may admit an object with a broken
invariant. The deviation is local in its reach, yet fundamental for the
guarantee of that path. If the same path is mandatory for the main scenario, the
scope becomes systemic. Count independent paths, not matching lines.

From the fact that a contract permits an action follows a conclusion about
authority. To claim that a client performs the action, find the call. A
conditional remark gives no automatic reduction. If the possible readings lead
to different scores and you cannot choose between them, record insufficient
evidence. If the score is the same either way, state the common grounds and the
limitation.

### One cause and several consequences

Give a root cause one ID and count it once. Repeated calls show its scope. For a
further reduction in another row, name a separate consequence. One fact may
serve as grounds in both profiles, because they answer different questions.

| If a client is handed an object of an external resource | What else has to be established |
|---|---|
| OI-009 · Representation | The client received information about the internal construction that its task does not require. |
| OI-013 · Behaviour | Someone else's operation, or the right to declare someone else's outcome, is available. |
| OI-002 · Autonomy | The client itself makes a decision that belongs to the owner of the resource. |
| OI-065 · Collaboration | The client is forced to coordinate several participants by someone else's protocol. |
| OI-001 · Behavioural object | The promised domain behaviour has moved out to the consumer, and the object merely supplies it with data. |

A reference to one and the same type does not prove all five consequences. For
example, an extra available operation with autonomy preserved gives grounds for
OI-013. Reducing OI-002 for the same cause would require separate proof that a
decision was handed over.

### What does not affect a score by itself

The size of a file, the number of objects, roles and views, the share of one-line
methods, the presence or absence of `^Type`, the number of `match` variants, the
choice of a concrete type instead of a role and the number of tests give no
automatic points. A short delegation may protect an important boundary. A
primitive may express the meaning completely. Evaluate a choice by its
consequences for the existing clients.

## 3. The scale of the 18 idioms

### The marks

| Mark | Rule |
|---|---|
| **2** | In the scope that was checked, the principle is upheld consistently. There is positive evidence, and the significant alternative paths were checked. |
| **1** | The principle is implemented partially. Show which part of the promise is preserved and where exactly the deviation arises. |
| **0** | The principle applies, but the main decision contradicts it. Name the decisive counterexample. |
| **N/A** | The subject of the assessment is absent. Name the condition of applicability that is not met. |
| **Insufficient evidence** | There is a significant question, but the available information is not enough to choose a score. Name the missing evidence. |

Establish applicability first. The absence of a language construct does not mean
the absence of the problem. If the evidence suffices for an unambiguous
conclusion, the unavailability of secondary details does not prevent scoring. If
the unknown could change the score, record insufficient evidence. Do not use 1
as a substitute for uncertainty, do not lower a mark for missing evidence, and
do not average the marks of several reviewers.

Each card gives reference points for the scope that was checked. A permitted
variant is scored by the same consequences as any other. The general rule for
insufficient evidence holds for all cards.

### How to choose a mark for each card

1. **Applicability.** Name the situation in which the principle makes sense. Choose N/A only when that subject is absent.
2. **Evidence.** If the area is closed to checking, or a missing fact could change the mark, record insufficient evidence and name the fact.
3. **The mark, by the anchors of the card.** 2 needs positive evidence over the significant paths; the absence of violations found does not by itself give it. 1 needs both the part of the promise that is preserved and a specific deviation. 0 needs the decisive counterexample to the main decision. When there are both good and bad paths, establish whether the contradiction is inevitable for the main promise.
4. **The neighbour.** Write down why the neighbouring mark does not fit. If the facts are established and two neighbouring marks still fit them equally well, choose the lower one; record both readings and the fact that decides between them.

**A tie.** A report object answers every question about its period itself, and
one public action also returns the stored start date, which its only caller
prints. All callers were read. One reading: the date is part of the promised
report, so autonomy is upheld, 2. The other: the promise speaks of a period
only, so the date is a small deviation, 1. Nothing is unknown and the contract
supports both. Record 1, both readings, and the deciding fact: whether the start
date belongs to the promise.

**A missing fact.** The same report is exported, and the module that calls the
action is not available. If that caller compares the date to decide whether the
period is over, the mark is 1; if it prints it, 2. The mark depends on a fact
that exists and was not seen: record insufficient evidence and name the caller.
Not 1.

### OI-001 · Behavioral Objects

Definition: `okkama agents idioms OI-001`. References: AD-01, AD-02.

**Applies when.** There are objects with actions available to a client.

**What to check.** Compare the purpose of the object, the names of its actions
and the intention they express at the place of the call.

- **2** — The actions form a coherent promise. Their meaning survives a replacement of the internal representation.
- **1** — There is behaviour of its own, but some actions reflect the way of storing or repeat the same promise under technical names.
- **0** — The main object serves as a set of fields and technical operations. Clients assemble the significant action entirely by themselves.
- **N/A** — Permissible for an isolated description of data without object behaviour.
- **Insufficient evidence** — By the general rule: the question is significant and the missing evidence could change the mark.

**Keep in mind.** A value with a single meaningful operation is enough.

### OI-002 · Behavioral Autonomy

Definition: `okkama agents idioms OI-002`. References: AD-02, AD-05.

**Applies when.** The owner of a state or a rule has to interact with a
consumer.

**What to check.** Find who interprets the fact and chooses the action. Check
whether the client can get the same result without knowing the internal order of
actions.

- **2** — The owner applies its rule itself. The client expresses an intention, or makes its own decision from a meaningful answer.
- **1** — The main rule is with the owner, but a particular client reproduces part of it or has to know the internal order of transitions.
- **0** — To fulfil the main promise, the consumer is forced to reconstruct an internal rule of the object.
- **N/A** — There is no interaction in which knowledge of a rule could be handed over.
- **Insufficient evidence** — By the general rule: the question is significant and the missing evidence could change the mark.

**Keep in mind.** Asking for a fact is justified if the decision belongs to the
client.

### OI-003 · Valid by Construction

Definition: `okkama agents idioms OI-003`. References: AD-02, AD-04.

**Applies when.** An object has invariants of its own.

**What to check.** Trace ordinary creation, overloads, restoration and the way
later states are obtained. Try to combine arguments that are each permissible
but come from different sources. Find out who guarantees that they belong
together, and whether that place can be bypassed during assembly.

- **2** — Every successful path gives a usable value. The owner checks the combinations of inputs. Creation does not start a separate future operation.
- **1** — The main path ensures the invariant; a particular path relies on external preparation or mixes creation with an optional operation.
- **0** — An ordinary client can obtain a contradictory value, or has to complete mandatory initialisation after creation.
- **N/A** — There are no created values with a validity condition of their own.
- **Insufficient evidence** — By the general rule: the question is significant and the missing evidence could change the mark.

**Keep in mind.** The types of the inputs may already guarantee validity. The
future availability of an external resource is not a permanent invariant.

### OI-004 · Semantic Constructors

Definition: `okkama agents idioms OI-004`. References: AD-01, AD-02.

**Applies when.** There is a choice of inputs for creation.

**What to check.** Compare the signature, the overloads, the defaults and the
calls with what the client really knows at the moment of creation.

- **2** — Every input has a clear meaning. The client does not encode the private construction of the object. Overloads and defaults express understandable ways of creating it.
- **1** — The meaning of the construction is readable, but some parameters require knowledge of the order of similar values, of a hidden convention or of derived fields.
- **0** — The client in effect fills in an internal structure, or has to reconcile several of its technical representations by itself.
- **N/A** — The scope contains no contract of creation to analyse.
- **Insufficient evidence** — By the general rule: the question is significant and the missing evidence could change the mark.

**Keep in mind.** A short constructor, a positional argument or a primitive is
permissible when the meaning is unambiguous.

### OI-007 · Deferred Computation and Memoization

Definition: `okkama agents idioms OI-007`. References: AD-02, AD-04.

**Applies when.** There is a substantial derived computation with a choice of
when to run it, a repeated request to the same value, or a retained result.

**What to check.** Show the algorithm, the path of the requests and the source
of the data.

- **2** — Mandatory checks are timely. The chosen moment of computation and the reuse preserve the meaning of the observation. Retaining the result, or not retaining it, is justified.
- **1** — The strategy preserves the meaning, but a specific path repeats significant work or does it before the request without need. Show that work.
- **0** — The main strategy replaces a live observation with a saved answer, defers a mandatory invariant, or inevitably repeats substantial work at a provable price.
- **N/A** — There is no choice of strategy of any substance.
- **Insufficient evidence** — If the conclusion depends on an unknown frequency or price, record insufficient evidence instead of an assumption about speed.

**Keep in mind.** A trivial conversion with no material timing choice is N/A.
If repeated retrieval matters but its cost or frequency would decide the mark
and is unknown, use insufficient evidence. An empty constructor does not by
itself justify 2. Compare a deferred action, a repeated computation and a saved
result on a real path where this choice is substantial. `once let` is optional.

### OI-009 · Minimal Representation Contracts

Definition: `okkama agents idioms OI-009`. References: AD-03.

**Applies when.** One participant receives information about another.

**What to check.** Compare the information required with the information
actually available, the units, the moment of observation and the dependence on
someone else's format.

- **2** — Every consumer receives the facts it needs. Representations hide no external actions. Changing the format of one client preserves the decisions of the others.
- **1** — There are narrow representations, but a particular consumer receives excess information or relies on someone else's format.
- **0** — The main interaction exposes the whole internal representation, forces decisions to be reconstructed from a rendering, or hides an effect behind a read.
- **N/A** — No representation is handed over.
- **Insufficient evidence** — By the general rule: the question is significant and the missing evidence could change the mark.

**Keep in mind.** A view, a direct argument, or the owner calling a collaborator
itself is permissible when the information is sufficiently limited. A common
source fact may be shared. Justify splitting a shared view by a permissible
change of one representation that would break the guarantee of the other.

### OI-013 · Minimal Behavioral Contracts

Definition: `okkama agents idioms OI-013`. References: AD-03, AD-06.

**Applies when.** A consumer uses the behaviour of another participant.

**What to check.** Check both sides of the contract. Which actions does the
consumer need, and what do the inputs, results and successors permit? For every
outcome and event, show by what the producer can substantiate it. Take into
account the right to pass on a confirmed fact of another participant. A shared
queue or a shared type does not by itself widen authority, if the contract
reliably restricts the senders.

- **2** — The client has a coherent, sufficient set of actions. The results preserve the boundary, or explicitly move the client to a new responsibility.
- **1** — Some interactions are restricted, but a specific input, result or successor opens an unrelated operation or permits an outcome that is someone else's responsibility.
- **0** — The main interaction requires a universal performer or a choice by its internal construction, or systematically lets a participant assume someone else's authority contrary to the promise.
- **N/A** — There is no consumer of another participant's behaviour.
- **Insufficient evidence** — By the general rule: the question is significant and the missing evidence could change the mark.

**Scope of authority.** Name the consumer, the call path and the promise it
would violate. A reader that receives a read-only view cannot withdraw the
draft through that view. If the result also permits withdrawal, that is a
specific leak even if the reader never calls it. Creating another draft is
an independent path. Count it only when the promise covers that path, for
example when only a registrar may create drafts. Role narrowing alone does
not guarantee application-wide authorisation.

**Choose the mark.** A single unintended action on an otherwise restricted
result supports 1. If the ordinary contract lets every participant issue
the registrar's decisions as its own, the substitution is systematic and
supports 0. A visible constructor alone does not prove either case. If the
promised scope is unclear and the two readings would change the mark, state
the missing fact and use insufficient evidence. Keep a justified score when
the ambiguity concerns only a separate interaction.

**Keep in mind.** A concrete type may be narrow enough. A role with one
implementation may restrict authority.

### OI-014 · Semantic State Evolution

Definition: `okkama agents idioms OI-014`. References: AD-02, AD-04.

**Applies when.** There is a continuation of the same domain value.

**What to check.** Trace the conditions, the integrity of the transition, the
use of the result, the preservation of the original value and the evolution of
nested participants.

- **2** — The operation expresses a complete transition, preserves the invariants and hands the client the new state it needs. Branching from the predecessor is meaningful.
- **1** — The transition is recognisable, but the client has to complete a particular part, carry over an internal field or keep hold of a changed collaborator by itself.
- **0** — For the main transition the client assembles uncoordinated replacements of fields, or a necessary new state is systematically lost.
- **N/A** — No value evolves.
- **Insufficient evidence** — By the general rule: the question is significant and the missing evidence could change the mark.

**Keep in mind.** An explicit constructor may express a correct continuation. An
independent value, or a change of an external resource alone, needs no
successor.

### OI-028 · Semantic Alternatives

Definition: `okkama agents idioms OI-028`. References: AD-02, AD-03, AD-07.

**Applies when.** There is a closed set of significant variants.

**What to check.** Compare the variants, the payload permissible for each and
the places where the next action is chosen.

- **2** — The variants exclude contradictory combinations. Every `match` belongs to a participant that is entitled to interpret the data.
- **1** — Some variants are expressed explicitly, but a particular path relies on a hidden code or a combination of flags, or repeats someone else's interpretation.
- **0** — Scattered conventions define the meaning of the main alternatives, or the client recognises a collaborator's implementation and does its work.
- **N/A** — There is no significant set of alternatives.
- **Insufficient evidence** — By the general rule: the question is significant and the missing evidence could change the mark.

**Keep in mind.** A plain flag is enough for a truly binary fact. Different
interpretations of the same data are legitimate.

### OI-029 · Semantic Absence

Definition: `okkama agents idioms OI-029`. References: AD-03, AD-07.

**Applies when.** A value may legitimately be absent, or an input may be
omitted.

**What to check.** Trace what happens on absence, on explicit clearing and on a
failed retrieval.

- **2** — The type and the behaviour preserve all significant distinctions. A default expresses a rule of the owner; a mandatory input stays mandatory.
- **1** — Ordinary absence is expressed explicitly, but at a particular boundary an important distinction disappears or an unstated default appears.
- **0** — A failure is passed off as absence, a conventional value replaces the possibility of absence, or omission and explicit clearing are systematically confused.
- **N/A** — All values are mandatory and there is no legitimate absence.
- **Insufficient evidence** — By the general rule: the question is significant and the missing evidence could change the mark.

**Keep in mind.** Choose between `Maybe<T>`, `Presence<T>` and domain variants
by the number of meanings.

### OI-033 · Semantic Equality

Definition: `okkama agents idioms OI-033`. References: AD-03, AD-04.

**Applies when.** A comparison affects a decision.

**What to check.** Name the relation, the operands used and the difference that
may be ignored.

- **2** — Full equality, domain equivalence, a match of variant and the identity of a resource are kept apart wherever their consequences differ.
- **1** — The main comparison is correct, but one client repeats a normalisation rule or implicitly substitutes one relation for another.
- **0** — A decision about the identity of a whole relies on an accidental projection, or structural equality is used contrary to the identity that is required.
- **N/A** — There are no significant comparisons.
- **Insufficient evidence** — By the general rule: the question is significant and the missing evidence could change the mark.

**Keep in mind.** Comparing one attribute is enough for a question about that
attribute. An explicit ADT constructor without a payload in a comparison may
check the tag.

### OI-036 · Semantic Failure

Definition: `okkama agents idioms OI-036`. References: AD-02, AD-07.

**Applies when.** An operation may fail to keep its promise.

**What to check.** Find the place where this first becomes known, the way it is
reported and the distinctions the calling code needs.

- **2** — The responsible object reports the failure in time. A normal variant, absence, failure and an unknown outcome are distinguished as far as the client needs.
- **1** — Significant causes are usually preserved, but in one case the detection is shifted to the client, or a distinction that affects its decision is lost.
- **0** — The main contract returns an ambiguous success, passes off the unknown as a definite result, or uses a crash for an expected failure.
- **N/A** — The scope contains no promise that could go unfulfilled.
- **Insufficient evidence** — By the general rule: the question is significant and the missing evidence could change the mark.

**Keep in mind.** A legitimate outcome may be a variant of an ADT. Several
causes may be combined if the contract permits a single answer and loses no
significant meaning. Match the strength of the answer to the knowledge
available. The absence of a confirmation does not prove a failure.

### OI-038 · Failure Boundaries

Definition: `okkama agents idioms OI-038`. References: AD-04, AD-07.

**Applies when.** A failure passes between participants or requires a reaction.

**What to check.** Trace the path from the source to the place where the
consequences can be decided, including the release of resources.

- **2** — Every catch adds a meaningful reaction or a translation between contracts. The important cause and the information about actions already performed are preserved.
- **1** — The main path is transparent, but a particular catch erases the cause, duplicates someone else's reaction or chooses recovery too early.
- **0** — A catch without sufficient knowledge systematically masks a failure, invents a success, or repeats an effect with an unknown result without grounds.
- **N/A** — There is no path on which a failure propagates or is handled.
- **Insufficient evidence** — By the general rule: the question is significant and the missing evidence could change the mark.

**Keep in mind.** Letting a failure propagate freely is permissible. Common
handling at the outer boundary may be justified.

### OI-055 · Semantic Effect Boundaries

Definition: `okkama agents idioms OI-055`. References: AD-04, AD-06.

**Applies when.** The code observes a mutable resource or performs an external
effect.

**What to check.** Find the owner of the access, the time of observation, the
point of commit and the obligations after it.

- **2** — The effect is expressed by an explicit action of its owner. A snapshot is distinguishable from a live resource. A compound guarantee is provided where it is promised.
- **1** — The main interaction is isolated, but a particular decision depends on an unrelated output channel, a repeated read or knowledge of the resource's mechanism.
- **0** — Access to a representation hides an external effect, or the mandatory consistency of several actions is left to unrelated clients.
- **N/A** — There are only computations over values.
- **Insufficient evidence** — By the general rule: the question is significant and the missing evidence could change the mark.

**Keep in mind.** An object may own a resource and an effect directly. A
separate role and a common transaction need grounds. Tell apart the need for
access, the term of ownership and the mechanism of release.

### OI-060 · No Redundant Intermediaries

Definition: `okkama agents idioms OI-060`. References: AD-05.

**Applies when.** There is an intermediate participant or a disputed delegation.

**What to check.** In thought, remove first the whole object, then a single
action. Compare the knowledge and the dependencies of the client.

- **2** — Every intermediary considered has a promise of its own. Its removal exposes a mechanism, loses a rule or forces the client to coordinate participants.
- **1** — The object as a whole is justified, but a particular link or action can be removed without changing the promises, duties and knowledge of the client.
- **0** — The main interaction passes through a chain of renamings that can be removed without losing a significant boundary.
- **N/A** — There is no intermediate participant or delegation to assess.
- **Insufficient evidence** — By the general rule: the question is significant and the missing evidence could change the mark.

**Keep in mind.** One line may isolate the client from an internal mechanism.

### OI-061 · Behavioral Testing

Definition: `okkama agents idioms OI-061`. References: AD-09, PL-07.

**Applies when.** There are tests of behaviour, or explicit requirements for
test access.

**What to check.** Compare the promise, the operation available to the client,
the observable assertion and a plausible wrong answer.

- **2** — The test distinguishes the outcomes significant for the client through the promised behaviour, and would survive a replacement of internal details. The production contract was not widened for its sake.
- **1** — The main expectations are observable, but some tests pin down the internal construction or let a result important to the client be substituted.
- **0** — Only the mechanism of execution is tested, or the regular interface was widened specially to read internal state instead of observing behaviour.
- **N/A** — The scope contains no executable behaviour to test.
- **Insufficient evidence** — If the application's tests were not provided, record insufficient evidence.

**Keep in mind.** A sequence of interactions may itself be a promise. The number
of tests and whether they pass are not assessed here.

### OI-064 · Semantic Fakes

Definition: `okkama agents idioms OI-064`. References: AD-06, PL-07.

**Applies when.** There is a simplified implementation with behavioural
obligations.

**What to check.** Compare the contract, the supported conditions, the
preparation of the scenario and the place where the implementation is chosen.

- **2** — Under the declared conditions the substitute keeps the promises of the role. The data and events of the scenario are given separately. The choice of the implementation is explicit.
- **1** — The main meaning is preserved, but some scenario data is hard-wired into the algorithm, the preparation requires a change of the production contract, or a significant limit of the substitute is unclear.
- **0** — The substitute breaks the main promise, returns a prepared success regardless of the significant actions, or silently replaces a mandatory production dependency.
- **N/A** — A fixed answer is enough, or a real isolated resource is used, and no behaviour is substituted.
- **Insufficient evidence** — By the general rule: the question is significant and the missing evidence could change the mark.

**Keep in mind.** A local implementation with a constructor, and preparation
through the actions of the role, are permissible. Check whether special inputs
or the expectations of one scenario are hard-wired into the general behaviour.

### OI-065 · Semantic Collaboration

Definition: `okkama agents idioms OI-065`. References: AD-02, AD-05, AD-06.

**Applies when.** Several participants fulfil one promise together.

**What to check.** Find the rule of order, continuation, stopping or joint
interpretation, and the owners of the individual invariants.

- **2** — The order and the common guarantee have a clear owner. The participants keep their own decisions. It is enough for the client to ask for the final action.
- **1** — The common operation is defined, but one step of coordination is repeated by clients, or the coordinator takes over part of a participant's internal policy.
- **0** — Every client reassembles a substantial protocol, or a central object carries out the main rules of the participants for them from extracted data.
- **N/A** — There is no joint promise.
- **Insufficient evidence** — By the general rule: the question is significant and the missing evidence could change the mark.

**Keep in mind.** Direct collaboration is enough when the order is simple. A
coordinator does not have to have state and storage of its own.

## 4. Ten design properties

Idioms describe separate principles. Here you evaluate their joint effect on a
real client. In particular, every object may have behaviour of its own while the
composition as a whole still requires the client to know the internal order of
calls. Do not convert the average of OI into a D score.

### How to choose the integer

Choose the range by the consequences for the client, then the integer by the D
card. Check the main path first, then the independent secondary paths. A D row
describes the property over the whole scope that was checked. A single example
illustrates the border of a level but does not replace checking the other
substantial paths. Do not average the scores of scenarios, and do not charge a
penalty for each finding.

| Scores | Meaning of the range |
|---|---|
| 0–2 | The violation is built into the main construction. The levels differ in how far individual decisions are preserved. |
| 3–4 | A reasonable decision is already visible, but a substantial problem remains on the main path. |
| 5–6 | A mixed result. At 6 the main path is already consistent, and deviations recur in other places. |
| 7–8 | The main decision is stable. At 7 there remains a local decision or dependency that belongs to someone else, at 8 a limited price for the client without handing over the main rule. |
| 9–10 | A strong decision. For 9, show a boundary that was checked and the trade-off that remains. For 10, also check the most convincing alternative and explain why it improves nothing substantial in this scope. |

Every D row needs evidence, the reason for choosing the level and the nearest
limitation of substance. For a score of 10, give the result of checking the
alternative instead of a limitation. A low score requires a specific impact on
the client. The lack of an occasion to demonstrate a complex technique says
nothing about the quality of a simple solution.

A D row holds an integer from 0 to 10 or insufficient evidence. There is no N/A
in this profile.

### How to justify the neighbouring scores

For every D, write down the decisive evidence and the reason why the nearest
other level describes the code worse. On a disputed border, name both
neighbouring levels, if there are two. For 0 and 10, check the only neighbour.
If the facts are established but two neighbouring wordings fit equally well,
choose the lower one and mark the disputed place explicitly. If a decisive fact
is unknown, record insufficient evidence. Where the general description and the
specific card diverge, the consequence for the main promise given in the card
takes priority.

| Border | Deciding question |
|---|---|
| 0 / 1 | Is there at least one element of the solution that is right in substance? |
| 1 / 2 | Does a separate working part give the promised guarantee in full? |
| 2 / 3 | Is there a recognisable right model in the main scenario that can be kept? |
| 3 / 4 | How localised is the serious limitation of the main path? |
| 4 / 5 | Does the limitation define the main path, or do comparable paths already show different quality? |
| 5 / 6 | Is the main path stable while problems recur on the secondary ones? |
| 6 / 7 | Does the deviation recur with independent clients, or is it confined to one joint? |
| 7 / 8 | Was excess authority or someone else's decision handed over? Or does only a limited technical price remain? |
| 8 / 9 | Is there a specific removable redundancy, or is the observed price necessary for the guarantee? |
| 9 / 10 | Was the strongest alternative checked on the same promise, and was it shown that it does not improve the solution? |

A nine requires a positive argument for the chosen boundary. If no trade-off is
visible, show what ensures the solution and name the limit of the check. Do not
invent a shortcoming to avoid a ten. Do not raise a score for the difficulty of
the task.

### D-01 · Idiomatic Okkama

References: OI-001, OI-004, OI-014, OI-028, OI-029.

**Criterion.** Compare the meaning of the public actions with the actual use of
types, constructors, matching on variants, roles and successors.

**Evidence.** Look at which convention the client had to remember. A simple type
and a direct call may solve the task completely.

| Score | Observable grounds |
|---:|---|
| 0 | The main meaning can be reconstructed only from external conventions. |
| 1 | Domain names occur, but technical codes still dictate how to call. |
| 2 | Individual types are expressive; the main scenarios rest on an implicit protocol. |
| 3 | Individual stages are expressed explicitly; between them the client restores the meaning by hand. |
| 4 | The types describe the main entry, but a significant transition requires knowledge of a hidden agreement. |
| 5 | Comparable actions are expressed by different conventions; the choice depends on the entry point. |
| 6 | The main path reads in the terms of the language; on other paths recurring manual conventions remain. |
| 7 | One local operation requires the client to reproduce a meaning already expressed by an available type. |
| 8 | The code is consistent; a particular construct adds an extra conversion without loss of meaning. |
| 9 | The intention is visible from the calls. A deliberate trade-off between brevity and explicitness remains. |
| 10 | All substantial distinctions can be read from the contracts. A more direct variant loses meaning or repeats the existing solution. |

### D-02 · Encapsulation

References: OI-002, OI-003, OI-009.

**Criterion.** Find an internal decision of the owner and, in thought, replace
the way of storing, computing or representing while the promise stays the same.
List the clients that are forced to change.

**Evidence.** An exchange contract may fix a format on purpose. In the thought
experiment change only a private detail.

| Score | Observable grounds |
|---:|---|
| 0 | Clients directly maintain the internal construction and its consistency. |
| 1 | The object hides the names of its fields, but the client reconstructs almost the whole structure. |
| 2 | Part of the construction is hidden; the main representation runs through the clients. |
| 3 | One boundary is protected; the main client still assembles the internal representation. |
| 4 | Details of creation are hidden, but a change of storage requires a change of the client's main decision. |
| 5 | Some clients are independent, others regularly take the internal format apart. |
| 6 | The main promise is protected; several auxiliary clients depend on a private detail. |
| 7 | One local dependency on the internal form requires a change elsewhere. |
| 8 | The representation is protected; a particular extra detail is visible, and no current decision depends on it. |
| 9 | Replacing the private form is local. An explicit format at one boundary restricts the owner's freedom for a justified reason. |
| 10 | Replacing the internal implementation in thought preserves all the checked uses; hiding more would deprive the client of a promised fact. |

### D-03 · Behavioural autonomy

References: OI-001, OI-002, OI-014, OI-065.

**Criterion.** For a significant rule, compare the place where the decision is
made, the facts available there and all the ways to initiate the action.

**Evidence.** Organising a joint action may belong to a separate participant.
Check which rules stayed with the owner in that case.

| Score | Observable grounds |
|---:|---|
| 0 | Outside clients make all the significant decisions. |
| 1 | The owner carries out commands over fields, while the clients determine what is permissible. |
| 2 | There are local checks, but the main rule is repeated by every consumer. |
| 3 | The object makes some of the decisions; the main transition is chosen by its internal attributes. |
| 4 | The owner knows the rule, but the main client has to duplicate a substantial condition. |
| 5 | Through one entry the object acts by itself; through another the client makes the same decisions by hand. |
| 6 | The main path is autonomous; a particular rule is repeated in several secondary uses. |
| 7 | One client still determines part of someone else's transition. |
| 8 | The decision is with the owner, but the client has to know an extra precondition for the call. |
| 9 | All decisions are assigned to their owners; one order of actions is explicitly agreed between the participants. |
| 10 | Replacing a substantial rule affects only its owner; the additional centralisation that was checked would take a decision away from its legitimate participant. |

### D-04 · Minimal contracts

References: OI-009, OI-013, AD-03, AD-07.

**Criterion.** Compare the necessary and the available information, actions and
authority of successors. Check the opposite direction as well: by what can the
producer confirm every permitted answer or event? In thought, narrow the
contract for both sides. Name a permissible scenario that is lost, or show that
all the needed scenarios are preserved.

**Evidence.** One implementation may justify a role. A concrete type may be
narrow enough. Check what the contract makes available, even when the client
does not use it yet.

| Score | Observable grounds |
|---:|---|
| 0 | Every client receives all the information and all the operations. |
| 1 | Boundaries are named, but behind them the same unrestricted access remains. |
| 2 | There are narrow actions; an ordinary result exposes the whole object again without grounds. |
| 3 | One consumer is isolated; the other main ones require a universal dependency. |
| 4 | One key contract gives the client unrelated power over another participant. |
| 5 | Some scenarios use a sufficient set, others receive excess authority at the same joint. |
| 6 | Boundaries hold in the main actions; on several secondary paths the capabilities widen again. |
| 7 | At one joint a substantial operation of someone else, or the right to declare someone else's result, is available. |
| 8 | One extra fact or variant of an answer makes reading harder while the boundaries of decisions and authority are preserved. |
| 9 | The actions and statements of both parties are justified. For a disputed shared contract, the benefit is shown at a known price. |
| 10 | Every disputed authority is justified, every outcome can be confirmed. Further narrowing destroys the promise or forces the client to reassemble it. |

### D-05 · State modelling

References: OI-003, OI-014, OI-028, OI-029, OI-033, OI-055.

**Criterion.** Analyse the initial state, the permitted transition, the
invariant of the result, its consumer and the meaning of comparison. For an
immutable value, check the validity of creation and of observations.

**Evidence.** A simple immutable object may get a high score without
transitions. If no model of values or state is available, record insufficient
evidence with an explanation.

| Score | Observable grounds |
|---:|---|
| 0 | The validity and the meaning of the state are left entirely to external conventions. |
| 1 | Fields are named, but every client has to restore their mutual consistency. |
| 2 | There are local restrictions; the central invariant has no owner. |
| 3 | Creation is protected on one path only; the client reconciles further states by hand. |
| 4 | The main state is recognisable, but one important transition or restoration bypasses the owner of the invariant. |
| 5 | Complete transitions and transitions assembled by the client exist side by side with the same meaning. |
| 6 | The main path is sound; the reconciliation of secondary states is repeated by several clients. |
| 7 | One local transition, comparison or choice of the current value requires knowledge that belongs to someone else. |
| 8 | The invariants are preserved; an extra representation of the state or optional coordination remains. |
| 9 | The meaning of the state and its evolution is clear; one additional form is justified by a separate guarantee. |
| 10 | All paths of the state are explained by a single contract. It was checked that a simpler form loses a significant distinction or gives no gain. |

### D-06 · Error modelling

References: OI-029, OI-036, OI-038, OI-055, AD-07.

**Criterion.** Trace one significant failure from the place of detection to the
client. Note who knows the cause, who determines the consequences and what is
known about the action already performed. Check that nobody inferred a failure
or a success from the absence of a confirmation without additional grounds.

**Evidence.** Error types do not have to mirror the lower level. If there are no
operations for which a failure makes sense, record insufficient evidence; do not
invent a failure.

| Score | Observable grounds |
|---:|---|
| 0 | The client cannot tell the fulfilment of the promise from its breakdown. |
| 1 | There is a sign of failure, but the consequences have to be guessed from side observations. |
| 2 | The main failures are marked, while the necessary distinction between them is lost everywhere. |
| 3 | The cause is known at the entry to the main path, then lost before the responsible decision. |
| 4 | The failure is distinguishable on the whole, but the main reaction is assigned to a participant without the necessary information. |
| 5 | Different entry points give incompatible meanings to one failure. |
| 6 | The main path preserves the meaning; in secondary branches the loss of significant context recurs. |
| 7 | One local catch or translation changes a decision that is available to the legitimate handler. |
| 8 | The substantial outcomes are distinguished; one superfluous translation makes the cause harder to trace. |
| 9 | The cause and the consequences reach the owner of the reaction; one deliberate generalisation is justified by the needs of the client. |
| 10 | All significant outcomes can be traced. A further separation of causes would not change a single justified decision of the client. |

### D-07 · Object composition

References: OI-013, OI-055, OI-060, OI-065, AD-02, AD-04, AD-05, PL-05.

**Criterion.** Choose a joint promise. Who chooses the implementations, sets the
order, decides whether it is possible to continue and answers for completion? In
thought, change the rule of one participant. If the coordinator has to choose
the conditions of that participant's internal transition anew, look for a
decision it has taken over. Leave the real rules of joint work with the
coordinator.

**Evidence.** Owning a dependency through the constructor and passing it for one
call are both permissible. Compare the lifetime of the dependency with the
lifetime of the promise. For D-03, establish who interprets the state. For D-07,
show separately how the interaction of the participants suffered.

| Score | Observable grounds |
|---:|---|
| 0 | It is impossible to name the owner of the joint action; clients assemble the whole interaction themselves. |
| 1 | Objects are grouped, but the order is repeated in full at the entries. |
| 2 | A common call has appeared, while the main decisions about the interaction remain scattered. |
| 3 | There is a coordinator, but the main collaboration requires direct access to the internals of the participants. |
| 4 | The owner of the order is defined, but it has taken over a significant individual rule of a collaborator. |
| 5 | Some interactions are coordinated; some similar chains are assembled anew. |
| 6 | The main composition is meaningful; several secondary paths repeat the wiring or the conditions. |
| 7 | One local dependency forces a participant to choose someone else's implementation or to know someone else's sequence. |
| 8 | The owners are clear; at one joint there is an excessive link to a mechanism or to a channel of representation. |
| 9 | Collaborators are replaceable within the declared limits. One explicit trade-off is justified by a common obligation. |
| 10 | Replacing a mechanism in thought and removing the disputed link confirm the boundaries. The owner of every duty is known. |

### D-08 · File organisation

References: AD-08, PL-01, PL-02, PL-03, PL-04, PL-05, PL-06, PL-07, PL-08.

**Criterion.** Compare the tree, the actual entries of the build, the imports
and the paths beyond imports. For a specific edit, predict the place of the
change and compare it with the owner of the rule. Find the agreements about
format, resource and lifetime. Compare three options on one edit: keep, split or
merge. Take into account the price of public names, of ways of creation and of
test dependencies.

**Evidence.** Building files together and separate modules are equally
permissible. Splitting files may keep `hidden` in the first case and force you
to open a constructor in the second. Check the real way of building. For a
separate reduction of D-08, show which consequence is caused by the location of
the code.

For 7, name one requested edit, two production sites that must change together
and the consequence of updating only one. A second file visited only to find
the owner can justify 8. Updating a test expectation does not duplicate the
rule. For 4, identify the forced export, the missing independent consumer and
the guarantee lost. A different hypothetical redesign supplies no evidence.

| Score | Observable grounds |
|---:|---|
| 0 | Location and dependencies systematically hide the owners of the main rules. |
| 1 | The paths give an orientation, but almost every change requires a tour of unrelated places. |
| 2 | Groups of files are recognisable, but the boundaries force internal details to be exposed everywhere. |
| 3 | Some owners are localised; the main decision is scattered because of the structure of the build. |
| 4 | The owner can be found, but a key boundary requires exposing interdependent details without an independent client. |
| 5 | Some rules are local; others of the same scale have to be searched for across technical layers. |
| 6 | The main duties are localised; in several independent areas excess exposure or dependencies recur. |
| 7 | One break forces the parts of a common decision to be maintained in unrelated places. |
| 8 | The boundaries work, but one file or path has a second topic that makes searching harder. |
| 9 | Navigation and visibility correspond to responsibility; the known price of one boundary is justified. |
| 10 | The tree correctly predicts the owners of the edits that were checked. Comparing the options revealed no useful move without a loss of clarity or guarantees. |

**One file can earn any score.** A single file is no reason for a deduction, a
directory is no reason for a point, and an alternative nobody examined proves
neither a 9 nor a 10. Take one program in one file, with an order, the discount
rules and `main`, and one edit: a new discount.

- **8.** The file also holds the parsing of a delivery timetable, between the order and its discounts. The reader looking for the discount rule went through the parser first. Name that detour: the topic, and the places visited on the way.
- **9.** The rule was where the reader predicted it. The order's constructor is `hidden`, so only the rules in the same module can build a discounted order; a separate imported module would need it public. The price, one longer file with two topics that change apart, is named, and the hidden constructor is the evidence that it buys something.
- **10.** For the edits checked (a new discount, a new way to print the total) the reader predicted both owners, and compared three layouts for them. Keep the file: one place for each edit. Split it into files of one build module: the constructor stays hidden, each edit still touches one place, and the reader has two files to open instead of one. Extract the discounts as an imported module: the constructor becomes public. No move brought an edit closer to its owner without a loss of clarity, visibility or cohesion. Show this comparison in the report.

Whether files can share one build module comes from the actual build, for example
`[build] entry` of `blade.toml`. If that decides the score and you cannot
establish it, record insufficient evidence. How many participants the program
has is the subject of D-10, not of D-08.

### D-09 · Expressiveness and readability

References: OI-001, OI-004, OI-014, OI-028, PL-04.

**Criterion.** Read the places of the call before the implementation. Formulate
the expected action, result and effect. Compare the expectation with the body
and with the neighbouring uses.

**Evidence.** Do not evaluate indentation or personal preferences. State a
specific wrong reading, or an extra jump through the code that is needed.

| Score | Observable grounds |
|---:|---|
| 0 | The public actions do not let you reconstruct the intention even on the main path. |
| 1 | Individual names are clear; the meaning of the calls opens only through internal details. |
| 2 | The main operations can be told apart only by the order of unnamed values and by hidden conventions. |
| 3 | Individual calls are clear; the key sequence requires constant reading of implementations. |
| 4 | The scenario can be guessed, but an important action or effect reads as the opposite of its actual meaning. |
| 5 | In comparable parts the same words denote different promises. |
| 6 | The main path reads as a whole; in secondary branches ambiguity recurs. |
| 7 | One significant call locally admits two plausible interpretations. |
| 8 | The intentions are clear; a particular argument or answer needs an extra jump to its declaration. |
| 9 | The scenarios read from the calls. One compact notation requires knowledge of an explicitly established convention. |
| 10 | The implementation confirms the expectations raised by the calls. A shorter or a more detailed notation that was checked clarifies no further distinctions. |

### D-10 · Architectural economy

References: OI-007, OI-060, OI-065, AD-05, PL-02, PL-03.

**Criterion.** Carry out two checks in thought. Remove the most disputed link
and name what the client loses. Then split the participant that most probably
has independent reasons to change. Who takes on the new duties? If there is no
candidate, explain it by the composition of the participants. Compare the
benefit and the price of both alternatives on one promise.

**Evidence.** The length of the code and the number of intermediaries prove
nothing by themselves. Take into account the price of both fragmentation and
merging. D-08 needs an effect of location, D-10 an effect of the set of
participants itself.

| Score | Observable grounds |
|---:|---|
| 0 | The architecture as a whole imposes an extra protocol, or merges all independent decisions in one place. |
| 1 | There are individual justified objects, but almost every path requires the same superfluous actions from the client. |
| 2 | Several boundaries are useful; the main chain systematically adds intermediaries or duplicates the coordination that is missing. |
| 3 | Individual parts can be kept, but simplifying the main path requires redistributing most of the duties. |
| 4 | One central superfluous layer or overloaded participant forces many clients to repeat work. |
| 5 | Comparable parts show both justified decisions and noticeable fragmentation or merging. |
| 6 | The main model is proportionate; on secondary paths superfluous links or missing owners recur. |
| 7 | There is one unambiguously useful local removal or split, which lifts a duty that belongs to someone else. |
| 8 | A small technical redundancy can be removed without moving substantial duties. The specific gain is named. |
| 9 | The disputed link provides a specific guarantee. Its price is justified, although it is not yet excluded that some alternative of substance is equivalent. |
| 10 | Both checks are passed. The most convincing removal loses a guarantee or shifts knowledge to the client, and a split localises no independent rule. |

## 5. Scoring and comparison

### Two independent results

| Profile | Sum | Available maximum | What to publish |
|---|---|---|---|
| OI | The sum of the numeric marks of the idioms | 2 × the number of numeric OI rows | The sum, the maximum, the percentage, the number and the IDs of the N/A rows and of the rows with insufficient evidence |
| D | The sum of the integer scores of the properties | 10 × the number of numeric D rows | For a complete profile, the sum out of 100. For an incomplete one, the sum out of the available maximum and the IDs of the omitted rows |

Every row has the same weight within its own profile. For OI, divide the sum by
the available maximum, multiply by 100 and round once, half up, to one decimal.
If the maximum is zero, write "no score". For D, when there are no grounds of
substance for a score, record insufficient evidence with an explanation. Do not
rescale an incomplete result to 100. Do not combine OI and D into a common
rating.

**Worked example.** An OI profile has 11 twos, 4 ones, 1 zero, 1 N/A and 1
insufficient evidence: 18 rows in total. 16 rows are scored, the sum is 26, the
maximum is 32, the result is 26/32 → 81.3%. In the D profile nine scores give 67
points and one row has insufficient evidence. Publish 67/90 and name the
omission.

### Comparison

1. Compare the same promises, scopes, versions of the methodology and modes of access. If a promise exists in only one variant, put it in a separate observation. Do not reward the exclusion of complex behaviour from the scope.
2. Keep the original profiles of all participants. For a direct comparison, use only the rows that have a numeric score for every participant and the same subject of assessment. Recompute the sums over this intersection separately for OI and for D. Name the excluded IDs and the reasons. With an empty intersection, a numeric comparison is impossible.
3. Explain the differences by specific decisions first, then give the numbers. An increase in one row does not cancel a violation in another. Report any confirmed violation of the main promise separately, even when the total is high.
4. In a repeated review, show the former and the new evidence for every score that changed. Mark a change of scope, of the version of the rules or of the availability of sources separately from a change of the code.

The result describes a specific snapshot and scope. There is no pass mark. For a
comparison with different sets of reviewers, also show the differences between
the scores that one and the same external reviewer gave to both variants. Keep
self-reviews and repeated runs separate. Do not mix results of different
versions of the scale. With a small sample, draw no general conclusions about
the superiority of an author or a method.

## 6. Calibrating reviewers

### Borderline cases

| Observation | How to tell the scores apart |
|---|---|
| A client reads one number | For OI-002, find out whose decision follows the read. The client's own decision is permissible. If it reconstructs the owner's rule, check the scope of the deviation. |
| A narrow role returns a concrete object | For OI-013, check the actions available on the result and the meaning of the transition. Obtaining a new authority may be the purpose of the operation. The name of a type alone is not enough. |
| The owner calls a collaborator itself | For OI-009, check the information actually passed. The absence of a view does not prevent a 2. For OI-065, establish separately to whom the initiative belongs. |
| An intermediary delegates a single call | For OI-060, compare the dependencies before and after removal. Isolation from a technical contract justifies the intermediary. A mere change of name that leaves the client's knowledge the same does not. |
| Two consumers use one representation | For OI-009, change the permitted precision or form of one answer. If the other consumer has to keep the original fact, establish where it gets it from. |
| No `fake` is found in the code | If no behaviour is substituted, OI-064 gets N/A. If the relevant sources are unavailable, record insufficient evidence. If there is a simplified implementation, assess its contract regardless of the syntax. |
| A producer returns the result of a later step | Clarify whether that step is delegated to it and whether it receives a confirmation. An available possibility to issue an unconfirmed outcome affects OI-013. For OI-036 or OI-038, establish in addition a loss of meaning or a wrong place of decision. |
| Two neighbouring OI marks fit the same established facts | Choose the lower one, and record both readings and the deciding fact. If the fact is unknown rather than disputed, record insufficient evidence. |
| The whole program is one file | For D-08, any score is possible. Compare keeping it, splitting it within one build module and extracting an imported module on the same edit; the card has a worked example. |
| One file contains a complex test rig | For D-08, show which edit is hard to find. One extra topic may justify an 8. A 6 requires the problem to recur in independent places. |
| A coordinator performs several calls in a row | For D-07, find out whether the order belongs to the common operation. If every change of one participant forces the coordinator to restore that participant's internal rule, establish who should know this rule. |
| A computation happens only on request | For OI-007, name the substantial choice of strategy. If there is no such choice, record N/A. If the decisive characteristic is unavailable, record insufficient evidence. |

### An example of one conclusion

**F-01 · OI-013 · 1 · D-04 · 7.** A hypothetical consumer receives a role with
one operation. On a repeated request this operation returns a concrete
implementation with a reset command available. The scenario that was checked
requires the same work to continue with the former authority. Other paths
preserve it.

**The argument for the decision.** The transition could have granted the right
to reset. However, the promise of the role preserves the former authority, and
the consumer uses only the original operation after the transition. Returning
the same role preserves the scenario. Narrowing the result affects one contract.
There is no evidence of excess exposure of information, so this conclusion does
not reduce OI-009.

This is a teaching illustration of the border between scores. In a real report,
add exact references to the declaration, the implementation and the place of the
call. The D-04 score assumes that the other significant contracts have already
been checked.

**How to check the choice.** The scope is local, the impact substantial. The
returned type and the available action confirm the excess right. An eight would
fit an extra piece of information without someone else's operation. A six would
require the problem to recur on independent secondary paths. One client that
uses the same contract many times does not prove that.

**A second example · D-10.** An intermediary has a single call. If it is
removed, two clients have to repeat the translation of an external failure into
a domain decision. This is a positive argument for a 9, if the other
participants are justified. If the translation is also duplicated in the
neighbouring link and the second conversion can be removed safely, explain the
remaining redundancy at level 8. For a 10, also check the strongest option of
splitting and that the promise is preserved.

### Resolving disagreements

Reviewers save their primary conclusions independently, before they see anyone
else's report. Match observations by the decision, the owner and the consequence
for the client. Different terms for the same consequence do not make a second
remark.

First resolve the disagreements about whether an idiom applies, then 0 against
2, then D scores from different ranges. For each, state whether the difference
is in the fact that was read, the scope of the check, the interpretation of the
promise or the choice of level. Return to one and the same place in the code. If
the disagreement remains, keep both scores with their grounds. Do not replace a
dispute with an average.

Later adjudication is a separate record: it never overwrites the frozen primary
scores. If some reviews began before this version was adopted, keep their
original scores and mark the later calibration explicitly. Do not present a
recalculation as an independent primary evaluation. Make changes to the scale in
the next version.

### How to test the methodology on independent examples

This subsection is for the organiser of a calibration. In an ordinary review, do
not ask for a reference key, statistics or a second run.

1. **Fix the key before handing out the task.** For every sample, authors who are independent of the reviewer write down the promise, the applicable IDs, the decisive observation, the permissible score or range, the grounds for the neighbouring level and a plausible false remark. Resolve a disagreement about the promise itself before the measurement, or leave the case as exploratory. The answer of most participants does not by itself establish the reference.
2. **Divide the examples by family.** Keep variants of one solution in one group. Use one group to refine the wording, and hold another out to check the fixed edition. Do not include private keys in the reviewer's materials. After tuning on the results of the held-out set, a new independent set is needed.
3. **Provide variety.** Include cases of 0, 1 and 2 for every idiom, permissible exceptions, situations of N/A and incomplete sources for insufficient evidence. Check strong and weak solutions, especially the borders 6/7, 7/8 and 8/9 of D. Add control cases where keeping a shared view, a simple type, a direct delegation or building files together is justified. Write down the expected scope of evaluation for every fragment.
4. **Change one factor at a time.** Fix the input files, the mode of access, the task, the versions of the texts, the model and the reasoning mode. Use clean sessions and a balanced order of presentation. First compare the availability of the definitions, then the influence of the guides, and separately the change of the scale. For repeatability, give the same snapshot to the same reviewer again without the former answer.
5. **Keep the primary data.** For every row store the identifiers of the example, the snapshot, the reviewer and the run, the version of the scale, the ID of the criterion, the status or number, the references to observations and the border of the choice. Record the agreed resolution separately. A statement that a guide was read confirms access. Assess understanding by the decision and its grounds.

### What to measure

The unit for comparing scores is one criterion on one and the same sample. For
pairwise agreement, compare different primary reviews of this sample. For
deviation from the reference, compare one review with the approved key. Do not
mix these results: agreement between reviewers is not accuracy.

| Measure | How to compute |
|---|---|
| Agreement on the applicability of OI | The share of matching statuses "scored", N/A and insufficient evidence over all rows. Show the disagreements between N/A and insufficient evidence separately. |
| Exact match | The share of equal scores among the pairs with two numbers. Show it separately for OI and for D. |
| D difference within one point | The share of numeric pairs of D with an absolute difference of at most 1. |
| Same D band | The share of numeric pairs in one group: 0–2, 3–4, 5–6, 7–8 or 9–10. For example, 8 and 9 differ by one point and fall into different groups. |
| Mean absolute deviation | The mean of the absolute differences. For comparison with a reference, compute it separately over the unambiguous keys. For a range, publish the share of hits and the distance to the nearest permissible bound, which is zero inside the range. |
| Systematic bias | For every reviewer and criterion, the mean of the differences "score minus unambiguous reference". Show the number of examples. Do not correct scores automatically. |
| Precision of remarks | TP / (TP + FP). The share of confirmed remarks among those made within the scope fixed in advance. |
| Recall of detection | TP / (TP + FN). The share of reference violations the reviewer found. Show the substantial and the fundamental ones separately. |
| False positives | FP / (FP + TN) on permissible decisions labelled in advance. State the number of control cases. |
| Repeatability | On repeated runs of one reviewer, compare the statuses, the matches of scores, the absolute differences and the reproduction of confirmed remarks. |

For detection, set the unit in advance: a specific decision, owner and
consequence. One opportunity for detection gives at most one match. TP is a
violation correctly found, FN a missed one, FP one wrongly claimed on a
permissible decision, TN a permissible decision kept with grounds. Match by
meaning and proof. Merge repetitions of one remark. Pass a new finding outside
the key to an independent review and show it separately. The status "not
checked" does not confirm that a decision is right. Show abstentions separately,
and state how many reference violations were missed because of them.

To check the calculations, take 4 TP, 1 FP, 2 FN and 9 TN. Then precision is
4/5, recall 4/6 and the share of false positives 1/10.

For every share, give the numerator and the denominator. With an empty
denominator, write "no data". If there are omissions, publish the coverage too.
If samples have different numbers of reviewers, show the results by sample and
state how the overall result is weighted. Pairs with a common participant are
dependent. A small difference on examples with a narrow range of scores does not
yet prove that the whole scale is applicable.

**Checking the calculation.** Three D scores of one property, 7, 8 and 9, give
three pairs. Exact matches are 0/3, within one point 2/3, in the same band 1/3.
The mean absolute difference is 4/3. With an unambiguous reference of 8, the
mean absolute deviation from it is 2/3, and the mean bias of these three scores
is zero. A zero bias allows errors in both directions.

**Limits of interpretation.** Fix threshold hypotheses, the composition of the
corpus, the sizes of the groups and the schedule of runs in a separate protocol
before the experiment. They are not requirements on the application under
evaluation. With enough varied examples, you can also estimate ordinal agreement
by Krippendorff's alpha, stating explicitly the units, the distance metric and
the omissions.

## 7. Report template

Use the following order. If the task requires its own format of answer, keep the
same information in it. Fill in all rows of OI and D, including the grounds for
omissions.

### 7.1. Scope and conclusion

- The snapshot, the scope, the mode, the version and the revision of the methodology (v0.3, revision 0.3.0), the versions of the catalogue and the guides. For a comparative series, add the anonymised ID of the run.
- The available sources, the exclusions and the limitations.
- The strongest decision, and the most significant limitation if one was established.

### 7.2. Ownership of decisions

| Scenario | Client and promise | Who knows and who decides | Who acts | Who confirms the outcome, and on what grounds | Who answers to the client | Place in the code |
|---|---|---|---|---|---|---|
| … | … | … | … | … | … | … |

### 7.3. Observations

For every substantial conclusion, fill in a short card. Collect related
consequences under one ID.

- **F-… · Verdict.** Give the place in the code and the use.
- **Promise.** Name the client, the expected and the actual owner of the decision.
- **Fact and consequence.** Separate an available authority from its real use.
- **Scope, impact, confidence.** For a disputed place, explain each attribute.
- **Counterargument and alternative.** Show the benefit of the current boundary, the cost of the change and what would refute the remark.
- **Mapping.** Link the observation to OI, AD, PL and D. If several rows are affected, match a separate consequence to each.

### 7.4. Two profiles

| Idiom | Mark or status | Evidence or finding ID | Border of the mark, or grounds for the exclusion |
|---|---|---|---|
| OI-001 · Behavioral Objects | | | |
| OI-002 · Behavioral Autonomy | | | |
| OI-003 · Valid by Construction | | | |
| OI-004 · Semantic Constructors | | | |
| OI-007 · Deferred Computation and Memoization | | | |
| OI-009 · Minimal Representation Contracts | | | |
| OI-013 · Minimal Behavioral Contracts | | | |
| OI-014 · Semantic State Evolution | | | |
| OI-028 · Semantic Alternatives | | | |
| OI-029 · Semantic Absence | | | |
| OI-033 · Semantic Equality | | | |
| OI-036 · Semantic Failure | | | |
| OI-038 · Failure Boundaries | | | |
| OI-055 · Semantic Effect Boundaries | | | |
| OI-060 · No Redundant Intermediaries | | | |
| OI-061 · Behavioral Testing | | | |
| OI-064 · Semantic Fakes | | | |
| OI-065 · Semantic Collaboration | | | |

**OI total** — … / … · … % · scored … of 18 · N/A … · insufficient evidence …

| Property | Score or insufficient evidence | Fact or finding ID | Why this level, and what sets the neighbouring one apart |
|---|---|---|---|
| D-01 · Idiomatic Okkama | | | |
| D-02 · Encapsulation | | | |
| D-03 · Behavioural autonomy | | | |
| D-04 · Minimal contracts | | | |
| D-05 · State modelling | | | |
| D-06 · Error modelling | | | |
| D-07 · Object composition | | | |
| D-08 · File organisation | | | |
| D-09 · Expressiveness and readability | | | |
| D-10 · Architectural economy | | | |

**D total** — … / … · scored … of 10 · insufficient evidence …

### 7.5. Priorities

State what should be kept. Name up to three changes with the greatest benefit
for the existing clients. For each, describe the decision that moves, the
expected benefit, the price and the promise that is preserved. If there are no
proven grounds for a change, record that.

Separate proposals about the methodology from the evaluation of the code. In a
comparison, state the comparable rows, the differences and the limits of the
conclusions.

## 8. Checklist before delivery

- [ ] Do the snapshot, the scope, the promises and the available guides match the task? Which limitations affected the conclusions?
- [ ] For every substantial scenario, are the owners of the fact, the decision, the action, the confirmation and the obligation to the client established?
- [ ] Are strong decisions, counterarguments and the price of the alternative shown? Is an observation of the code separated from an assumption and a thought experiment?
- [ ] Are scope, impact and confidence told apart? Is there a separate consequence for every additional row that the same cause changes?
- [ ] Have all 18 OI received grounds for 0, 1, 2, N/A or insufficient evidence? Is there positive evidence for every two, and are both sides of partial adherence shown for every one?
- [ ] Do all 10 properties D have an integer from 0 to 10 or a justified insufficient evidence? Is the border with the neighbouring score shown?
- [ ] Who can request or confirm each action, through which path and under which promise? Who orders the actions? For the actual build, distinguish lookup costs, coordinated edits and forced exports. What would removal cost?
- [ ] Do the sums and the available maximums add up? Are omissions excluded from the numeric calculations and stated explicitly?
- [ ] In a comparison, are the original profiles kept, is the common intersection used and is later calibration kept separate?
- [ ] Are substantial violations of the main promise reported separately from the sum? Is it stated what should be kept, and why?
