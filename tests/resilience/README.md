# Resilience tests

Power loss during a show, network drop/reconnect, conflicting edits during sync.

Owner: QA reviewer, Realtime engineer, Sync engineer.

## M1.8 recovery suite (`cs-resilience`)

Process kill during writes (cs-store, cs-repo-format, cs-backup), corrupted files, disk-full
simulation. Results and findings: [RESULTS.md](RESULTS.md); progress log: [NOTES.md](NOTES.md).

```sh
cargo test -p cs-resilience                                      # gate (12 kill iterations)
CS_RESILIENCE_ITERATIONS=200 cargo test -p cs-resilience -- --nocapture   # long run
cargo test -p cs-resilience -- --ignored                         # findings (fail today)
```
