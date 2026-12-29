# Okkama project layout (v0.5)

**This guide is 35 KB, more than many tools show of one command.** Read it in
steps, one command per tool call and no filter: start with
`okkama agents layout 0-6`, each step ends with the command of the next one.
`okkama agents layout --index` lists the steps and every section with its size;
`okkama agents layout 2` prints one section alone.

Apply this guide when you create, change or review projects in Okkama. The task
itself is given separately. Derive which files, directories and modules there
are from the behaviour of the program, its dependencies and the conditions of
the build. Keep the conventions the project already has while they help to do
the task.

**The project tree should help to find the owner of a rule. From the code and
the contracts it should be clear what will change together with that rule and
what will stay independent.**

## Five questions to the structure of a project

1. **Where does the knowledge live?** Find the declaration that defines the rule, the format, the protocol or the condition of a transition.
2. **Where would one look for its owner?** Predict the path from the meaning of the change, then check the guess against the code.
3. **Which parts of the program must change together?** Name the shared agreement and the participants that rely on it.
4. **Which parts must stay independent?** Give an edit that one participant may make without agreeing it with the other.
5. **What does each boundary cost?** Weigh the gain in search, isolation and clarity against the new public names, dependencies and duties of the clients.

## How to use the guides

Start with `okkama agents`. Check the way of building and visibility against
`okkama agents language` (section 2) and `okkama agents workflow` of the
installed version. Work out who owns a behaviour with `okkama agents design`;
the AD references in this text are to its version 0.6. `okkama agents style` is
about single constructs.

This guide is about physical organisation: where knowledge lies, what depends on
what and who can see it. Before a substantial reorganisation, read the overview
of all accepted idioms with `okkama agents idioms`. Open the full definitions as
you choose boundaries, for example `okkama agents idioms OI-013`; `okkama agents
idioms --checklist` prints the checks alone. The references at the head of each
section help to choose the definitions you need.

If the installed `okkama` lacks one of these guides, or has another version of
it, say so in the report as a limitation of the review, and do not reconstruct a
definition from its title. The idioms are also published in the [catalogue of
accepted idioms](https://github.com/Okkama-lang/okkama-idioms/blob/main/idioms/README.md).

Keep the limits of a tool apart from recommendations about the project.
Everything here is judgement unless the text says that a tool enforces it.

## How to apply the checklists

Before you edit, find out which guarantees and boundaries the task touches. Go
through the matching checklists as you work. Before you deliver, go through them
again against the actual diff. If the task is a review only, check the current
implementation and change nothing. In a review, respect the limits on reading
the history and running commands (`okkama agents workflow 0` says which commands
only read), and mark the checks that need an action you may not take as not done.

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

## 1. Start with a map of changes

Definitions: OI-001, OI-002 (`okkama agents idioms OI-NNN`);
AD-01, AD-02 (`okkama agents design AD-NN`).

Read the repository's instructions, the Blade manifests and the scripts that
build, test and deliver. Find the entry points, sources, generators, resources
and public import paths. Establish which files a developer maintains and which
tools create.

Choose real changes from the task, the tests or the history you can read. If the
project is new, take two different intentions of a client from the requirements.
Answer three questions for each change.

1. With which word of the domain would a developer name this change?
2. Who owns the rule, and which declarations are needed to understand it whole?
3. Which parts of the application must stay untouched?

Compare the answers with the tree and the import graph. Keep boundaries that
work well. Move code where its current place makes searching hard, tears apart
connected behaviour or ties independent decisions together.

**Walk the path in both directions.** First look at the tree and predict what a
file contains. Then start from the description of an edit and name the first path
you would open. Check both guesses against the owner of the decision. If the
right file is found at once but several intermediaries have to be read after it,
establish what each of them adds to the understanding of the rule.

Before the move, state the expected benefit on one example. For instance, "when
the precision of the output changes, I will open only the representation, and the
rules of comparison will stay as they were". Come back to the same example in
PL-08.

### Checklist PL-01 · Navigation

- [ ] Which rules do you expect to see behind the chosen path? What turned out to be unexpected when you read the declarations?
- [ ] Where will you start two different edits? Compare the prediction with the owners of the rules and the call sites. What was misleading?
- [ ] Which part of the project already localizes a change well? Keep it unless the task gives a reason to intervene.

## 2. Tell apart object, file, directory and module

Definitions: OI-003, OI-013, OI-060 (`okkama agents idioms OI-NNN`);
AD-03, AD-05, AD-08 (`okkama agents design AD-NN`).

| Unit | What it brings together | When to separate one |
|---|---|---|
| Object | Behaviour, knowledge and guarantees for a client | You can name the promise it answers for |
| File | A coherent concept that is convenient to read and change as a whole | A part of the code got its own subject and a clear name |
| Directory | A family of files in which a developer looks for related rules | A common name narrows the search and explains why the files are neighbours |
| Module | A public contract and hidden implementation details | You can name the consumer, what it may do and what must stay inside |

**Justify each boundary separately.** Several objects may express one concept
together in one file. Placing them in different files may make reading easier and
keep the scope of visibility they share. A separate module is needed where it
makes sense to set a contract between a consumer and an implementation. A
directory should narrow the search.

Check how the actual build includes a new file.

| How the file is included | What happens to visibility |
|---|---|
| The entry files are built together as one module, for example through a list in `[build] entry` of `blade.toml` (or `entry` of an app), or `okkama run main.ok part.ok` | Top-level declarations marked `hidden` are visible to the other files of this module. Each file states its own imports |
| A consumer includes another module by `import` | The consumer can reach only declarations visible from outside. `hidden` details stay behind the boundary of the module |

Neighbouring files and the same text of `module` do not by themselves put them
into one build: an imported module is one file, and its `hidden` names stay
closed even to a file with the same `module` line. Check the abilities of the
entry module apart from those of imported modules. If the chosen way of
building requires a separate module for a new file, weigh the gain of the split
against the price of new public names, imports and access paths. Leaving
connected declarations in one file is acceptable.

**One move, two different prices.** Suppose the hidden implementation of parsing
a format gets in the way of reading the main scenario. In a module that is built
jointly it can go to a neighbouring file and stay `hidden`. When you separate an
imported module instead, find out which contract the calling code needs. If all
the intermediate states of parsing would have to be opened, try to leave them
together and offer only the finished action. If there is no consumer of its own,
it is reasonable to keep the former place.

For the requested edit, record the path a maintainer would open first, the
production sites that must change together and the guarantees a move would
alter. A detour costs a lookup. Two copies of one rule risk disagreement.
Record changes to test expectations separately.

### Checklist PL-02 · The price of a boundary

- [ ] What does the new file give the reader? What more does a separate module give the consumer? Which ambiguity will disappear thanks to the directory?
- [ ] Which entries or imports include this file? Compare keeping it in place, moving it inside the same build module and crossing an import. Which names must become public?
- [ ] Does every new public name have a consumer with a need of its own? If the name is needed only to connect the parts of one decision that were moved apart, compare a joint build with keeping one file.

## 3. Group by meaning and reasons to change

Definitions: OI-001, OI-002, OI-009, OI-060, OI-065 (`okkama agents idioms OI-NNN`);
AD-02, AD-03, AD-05 (`okkama agents design AD-NN`).

Start from the concepts and operations of the application's domain. Keep
together the declarations that change by one rule. Separate the parts that may
evolve independently and require different knowledge of the developer.

- Keep next to each other an object, its local alternatives, errors and hidden details, when they explain one behaviour. The number of lines and types is a reason to reread a file, not a way to draw a boundary.
- Put a role next to the area that states the requirements for the behaviour. A concrete implementation depends on that contract. With several consumers, find out whether they really require the same guarantees.
- Keep views with the owner of the representation. Put the conversion to a particular external format where the rules of that format are known.
- If the collaboration of objects has rules of its own, give them a place next to the operation they define. Do not spread one scenario over files only to pass through a set of layers.
- Extract common code when consumers share one rule and must change together. A few matching lines do not yet establish such a link.

**Test of a boundary.** Try to finish the sentence "This file has to be opened
when ... changes". Several independent endings point to a possible split. If
neighbouring files always have to be read together to understand one simple
decision, check what their separation gives.

### Find the shared rule

Follow the paired operations. Who defines the correspondence between writing and
reading, between forming and parsing a message, between creating a value and
restoring it? Name the source of the agreement. It may be an object, a type, a
schema or an external protocol. Find out whether one side can be changed so that
the other breaks unnoticed.

For example, a writer and a reader may list the fields of one version of a format
independently. If both have to change at the same time, find a place where the set
of fields can be defined once. If the reader supports several old versions and
the writer produces only the current one, keep the rule of compatibility
independent. Shared knowledge does not require all the operations to be in one
file.

### Compare three options on one edit

| Option | What shows the benefit | What may be lost |
|---|---|---|
| Keep | The rule reads as a whole, the internal names are closed | An independent change still requires studying someone else's implementation |
| Split | A dependency is isolated, or an edit gets a place of its own | Details are opened, the build gets more complex, one decision has to be found in parts |
| Merge | A duplicated rule or an artificial public contract disappears | An independent point of change is lost, the area of dependencies grows |

For a disputed boundary, compare how local the edit is, how clear the path is,
whether the rule stays whole, visibility, the direction of dependencies and the
cost of building and maintenance. If an option is not available, name the reason.
When the benefit is equal, keep the current structure. If two objects still
define the rule, being neighbours in one file does not by itself remove the
duplication.

### Checklist PL-03 · Split, merge or keep

- [ ] Who defines the shared rule of paired operations? What has to match, and which differences are allowed?
- [ ] **Split.** Find two rules in the most mixed file. Give a real edit of one that leaves the other as it was. Which unnecessary dependency or confusion does the split remove?
- [ ] **Merge.** Follow one rule through several small files. If they were put together, which guarantee, independent point of change or possibility of reuse would disappear?
- [ ] **Keep.** Compare the options on the same edit. If moving only changes the number of files, keep the current boundary. Do not introduce a new duty to justify a separate file.

## 4. Give the project clear navigation

Definitions: OI-001, OI-060 (`okkama agents idioms OI-NNN`);
AD-08 (`okkama agents design AD-NN`).

For a new Blade application the starting points are `blade.toml` and
`src/main.ok` (`blade new NAME`). Keep a small area flat while the file names
let you find your way quickly. When one concept grows into a family of
independent concepts, its name may become the name of a directory. The other
areas need not grow at the same time.

Read the full path aloud. The directory sets the context and the file name makes
the content precise. Avoid repeating one word at every level, and names behind
which almost any code could hide. Directories called `models`, `services`,
`interfaces`, `helpers`, `common` and `utils` need a particularly clear
explanation of what connects their content. Do not create empty directories or
symmetrical subtrees in expectation of future tasks.

**Check a name by the reasons to change.** If a settings file holds the errors of
the whole application, try to find there a failure that has nothing to do with
settings, from the description of a task alone. Decide whether a more precise
name for the file is enough or some of the declarations have another owner. The
name of a technology is appropriate when that technology is what determines what
changes here. In `sqlite.ok`, for example, it is natural to look for the
conventions of access to SQLite. A domain rule placed there needs an explanation
of its own.

Leave in the root what is needed to understand and operate the project as a
whole. For resources and generators, keep a clear link between the source
material, the way it is processed and the consumer. Keep build results and
changing environment data apart from hand-written sources.

### Checklist PL-04 · A meaningful path

- [ ] If one level of nesting were removed, would a real ambiguity appear? Check this on the neighbouring paths.
- [ ] Which change does the name of the file promise? Is there a rule inside that a developer would reasonably look for elsewhere? Would renaming alone help?
- [ ] Is it clear why the declarations in the root belong to the whole application, or are for now convenient as independent files? Do not group the leftovers by the principle "everything else".

## 5. Make the direction of dependencies visible

Definitions: OI-002, OI-013, OI-055, OI-065 (`okkama agents idioms OI-NNN`);
AD-02, AD-04, AD-06, AD-07 (`okkama agents design AD-NN`).

Domain rules should stay available however the program is started and whatever
technology is used. Input adapters turn an external protocol into calls of the
application. Implementations of external dependencies fulfil contracts defined
by the needs of the application.

To place an implementation, do two checks.

1. **Replacing the technology.** Which files would have to be replaced together? If they share settings, a lifecycle or an integration mechanism, a directory of their own for the technology may make the replacement easier.
2. **Changing a domain rule.** Which of these files must change independently? Inside a technology group, keep distinct domain names and boundaries. Using one library does not by itself make implementations one module.

If a dependency is needed by one area only and changes with it, consider placing
it locally. If several areas use it, extract only what is really common. Do not
move a contract to the supplier of a technology to make imports convenient.

The entry point answers for the environment, the wiring of dependencies, the
start and the shutdown. With complex wiring, extract a named composition. With
several executables, keep a separate start for each and share the domain rules
without copying them.

### Check the agreements beyond imports

Follow one significant action from the input to the result. Even without a direct
import, two participants may depend on one agreement.

| What connects the participants | How the dependency shows |
|---|---|
| The meaning of a state | One reports that a request is accepted, the other considers it completed |
| A protocol | The actions must be performed in an order that both sides know |
| A representation | The reader and the writer choose units, precision, keys or a version independently |
| A resource | Two participants must choose one and the same path, key or lock name |
| A lifetime | One object must stay available until another has finished its work |

Change the agreement at one participant in a thought experiment. How will the
other learn of the change? For example, two operations may reach one resource by a
name in a string. If they have to stay in agreement, find out who should choose
the resource. A shared constant removes the repeated string but still leaves the
choice of the mechanism to every client. Check whether an existing operation of
the owner is enough.

If the agreement is set by an external standard, show where the code translates it
into the concepts of the application. For independent implementations, a shared
check of the contract may ensure compatibility. If the distribution of
responsibility has to change, treat that decision separately and check it against
the limits of the task.

### Checklist PL-05 · Actual dependencies

- [ ] For a disputed import, find a concrete use. Is it needed by a working operation, by the wiring of objects, by a `fake` or only by the preparation of a test? Check the path through an intermediate module too.
- [ ] If one external mechanism serves different domain areas, can the rules of one be changed without edits in the others? If the mechanism were replaced completely, which paths would the replacement really touch?
- [ ] Which files must change a key, a format, an order of actions or how long something is owned, in agreement, although neither imports the other? Who defines this agreement and who checks it?
- [ ] What does a domain client learn about the mechanism of access? Can it still choose how long it owns the resource after the mechanism is replaced?

## 6. Respect the boundaries of Okkama

Definitions: OI-003, OI-004, OI-009, OI-013 (`okkama agents idioms OI-NNN`);
AD-02, AD-03, AD-08 (`okkama agents design AD-NN`).

- Check the versions of Okkama and Blade in the project. Make the `module` declarations, versions, import paths and build settings agree. For files of one module that are built together, keep one and the same module declaration and version; the build refuses files that disagree. In a Blade project the version is set once in `blade.toml` and the `module` lines have none. Each file states its own imports.
- When splitting the entry module, check the full list of its files. When separating an imported module, check that its declarations are reachable by the actual import path. If the behaviour of a tool is unclear and the task allows an experiment, build a minimal example the same way and check access to one hidden declaration.
- Keep implementation details `hidden` if nothing outside the module needs them. If a move forces an inner type to be opened, reconsider the boundary first. On an import cycle, find out who owns the connecting concept. The compiler rejects cycles.
- Note that moving a public declaration to another module can change its identity for consumers. Keep public paths and compatibility unless the task includes a migration.
- Inside a file, after the module declaration and the imports, show the main concept or contract. Put related declarations nearby. In an object, let the reader see in turn the dependencies, the creation, the public behaviour, the representations and the implementation details. Take the project's style and the formatter's requirements into account.

### Estimate the price of being public

Compare what a client can do before and after the move. For each new public name,
state the real consumer, the action it needs and what it will be able to do
beyond that action. Check the types of arguments and results too. Even a familiar
name may now lead to a wider contract.

For example, a hidden object ties a request to the confirmation of that very
request. While only the owner of the protocol puts the pair together, it
guarantees that they match. Constructors in Okkama are always public, so making
the object public opens its construction as well, and a client may become able to
combine a request with someone else's confirmation. Establish what still ensures
the link. If the behaviour of an already assembled pair is enough for the client,
consider passing it through an existing role, leaving creation with the owner (a
hidden object that a public action returns as a public role) or keeping the
former boundary. That a constructor is called from outside does not yet justify a
right to choose its arguments freely.

Trace new construction rights to a specific client. Being able to construct
a value need not let a client install it in an existing resource. Report the
exposure itself if the contract forbids it. To claim a forbidden update, show
the public operation that accepts the value and makes the update effective.

### Checklist PL-06 · Visibility and build

- [ ] Compare the changed paths with the `module` declarations, the imports and the manifests. Can a consumer still get the same type by the promised public path?
- [ ] Which declarations became more visible? Find a concrete consumer of each new public contract. If one is needed only to get around a cycle, reconsider the direction of the dependency.
- [ ] Can a new consumer construct a value, submit it, or commit a change? Which promise covers each path? Which test modules does the selected command reach?
- [ ] Are the links between arguments that closed assembly used to ensure still there? Can the needed action be offered with less authority?

## 7. Keep tests runnable and meaningful

Definitions: OI-061, OI-064 (`okkama agents idioms OI-NNN`);
AD-06, AD-09 (`okkama agents design AD-NN`).

### Where to put a check

Start with the owner of the behaviour. Place a check so that a change of the
rule and the check of its consequences are easy to find together. Decide on
physical closeness with visibility, dependencies and the way of running in mind.

| Situation | Preferred place |
|---|---|
| A check of one concept needs several local examples | In the owner's file. Keep the helper objects hidden |
| Access to hidden details is needed to check an inner invariant | First check whether it can be observed through public behaviour. If necessary, keep the test in the same module with PL-02 in mind |
| One check of a contract runs for several implementations | Where they can be brought together without a reverse dependency of the domain module on the implementations |
| A scenario connects several modules, needs a complex environment or many test dependencies | With the composition under test, or in a separate test module that the normal command runs |
| The check belongs to one concept, and the imitation of an external protocol changes independently | Leave the check with the owner. Compare a separate file of the same module and a separate test module, with the build and visibility in mind |

**Test imports are acceptable** in the owner's file when its checks need them,
they do not enter the public contract and they demand no extra environment from
the user in operation. Establish separately what is needed to compile, what is
part of the delivery and what runs at start. An import used only in a test is
still a dependency of the build: `blade build` fails when the module is missing,
although the compiled program does not contain it.

If test infrastructure makes the owner hard to read or changes the requirements
of the working build, consider a separate module next to the area under test or
in the directory the project uses for tests. A test module imports the contracts
it checks. Working code must not depend on it. Do not open hidden declarations
to move a test, and do not create a separate tree for every local check.

Create the data of a particular scenario next to it. If a role only reads,
prepared values can be passed to a hidden test implementation through its
constructor. If the ordinary operations of the role are enough, prepare the
state with them. The shared behaviour of an implementation and the data of one
check must be able to change independently.

### Separate a check from its infrastructure

Read a check as a promise to a client. The significant conditions, the call and
the observable result should be visible. The details of putting the environment
together may be hidden if it stays clear why this very result is expected.

For example, a rule of a transition in time is checked with a controlled clock
and an imitation of a network exchange. A change in the format of the network
response may touch only the imitation. A change in the rule of the transition
should be clear from the check at the owner. If these edits are independent,
compare three places for the harness: next to the check, in a neighbouring file
of the joint build and in a separate test module. Moving it to another file of
one module may make reading easier and leave the dependencies of the build as
they were: `blade check` and `blade build` still need every import of every file
in `entry`. A file of the module that is named only on the command line of
`okkama run -t` is outside that build, but then `blade test` does not run it
either.

The role determines the behaviour of a `fake`. A fixture sets the conditions, and
the check states what a particular scenario expects. If a shared substitute
rejects a permitted call only because one scenario did not expect it, find a
place for that expectation in the scenario itself. Take the length of the harness
and the number of imports as a reason to look into the reasons to change.

### What to preserve when moving

Before editing, record which tests ran, by module and name. For the affected
scenarios, note the significant initial conditions, the action, the expected
result and the mistake the check must detect. After the move, match the runs and
check the content of the changed assertions. For merged and split tests, show
where each former case is checked now.

Check simplified fixtures with particular care. If the original scenario told
apart two acceptable results and the new data makes only one possible, a wrong
choice may go unnoticed. If the test checked which result came out, asserting
only that there is a result is weaker. For the riskiest replacement, check that
the former breakage is still detected. When you apply both guides, use AD-09.

Establish which modules the installed test tool visits. A file named in
`okkama run -t` and a module imported by it have different test scopes. For
`blade test`, check the installed version, selected applications and actual
test list. Compare that list with the project suites, including imported and
standalone modules. Cover any missing modules in the normal project command
and CI, grouping the files of each build module together. Avoid duplicate runs
when discovery already covers them. See `okkama agents workflow`.

### Checklist PL-07 · The boundary of test code

- [ ] Where do the dependencies of working behaviour end and those of the checks begin? What is needed for a clean build, delivery and start?
- [ ] Can the conditions of one scenario be changed without editing a shared implementation or another test? Did a name have to be opened to reach a fixture?
- [ ] Can the rule under test be understood without reading how the harness is built? Where will the imitation have to change when the external protocol changes?
- [ ] Which dependencies really left the working build after the move, and which only went to another file?
- [ ] Match the runs before and after by module and test name, taking moves into account. Explain what disappeared, what is duplicated and what is new. Confirm that the normal command really runs the tests from the new paths.
- [ ] Which wrong result did the former test distinguish? Show in the new check both the data that make the difference visible and the assertion that detects it.

## 8. Carry the move through to a working result

Definitions: OI-060, OI-061 (`okkama agents idioms OI-NNN`);
AD-05, AD-08, AD-09 (`okkama agents design AD-NN`).

When the task requires reorganization, do it physically in the repository.
Comments with future file names and a drawn tree leave the move unfinished.
When changing the structure, preserve behaviour. Keep mechanical moves apart
from changes of domain rules so that each can be checked on its own.

1. Update imports, manifests, generators, references from source resources, build, packaging and start scripts and the documentation for the affected paths. Fix the source of generation and reproduce the result with the normal command.
2. Check the build in a clean environment without old artifacts or accidental local search paths. Use a temporary copy if cleaning could touch the user's data.
3. Check the tests, the applicable entry points and that resources are reachable in the built application. Make sure the new files get into the delivery and the old paths are no longer needed, or are kept deliberately for compatibility.
4. Return to the changes of the first section. Can the place of an edit now be predicted from the name of a concept? Did independent areas stay independent? Remove nesting that improved neither navigation nor isolation.

### Compare the promise with the result

On the example from PL-01, repeat the search and follow the same path of calls.
Compare with the original by the property the move was made for.

| Expected benefit | What to check in the final code |
|---|---|
| A format is localized | Find the only place that defines the shared rule, and the separate rules of compatibility if they are needed |
| A mechanism is isolated | Show which domain client no longer knows the details of access |
| A contract is narrowed | Name the concrete authority that can no longer be obtained from outside, and the ability the client kept |
| Navigation is better | Show the path from the description of an edit to the owner, and explain which ambiguity disappeared |
| Infrastructure is separated | Show where the promise under test is read and where the harness changes independently |

A gain in navigation may be enough even if the imports stay the same. State
separately which new duties appeared. If the result does not justify the price,
reconsider your own move. In a review without edits, describe the expected effect
as a hypothesis and say how to check it.

### Checklist PL-08 · The benefit of the move and the delivery

- [ ] Is the version under check built from the set of files another developer or CI will get? Compare additions, moves, ignored files and generation results.
- [ ] Can the built program find the resources it needs outside the source tree, if the way of delivery promises that? Check a start in the matching environment.
- [ ] Which concrete search, change or check became simpler? If no gain can be shown, reconsider unnecessary moves before delivering.
- [ ] Did the original prediction from PL-01 come true on the same edit? What became available from outside, and which duties did the clients get in exchange?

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

Show the actual tree of the affected part of the project with short
explanations. On one real change, explain the choice of boundary, the direction
of dependency and the price of new public names, if any appeared. State the
commands run, the results of comparing the runs and that the significant
scenarios are preserved. If a tool limited the move, give the concrete
manifestation of the limitation and name the remaining work. In a review without
changes, describe the current boundary, its consequence for a concrete client and
the strongest argument for keeping the structure. Tell apart a move you recommend
and a result already verified.
