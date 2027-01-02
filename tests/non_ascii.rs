//! A character of more than one byte in a position field used to panic.

use nmea_lift::{lift_sentence, xor_checksum, Lifted, Reject};

#[test]
fn a_non_ascii_position_is_rejected_and_does_not_panic() {
    for payload in [
        "GPGGA,123519,48é7.038,N,01131.000,E,1,08,0.9,545.4,M,46.9,M,,",
        "GPGGA,123519,😀,N,01131.000,E,1,08,0.9,545.4,M,46.9,M,,",
        "GPRMC,123519,A,4é07.038,N,01131.000,E,022.4,084.4,230394,003.1,W",
        "GPRMC,123519,A,4807.038,N,01é31.000,E,022.4,084.4,230394,003.1,W",
    ] {
        let line = format!("${payload}*{:02X}", xor_checksum(payload));
        assert!(
            matches!(
                lift_sentence("nmea1", &line),
                Lifted::Rejected(Reject::Malformed(_))
            ),
            "{line}"
        );
    }
}
