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
