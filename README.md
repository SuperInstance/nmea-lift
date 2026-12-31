# nmea-lift

Lift one already-delimited NMEA 0183 sentence into ground facts.

Accepted sentence ids: `GGA`, `DPT`, `DBT`. Any two-letter talker is accepted. The checksum is the XOR of the bytes between `$` and `*`.

Each accepted sentence gets an id such as `nmea1`. Every fact names that id. Units are integers:

- latitude and longitude: signed ten-thousandths of a minute
- depth: millimeters
- fix quality: the GGA quality digit

A bad checksum, an unknown sentence, or a malformed field produces a rejection and no facts.

This crate does not open a serial port, store facts in Quilt, or answer queries.
