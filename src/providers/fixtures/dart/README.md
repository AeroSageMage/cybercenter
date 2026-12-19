# NOAA DART pressure replay

Original data: [NOAA NCEI March 11, 2011 Japan Earthquake DART archive](https://www.ncei.noaa.gov/products/natural-hazards/tsunamis-earthquakes-volcanoes/tsunamis/recent-significant-events/japan-march-2011-earthquake-dart-summary)
for stations 21418, 21401, and 21413. Dataset citation:
National Oceanic and Atmospheric Administration (2005), Deep-Ocean
Assessment and Reporting of Tsunamis (DART), NOAA NCEI,
[doi:10.7289/V5F18WNS](https://doi.org/10.7289/V5F18WNS), accessed December 18, 2026.
Each station entry includes its original download URL, file digest,
location, and installation depth from the event table. Station depth is not
the same as the pressure-derived equivalent water column.

The March 11, 2011 05:00–12:00 UTC window is historical. Row fields are
seconds since 05:00 UTC, observation, fitted tide, and residual. Each of the
last three is a signed integer in units of 0.00001 m equivalent water column.
NOAA's supplied residual is retained rather than recalculated from rounded
values. Pairs of source 9999.00000 observation and residual values are
missing: these become null while the fitted tide remains. Sample cadence
varies; compare on exact UTC, not by interpolating or filling gaps. A pressure
residual does not specify local wave height or run-up. This is not a warning.

Save the original station texts as 21418.txt, 21401.txt, and 21413.txt, then
run with Python 3 from the repo root:

```sh
python3 tools/make_dart_replay.py INPUT_DIRECTORY src/providers/fixtures/dart/window.json
```

The script refuses changed file hashes. It ignores the rounded leading day
and uninterpreted trailing field. No imagery or NOAA algorithms are embedded.
