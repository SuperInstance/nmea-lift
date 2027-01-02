//! Lift a closed set of NMEA 0183 sentences into ground facts.
//!
//! The checksum is required. A rejected sentence yields no facts.
//! Latitude and longitude are signed ten-thousandths of a minute.
//! Depth and DPT offset are millimeters. Speed over ground is milliknots.
//!
//! ```
//! use nmea_lift::{lift_sentence, Arg, Lifted};
//!
//! let line = "$SDDPT,1.50,0.0*63";
//! match lift_sentence("nmea1", line) {
//!     Lifted::Facts(facts) => {
//!         let depth = facts.iter().find(|fact| fact.pred == "depth_mm").unwrap();
//!         assert_eq!(depth.args[1], Arg::Int(1500));
//!     }
//!     Lifted::Rejected(reason) => panic!("{reason:?}"),
//! }
//! ```

#![forbid(unsafe_code)]

/// One ground fact, written so another crate can parse the text form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fact {
    pub pred: String,
    pub args: Vec<Arg>,
    pub source_id: String,
    pub sentence: String,
}

/// Fact argument. Integers stay integers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Arg {
    Atom(String),
    Int(i64),
}

/// Why a sentence produced no facts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reject {
    MissingDollar,
    MissingChecksum,
    BadChecksum { expected: u8, found: u8 },
    UnknownSentence(String),
    Malformed(String),
}

/// Result of lifting one line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Lifted {
    Facts(Vec<Fact>),
    Rejected(Reject),
}

/// Lift every non-empty line. Ids are `nmea1`, `nmea2`, ... in acceptance order.
/// Rejected lines keep their line number and do not consume an id.
pub fn lift_log(text: &str) -> Vec<(usize, Lifted)> {
    let mut next = 1usize;
    let mut out = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let id = format!("nmea{next}");
        let lifted = lift_sentence(&id, line);
        if matches!(lifted, Lifted::Facts(_)) {
            next += 1;
        }
        out.push((index + 1, lifted));
    }
    out
}

/// Lift one sentence. `source_id` is copied onto every fact.
pub fn lift_sentence(source_id: &str, line: &str) -> Lifted {
    let line = line.trim();
    let Some(body) = line.strip_prefix('$') else {
        return Lifted::Rejected(Reject::MissingDollar);
    };
    let Some((payload, checksum_text)) = body.split_once('*') else {
        return Lifted::Rejected(Reject::MissingChecksum);
    };
    if checksum_text.len() != 2 || payload.contains('*') {
        return Lifted::Rejected(Reject::Malformed("checksum field".into()));
    }
    let Ok(found) = u8::from_str_radix(checksum_text, 16) else {
        return Lifted::Rejected(Reject::Malformed("checksum digits".into()));
    };
    let expected = xor_checksum(payload);
    if expected != found {
        return Lifted::Rejected(Reject::BadChecksum { expected, found });
    }
    let mut fields = payload.split(',');
    let Some(address) = fields.next() else {
        return Lifted::Rejected(Reject::Malformed("empty address".into()));
    };
    if address.len() != 5 || !address.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Lifted::Rejected(Reject::Malformed("address".into()));
    }
    let talker = &address[..2];
    let sentence = &address[2..];
    let fields: Vec<&str> = fields.collect();
    let parsed = match sentence {
        "GGA" => parse_gga(source_id, line, talker, &fields),
        "DPT" => parse_dpt(source_id, line, talker, &fields),
        "DBT" => parse_dbt(source_id, line, talker, &fields),
        "RMC" => parse_rmc(source_id, line, talker, &fields),
        other => return Lifted::Rejected(Reject::UnknownSentence(other.to_string())),
    };
    match parsed {
        Ok(facts) => Lifted::Facts(facts),
        Err(reason) => Lifted::Rejected(Reject::Malformed(reason)),
    }
}

/// XOR of the payload bytes. The payload excludes `$` and `*hh`.
pub fn xor_checksum(payload: &str) -> u8 {
    payload.bytes().fold(0u8, |acc, byte| acc ^ byte)
}

/// Render facts as lines ending in `.` so a fact file can be loaded elsewhere.
pub fn facts_as_lines(facts: &[Fact]) -> String {
    let mut out = String::new();
    for fact in facts {
        out.push_str(&fact.pred);
        out.push('(');
        for (i, arg) in fact.args.iter().enumerate() {
            if i > 0 {
                out.push_str(", ");
            }
            match arg {
                Arg::Atom(text) => {
                    out.push('\'');
                    out.push_str(&text.replace('\'', "''"));
                    out.push('\'');
                }
                Arg::Int(value) => out.push_str(&value.to_string()),
            }
        }
        out.push_str(").\n");
    }
    out
}

fn fact(pred: &str, args: Vec<Arg>, source_id: &str, sentence: &str) -> Fact {
    Fact {
        pred: pred.to_string(),
        args,
        source_id: source_id.to_string(),
        sentence: sentence.to_string(),
    }
}

fn atom(text: &str) -> Arg {
    Arg::Atom(text.to_string())
}

fn parse_gga(
    source_id: &str,
    line: &str,
    talker: &str,
    fields: &[&str],
) -> Result<Vec<Fact>, String> {
    if fields.len() < 6 {
        return Err("GGA needs quality and position fields".into());
    }
    let quality = parse_u8_field(fields[5], "quality")?;
    if quality > 8 {
        return Err("quality out of range".into());
    }
    let time = parse_gga_time(fields[0], quality)?;
    let mut facts = vec![
        fact(
            "sentence",
            vec![atom(source_id), atom("gga"), atom(talker)],
            source_id,
            line,
        ),
        fact(
            "fix_quality",
            vec![atom(source_id), Arg::Int(quality as i64)],
            source_id,
            line,
        ),
        fact(
            "lifted_from",
            vec![atom(source_id), atom(line)],
            source_id,
            line,
        ),
    ];
    if let Some((utc_hms, utc_ms)) = time {
        facts.push(fact(
            "utc_hms",
            vec![atom(source_id), Arg::Int(utc_hms)],
            source_id,
            line,
        ));
        if let Some(ms) = utc_ms {
            facts.push(fact(
                "utc_ms",
                vec![atom(source_id), Arg::Int(ms)],
                source_id,
                line,
            ));
        }
    }
    if quality == 0 {
        facts.push(fact("no_fix", vec![atom(source_id)], source_id, line));
        return Ok(facts);
    }
    let lat = parse_coord(fields[1], fields[2], 2, "latitude", "N", "S")?;
    let lon = parse_coord(fields[3], fields[4], 3, "longitude", "E", "W")?;
    facts.push(fact(
        "lat_e4min",
        vec![atom(source_id), Arg::Int(lat)],
        source_id,
        line,
    ));
    facts.push(fact(
        "lon_e4min",
        vec![atom(source_id), Arg::Int(lon)],
        source_id,
        line,
    ));
    Ok(facts)
}

fn parse_dpt(
    source_id: &str,
    line: &str,
    talker: &str,
    fields: &[&str],
) -> Result<Vec<Fact>, String> {
    if fields.is_empty() || fields[0].is_empty() {
        return Err("DPT depth missing".into());
    }
    let depth_mm = parse_meters_as_mm(fields[0])?;
    let mut facts = vec![
        fact(
            "sentence",
            vec![atom(source_id), atom("dpt"), atom(talker)],
            source_id,
            line,
        ),
        fact(
            "depth_mm",
            vec![atom(source_id), Arg::Int(depth_mm)],
            source_id,
            line,
        ),
    ];
    if fields.len() > 1 && !fields[1].is_empty() {
        let offset_mm = parse_signed_meters_as_mm(fields[1])?;
        facts.push(fact(
            "dpt_offset_mm",
            vec![atom(source_id), Arg::Int(offset_mm)],
            source_id,
            line,
        ));
    }
    facts.push(fact(
        "lifted_from",
        vec![atom(source_id), atom(line)],
        source_id,
        line,
    ));
    Ok(facts)
}

fn parse_dbt(
    source_id: &str,
    line: &str,
    talker: &str,
    fields: &[&str],
) -> Result<Vec<Fact>, String> {
    // DBT: feet, f, meters, M, fathoms, F. The meter field is index 2.
    if fields.len() < 3 || fields[2].is_empty() {
        return Err("DBT meter depth missing".into());
    }
    let depth_mm = parse_meters_as_mm(fields[2])?;
    check_dbt_units(fields, fields[2], depth_mm)?;
    Ok(vec![
        fact(
            "sentence",
            vec![atom(source_id), atom("dbt"), atom(talker)],
            source_id,
            line,
        ),
        fact(
            "depth_mm",
            vec![atom(source_id), Arg::Int(depth_mm)],
            source_id,
            line,
        ),
        fact(
            "lifted_from",
            vec![atom(source_id), atom(line)],
            source_id,
            line,
        ),
    ])
}

fn parse_rmc(
    source_id: &str,
    line: &str,
    talker: &str,
    fields: &[&str],
) -> Result<Vec<Fact>, String> {
    if fields.len() < 2 || fields[1].is_empty() {
        return Err("RMC status missing".into());
    }
    let status = fields[1];
    if status != "A" && status != "V" {
        return Err("RMC status".into());
    }
    let mut facts = vec![
        fact(
            "sentence",
            vec![atom(source_id), atom("rmc"), atom(talker)],
            source_id,
            line,
        ),
        fact(
            "rmc_status",
            vec![atom(source_id), atom(status)],
            source_id,
            line,
        ),
        fact(
            "lifted_from",
            vec![atom(source_id), atom(line)],
            source_id,
            line,
        ),
    ];
    if status == "V" {
        return Ok(facts);
    }
    if fields.len() < 8 {
        return Err("RMC needs position, speed, and course".into());
    }
    let lat = parse_coord(fields[2], fields[3], 2, "latitude", "N", "S")?;
    let lon = parse_coord(fields[4], fields[5], 3, "longitude", "E", "W")?;
    facts.push(fact(
        "lat_e4min",
        vec![atom(source_id), Arg::Int(lat)],
        source_id,
        line,
    ));
    facts.push(fact(
        "lon_e4min",
        vec![atom(source_id), Arg::Int(lon)],
        source_id,
        line,
    ));
    // Receivers leave the course blank when the boat is still. The position still counts.
    if !fields[6].is_empty() {
        let sog = parse_sog_milliknots(fields[6])?;
        facts.push(fact(
            "sog_milliknots",
            vec![atom(source_id), Arg::Int(sog)],
            source_id,
            line,
        ));
    }
    if !fields[7].is_empty() {
        let cog = parse_cog_e1deg(fields[7])?;
        facts.push(fact(
            "cog_e1deg",
            vec![atom(source_id), Arg::Int(cog)],
            source_id,
            line,
        ));
    }
    if fields.len() > 8 && !fields[8].is_empty() {
        let date = parse_rmc_date(fields[8])?;
        facts.push(fact(
            "rmc_date",
            vec![atom(source_id), atom(date)],
            source_id,
            line,
        ));
    }
    Ok(facts)
}

fn parse_u8_field(text: &str, name: &str) -> Result<u8, String> {
    if text.is_empty() {
        return Err(format!("{name} missing"));
    }
    text.parse::<u8>()
        .map_err(|_| format!("{name} not an integer"))
}

/// Parse `ddmm.mmmm` or `dddmm.mmmm` into signed ten-thousandths of a minute.
/// Latitude accepts `N`/`S`. Longitude accepts `E`/`W`.
fn parse_coord(
    value: &str,
    hemi: &str,
    degree_digits: usize,
    name: &str,
    positive: &str,
    negative: &str,
) -> Result<i64, String> {
    if value.len() < degree_digits + 2 {
        return Err(format!("{name} too short"));
    }
    // `get`, not `split_at`: a multi-byte character here must be a refusal, not a panic.
    let (Some(deg_text), Some(min_text)) = (value.get(..degree_digits), value.get(degree_digits..))
    else {
        return Err(format!("{name} degrees"));
    };
    if !deg_text.bytes().all(|b| b.is_ascii_digit()) {
        return Err(format!("{name} degrees"));
    }
    let degrees: i64 = deg_text.parse().map_err(|_| format!("{name} degrees"))?;
    let minutes_e4 = parse_decimal_scaled(min_text, 4).map_err(|_| format!("{name} minutes"))?;
    // Judge the digits as sent: 59.99999 is in range and rounds to 60.0000, 60.0 is not.
    let whole_minutes = min_text.split('.').next().unwrap_or("");
    if minutes_e4 > 60 * 10_000 || whole_minutes.parse::<i64>().map_or(true, |m| m >= 60) {
        return Err(format!("{name} minutes out of range"));
    }
    let abs_e4min = degrees * 60 * 10_000 + minutes_e4;
    let max_e4min = if name == "latitude" {
        90 * 60 * 10_000
    } else {
        180 * 60 * 10_000
    };
    if abs_e4min > max_e4min {
        return Err(format!("{name} degrees out of range"));
    }
    let sign = if hemi == positive {
        1
    } else if hemi == negative {
        -1
    } else {
        return Err(format!("{name} hemisphere"));
    };
    Ok(sign * abs_e4min)
}

/// Meters with up to 3 decimal places, returned as millimeters.
fn parse_meters_as_mm(text: &str) -> Result<i64, String> {
    let scaled = parse_decimal_scaled(text, 3).map_err(|_| "depth".to_string())?;
    Ok(scaled)
}

/// Signed meters with up to 3 decimal places, returned as millimeters.
/// Used only for the DPT transducer offset.
fn parse_signed_meters_as_mm(text: &str) -> Result<i64, String> {
    let (sign, digits): (i64, &str) = if let Some(rest) = text.strip_prefix('-') {
        (-1, rest)
    } else {
        (1, text)
    };
    let scaled = parse_decimal_scaled(digits, 3).map_err(|_| "DPT offset".to_string())?;
    sign.checked_mul(scaled)
        .ok_or_else(|| "DPT offset".to_string())
}

/// Parse GGA UTC. Quality above 0 requires `hhmmss` or `hhmmss.sss`.
/// Quality 0 may leave the field empty. A present field must still be a time.
fn parse_gga_time(text: &str, quality: u8) -> Result<Option<(i64, Option<i64>)>, String> {
    if text.is_empty() {
        if quality > 0 {
            return Err("GGA time missing".into());
        }
        return Ok(None);
    }
    let (hms_text, frac) = match text.split_once('.') {
        Some((hms, frac)) => (hms, Some(frac)),
        None => (text, None),
    };
    if hms_text.len() != 6 || !hms_text.bytes().all(|b| b.is_ascii_digit()) {
        return Err("GGA time".into());
    }
    let packed: i64 = hms_text.parse().map_err(|_| "GGA time".to_string())?;
    let hours = packed / 10_000;
    let minutes = (packed / 100) % 100;
    let seconds = packed % 100;
    if hours > 23 || minutes > 59 || seconds > 60 {
        return Err("GGA time".into());
    }
    let utc_ms = match frac {
        None => None,
        Some(frac) => {
            if frac.is_empty() || frac.len() > 3 || !frac.bytes().all(|b| b.is_ascii_digit()) {
                return Err("GGA time".into());
            }
            let mut ms: i64 = frac.parse().map_err(|_| "GGA time".to_string())?;
            for _ in frac.len()..3 {
                ms *= 10;
            }
            Some(ms)
        }
    };
    Ok(Some((packed, utc_ms)))
}

/// How far a foot or fathom field may be from the meter field, in millimeters.
///
/// Sounders cut digits off as well as rounding them, so each field may be a whole
/// step of its last digit out. They also disagree about the units: one real log
/// uses 1.851 m to the fathom, 1.2% over 1.8288 m. Two percent covers that.
fn dbt_slack_mm(text: &str, mm_per_unit_e1: i64, meters: &str, meter_mm: i64) -> i64 {
    let step = |text: &str, unit_um: i64| {
        let digits = text
            .split_once('.')
            .map_or(0, |(_, frac)| frac.len().min(6));
        unit_um / 10_i64.pow(digits as u32) / 1000 + 1
    };
    step(text, mm_per_unit_e1 * 100) + step(meters, 1_000_000) + meter_mm / 50
}

fn check_dbt_units(fields: &[&str], meters: &str, meter_mm: i64) -> Result<(), String> {
    if !fields[0].is_empty() {
        if fields.len() < 2 || fields[1] != "f" {
            return Err("DBT feet unit".into());
        }
        let feet_e3 = parse_decimal_scaled(fields[0], 3).map_err(|_| "DBT feet".to_string())?;
        let feet_mm = scaled_unit_to_mm(feet_e3, 3048)?;
        if (feet_mm - meter_mm).abs() > dbt_slack_mm(fields[0], 3048, meters, meter_mm) {
            return Err("DBT feet disagree with meters".into());
        }
    }
    if fields.len() > 4 && !fields[4].is_empty() {
        if fields.len() < 6 || fields[5] != "F" {
            return Err("DBT fathom unit".into());
        }
        let fathom_e3 =
            parse_decimal_scaled(fields[4], 3).map_err(|_| "DBT fathoms".to_string())?;
        let fathom_mm = scaled_unit_to_mm(fathom_e3, 18288)?;
        if (fathom_mm - meter_mm).abs() > dbt_slack_mm(fields[4], 18288, meters, meter_mm) {
            return Err("DBT fathoms disagree with meters".into());
        }
    }
    Ok(())
}

/// Convert thousandths of a foot or fathom to millimeters.
/// `mm_per_unit_e1` is tenths of a millimeter per unit: 3048 for a foot,
/// 18288 for a fathom.
fn scaled_unit_to_mm(unit_e3: i64, mm_per_unit_e1: i64) -> Result<i64, String> {
    let prod = unit_e3
        .checked_mul(mm_per_unit_e1)
        .ok_or_else(|| "DBT depth overflow".to_string())?;
    Ok((prod + 5000) / 10_000)
}

fn parse_sog_milliknots(text: &str) -> Result<i64, String> {
    parse_decimal_scaled(text, 3).map_err(|_| "RMC speed".to_string())
}

fn parse_cog_e1deg(text: &str) -> Result<i64, String> {
    let tenths = parse_decimal_scaled(text, 1).map_err(|_| "RMC course".to_string())?;
    if tenths > 3600 {
        return Err("RMC course out of range".into());
    }
    Ok(tenths)
}

fn parse_rmc_date(text: &str) -> Result<&str, String> {
    if text.len() != 6 || !text.bytes().all(|b| b.is_ascii_digit()) {
        return Err("RMC date".into());
    }
    Ok(text)
}

/// Parse a non-negative decimal into an integer scaled by 10^scale.
/// Digits past the scale round to the nearest unit, half up. Missing fraction means zeros.
fn parse_decimal_scaled(text: &str, scale: u32) -> Result<i64, ()> {
    if text.is_empty() || text.starts_with('-') {
        return Err(());
    }
    let (whole, frac) = match text.split_once('.') {
        Some((whole, frac)) => (whole, frac),
        None => (text, ""),
    };
    if whole.is_empty() || !whole.bytes().all(|b| b.is_ascii_digit()) {
        return Err(());
    }
    if !frac.bytes().all(|b| b.is_ascii_digit()) {
        return Err(());
    }
    let (frac, rest) = frac.split_at(frac.len().min(scale as usize));
    let round_up = i64::from(rest.bytes().next().is_some_and(|b| b >= b'5'));
    let mut value: i64 = whole.parse().map_err(|_| ())?;
    let mut frac_value: i64 = if frac.is_empty() {
        0
    } else {
        frac.parse().map_err(|_| ())?
    };
    for _ in frac.len() as u32..scale {
        frac_value *= 10;
    }
    for _ in 0..scale {
        value = value.checked_mul(10).ok_or(())?;
    }
    value
        .checked_add(frac_value)
        .and_then(|v| v.checked_add(round_up))
        .ok_or(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn published_gga_checksum_matches() {
        let line = "$GPGGA,123519,4807.038,N,01131.000,E,1,08,0.9,545.4,M,46.9,M,,*47";
        match lift_sentence("nmea1", line) {
            Lifted::Facts(facts) => {
                assert!(facts
                    .iter()
                    .any(|f| f.pred == "fix_quality" && f.args[1] == Arg::Int(1)));
                assert!(facts
                    .iter()
                    .any(|f| f.pred == "utc_hms" && f.args[1] == Arg::Int(123519)));
                // 48 deg + 7.0380 min = 48*60*10000 + 70380
                let lat = facts.iter().find(|f| f.pred == "lat_e4min").unwrap();
                assert_eq!(lat.args[1], Arg::Int(48 * 60 * 10_000 + 7 * 10_000 + 380));
                assert!(facts
                    .iter()
                    .all(|f| f.source_id == "nmea1" && f.sentence == line));
            }
            other => panic!("expected facts, got {other:?}"),
        }
    }

    #[test]
    fn bad_checksum_emits_no_facts() {
        let line = "$SDDPT,1.50,0.0*00";
        match lift_sentence("nmea1", line) {
            Lifted::Rejected(Reject::BadChecksum { expected, found }) => {
                assert_eq!(found, 0);
                assert_ne!(expected, 0);
            }
            other => panic!("expected checksum rejection, got {other:?}"),
        }
    }

    #[test]
    fn dpt_depth_is_millimeters() {
        let line = "$SDDPT,1.50,0.0*63";
        match lift_sentence("nmea2", line) {
            Lifted::Facts(facts) => {
                let depth = facts.iter().find(|f| f.pred == "depth_mm").unwrap();
                assert_eq!(depth.args[1], Arg::Int(1500));
                let offset = facts.iter().find(|f| f.pred == "dpt_offset_mm").unwrap();
                assert_eq!(offset.args[1], Arg::Int(0));
            }
            other => panic!("expected facts, got {other:?}"),
        }
    }
}
