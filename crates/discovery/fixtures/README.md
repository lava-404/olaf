# Fixtures

**These fixtures are hand-authored from each vendor's documented public API schema. They are NOT recordings of live responses.**
They exist so parsing/pagination/error handling has deterministic regression tests.

To replace them with real recordings (recommended, on a networked machine):

    ./scripts/record-fixtures.sh   # writes fixtures/recorded/*.json

and run the live checks:

    cargo test -p jobpilot-discovery --test live -- --ignored --nocapture
