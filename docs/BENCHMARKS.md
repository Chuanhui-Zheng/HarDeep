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

- Offline Rust unit/integration tests for real local code paths (`cargo test --locked`),
  including local HTTP wire tests for DeepSeek thinking toggles, reasoning replay
  with tools, prefix continuation, capacity retries, strict/server tools and
  pricing/cost accounting (`tests/deepseek.rs`).
- Repository/site checks are part of the Rust test suite.
- Optional live provider check with your own key: `hardeep doctor --online`.
- Optional env-gated live test: `HARDEEP_LIVE_TEST=1`.

No real DeepSeek API call or DeepSeek Harness execution was performed in the
build environment for the published docs. DeepSeek optimizations are verified
against deterministic local wire fixtures that inspect exact request bodies and
URLs; cost fields are computed from those fixture usage numbers and the public
price table, not presented as measured provider latency or savings. Real
DeepSeek Harness evaluation runs will be added when the harness is provided for
testing; only those future runs will produce comparison numbers.
