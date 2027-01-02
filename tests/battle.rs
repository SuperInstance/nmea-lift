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
            assert!(facts
                .iter()
                .any(|f| f.pred == "utc_hms" && f.args[1] == Arg::Int(123520)));
        }
        other => panic!("{other:?}"),
    }
}

fn int_pred(facts: &[nmea_lift::Fact], pred: &str) -> i64 {
    match facts.iter().find(|f| f.pred == pred).map(|f| &f.args[1]) {
        Some(Arg::Int(value)) => *value,
        other => panic!("{pred}: {other:?}"),
    }
}

fn atom_pred<'a>(facts: &'a [nmea_lift::Fact], pred: &str) -> &'a str {
    match facts.iter().find(|f| f.pred == pred).map(|f| &f.args[1]) {
        Some(Arg::Atom(value)) => value,
        other => panic!("{pred}: {other:?}"),
    }
}

fn assert_malformed_no_facts(line: &str) {
    match lift_sentence("nmea1", line) {
        Lifted::Rejected(Reject::Malformed(_)) => {}
        other => panic!("expected Malformed for {line}, got {other:?}"),
    }
}

#[test]
fn dpt_offset_is_signed_millimeters_and_depth_stays_transducer() {
    let positive = sentence("SDDPT,1.50,1.5");
    match lift_sentence("nmea1", &positive) {
        Lifted::Facts(facts) => {
            assert_eq!(int_pred(&facts, "depth_mm"), 1500);
            assert_eq!(int_pred(&facts, "dpt_offset_mm"), 1500);
        }
        other => panic!("{other:?}"),
    }

    let negative = sentence("SDDPT,8.00,-1.2");
    match lift_sentence("nmea1", &negative) {
        Lifted::Facts(facts) => {
            assert_eq!(int_pred(&facts, "depth_mm"), 8000);
            assert_eq!(int_pred(&facts, "dpt_offset_mm"), -1200);
        }
        other => panic!("{other:?}"),
    }

    let zero = sentence("SDDPT,1.50,0.0");
    match lift_sentence("nmea1", &zero) {
        Lifted::Facts(facts) => {
            assert_eq!(int_pred(&facts, "depth_mm"), 1500);
            assert_eq!(int_pred(&facts, "dpt_offset_mm"), 0);
        }
        other => panic!("{other:?}"),
    }

    for line in [sentence("SDDPT,1.50"), sentence("SDDPT,1.50,")] {
        match lift_sentence("nmea1", &line) {
            Lifted::Facts(facts) => {
                assert_eq!(int_pred(&facts, "depth_mm"), 1500);
                assert!(facts.iter().all(|f| f.pred != "dpt_offset_mm"));
            }
            other => panic!("{other:?}"),
        }
    }

    assert_malformed_no_facts(&sentence("SDDPT,1.50,offset"));
}

#[test]
fn coordinates_stop_at_the_pole_and_the_antimeridian() {
    let pole = sentence("GPGGA,123519,9000.000,N,18000.000,E,1,08,0.9,545.4,M,46.9,M,,");
    match lift_sentence("nmea1", &pole) {
        Lifted::Facts(facts) => {
            assert_eq!(int_pred(&facts, "lat_e4min"), 90 * 60 * 10_000);
            assert_eq!(int_pred(&facts, "lon_e4min"), 180 * 60 * 10_000);
        }
        other => panic!("{other:?}"),
    }

    let south_west = sentence("GPGGA,123519,9000.000,S,18000.000,W,1,08,0.9,545.4,M,46.9,M,,");
    match lift_sentence("nmea1", &south_west) {
        Lifted::Facts(facts) => {
            assert_eq!(int_pred(&facts, "lat_e4min"), -(90 * 60 * 10_000));
            assert_eq!(int_pred(&facts, "lon_e4min"), -(180 * 60 * 10_000));
        }
        other => panic!("{other:?}"),
    }

    for payload in [
        "GPGGA,123519,9000.001,N,01131.000,E,1,08,0.9,545.4,M,46.9,M,,",
        "GPGGA,123519,9907.038,N,01131.000,E,1,08,0.9,545.4,M,46.9,M,,",
        "GPGGA,123519,4807.038,N,18000.001,E,1,08,0.9,545.4,M,46.9,M,,",
        "GPGGA,123519,4807.038,N,18131.000,E,1,08,0.9,545.4,M,46.9,M,,",
        "GPGGA,123519,9000.001,S,01131.000,W,1,08,0.9,545.4,M,46.9,M,,",
        "GPGGA,123519,4807.038,S,18000.001,W,1,08,0.9,545.4,M,46.9,M,,",
    ] {
        assert_malformed_no_facts(&sentence(payload));
    }
}

#[test]
fn rmc_active_fix_lifts_status_position_speed_course_and_date() {
    let line = "$GPRMC,123519,A,4807.038,N,01131.000,E,022.4,084.4,230394,003.1,W*6A";
    assert_eq!(xor_checksum(&line[1..line.find('*').unwrap()]), 0x6A);
    match lift_sentence("nmea1", line) {
        Lifted::Facts(facts) => {
            assert_eq!(atom_pred(&facts, "rmc_status"), "A");
            assert_eq!(
                int_pred(&facts, "lat_e4min"),
                48 * 60 * 10_000 + 7 * 10_000 + 380
            );
            assert_eq!(
                int_pred(&facts, "lon_e4min"),
                11 * 60 * 10_000 + 31 * 10_000
            );
            assert_eq!(int_pred(&facts, "sog_milliknots"), 22400);
            assert_eq!(int_pred(&facts, "cog_e1deg"), 844);
            assert_eq!(atom_pred(&facts, "rmc_date"), "230394");
            assert!(facts.iter().any(|f| f.pred == "sentence"));
            assert!(facts.iter().any(|f| f.pred == "lifted_from"));
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn rmc_void_status_emits_status_and_no_coordinates() {
    let line = sentence("GPRMC,123519,V,,,,,,,230394,,");
    match lift_sentence("nmea1", &line) {
        Lifted::Facts(facts) => {
            assert_eq!(atom_pred(&facts, "rmc_status"), "V");
            assert!(facts.iter().all(|f| f.pred != "lat_e4min"));
            assert!(facts.iter().all(|f| f.pred != "lon_e4min"));
            assert!(facts.iter().all(|f| f.pred != "sog_milliknots"));
            assert!(facts.iter().all(|f| f.pred != "cog_e1deg"));
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn rmc_rejects_bad_status_checksum_and_impossible_coordinates() {
    assert_malformed_no_facts(&sentence(
        "GPRMC,123519,Q,4807.038,N,01131.000,E,022.4,084.4,230394,003.1,W",
    ));
    match lift_sentence(
        "nmea1",
        "$GPRMC,123519,A,4807.038,N,01131.000,E,022.4,084.4,230394,003.1,W*00",
    ) {
        Lifted::Rejected(Reject::BadChecksum { .. }) => {}
        other => panic!("{other:?}"),
    }
    assert_malformed_no_facts(&sentence(
        "GPRMC,123519,A,9000.001,N,01131.000,E,022.4,084.4,230394,003.1,W",
    ));
    assert_malformed_no_facts(&sentence(
        "GPRMC,123519,A,4807.038,E,01131.000,E,022.4,084.4,230394,003.1,W",
    ));
}

#[test]
fn unknown_motion_and_ais_sentences_stay_unknown() {
    for payload in ["GPVTG,1,2,3", "GPGLL,1,2,3", "GPHDT,1,2", "AIVDM,1,1,,A,1"] {
        match lift_sentence("nmea1", &sentence(payload)) {
            Lifted::Rejected(Reject::UnknownSentence(_)) => {}
            other => panic!("{payload}: {other:?}"),
        }
    }
    match lift_sentence("nmea1", "!AIVDM,1,1,,A,1*00") {
        Lifted::Rejected(Reject::MissingDollar) => {}
        other => panic!("{other:?}"),
    }
}

#[test]
fn gga_quality_above_zero_requires_utc_and_emits_utc_hms() {
    let published = "$GPGGA,123519,4807.038,N,01131.000,E,1,08,0.9,545.4,M,46.9,M,,*47";
    match lift_sentence("nmea1", published) {
        Lifted::Facts(facts) => {
            assert_eq!(int_pred(&facts, "utc_hms"), 123519);
            assert!(facts.iter().all(|f| f.pred != "utc_ms"));
        }
        other => panic!("{other:?}"),
    }

    let fractional = sentence("GPGGA,123519.000,4807.038,N,01131.000,E,1,08,0.9,545.4,M,46.9,M,,");
    match lift_sentence("nmea1", &fractional) {
        Lifted::Facts(facts) => {
            assert_eq!(int_pred(&facts, "utc_hms"), 123519);
            assert_eq!(int_pred(&facts, "utc_ms"), 0);
        }
        other => panic!("{other:?}"),
    }

    assert_malformed_no_facts(&sentence(
        "GPGGA,,4807.038,N,01131.000,E,1,08,0.9,545.4,M,46.9,M,,",
    ));
    assert_malformed_no_facts(&sentence(
        "GPGGA,nottime,4807.038,N,01131.000,E,1,08,0.9,545.4,M,46.9,M,,",
    ));

    let empty_no_fix = sentence("GPGGA,,,,,,0,00,,,M,,M,,");
    match lift_sentence("nmea1", &empty_no_fix) {
        Lifted::Facts(facts) => {
            assert!(facts.iter().any(|f| f.pred == "no_fix"));
            assert!(facts.iter().all(|f| f.pred != "utc_hms"));
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn dbt_rejects_units_that_disagree_with_the_meter_field() {
    let agree = sentence("SDDBT,7.8,f,2.4,M,1.3,F");
    match lift_sentence("nmea1", &agree) {
        Lifted::Facts(facts) => assert_eq!(int_pred(&facts, "depth_mm"), 2400),
        other => panic!("{other:?}"),
    }

    assert_malformed_no_facts(&sentence("SDDBT,7.8,f,9.9,M,1.3,F"));

    let meters_only = sentence("SDDBT,,,2.4,M,,");
    match lift_sentence("nmea1", &meters_only) {
        Lifted::Facts(facts) => assert_eq!(int_pred(&facts, "depth_mm"), 2400),
        other => panic!("{other:?}"),
    }
}

#[test]
fn gga_quality_must_be_zero_through_eight() {
    for quality in [0_u8, 1, 6, 8] {
        let payload = if quality == 0 {
            "GPGGA,123520,,,,,0,00,,,M,,M,,".to_string()
        } else {
            format!("GPGGA,123519,4807.038,N,01131.000,E,{quality},08,0.9,545.4,M,46.9,M,,")
        };
        match lift_sentence("nmea1", &sentence(&payload)) {
            Lifted::Facts(facts) => {
                assert_eq!(int_pred(&facts, "fix_quality"), i64::from(quality));
                if quality == 0 {
                    assert!(facts.iter().any(|f| f.pred == "no_fix"));
                    assert!(facts.iter().all(|f| f.pred != "lat_e4min"));
                } else {
                    assert!(facts.iter().any(|f| f.pred == "lat_e4min"));
                }
            }
            other => panic!("quality {quality}: {other:?}"),
        }
    }

    assert_malformed_no_facts(&sentence(
        "GPGGA,123519,4807.038,N,01131.000,E,9,08,0.9,545.4,M,46.9,M,,",
    ));
    assert_malformed_no_facts(&sentence(
        "GPGGA,123519,4807.038,N,01131.000,E,10,08,0.9,545.4,M,46.9,M,,",
    ));
    match lift_sentence(
        "nmea1",
        &sentence("GPGGA,123519,4807.038,N,01131.000,E,,08,0.9,545.4,M,46.9,M,,"),
    ) {
        Lifted::Rejected(Reject::Malformed(reason)) => {
            assert!(reason.contains("quality missing"), "{reason}");
        }
        other => panic!("{other:?}"),
    }
}

fn lifted(body: &str) -> Vec<nmea_lift::Fact> {
    match lift_sentence("nmea1", &sentence(body)) {
        Lifted::Facts(facts) => facts,
        other => panic!("{body}: {other:?}"),
    }
}

#[test]
fn extra_digits_round_to_the_stored_unit() {
    let facts = lifted("SDDPT,1.5004,-1.5005");
    assert_eq!(int_pred(&facts, "depth_mm"), 1500);
    assert_eq!(int_pred(&facts, "dpt_offset_mm"), -1501);
    // Both forms are in Signal K's public sample logs.
    let facts = lifted("GPRMC,085411.000,A,5222.3215,N,00454.5778,E,0.58,251.34,030414,,,A");
    assert_eq!(int_pred(&facts, "cog_e1deg"), 2513);
    let facts = lifted("GPRMC,200255.00,A,5310.81257,N,00525.70577,E,0.021,90.0,160414,,,D");
    assert_eq!(
        int_pred(&facts, "lat_e4min"),
        (53 * 60 + 10) * 10_000 + 8126
    );
    assert_eq!(int_pred(&facts, "lon_e4min"), (5 * 60 + 25) * 10_000 + 7058);
}

#[test]
fn minutes_are_judged_as_sent() {
    let gga = |lat: &str| format!("GPGGA,123519,{lat},N,01131.000,E,1,08,0.9,1.0,M,1.0,M,,");
    assert_eq!(
        int_pred(&lifted(&gga("5359.99999")), "lat_e4min"),
        54 * 60 * 10_000
    );
    assert_malformed_no_facts(&sentence(&gga("5360.0")));
    assert_malformed_no_facts(&sentence(&gga("5360.00001")));
}

#[test]
fn dbt_allows_for_how_sounders_print() {
    // Digits cut off: 1.9 ft is 0.579 m, sent as 0.5.
    assert_eq!(
        int_pred(&lifted("SDDBT,1.9,f,0.5,M,0.3,F"), "depth_mm"),
        500
    );
    // 1.851 m to the fathom, in the style of a real log.
    assert_eq!(
        int_pred(&lifted("IIDBT,034.25,f,010.44,M,005.64,F"), "depth_mm"),
        10_440
    );
    // Deep and shallow mix-ups are still refused.
    assert_malformed_no_facts(&sentence("SDDBT,34.25,f,10.90,M,5.71,F"));
    assert_malformed_no_facts(&sentence("SDDBT,34.25,f,10.44,M,6.10,F"));
    assert_malformed_no_facts(&sentence("SDDBT,5.0,f,5.0,M,5.0,F"));
}

#[test]
fn rmc_from_a_still_boat_keeps_its_position() {
    // From a Signal K sample log: the receiver leaves the course blank.
    let facts = lifted("GPRMC,200255.00,A,5310.81257,N,00525.70577,E,0.021,,160414,,,D");
    assert_eq!(
        int_pred(&facts, "lat_e4min"),
        (53 * 60 + 10) * 10_000 + 8126
    );
    assert_eq!(int_pred(&facts, "sog_milliknots"), 21);
    assert!(facts.iter().all(|f| f.pred != "cog_e1deg"));
    assert_malformed_no_facts(&sentence(
        "GPRMC,200255.00,A,5310.8,N,00525.7,E,0.0,x,160414,,,D",
    ));
}
