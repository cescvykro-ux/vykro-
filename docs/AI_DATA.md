# Vykro AI and Data Architecture

## Runtime layers

1. Vykro language and type system.
2. Scientific core: dense arrays, matrix operations, statistics and linear algebra.
3. Data core: DataFrames, CSV, missing values and aggregations.
4. Machine learning: native CPU algorithms, model evaluation and serialization.
5. Neural/accelerated core: future optional tensor and GPU backends.
6. AI orchestration: future provider-neutral model and agent interfaces.

## Implemented numerical and data vertical slice

- Dense two-dimensional arrays.
- Matrix multiplication and transpose.
- Mean and population variance.
- CSV loading with quoted fields and missing-value markers.
- Equal-length DataFrame column validation.
- Missing-row removal.
- Ordinary least-squares linear regression using a pivoted normal-equations solver.
- QR-based least-squares fitting for numeric linear regression.
- Rank-deficiency detection and numeric DataFrame transforms.
- Small CPU dense-network training with deterministic finite differences.
- MSE and R-squared evaluation.
- JSON linear-regression model serialization and restoration.

## Explicit limitations

- GPU acceleration is not implemented.
- Neural networks and transformers are not implemented.
- Pandas/NumPy parity is not implemented.
- Logistic regression, trees, clustering and other ML algorithms are not implemented.
- DataFrame CSV support is numeric-only for now.
- The linear solver is suitable for a small CPU vertical slice but is not a production
  large-scale linear-algebra engine.
- Neural training is a small CPU numerical baseline, not a deep-learning framework.
- No benchmark results should be inferred from unit tests.

## Hardware acceleration

CPU execution is the only supported numerical backend. Future backends should expose capability
detection and fall back deliberately. CUDA, Metal, Vulkan and WebGPU must not be advertised until
they execute real workloads.

## Python interoperability

Python support is an optional isolated process interface. It requires an explicit process
capability, uses `-I` isolated mode, and does not import Python into the core compiler. NumPy,
PyTorch and ONNX exchange remain future features.
