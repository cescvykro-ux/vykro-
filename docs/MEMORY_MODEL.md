# Vykro Memory Model

Status: design proposal. No memory safety analysis or runtime allocation model is implemented.

## Initial rules

- Every value has one owning binding or a shared ownership wrapper.
- Moving ownership into a new binding invalidates the old binding.
- Immutable borrows may coexist for the duration of a valid lexical scope.
- Mutable borrows are exclusive and cannot outlive their owner.
- Lifetimes are inferred where possible and explicit where inference is ambiguous.
- Resources have deterministic destruction at scope exit or via an explicit release primitive.

## Guarantees

The compiler will distinguish compile-time guarantees from runtime checks. Unsafe operations,
foreign boundaries, reference-count cycles, and runtime-enforced invariants must be documented
before exposure. Milestone 1 makes no claim that Vykro memory safety is implemented.
