# nmea-lift guide

## Why the checksum comes first

NMEA 0183 sentences are text. A flipped bit can turn a depth into a different depth and still look like a sentence. The checksum is an XOR, so it catches any single-bit change in the payload. `nmea-lift` refuses the sentence before field parsing when the checksum fails. That refusal is the whole output: `Lifted::Rejected`, with no facts.

## Field layout

The address is five characters: two talker characters and a three-character sentence id.

`GGA` fields used here:

| Index | Field |
|---|---|
| 0 | UTC time `hhmmss` or `hhmmss.sss`, stored as `utc_hms` and, when a fraction is present, `utc_ms` |
| 1 | latitude `ddmm.mmmm` |
| 2 | `N` or `S` |
| 3 | longitude `dddmm.mmmm` |
| 4 | `E` or `W` |
| 5 | fix quality, 0 through 8 |

Latitude rejects `E` or `W`. Longitude rejects `N` or `S`. Those letters belong to the other axis, so the sentence is malformed and no facts are emitted. Latitude past 90 degrees and longitude past 180 degrees are also malformed. `9000.000` and `18000.000` stay valid.

Quality `0` means no fix. The lifter still records `fix_quality` and `no_fix`, and it does not invent coordinates from empty fields. Quality 0 may keep an empty time. Quality above 0 requires a UTC time. Quality 9 and quality 10 are malformed.

`DPT` field 0 is transducer depth in meters. Field 1 is the signed offset in meters. When field 1 is present and non-empty, the lifter emits `dpt_offset_mm` and leaves `depth_mm` as the transducer depth. An empty or missing offset emits no offset fact. The lifter does not add the offset into `depth_mm`.

`DBT` fields are feet, `f`, meters, `M`, fathoms, `F`. The meter field is index 2. When feet and `f` are present, feet convert to millimeters and must agree with the meter field within 50 mm. Fathoms use the same check when that field is present. A sentence with only the meter field filled still lifts from meters.

`RMC` fields used here:

| Index | Field |
|---|---|
| 1 | status `A` or `V` |
| 2 | latitude `ddmm.mmmm` |
| 3 | `N` or `S` |
| 4 | longitude `dddmm.mmmm` |
| 5 | `E` or `W` |
| 6 | speed over ground, knots |
| 7 | course over ground, degrees |
| 8 | date `ddmmyy` |

Status `A` emits position, `sog_milliknots`, `cog_e1deg`, and `rmc_date` when the date is present. Status `V` emits `rmc_status` and does not invent coordinates. Status other than `A` or `V` is malformed. RMC reuses the same hemisphere and degree checks as GGA.

## Integer units

Ten-thousandths of a minute keep the common three-decimal NMEA minute exact:

```text
7.038 minutes = 70380 ten-thousandths
```

A fourth decimal in the minute field is accepted and stored. A fifth decimal is rejected. Depth and DPT offset use millimeters, so `1.50` and `1.5` both become `1500`. Speed uses thousandths of a knot, so `022.4` becomes `22400`. Course uses tenths of a degree, so `084.4` becomes `844`. UTC `123519` is stored as the integer `123519`.

DBT agreement uses integer conversion: one foot is 304.8 mm and one fathom is 1828.8 mm. The stored depth stays the meter field.

## Worked rejection

```text
$SDDPT,1.50,0.0*00
```

The payload `SDDPT,1.50,0.0` has checksum `63`. The lifter returns `BadChecksum { expected: 0x63, found: 0x00 }` and emits no `depth_mm` fact. A later query for that depth must fail because the fact was never written.

## Neighbor crates

This crate takes one sentence or a log of sentences. Published neighbors
own the jobs around that lift:

- `byte-source` 0.1.0 reads a path or stream in caller-sized chunks. It does not frame sentences.
- `nmea-lines` 0.1.0 frames those chunks into `$` sentences. A framed sentence is not a checksum proof.
- `nmea-lift` 0.1.3 lifts GGA, DPT, DBT, and RMC.
- `dpt-surface` 0.1.0 adds transducer `depth_mm` and optional `dpt_offset_mm`. A missing offset is a refusal. Zero is not invented.
- `nmea-void` 0.1.0 classifies lifted status `V` or `no_fix` as VOID. A reject is not VOID.
- `closed-kb` queries the lifted facts.
- Other published lifters stay separate: `nmea-hdg` for HDG, `nmea-zda` for ZDA, `nmea-mtw` for MTW, `nmea-gsa` for GSA, `nmea-vhw` for VHW, `nmea-gst` for GST, `nmea-gsv` for one GSV fragment, `nmea-course` for VTG, HDT, and GLL, and `nmea-mwv` for MWV.

VTG, GLL, HDT, and AIS stay out of this crate.

## Composing with closed-kb

1. Frame bytes with `nmea-lines` when the input is a chunk stream.
2. Lift each accepted sentence with this crate.
3. Concatenate `facts_as_lines` for every accepted sentence.
4. Append rules, for example `shallow_depth(S) :- depth_mm(S, D), lt(D, 2000).`
5. Query `closed-kb`. A missing depth is a query gap, not a lift success.

Surface depth is `depth_mm + dpt_offset_mm`. This crate emits `depth_mm` and, when the offset field is present and non-empty, `dpt_offset_mm`. It leaves the sum to the caller. Published `dpt-surface` is that checked add. Pass `None` when `dpt_offset_mm` was absent; that call is a refusal and does not invent zero.

RMC status `V` emits `rmc_status` and no coordinates. Published `nmea-void` classifies that lifted status. This crate does not emit VOID.

The lifter and the query engine stay separate so a checksum failure cannot be mistaken for a failed rule.
