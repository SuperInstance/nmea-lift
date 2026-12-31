//! Lift a closed set of NMEA 0183 sentences into ground facts.
//!
//! The checksum is required. A rejected sentence yields no facts.
//! Latitude and longitude are signed ten-thousandths of a minute.
//! Depth is millimeters.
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
    Ok(vec![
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
        fact(
            "lifted_from",
            vec![atom(source_id), atom(line)],
            source_id,
            line,
        ),
    ])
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
    let (deg_text, min_text) = value.split_at(degree_digits);
    if !deg_text.bytes().all(|b| b.is_ascii_digit()) {
        return Err(format!("{name} degrees"));
    }
    let degrees: i64 = deg_text.parse().map_err(|_| format!("{name} degrees"))?;
    let minutes_e4 = parse_decimal_scaled(min_text, 4).map_err(|_| format!("{name} minutes"))?;
    if minutes_e4 >= 60 * 10_000 {
        return Err(format!("{name} minutes out of range"));
    }
    let sign = if hemi == positive {
        1
    } else if hemi == negative {
        -1
    } else {
        return Err(format!("{name} hemisphere"));
    };
    Ok(sign * (degrees * 60 * 10_000 + minutes_e4))
}

/// Meters with up to 3 decimal places, returned as millimeters.
fn parse_meters_as_mm(text: &str) -> Result<i64, String> {
    let scaled = parse_decimal_scaled(text, 3).map_err(|_| "depth".to_string())?;
    Ok(scaled)
}

/// Parse a non-negative decimal into an integer scaled by 10^scale.
/// Extra fractional digits are rejected. Missing fraction means zeros.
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
    if !frac.bytes().all(|b| b.is_ascii_digit()) || frac.len() as u32 > scale {
        return Err(());
    }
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
    value.checked_add(frac_value).ok_or(())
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
            }
            other => panic!("expected facts, got {other:?}"),
        }
    }
}
