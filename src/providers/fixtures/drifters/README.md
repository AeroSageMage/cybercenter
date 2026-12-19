# NOAA Global Drifter Program: North Atlantic, 2012

Source: Elipot, S., Sykulski, A., Lumpkin, R., Centurioni, L., and Pazos, M.
(2022), [Hourly location, current velocity, and temperature collected from
Global Drifter Program drifters world-wide](https://doi.org/10.25921/x46c-3620),
v2.01, NOAA National Centers for Environmental Information. Accessed
2026-12-18 via [NOAA AOML ERDDAP](https://erddap.aoml.noaa.gov/gdp/erddap/info/drifter_hourly_qc/index.html).
This subset of the original product is licensed CC BY 4.0. No endorsement
or affiliation is implied.

The CSV is NOAA's exact query response (columns and units appear in the
first two rows). Retrieve it using `curl -fsSL "$(cat source-url.txt)"`
from this folder. Expected SHA-256:
`c15506319d934dd07df6710d8967098ef079f56f4a21ddc8c9e4a58f45426f90`.

Four NOAA identifiers (36300, 37658, 37663, 37702) share experiment code
6129. The subset covers Sep 22 through Oct 5, 2012 UTC, inclusive.
All four drogues were attached over this time range according to NOAA's
drogue-loss timestamps. Hourly coordinates and east/north velocities are
quality-controlled interpolated estimates, not the original irregular
position fixes or a current field across the ocean. The gap field is the
elapsed time between bracketing original fixes. Drifter 36300 has 15
unreported hours starting Sep 29 at 11 UTC; the others have all 336 hours.
No values are inferred across absent rows. Lat/lon describe the drifter,
not a parcel's forecast or a navigation layer.

## SPURS satellite comparison

The independent daily product is NOAA/NESDIS/STAR's [delayed-time sea-level
anomalies and geostrophic currents, `noaa_sla_dt`](https://oceanwatch.pifsc.noaa.gov/erddap/griddap/noaa_sla_dt.html).
Its catalog permits free reuse. The packed subset records sea-level anomaly
relative to the DTU15 mean sea surface (m) and the published absolute zonal
and meridional geostrophic velocities (m/s). It covers 14 UTC dates,
21.125–28.875° N and 319.125–328.875° E at 0.25° cell-center spacing.
The CSV SHA-256 is `bceffdebb38fd287456fe2a5d5d14264adda7c29c0823f5718312c7a69eede85`.
The exporter checks the axes, dates, units and finite values. The zlib stream
starts with SLA1 then three signed little-endian 16-bit values per cell
scaled by 10,000 in SI, in date/latitude/longitude order.

Download the pinned query and regenerate from the repository root:
```sh
curl -g -fSL --compressed "$(cat src/providers/fixtures/drifters/spurs-source-url.txt)" -o spurs-grid.csv
python tools/make_spurs_grid.py spurs-grid.csv src/providers/fixtures/drifters/spurs-grid.zlib
```

The paired vector diagram averages both sources over the same available
buoy hours for that UTC day. At each supplied buoy position the comparison
uses the nearest same-date satellite grid cell, not an independent satellite
measurement for that hour. Missing buoy hours aren't filled; the paired
count appears alongside the result. A heading difference is not shown when
either mean vector is below 0.02 m/s. Differences don't establish which
source is right, why they differ, or future motion.

Two of the drifters (36300 and 37658) are explicitly listed in the
[SPURS R/V Knorr cruise report deployment table](https://salinity.oceansciences.org/docs/2012_Knorr_Cruise_Report-compressed.pdf#page=88).
The records used here begin five days later. The map shows only this
archive footprint, not the entire study region or live circulation.
