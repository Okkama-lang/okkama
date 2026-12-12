# Highlighting preview (temporary)

The same Okkama code with three borrowed highlighters. GitHub has no Okkama grammar, so one of these goes into the README fences.

## A. Scala

```scala
// What an audit may do with an account: read the balance, and nothing else.
role Audited { balance() is int; }

object Account does Audited {
    has owner is string;
    has cents is int = 0;

    // Valid by construction: an account without an owner never exists.
    Account(:owner) { confirm owner != "" else throw Refused.no_owner; }

    // Successors say what happened to the account. The old value stays as it was.
    deposited(amount is int) is ^Account { ^cents = cents + amount; }
    withdrawn(amount is int) is ^Account {
        confirm amount <= cents else throw Refused.overdrawn(cents, amount);
        ^cents = cents - amount;
    }

    balance() is int { cents; }

    // What a statement may show: a named view, not the account's fields.
    cap Statement { holder is string { owner; } }
}
```

```scala
let opened = Account(owner: "Ada");
let account = opened.deposited(500).withdrawn(200);   // account: 300, opened: still 0
match account.balance() > 0 {
    case true { "funded"; }
    case false { "empty"; }
}
let picture = await Png(bytes: File(source).binary().bytes()).picture();
```

## B. TypeScript

```typescript
// What an audit may do with an account: read the balance, and nothing else.
role Audited { balance() is int; }

object Account does Audited {
    has owner is string;
    has cents is int = 0;

    // Valid by construction: an account without an owner never exists.
    Account(:owner) { confirm owner != "" else throw Refused.no_owner; }

    // Successors say what happened to the account. The old value stays as it was.
    deposited(amount is int) is ^Account { ^cents = cents + amount; }
    withdrawn(amount is int) is ^Account {
        confirm amount <= cents else throw Refused.overdrawn(cents, amount);
        ^cents = cents - amount;
    }

    balance() is int { cents; }

    // What a statement may show: a named view, not the account's fields.
    cap Statement { holder is string { owner; } }
}
```

```typescript
let opened = Account(owner: "Ada");
let account = opened.deposited(500).withdrawn(200);   // account: 300, opened: still 0
match account.balance() > 0 {
    case true { "funded"; }
    case false { "empty"; }
}
let picture = await Png(bytes: File(source).binary().bytes()).picture();
```

## C. Kotlin

```kotlin
// What an audit may do with an account: read the balance, and nothing else.
role Audited { balance() is int; }

object Account does Audited {
    has owner is string;
    has cents is int = 0;

    // Valid by construction: an account without an owner never exists.
    Account(:owner) { confirm owner != "" else throw Refused.no_owner; }

    // Successors say what happened to the account. The old value stays as it was.
    deposited(amount is int) is ^Account { ^cents = cents + amount; }
    withdrawn(amount is int) is ^Account {
        confirm amount <= cents else throw Refused.overdrawn(cents, amount);
        ^cents = cents - amount;
    }

    balance() is int { cents; }

    // What a statement may show: a named view, not the account's fields.
    cap Statement { holder is string { owner; } }
}
```

```kotlin
let opened = Account(owner: "Ada");
let account = opened.deposited(500).withdrawn(200);   // account: 300, opened: still 0
match account.balance() > 0 {
    case true { "funded"; }
    case false { "empty"; }
}
let picture = await Png(bytes: File(source).binary().bytes()).picture();
```

## D. Plain (now)

```okkama
// What an audit may do with an account: read the balance, and nothing else.
role Audited { balance() is int; }

object Account does Audited {
    has owner is string;
    has cents is int = 0;

    // Valid by construction: an account without an owner never exists.
    Account(:owner) { confirm owner != "" else throw Refused.no_owner; }

    // Successors say what happened to the account. The old value stays as it was.
    deposited(amount is int) is ^Account { ^cents = cents + amount; }
    withdrawn(amount is int) is ^Account {
        confirm amount <= cents else throw Refused.overdrawn(cents, amount);
        ^cents = cents - amount;
    }

    balance() is int { cents; }

    // What a statement may show: a named view, not the account's fields.
    cap Statement { holder is string { owner; } }
}
```

```okkama
let opened = Account(owner: "Ada");
let account = opened.deposited(500).withdrawn(200);   // account: 300, opened: still 0
match account.balance() > 0 {
    case true { "funded"; }
    case false { "empty"; }
}
let picture = await Png(bytes: File(source).binary().bytes()).picture();
```
