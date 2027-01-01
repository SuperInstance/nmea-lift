# nmea-lift agent contract

## Call

- `lift_sentence(source_id, line) -> Lifted`
- `lift_log(text) -> Vec<(line_number, Lifted)>`
- `facts_as_lines(facts) -> String`
- `xor_checksum(payload) -> u8` where `payload` excludes `$` and `*hh`

## Success

`Lifted::Facts` is a non-empty vector. Every fact has the same `source_id` and the same original `sentence`. Predicates are only `sentence`, `fix_quality`, `lat_e4min`, `lon_e4min`, `depth_mm`, `dpt_offset_mm`, `lifted_from`, `no_fix`, `utc_hms`, `utc_ms`, `rmc_status`, `sog_milliknots`, `cog_e1deg`, and `rmc_date`.

## Failure

`Lifted::Rejected` means emit nothing for that line. Record the line number and the `Reject` value. Do not retry by stripping the checksum.

| `Reject` | Meaning |
|---|---|
| `MissingDollar` | the line does not start with `$` |
| `MissingChecksum` | there is no `*hh` field |
| `BadChecksum { expected, found }` | the XOR does not match |
| `UnknownSentence` | the id is not `GGA`, `DPT`, `DBT`, or `RMC` |
| `Malformed` | a required field is missing, non-numeric, or out of range |

Example: `$SDDPT,1.50,0.0*00` returns `BadChecksum` and emits no `depth_mm` fact.

## Invariants

- A rejected line does not consume a `nmeaN` id.
- Integers are the stored values. Do not round-trip them through `f64` before a later equality check.
- `facts_as_lines` quotes every atom.
- Latitude hemisphere is `N` or `S`. Longitude hemisphere is `E` or `W`. Any other letter is `Malformed`.
- Latitude absolute value stops at 90 degrees. Longitude absolute value stops at 180 degrees.
- `depth_mm` is transducer depth. `dpt_offset_mm` is a separate signed millimeter fact. Do not add them inside this crate.
- An empty or missing DPT offset emits no `dpt_offset_mm` fact.
- RMC status `V` emits `rmc_status` and no coordinates.
- GGA quality is 0 through 8. Quality above 0 requires `utc_hms`.

## Out of scope

Serial I/O, framing, VTG, GLL, HDT, AIS, Quilt storage, query answering, surface-depth arithmetic, VOID classification, and endpoint generation.

Those jobs belong to the caller or to a published neighbor:

- `byte-source` reads a path or stream in caller-sized chunks.
- `nmea-lines` frames byte chunks into `$` sentences.
- `dpt-surface` adds transducer `depth_mm` and optional `dpt_offset_mm`.
- `nmea-void` classifies lifted status `V` or `no_fix` as VOID.
- `closed-kb` queries the lifted facts.
- `nmea-hdg` lifts HDG. `nmea-zda` lifts ZDA. `nmea-mtw` lifts MTW. `nmea-gsa` lifts GSA. `nmea-vhw` lifts VHW. `nmea-gst` lifts GST. `nmea-gsv` lifts one GSV fragment.
- `nmea-course` lifts VTG, HDT, and GLL. `nmea-mwv` lifts MWV.

## Does not prove

A good checksum does not prove that the sensor is correct, that the talker is the intended device, or that a later query used the units correctly. A lifted DPT offset does not produce surface depth. Status `V` does not by itself become VOID.
