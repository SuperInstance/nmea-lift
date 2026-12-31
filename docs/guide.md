# nmea-lift guide

## Why the checksum comes first

NMEA 0183 sentences are text. A flipped bit can turn a depth into a different depth and still look like a sentence. The checksum is an XOR, so it catches any single-bit change in the payload. `nmea-lift` refuses the sentence before field parsing when the checksum fails. That refusal is the whole output: `Lifted::Rejected`, with no facts.

## Field layout

The address is five characters: two talker characters and a three-character sentence id.

`GGA` fields used here:

| Index | Field |
|---|---|
| 0 | UTC time, stored only inside `lifted_from` |
| 1 | latitude `ddmm.mmmm` |
| 2 | `N` or `S` |
| 3 | longitude `dddmm.mmmm` |
| 4 | `E` or `W` |
| 5 | fix quality |

Latitude rejects `E` or `W`. Longitude rejects `N` or `S`. Those letters belong to the other axis, so the sentence is malformed and no facts are emitted.

Quality `0` means no fix. The lifter still records `fix_quality` and `no_fix`, and it does not invent coordinates from empty fields.

`DPT` field 0 is depth in meters.

`DBT` fields are feet, `f`, meters, `M`, fathoms, `F`. The meter field is index 2.

## Integer units

Ten-thousandths of a minute keep the common three-decimal NMEA minute exact:

```text
7.038 minutes = 70380 ten-thousandths
```

A fourth decimal in the minute field is accepted and stored. A fifth decimal is rejected. Depth uses millimeters, so `1.50` and `1.5` both become `1500`.

## Worked rejection

```text
$SDDPT,1.50,0.0*00
```

The payload `SDDPT,1.50,0.0` has checksum `63`. The lifter returns `BadChecksum { expected: 0x63, found: 0x00 }` and emits no `depth_mm` fact. A later query for that depth must fail because the fact was never written.

## Composing with closed-kb

1. Lift the log.
2. Concatenate `facts_as_lines` for every accepted sentence.
3. Append rules, for example `shallow_depth(S) :- depth_mm(S, D), lt(D, 2000).`
4. Query `closed-kb`. A missing depth is a query gap, not a lift success.

The lifter and the query engine stay separate so a checksum failure cannot be mistaken for a failed rule.
