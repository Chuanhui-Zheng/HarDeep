# Evaluation status — HarDeep

**No synthetic benchmark numbers are published.** The earlier deterministic
simulation (fake effective-unit scores, abstract comparison policies and
generated report files) was removed. It was not a run of DeepSeek Harness and
was not a live provider measurement, so it must not be presented as evidence.

## What is compared

HarDeep compares itself only with **DeepSeek Harness**. Six dated kernel reviews
in `docs/kernel-reviews/` record what DeepSeek Harness does well and the defects
those reviews exposed in HarDeep.

## What is verified today

- Offline Rust unit/integration tests for real local code paths (`cargo test --locked`).
- Repository/site checks are part of the Rust test suite.
- Optional live provider check with your own key: `hardeep doctor --online`.
- Optional env-gated live test: `HARDEEP_LIVE_TEST=1`.

No real DeepSeek API call or DeepSeek Harness execution was performed in the
build environment. Real DeepSeek Harness evaluation runs will be added when the
harness is provided for testing; only those future runs will produce comparison
numbers.
