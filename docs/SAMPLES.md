# Vykro Code Samples

This guide separates syntax that is runnable today from syntax that is currently parsed or
planned. A sample is runnable only when it uses the implemented interpreter, native subset, or
documented WebAssembly subset.

## 1. Variables

```vyk
let name := "Vykro"
let version := 1
let active := true

show name
```

Status: runnable through `vykro run`.

## 2. Mutable variables

```vyk
mut counter := 0
counter = counter + 1
show counter
```

Status: runnable through `vykro run`.

## 3. Constants

```vyk
const language := "Vykro"
show language
```

Status: parsed and checked; the interpreter currently executes constants as immutable bindings.

## 4. Functions

```vyk
do calculate(a: Int, b: Int) -> Int {
    give a + b
}

show calculate(20, 30)
```

Status: runnable through `vykro run` and the native subset.

## 5. Conditions

```vyk
let answer := 50

when answer > 40 {
    show "Large"
} otherwise {
    show "Small"
}
```

Status: runnable through `vykro run`.

## 6. Loops

```vyk
mut counter := 0

repeat 10 times {
    counter = counter + 1
}

show counter
```

Status: runnable through `vykro run`.

## 7. Records

```vyk
record Person {
    name: Text
    age: Int
}
```

Status: parsed and declared. Record construction and field access are not yet implemented.

## 8. Choice types

```vyk
choice Status {
    Ready
    Running
    Failed(Text)
}
```

Status: parsed and declared. Choice construction and pattern matching are not yet implemented.

## 9. Pattern matching

```vyk
match status {
    Ready => show "Ready"
    Running => show "Running"
    Failed(reason) => show reason
}
```

Status: syntax is designed; `match` parsing and evaluation are not implemented.

## 10. Modules

```vyk
use std.math
use std.collections
```

Status: import syntax is parsed. Module loading and standard-library linking are not implemented.

## 11. Error handling

```vyk
attempt {
    let data := load_data()
    show data
} recover error {
    show error
}
```

Status: syntax is planned. `attempt` and `recover` parsing/evaluation are not implemented.

## 12. Async functions

```vyk
async do fetch_data() -> Result<Data, Error> {
    give await network.get("/data")
}
```

Status: async syntax is parsed. Task scheduling and network execution are not implemented.

## 13. Arrays and matrices

```rust
// Rust runtime API; Vykro language syntax is not yet connected.
use vykro::runtime::arrays::Array;

let left = Array::from_shape(vec![2, 3], vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0]).unwrap();
let right = Array::from_shape(vec![3, 2], vec![7.0, 8.0, 9.0, 10.0, 11.0, 12.0]).unwrap();
let result = left.matmul(&right).unwrap();
```

Status: implemented in the Rust runtime with numerical tests.

## 14. DataFrames and CSV

```rust
use vykro::runtime::dataframe::DataFrame;

let frame = DataFrame::from_csv("x,y\n1,10\n2,20\n").unwrap();
let cleaned = frame.drop_missing().unwrap();
```

Status: implemented in the Rust runtime for numeric CSV data.

## 15. Linear regression

```rust
use vykro::runtime::dataframe::DataFrame;
use vykro::runtime::linear_regression::LinearRegression;

let frame = DataFrame::from_csv("x,y\n1,3\n2,5\n3,7\n").unwrap();
let model = LinearRegression::fit(&frame, "y").unwrap();
let prediction = model.predict(&[4.0]).unwrap();
assert!((prediction - 9.0).abs() < 1e-9);
```

Status: implemented in the Rust runtime.

## 16. Capability-gated Python interoperability

```rust
use vykro::runtime::python::PythonProcess;
use vykro::runtime::security::{Capability, CapabilitySet};

let capabilities = CapabilitySet::none().grant(Capability::Process);
let python = PythonProcess::detect().unwrap();
let result = python.run(&capabilities, "print(42)").unwrap();
```

Status: implemented only as an optional Rust runtime API.

## Running runnable `.vyk` samples

```powershell
cargo run -p vykro -- run .\examples\native_app.vyk
cargo run -p vykro -- check .\examples\function.vyk
cargo run -p vykro -- build .\examples\native_app.vyk
cargo run -p vykro -- target web .\examples\native_app.vyk
cargo run -p vykro -- serve 8000
```

## Native executable

The standalone native executable produced from `native_app.vyk` is:

- [vykro-native-app.exe](../target/dist/vykro-native-app.exe)

When run, it prints `50`.
