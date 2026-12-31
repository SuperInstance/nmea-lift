# nmea-lift agent contract

## Call

- `lift_sentence(source_id, line) -> Lifted`
- `lift_log(text) -> Vec<(line_number, Lifted)>`
- `facts_as_lines(facts) -> String`
- `xor_checksum(payload) -> u8` where `payload` excludes `$` and `*hh`

## Success

`Lifted::Facts` is a non-empty vector. Every fact has the same `source_id` and the same original `sentence`. Predicates are only `sentence`, `fix_quality`, `lat_e4min`, `lon_e4min`, `depth_mm`, `lifted_from`, and `no_fix`.

## Failure

`Lifted::Rejected` means emit nothing for that line. Record the line number and the `Reject` value. Do not retry by stripping the checksum.

## Invariants

- A rejected line does not consume a `nmeaN` id.
- Integers are the stored values. Do not round-trip them through `f64` before a later equality check.
- `facts_as_lines` quotes every atom.
- Latitude hemisphere is `N` or `S`. Longitude hemisphere is `E` or `W`. Any other letter is `Malformed`.

## Out of scope

Serial I/O, other sentence ids, Quilt storage, query answering, and endpoint generation.
