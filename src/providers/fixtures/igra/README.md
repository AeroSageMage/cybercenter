# Quillayute, Washington: two NOAA IGRA 2.2 soundings

Source: NOAA National Centers for Environmental Information,
[Integrated Global Radiosonde Archive](https://www.ncei.noaa.gov/products/weather-balloon/integrated-global-radiosonde-archive),
[station USM00072797 ZIP](https://www.ncei.noaa.gov/pub/data/igra/data/data-por/USM00072797-data.txt.zip)
and [fixed-column format](https://www.ncei.noaa.gov/pub/data/igra/data/igra2-data-format.txt).
The two files are verbatim extracts of the station record, including original
header, data row order, flags and trailing whitespace. The archive is rolling.

- 2021-06-24 12:00 UTC nominal, release 11:05 UTC, 222 rows.
- 2021-06-28 12:00 UTC nominal, release 11:05 UTC, 287 rows.
- Archive copy seen: 92,134,540 B; SHA-256
  `386a8f6cb8c3f4aeefe320f8c00a47151bed124605de3d5a5e27005754f641ef`.
- Run `python3 tools/make_igra_quillayute.py USM00072797-data.txt.zip src/providers/fixtures/igra`
  to verify each block digest and extract the matching original bytes.

June 24 is an individual pre-event sounding, not a climatology.
June 28 is during the [Pacific Northwest heat event](https://airs.jpl.nasa.gov/resources/228/nasas-airs-tracks-record-breaking-heat-wave-in-pacific-northwest/).
Reported temperature at 850 hPa was 14.9 °C on June 24 and 29.3 °C on June 28.
The latter flight has 14 consecutive low-level records with the temperature
and dew point depression removed by archive quality control; winds remain.
The 12:00 cycle and 11:05 release are distinct. These ascent records are
not daytime highs, interpolated forecasts, or simultaneous vertical snapshots.
