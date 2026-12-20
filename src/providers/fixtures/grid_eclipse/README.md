# Eclipse Grid Replay: EIA-930 reported observations

The [Hourly Electric Grid Monitor](https://www.eia.gov/electricity/930-content/about.html)
publishes average MW at hour-ending timestamps, not instantaneous readings at
the clock tick. This extract uses reported (not adjusted, imputed or forecast)
fields from the [January–June 2024 balance archive](https://www.eia.gov/electricity/gridmonitor/sixMonthFiles/EIA930_BALANCE_2024_Jan_Jun.csv).
EIA distributes its data for [public-domain reuse](https://www.eia.gov/about/copyrights_reuse.php);
credit the U.S. Energy Information Administration. The retrieved archive
SHA-256 is `26768c495c3ba987e29d79df2e40d4e741f9dbcff086f53c12ff774465756a10`.

* Balancing authorities: ERCOT (`ERCO`, CDT, UTC−05:00) and California ISO
  (`CISO`, PDT, UTC−07:00). Use the reported local hour ending (HE 24 is
  the next local midnight). Pair April 8 and April 1, 2024 by region and
  **local hour ending**. April 1 is a weekday comparison, not a weather-matched
  baseline or an estimate of what April 8 would have been without an eclipse.
* All 96 original hour timestamps and all eight displayed fuel columns are
  retained exactly, including signed values. For example, ERCOT petroleum
  is blank in the archive, not zero; California coal is reported as zero.
  The source's unknown fuel column is blank in all 96 rows and is noted
  separately, not silently added to Other. Signed net interchange follows EIA:
  negative is net imports, positive is net exports. These are aggregate
  balancing-authority measurements; columns do not describe plant or line
  flows. Do not interpret Other as battery power.
* ERCOT solar falls from 12,289 MW in the hour ending 13:00 CDT to 3,397 MW
  in the hour ending 14:00 CDT on April 8. Reported gas increases from 20,191
  to 26,446 MW over those two hours. California's hour ending 13:00 PDT
  reports 9,276 MW solar vs 11,816 MW on April 1. These are reported hourly
  changes, not estimated losses, warning thresholds or outage analytics.
* Amber shading marks the range of whole hourly slots that overlap regional
  eclipse periods. It is not a physical shadow overlay or a claim that the
  whole slot was affected. See [EIA's event analysis](https://www.eia.gov/TODAYinENERGY/detail.php?id=61824)
  for Texas (observed solar decline starting at 12:20 CDT; eclipse ended at 15:07 CDT) and the [California ISO post-analysis](https://www.caiso.com/documents/april-2024-eclipse-post-analysis-report.pdf)
  for California (10:05–12:30 PDT across major solar areas).

Recreate the extract from the downloaded EIA CSV:

```sh
python tools/make_grid_eclipse_fixture.py EIA930_BALANCE_2024_Jan_Jun.csv src/providers/fixtures/grid_eclipse/reported.csv
```
