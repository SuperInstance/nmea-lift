# nmea-lift

[Source](https://github.com/SuperInstance/nmea-lift) · [API docs](https://docs.rs/nmea-lift) · [crates.io](https://crates.io/crates/nmea-lift)

`nmea-lift` turns a closed set of NMEA 0183 sentences into ground facts. A fact is a predicate, integer or atom arguments, a source id, and the original sentence. The crate checks the checksum before it emits anything. A rejected sentence produces no facts.

This is a lifter. It does not open a serial port, answer queries, or store facts in a database.

## Install

```sh
cargo add nmea-lift
```

Library name: `nmea_lift`.

## Level 1 — lift one sentence

```rust
use nmea_lift::{lift_sentence, Lifted};

let line = "$GPGGA,123519,4807.038,N,01131.000,E,1,08,0.9,545.4,M,46.9,M,,*47";
match lift_sentence("nmea1", line) {
    Lifted::Facts(facts) => {
        for fact in facts {
            println!("{} {:?}", fact.pred, fact.args);
        }
    }
    Lifted::Rejected(reason) => println!("rejected: {reason:?}"),
}
```

The checksum is the XOR of every byte between `$` and `*`, written as two hex digits. `*47` is the checksum of that published GGA example. Change one payload byte and the sentence is rejected.

## Level 2 — lift a log

`lift_log` reads lines. Empty lines are skipped. Accepted sentences receive ids `nmea1`, `nmea2`, and so on, in acceptance order. A rejected line keeps its 1-based line number and does not consume an id.

```rust
use nmea_lift::{lift_log, Lifted};

let log = "$SDDPT,1.50,0.0*63\n$SDDPT,1.50,0.0*00\n";
for (line_no, lifted) in lift_log(log) {
    match lifted {
        Lifted::Facts(facts) => println!("line {line_no}: {} facts", facts.len()),
        Lifted::Rejected(reason) => println!("line {line_no}: {reason:?}"),
    }
}
```

## Neighbor crates

This crate stays sentence-in, facts-or-reject. Published neighbors own the
jobs this crate leaves to the caller:

| Job | Published crate |
|---|---|
| Read a path or stream in caller-sized chunks | [`byte-source`](https://crates.io/crates/byte-source) |
| Frame byte chunks into `$` sentences | [`nmea-lines`](https://crates.io/crates/nmea-lines) |
| Lift GGA, DPT, DBT, and RMC | `nmea-lift` (this crate) |
| Add transducer `depth_mm` and `dpt_offset_mm` | [`dpt-surface`](https://crates.io/crates/dpt-surface) |
| Classify lifted status `V` or `no_fix` as VOID | [`nmea-void`](https://crates.io/crates/nmea-void) |
| Query the lifted facts | [`closed-kb`](https://crates.io/crates/closed-kb) |
| Lift HDG | [`nmea-hdg`](https://crates.io/crates/nmea-hdg) |
| Lift ZDA | [`nmea-zda`](https://crates.io/crates/nmea-zda) |
| Lift MTW | [`nmea-mtw`](https://crates.io/crates/nmea-mtw) |
| Lift GSA | [`nmea-gsa`](https://crates.io/crates/nmea-gsa) |
| Lift VHW | [`nmea-vhw`](https://crates.io/crates/nmea-vhw) |
| Lift GST | [`nmea-gst`](https://crates.io/crates/nmea-gst) |
| Lift one GSV fragment | [`nmea-gsv`](https://crates.io/crates/nmea-gsv) |
| Lift VTG, HDT, and GLL | [`nmea-course`](https://crates.io/crates/nmea-course) |
| Lift MWV | [`nmea-mwv`](https://crates.io/crates/nmea-mwv) |

VTG, GLL, HDT, MWV, and AIS stay out of this crate.

## Level 3 — hand facts to a query engine

`facts_as_lines` writes each fact as a clause that `closed-kb` can parse:

```text
sentence('nmea1', 'gga', 'GP').
fix_quality('nmea1', 1).
utc_hms('nmea1', 123519).
lifted_from('nmea1', '$GPGGA,...*47').
lat_e4min('nmea1', 28870380).
lon_e4min('nmea1', 6910000).
```

Atoms are single-quoted. A quote inside an atom is doubled. Integers stay integers. The query engine is a separate crate. This crate only produces the text.

## What each sentence becomes

| Sentence | Facts | Units |
|---|---|---|
| `GGA` with quality 0 | `sentence`, `fix_quality`, `lifted_from`, `no_fix`, and `utc_hms` when the time field is a time | quality digit; UTC as `hhmmss` |
| `GGA` with quality 1 through 8 | `sentence`, `fix_quality`, `lifted_from`, `utc_hms`, `lat_e4min`, and `lon_e4min` | UTC as `hhmmss`; signed ten-thousandths of a minute |
| `DPT` | `sentence`, `depth_mm`, `lifted_from`, and `dpt_offset_mm` when the offset field is present and non-empty | millimeters |
| `DBT` | `sentence`, `depth_mm`, `lifted_from` | millimeters, from the meter field |
| `RMC` with status `A` | `sentence`, `rmc_status`, `lifted_from`, `lat_e4min`, `lon_e4min`, and `sog_milliknots`, `cog_e1deg`, and `rmc_date` when those fields are present | status atom `A`; milliknots; tenths of a degree; `ddmmyy` digits |
| `RMC` with status `V` | `sentence`, `rmc_status`, `lifted_from` | status atom `V` |

Latitude `4807.038` means 48 degrees and 7.038 minutes. The stored value is `48 * 60 * 10000 + 70380 = 28870380`. Latitude hemisphere must be `N` or `S`. Longitude hemisphere must be `E` or `W`. South and west are negative. Latitude stops at 90 degrees. Longitude stops at 180 degrees. Depth `1.50` meters is `1500` millimeters. Depth `2.4` meters is `2400` millimeters. DPT offset `1.5` meters is `1500` millimeters. Offset `-1.2` meters is `-1200` millimeters. `depth_mm` stays the transducer depth. The offset is a separate fact. Speed `022.4` knots is `22400` milliknots. Course `084.4` degrees is `844` tenths of a degree.

A GGA time with a fraction also emits `utc_ms`. `123519.000` stores `utc_hms` `123519` and `utc_ms` `0`.

When DBT feet and `f` are present, the feet convert to millimeters with integer arithmetic and must agree with the meter field. The same check applies to fathoms and `F`. Each field may be out by one step of its last digit, because sounders cut digits off as well as rounding them, plus 2% of the depth, because they disagree about the length of a fathom. The depth stored is always the meter field. `7.8` feet agrees with `2.4` m, and not with `9.9` m. A sentence with only the meter field filled lifts from meters.

Any two-letter talker is accepted. The sentence id is the last three characters of the five-character address, so `GPGGA` and `SDDPT` both work.

## Rejections

| `Reject` | Meaning |
|---|---|
| `MissingDollar` | the line does not start with `$` |
| `MissingChecksum` | there is no `*hh` field |
| `BadChecksum { expected, found }` | the XOR does not match |
| `UnknownSentence` | the id is not `GGA`, `DPT`, `DBT`, or `RMC` |
| `Malformed` | a required field is missing, non-numeric, or out of range |

A malformed sentence with a good checksum is still rejected. Minutes of 60 or more are out of range. Latitude past 90 degrees and longitude past 180 degrees are out of range. `9000.000,N` and `18000.000,E` stay valid. A latitude hemisphere other than `N` or `S`, or a longitude hemisphere other than `E` or `W`, is malformed. Digits past the stored unit round to the nearest unit, half up: a millimeter, a thousandth of a knot, a tenth of a degree, a ten-thousandth of a minute of position. `lifted_from` keeps the digits as sent. GGA quality must be 0 through 8. Quality above 0 requires a UTC time. RMC status must be `A` or `V`. An empty DPT offset emits no offset fact.

## Level 4 — what a successful lift does not prove

A good checksum shows that the bytes between `$` and `*` match the two hex digits. It does not show that the sensor is correct, that the talker is the device you meant, or that a later query interpreted the units correctly. `lifted_from` preserves the sentence so a later check can compare the facts with the source line. A lifted DPT offset does not by itself produce surface depth. The caller adds `depth_mm` and `dpt_offset_mm`. Published `dpt-surface` is that checked add when the offset is present. A missing offset is a refusal. Status `V` is not VOID until published `nmea-void` classifies the lifted status facts.

The battle tests flip each checksum bit, reject unknown sentences, keep ids stable across a rejected line, and check south, west, no-fix, `DBT`, DPT offset, coordinate limits, RMC, GGA UTC, DBT unit agreement, GGA quality, and lowercase checksum digits.

## For agents

1. Call `lift_sentence` or `lift_log`. Do not invent facts for a `Rejected` result.
2. Keep `source_id` and `sentence` with every fact you forward.
3. Treat units as integers. Do not convert `lat_e4min` through floating point if a later check needs the same integer.
4. Pass `facts_as_lines` to a query engine only after you have dropped rejected lines.
5. Facts have no age. For a question about now, pass only the newest reading from each instrument, and drop it once it is too old. [`newest-only`](https://crates.io/crates/newest-only) does that.
6. Every lifter's `lift_log` starts at `nmea1`. To join facts from two lifters, number the sentences yourself and call `lift_sentence`. Otherwise `nmea1` names two different sentences.
7. Read [docs/guide.md](docs/guide.md) for the field layout and [docs/agents.md](docs/agents.md) for the call contract.

## License

MIT OR Apache-2.0.
