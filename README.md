# nmea-lift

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

## Level 3 — hand facts to a query engine

`facts_as_lines` writes each fact as a clause that `closed-kb` can parse:

```text
sentence('nmea1', 'gga', 'GP').
fix_quality('nmea1', 1).
lat_e4min('nmea1', 28870380).
lon_e4min('nmea1', 6910000).
lifted_from('nmea1', '$GPGGA,...*47').
```

Atoms are single-quoted. A quote inside an atom is doubled. Integers stay integers. The query engine is a separate crate. This crate only produces the text.

## What each sentence becomes

| Sentence | Facts | Units |
|---|---|---|
| `GGA` with quality 0 | `sentence`, `fix_quality`, `lifted_from`, `no_fix` | quality digit |
| `GGA` with quality above 0 | those facts, plus `lat_e4min` and `lon_e4min` | signed ten-thousandths of a minute |
| `DPT` | `sentence`, `depth_mm`, `lifted_from` | millimeters |
| `DBT` | `sentence`, `depth_mm`, `lifted_from` | millimeters, from the meter field |

Latitude `4807.038` means 48 degrees and 7.038 minutes. The stored value is `48 * 60 * 10000 + 70380 = 28870380`. Latitude hemisphere must be `N` or `S`. Longitude hemisphere must be `E` or `W`. South and west are negative. Depth `1.50` meters is `1500` millimeters. Depth `2.4` meters is `2400` millimeters.

Any two-letter talker is accepted. The sentence id is the last three characters of the five-character address, so `GPGGA` and `SDDPT` both work.

## Rejections

| `Reject` | Meaning |
|---|---|
| `MissingDollar` | the line does not start with `$` |
| `MissingChecksum` | there is no `*hh` field |
| `BadChecksum { expected, found }` | the XOR does not match |
| `UnknownSentence` | the id is not `GGA`, `DPT`, or `DBT` |
| `Malformed` | a required field is missing, non-numeric, or out of range |

A malformed sentence with a good checksum is still rejected. Minutes of 60 or more are out of range. A latitude hemisphere other than `N` or `S`, or a longitude hemisphere other than `E` or `W`, is malformed. Depth may have at most three decimal places, because the stored unit is millimeters.

## Level 4 — what a successful lift does not prove

A good checksum shows that the bytes between `$` and `*` match the two hex digits. It does not show that the sensor is correct, that the talker is the device you meant, or that a later query interpreted the units correctly. `lifted_from` preserves the sentence so a later check can compare the facts with the source line.

The battle tests flip each checksum bit, reject unknown sentences, keep ids stable across a rejected line, and check south, west, no-fix, `DBT`, and lowercase checksum digits.

## For agents

1. Call `lift_sentence` or `lift_log`. Do not invent facts for a `Rejected` result.
2. Keep `source_id` and `sentence` with every fact you forward.
3. Treat units as integers. Do not convert `lat_e4min` through floating point if a later check needs the same integer.
4. Pass `facts_as_lines` to a query engine only after you have dropped rejected lines.
5. Read [docs/guide.md](docs/guide.md) for the field layout and [docs/agents.md](docs/agents.md) for the call contract.

## License

MIT OR Apache-2.0.
