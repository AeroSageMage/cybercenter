# Apollo Heat Flow Experiment daily temperature replay

The NASA PDS Geosciences Node [Apollo 15 and 17 Heat Flow Experiment archive][archive]
publishes the reduced split gradient-bridge temperatures. This fixture uses probe
1 at each site and all 60 common UTC dates from 1973-04-01 through 1973-05-30.

Products `a15p1f1_split`, `a15p1f2_split`, `a17p1f1_split`, and
`a17p1f2_split` come from the [PDS split directory][split]. Retrieve the
original `.tab` and `.xml` for each product. The [PDS sensor-position
table][geometry] defines the measurement depths:

| Site | TG11A | TG11B | TG12A | TG12B |
| --- | ---: | ---: | ---: | ---: |
| Apollo 15 probe 1 | 35 cm | 84 cm | 91 cm | 139 cm |
| Apollo 17 probe 1 | 130 cm | 177 cm | 185 cm | 233 cm |

The CSV records each sensor's median of accepted measurements, in kelvins, by
Earth-received UTC date. Each probe's upper and lower bridges have separate
accepted/excluded counts. Clock alignment across missions is at UTC-day
resolution; the source samples are not asserted to be simultaneous.
Flag 2 (ambiguous correction) excludes eight Apollo 15 upper-bridge records:
April 12 (1), April 28 (2), May 12 (2), and May 27 (3). All four bridges
have at least 21 accepted samples on every included date.

The split product uses the PDS reprocessing team's differential-temperature
corrections. The Apollo 15 upper bridge (TG11A/B) warrants special caution:
the [PDS corrections discussion][corrections] identifies that bridge as
particularly affected by erroneous negative differential values in the original
input; the reversal is not unique for some records. An [independent study][study]
also documents unusual behavior in the older Apollo 15 TG11 series for
1971–1974. That earlier series is not the same release as the corrected PDS
split file. Treat the reported shallow excursions as recovered instrument
readings, not as a quantitative comparison of lunar heating at the two sites.

Measurements are discrete in depth, not interpolated soil temperature,
heat flow, or a laboratory comparison under controlled conditions.
The selected days are a replay window inside a much longer archive.
Readings and counts in the fixture are deterministic and reproducible:

```sh
python3 tools/make_apollo_hfe_fixture.py DIRECTORY_WITH_PDS_TABLES_AND_LABELS \
  src/providers/fixtures/apollo_hfe/daily-probe-1-1973.csv
```

[archive]: https://pds-geosciences.wustl.edu/lunar/urn-nasa-pds-a15_17_hfe_concatenated/
[split]: https://pds-geosciences.wustl.edu/lunar/urn-nasa-pds-a15_17_hfe_concatenated/data/split/
[geometry]: https://pds-geosciences.wustl.edu/lunar/urn-nasa-pds-a15_17_hfe_concatenated/document/bundle_documentation.md#thermometer-positions
[corrections]: https://pds-geosciences.wustl.edu/lunar/urn-nasa-pds-a15_17_hfe_concatenated/document/bundle_documentation.md#bitflip-error
[study]: https://doi.org/10.1029/2018JE005579
