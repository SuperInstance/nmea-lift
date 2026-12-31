use nmea_lift::{lift_log, lift_sentence, xor_checksum, Arg, Lifted, Reject};

fn sentence(payload: &str) -> String {
    format!("${payload}*{:02X}", xor_checksum(payload))
}

#[test]
fn southern_and_western_coordinates_are_negative() {
    let line = sentence("GPGGA,123519,4807.038,S,01131.000,W,1,08,0.9,545.4,M,46.9,M,,");
    match lift_sentence("nmea1", &line) {
        Lifted::Facts(facts) => {
            let lat = facts.iter().find(|f| f.pred == "lat_e4min").unwrap();
            let lon = facts.iter().find(|f| f.pred == "lon_e4min").unwrap();
            assert!(matches!(lat.args[1], Arg::Int(v) if v < 0));
            assert!(matches!(lon.args[1], Arg::Int(v) if v < 0));
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn dbt_uses_the_meter_field() {
    let line = sentence("SDDBT,7.8,f,2.4,M,1.3,F");
    match lift_sentence("nmea1", &line) {
        Lifted::Facts(facts) => {
            let depth = facts.iter().find(|f| f.pred == "depth_mm").unwrap();
            assert_eq!(depth.args[1], Arg::Int(2400));
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn every_single_bit_checksum_flip_is_rejected() {
    let good = sentence("SDDPT,1.50,0.0");
    let Lifted::Facts(_) = lift_sentence("nmea1", &good) else {
        panic!("fixture");
    };
    let (payload, _) = good[1..].split_once('*').unwrap();
    for bit in 0..8 {
        let bad = format!("${payload}*{:02X}", xor_checksum(payload) ^ (1 << bit));
        match lift_sentence("nmea1", &bad) {
            Lifted::Rejected(Reject::BadChecksum { .. }) => {}
            other => panic!("bit {bit}: {other:?}"),
        }
    }
}

#[test]
fn malformed_inputs_emit_no_facts() {
    let cases = [
        "GPGGA,1*00",
        "$GPGGA,1",
        "$GPGGA,1*0",
        "$GPGGA,1*ZZ",
        &sentence("GPGGA,123519,4807.038,N,01131.000,E"),
        &sentence("GPGGA,123519,4860.000,N,01131.000,E,1,08,0.9,1.0,M,1.0,M,,"),
        &sentence("GPGGA,123519,4807.038,Q,01131.000,E,1,08,0.9,1.0,M,1.0,M,,"),
        &sentence("SDDPT,,0.0"),
        &sentence("SDDPT,1.5000,0.0"),
        &sentence("GPVTG,1,2,3"),
        &sentence("GGA,1,2"),
    ];
    for line in cases {
        match lift_sentence("nmea1", line) {
            Lifted::Rejected(_) => {}
            Lifted::Facts(facts) => panic!("accepted {line}: {facts:?}"),
        }
    }
}

#[test]
fn rejected_lines_do_not_consume_ids() {
    let log = format!(
        "{}\n{}\n{}\n",
        sentence("SDDPT,1.50,0.0"),
        "$SDDPT,1.50,0.0*00",
        sentence("SDDPT,8.00,0.0")
    );
    let lifted = lift_log(&log);
    let ids: Vec<_> = lifted
        .iter()
        .filter_map(|(_, item)| match item {
            Lifted::Facts(facts) => Some(facts[0].source_id.clone()),
            Lifted::Rejected(_) => None,
        })
        .collect();
    assert_eq!(ids, vec!["nmea1", "nmea2"]);
}

#[test]
fn lowercase_checksum_is_accepted() {
    let payload = "SDDPT,1.50,0.0";
    let line = format!("${payload}*{:02x}", xor_checksum(payload));
    assert!(matches!(lift_sentence("nmea1", &line), Lifted::Facts(_)));
}

#[test]
fn latitude_and_longitude_hemispheres_must_match_the_axis() {
    let cases = [
        sentence("GPGGA,123519,4807.038,E,01131.000,E,1,08,0.9,545.4,M,46.9,M,,"),
        sentence("GPGGA,123519,4807.038,W,01131.000,E,1,08,0.9,545.4,M,46.9,M,,"),
        sentence("GPGGA,123519,4807.038,N,01131.000,N,1,08,0.9,545.4,M,46.9,M,,"),
        sentence("GPGGA,123519,4807.038,N,01131.000,S,1,08,0.9,545.4,M,46.9,M,,"),
    ];
    for line in cases {
        match lift_sentence("nmea1", &line) {
            Lifted::Rejected(_) => {}
            Lifted::Facts(facts) => panic!("accepted {line}: {facts:?}"),
        }
    }
}

#[test]
fn no_fix_gga_has_quality_and_no_coordinates() {
    let line = sentence("GPGGA,123520,,,,,0,00,,,M,,M,,");
    match lift_sentence("nmea1", &line) {
        Lifted::Facts(facts) => {
            assert!(facts.iter().any(|f| f.pred == "no_fix"));
            assert!(facts.iter().all(|f| f.pred != "lat_e4min"));
        }
        other => panic!("{other:?}"),
    }
}
