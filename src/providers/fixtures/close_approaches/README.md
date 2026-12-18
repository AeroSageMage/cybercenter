# JPL Earth close-approach snapshots

Unmodified responses from the [NASA/JPL SBDB Close-Approach Data API](https://ssd-api.jpl.nasa.gov/doc/cad.html),
version 1.5, retrieved 2026-12-18 UTC.

- `approaches.json`: `body=Earth&date-max=%2B21&dist-max=0.05&sort=date&limit=120&diameter=true&fullname=true`
- `apophis.json`: `des=99942&body=Earth&date-min=2029-04-12&date-max=2029-04-15&dist-max=0.05&diameter=true&fullname=true`

These are trajectory-model summaries, not observations of a pass. JPL's
calendar times are TDB and distances are from Earth's center. The distance
range is the published 3-sigma interval, not an estimate of impact likelihood.
The separate Apophis reference must not appear as an upcoming event in the
21-day window. Blank diameters are unknown, not zero.
