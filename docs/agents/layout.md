# Okkama project layout (v0.3)

You are working with a project in Okkama. The task itself is given separately.
Apply this guide to the organisation of the source code. Decide by yourself which
files, directories and modules there are, from the behaviour of the application,
its dependencies and the conditions of the build.

**From the project tree a developer should understand what the program does and
where to look for a particular rule. From the imports they should see which
contracts that rule depends on.**

This guide is about physical organisation. `okkama agents design` is about
collaborations and guarantees, `okkama agents style` about single constructs.
Module resolution and visibility are in `okkama agents language`, section 2;
the commands of a project are in `okkama agents workflow`. Everything here is
judgement unless the text says that a tool enforces it.

## How to apply the checklists

Before you edit, find out which guarantees and boundaries the task touches. Go
through the matching checklists as you work. Before you deliver, go through them
again against the actual diff. If the task is a review only, check the current
implementation and change nothing.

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

Read the repository's instructions, the Blade manifests and the scripts that
build, test and deliver. Find the entry points, sources, generators, resources
and public import paths. Establish which files a developer maintains and which
tools create.

Choose several real changes from the current task, the tests or the history of
the project. Answer three questions for each.

1. With which word of the domain would a developer name this change?
2. Who owns the rule, and which declarations are needed to understand it whole?
3. Which parts of the application must stay untouched?

Compare the answers with the tree and the import graph. Keep boundaries that
work well. Move code where its current place makes searching hard, tears apart
connected behaviour or ties independent decisions together.

### Checklist PL-01 · Navigation

- [ ] Can I predict from the tree alone where two different edits go? Compare the prediction with the declarations and the call sites. If it is wrong, which name or neighbourhood was misleading?
- [ ] Which part of the project already localizes a change well? Keep it unless the task gives a reason to intervene.

## 2. Tell apart file, directory and module

| Unit | What it brings together | When to separate one |
|---|---|---|
| File | A coherent concept that is convenient to read and change as a whole | A part of the code got its own subject and a clear name |
| Directory | A family of files in which a developer looks for related rules | A common name narrows the search and explains why the files are neighbours |
| Module | A public contract and hidden implementation details | You can name the consumer, what it may do and what must stay inside |

A directory helps navigation. Visibility of declarations is set by the module.
Before moving code, establish how the build includes a new file.

| How the file is included | What happens to visibility |
|---|---|
| The entry files are built together as one module, for example through the list `build.entry` in Blade, or `okkama run main.ok part.ok` | Top-level declarations marked `hidden` are visible to the other files of this module. Each file states its own imports |
| A consumer includes another module by `import` | The consumer can reach only declarations visible from outside. `hidden` details stay behind the boundary of the module |

Neighbouring files and the same text of `module` do not by themselves put them
into one build: an imported module is one file. Check the abilities of the entry
module apart from those of imported modules. If the chosen way of building
requires a separate module for a new file, weigh the gain of the split against
the price of new public names, imports and access paths. Leaving connected
declarations in one file is acceptable.

### Checklist PL-02 · The price of a boundary

- [ ] How exactly will the new file get into the build? Will the visibility boundary change? What can be hidden, and which names that were internal will have to be opened?
- [ ] Does every new public name have a consumer with a need of its own? If the name is needed only to connect the parts of one decision that were moved apart, compare a joint build with keeping one file.

## 3. Group by meaning and reasons to change

Start from the concepts and operations of the application's domain. Keep
together the declarations that change by one rule. Separate the parts that may
evolve independently and require different knowledge of the developer.

- Keep next to each other an object, its local alternatives, errors and hidden details, when they explain one behaviour. The number of lines and types is a reason to reread a file, not a way to draw a boundary.
- Put a role next to the area that states the requirements for the behaviour. A concrete implementation depends on that contract. With several consumers, find out whether they really require the same guarantees.
- Keep caps with the owner of the representation. Put the conversion to a particular external format where the rules of that format are known.
- If the collaboration of objects has rules of its own, give them a place next to the operation they define. Do not spread one scenario over files only to pass through a set of layers.
- Extract common code when consumers share one rule and must change together. A few matching lines do not yet establish such a link.

**Test of a boundary.** Try to finish the sentence "This file has to be opened
when ... changes". Several independent endings point to a possible split. If
neighbouring files always have to be read together to understand one simple
decision, check what their separation gives.

### Checklist PL-03 · Split, merge or keep

- [ ] **Split.** Find two rules in the most mixed file. Give a real edit of one that leaves the other as it was. Which unnecessary dependency or confusion does the split remove?
- [ ] **Merge.** Follow one rule through several small files. If they were put together, which guarantee, independent point of change or possibility of reuse would disappear?
- [ ] **Keep.** Compare the options on the same edit. If moving only changes the number of files, keep the current boundary. Do not introduce a new duty to justify a separate file.

## 4. Give the project clear navigation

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

Leave in the root what is needed to understand and operate the project as a
whole. For resources and generators, keep a clear link between the source
material, the way it is processed and the consumer. Keep build results and
changing environment data apart from hand-written sources.

### Checklist PL-04 · A meaningful path

- [ ] If one level of nesting were removed, would a real ambiguity appear? Check this on the neighbouring paths.
- [ ] Is it clear why the declarations in the root belong to the whole application, or are for now convenient as independent files? Do not group the leftovers by the principle "everything else".

## 5. Make the direction of dependencies visible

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

### Checklist PL-05 · Actual dependencies

- [ ] For a disputed import, find a concrete use. Is it needed by a working operation, by the wiring of objects, by a `fake` or only by the preparation of a test? Check the path through an intermediate module too.
- [ ] If one external mechanism serves different domain areas, can the rules of one be changed without edits in the others? If the mechanism were replaced completely, which paths would the replacement really touch?

## 6. Respect the boundaries of Okkama

- Check the versions of Okkama and Blade in the project. Make the `module` declarations, versions, import paths and build settings agree. For files of one module that are built together, keep one and the same module declaration and version. Each file states its own imports.
- When splitting the entry module, check the full list of its files. When separating an imported module, check that its declarations are reachable by the actual import path. If the behaviour of a tool is unclear, build a minimal example the same way and check access to one hidden declaration.
- Keep implementation details `hidden` if nothing outside the module needs them. If a move forces an inner type to be opened, reconsider the boundary first. On an import cycle, find out who owns the connecting concept. The compiler rejects cycles.
- Note that moving a public declaration to another module can change its identity for consumers. Keep public paths and compatibility unless the task includes a migration.
- Inside a file, after the module declaration and the imports, show the main concept or contract. Put related declarations nearby. In an object, let the reader see in turn the dependencies, the creation, the public behaviour, the representations and the implementation details. Take the project's style and the formatter's requirements into account.

### Checklist PL-06 · Visibility and build

- [ ] Compare the changed paths with the `module` declarations, the imports and the manifests. Can a consumer still get the same type by the promised public path?
- [ ] Which declarations became more visible? Find a concrete consumer of each new public contract. If one is needed only to get around a cycle, reconsider the direction of the dependency.

## 7. Keep tests runnable and meaningful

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

**Test imports are acceptable** in the owner's file when its checks need them,
they do not enter the public contract and they demand no extra environment from
the user in operation. Establish separately what is needed to compile, what is
part of the delivery and what runs at start. An import used only in a test can
still be a dependency of the build.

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

Establish which modules the test tool really visits. In Okkama, `okkama run -t
FILE.ok` runs only the tests of the files named on the command line, and `blade
test` runs those of the package's entry: neither runs the tests of an imported
module. Run every file that holds tests, check nested directories and all entry
points, and put that into the project's normal command and CI so that a
developer does not have to remember extra steps (`okkama agents workflow`).

### Checklist PL-07 · The boundary of test code

- [ ] Where do the dependencies of working behaviour end and those of the checks begin? What is needed for a clean build, delivery and start?
- [ ] Can the conditions of one scenario be changed without editing a shared implementation or another test? Did a name have to be opened to reach a fixture?
- [ ] Match the runs before and after by module and test name, taking moves into account. Explain what disappeared, what is duplicated and what is new. Confirm that the normal command really runs the tests from the new paths.
- [ ] Which wrong result did the former test distinguish? Show in the new check both the data that make the difference visible and the assertion that detects it.

## 8. Carry the move through to a working result

When the task requires reorganization, do it physically in the repository.
Comments with future file names and a drawn tree leave the move unfinished.
When changing the structure, preserve behaviour. Keep mechanical moves apart
from changes of domain rules so that each can be checked on its own.

1. Update imports, manifests, generators, references from source resources, build, packaging and start scripts and the documentation for the affected paths. Fix the source of generation and reproduce the result with the normal command.
2. Check the build in a clean environment without old artifacts or accidental local search paths. Use a temporary copy if cleaning could touch the user's data.
3. Check the tests, the applicable entry points and that resources are reachable in the built application. Make sure the new files get into the delivery and the old paths are no longer needed, or are kept deliberately for compatibility.
4. Return to the changes of the first section. Can the place of an edit now be predicted from the name of a concept? Did independent areas stay independent? Remove nesting that improved neither navigation nor isolation.

### Checklist PL-08 · Checking the delivery

- [ ] Is the version under check built from the set of files another developer or CI will get? Compare additions, moves, ignored files and generation results.
- [ ] Can the built program find the resources it needs outside the source tree, if the way of delivery promises that? Check a start in the matching environment.
- [ ] Which concrete search, change or check became simpler? If no gain can be shown, reconsider unnecessary moves before delivering.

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
manifestation of the limitation and name the remaining work.
