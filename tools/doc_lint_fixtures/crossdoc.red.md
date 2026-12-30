# Cross-doc — red fixture

Every line below breaks a cross-doc rule; the trailing comment names the expected rule.

`W2c1b` precedes the `W7c` TS=0 gate. <!-- expect: crossdoc-w2c1b -->
W2c1b closes before W7c in Stage 2B. <!-- expect: crossdoc-w2c1b -->
Canonical host path is `apps/_shared/web`. <!-- expect: crossdoc-shared-path -->
Desktop tree `apps/_shared/desktop` is reserved for later. <!-- expect: crossdoc-shared-path -->
Generated code lives in `apps/_shared/web/server`. <!-- expect: crossdoc-shared-path -->
