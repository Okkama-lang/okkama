# Behavioral representations

`representation` is a consumer-independent way to describe application data.
It uses ordinary Okkama roles, caps, collections and closures. There is no new
language rule, builder, universal value type, reflection or required JSON tree.

```okkama
import "representation" take Field, Record, Rows;
import "representation/json" take RepresentationJson;

let page = Record(
    Field("orders", Rows([101, 102], (number is int) is @Field {
        [Field("number", number)];
    })),
    Field("profile", Record(Field("name", "Ada"))),
    Field("campaign_id", "home-7")
);
let json = RepresentationJson(page).string();
```

The runnable `examples/representation/orders.ok` also shows `Customer` and
`Order` exposing `Representation` through a `Presentation` cap. Domain classes
do not have to implement the protocol: `Field`, `Record` and `Rows<T>` compose
existing service results inline. A cap can expose an explicit presentation
without exposing the rest of an object's capabilities.

## Contract and names

| Capability | Interaction |
|---|---|
| `Representation` | `describe(output is Receiver)` delivers exactly one value |
| `Receiver` | `null_value`, `boolean`, `integer`, `floating`, `decimal`, `text`, `bytes`, `record`, `sequence` |
| `Fields` | `fields(output is FieldReceiver)` enumerates immediate named children |
| `FieldReceiver` | `field(name, value is Representation)` |
| `Items` | `items(output is ItemReceiver)` enumerates immediate ordered children |
| `ItemReceiver` | `item(value is Representation)` |

Calls are synchronous, sequential and non-reentrant. A successful `describe`
completes exactly one receiver callback. A record emits unique names in its
chosen order (`Record` and `Rows` rows throw
`InvalidRepresentation.duplicate_field` before delivering a repeated name); a
sequence emits elements in its chosen order. Containers may be
empty. A consumer may ignore a container or child without entering it. There
is no required kind getter, member lookup or collection size operation on a
domain object. Null is explicit; an absent field is not null.

`Null`, `Scalar`, `Field`, `Record`, `Sequence` and `Rows<T>` are convenience
objects. `Scalar` and `Field` accept bool, int, float, Decimal, string and @byte.
`Record` accepts variadic fields, an array, or a deferred `() is @Field`.
`Sequence` accepts an array or variadic representations. `Rows<T>` keeps an
array of domain results and a `(T) is @Field` projection; enumerating rows
creates deferred records, and a projection runs only when its row is entered.
No projection is memoized by these adapters.

## Validation and ownership

`representation/checked.CheckedRepresentation(origin, depth, members)` is an
optional boundary decorator used by the JSON writer and the companion
templates library. Defaults are 64 entered levels and 100,000 members per
container. It refuses missing/multiple deliveries, duplicate field names,
reentrant and escaped receiver callbacks, swallowed callback failures, and
entering the same checked value, record or sequence again from inside its own
delivery. A provider that offers itself as its own child makes a new checked
child each time; such recursion ends at the depth bound. A
closed or failed receiver stays so. Errors are `InvalidRepresentation` cases,
declared in `representation`. Ignored descendants are not
validated. Limits count delivered events, not arbitrary work in provider code;
this is not a sandbox or a concurrent synchronization protocol.

Receivers are borrowed only until the call returns and must not be saved by a
provider. Values supplied to callbacks are usable during that callback. A
consumer that retains references needs the resource owners to remain live for
its entire use. Ordinary owning object/collection/closure graphs can be returned
to the render's caller with existing Okkama ownership. Saving a borrowed child
in `Atomic` does **not** extend its deterministic resource lifetime.

In particular, making a fresh resource as an argument of
`output.field("x", FreshResource())` does not permit a consumer to use it after
the callback returns. Put that resource in a graph owned by the caller and
finish rendering before the owner closes. There is no automatic ownership
guarantee for arbitrary future callback-created resources. Pure immutable
scalar/record adapters need no extra application session object.

## JSON and other consumers

`JsonRepresentation(existingJson)` adapts an existing immutable Json value
without a stringify/parse round trip. JSON numbers are delivered as exact
Decimal values. Containers are enumerated only when the consumer enters them.

`RepresentationJson(value).string()` returns complete JSON. Its `write(output
is WritingText)` traverses callbacks directly and may leave an output prefix
if a later callback fails; it never closes the destination. Scalar quoting and
number spelling reuse the existing Json encoder, one scalar at a time. It does
not construct an intermediate document. Raw bytes require an explicit encoding.
Structural limits and the default 4,194,304-character output bound are
configurable; an array of an existing Json is walked one element at a time, and
text that could not fit even unescaped is refused before it is escaped.

In a web handler, `JsonReply(value: page)` from `web/reply` writes the
representation as JSON when the reply is made, so the reply keeps only text.

The separate `Okkama-lang/okkama-templates` package uses this same protocol for
Template Toolkit-style `[% ... %]` templates. It can index only the immediate
child references of records/sequences entered during a render. This library
does not prescribe that strategy or promise a snapshot to every consumer.

## Repeated reads, consistency and security

A description is behavior: repeated calls may repeat computation or observe
changed state. There is no implied memoization, database query cache or snapshot.
Choose immutable service results or an application-controlled snapshot when
consistency matters. A page combining orders, profile and campaign data must
apply the same authorization/tenant key and whatever version or transaction
policy those services require. A representation cannot create a transaction
across independent services.

Only explicitly supplied fields are exposed. This is useful capability
selection, not authorization by itself. Text is not safe HTML, JavaScript,
URLs or SQL; escaping and accepted positions belong to the output consumer.
The template package checks HTML insertion contexts, and has no raw-data markup
callback. JSON text must not be inserted into a script element without a
separate embedding policy.

SQL remains `db`'s responsibility. Keep parameter binding through `DbValue` and
the database's typed query API; do not turn representations into SQL fragments.
Load or batch required data before rendering to avoid repeated queries and
N+1 access from behavioral callbacks. No SQL adapter or transaction rule is
introduced by this module.
