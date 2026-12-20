# Aerosol Prism: archived AERONET observations

Source: NASA AERONET Version 3 Direct Sun, quality-assured AOD Level 2.0,
all points. Public-domain data from the International AERONET Federation
([data usage and attribution guidelines](https://aeronet.gsfc.nasa.gov/data_usage.html)).
We thank Pawan Gupta and Elena Lind for establishing and maintaining GSFC
and Wallops, and Olga Mayol-Bracero for establishing and maintaining
Cape San Juan, as credited in the original captures.

The rack shows dimensionless AOD at nominal 440, 500, 675, 870 and 1020 nm.
The receipt shows the source's dimensionless 440–870 nm Ångström exponent
(AE), which describes how optical depth depends on wavelength. It is not
recalculated from the five bars. Ratio mode divides each observed band
by the same sample's positive 500 nm value; otherwise the ratio is blank.
Negative source values, if present, are not missing markers; the frozen
AOD fixture here contains no negative values. A source `-999` is blank
per field. No UTC time bins or interpolation were added. Time clicks
select the nearest original report within six minutes or show no report.

The two known regional events are context from independent descriptions,
not individual aerosol type identifications from the spectrum:
[NASA GMAO June 2023 smoke](https://gmao.gsfc.nasa.gov/science-snapshots/exceptional-wildfire-smoke-across-canada-inundates-the-northeastern-united-states/)
and [NASA June 2020 dust event overview](https://ntrs.nasa.gov/api/citations/20240005059/downloads/Colarco%20UPR%20Dust%20Forecasting.pdf#page=11).
The reference is fixed and clearly dated independently from the cursored
series. The three examples are illustrative comparisons near 1.8 AOD at
500 nm, not representative statistics or simultaneous observations.
The data do not establish ground-level air quality, aerosol mass, source
apportionment, or chemical composition.

## Reproduce

Download each response from the
[AERONET V3 Data Service](https://aeronet.gsfc.nasa.gov/print_web_data_help_v3.html)
at `https://aeronet.gsfc.nasa.gov/cgi-bin/print_web_data_v3`.
Use `site=<site>&year=...&month=...&day=...&year2=...&month2=...&day2=...&AOD20=1&AVG=10&if_no_html=1`,
with the ranges below; save each as `<site>.csv`. The export retains just
the indicated UTC dates. Provider reprocessing can change future downloads.

| Site | Download dates | Export date | Rows | Original SHA-256 |
|---|---|---|---:|---|
| GSFC | 2023-06-05 to 2023-06-08 | 2023-06-06 | 71 | `bd39d50dad3259183fe8191e25ca79e20f7ad105ef6999ea571b4f71f75f366d` |
| Wallops | 2023-06-05 to 2023-06-08 | 2023-06-06 | 105 | `ba721bc8b7d12e4b50b90a0b10237cae440d3bd06d3e14e062f0eddf5cd63a6e` |
| Cape_San_Juan | 2020-06-20 to 2020-06-26 | 2020-06-22 | 77 | `b4a767a47941be8b2554bfc5563933362865295cbb0bf7d857d6ad03d7e56601` |

```sh
python tools/make_aerosol_prism_fixture.py RAW_CSV_DIRECTORY src/providers/fixtures/aerosol_prism/direct-sun.csv
```
