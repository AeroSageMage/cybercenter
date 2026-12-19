# Commercial vessel records (preflight)

- Live source: [Kystdatahuset Open API](https://kystdatahuset.kystverket.no/ws/swagger/index.html),
  [Kystverket license and coverage](https://www.kystverket.no/en/sea-transport-and-ports/ais/access-to-ais-data/).
  Attribute Kystverket, Norwegian Coastal Administration, under its published NLOD open-data terms.
  `kystverket-cargo.json` is a commercial-only subset of a successfully obtained public GeoJSON
  response at 2026-12-19 09:31:30 UTC. It preserves 30 vessels from three broad sectors,
  with up to 64 positions each and no destinations. Fixes inside each live linestring do not carry
  individual timestamps. The API is not a global service; silence means no report available here.
  SHA-256 of original response: `ba19600a9320ccb8bac701e1be999da87d8db759698935c872cbb21339625efc`.
- U.S. replay source: NOAA Office for Coastal Management/USCG [AIS bulk archive](https://noaaocm.blob.core.windows.net/ais/csv2/csv2025/index.html).
  Source file `ais-2025-01-15.csv.zst`; retrieved byte range 0–2999999 inclusive, SHA-256
  `76815b78c15d7d74965ff688b32aa4abc9fba780f8e2b810fc130a8a574878a6`.
  `tools/select_ocean_ais_noaa.py` decompresses the readable prefix, discards the last partial row,
  then selects reported cargo/tanker tracks from Southern California and the New York Bight up to
  00:20 UTC. This is a bounded replay sample, not a coverage claim or vessel count. AIS positions
  are reported, identities/categories can be stale or erroneous, and neither source is for navigation.

Shaded land: Natural Earth 1:10m land, v5.1.1, public domain,
[download and metadata](https://www.naturalearthdata.com/downloads/10m-physical-vectors/10m-land/).
Use `tools/make_ocean_cargo_coasts.py` with the published `ne_10m_land.zip`
and the destination `coasts.txt` (PyShp and Shapely required). Geometries are
clipped and simplified for display; these are not nautical charts.

## Annual transit layer

`ocean-lanes.bin` is a reduced **all-vessel** historical observation product,
from NOAA Office for Coastal Management, BOEM and USCG:
[AIS Vessel Transit Counts 2023](https://www.fisheries.noaa.gov/inport/item/73063)
and [AIS Vessel Transit Counts 2024](https://www.fisheries.noaa.gov/inport/item/75938).
A source count records how often a reconstructed AIS track crosses, starts,
or ends in a 100 m projected cell. It is not a unique vessel count. Each color
bin keeps the maximum valid source-cell count in the bin, not a bin-wide sum.
The source cells attaining the peak may differ between years. No valid source
cell means missing, not a measured zero; coverage and recording can change.

Regenerate with `/usr/bin/python3 tools/make_ocean_lane_fixture.py
src/providers/fixtures/ocean_ais/ocean-lanes.bin` (GDAL and NumPy). The script
reads bounded windows from the original NOAA cloud-optimized GeoTIFFs.
The output starts with `AIS1`, four little-endian u16 fields (width, height,
number of years, number of coasts), then little-endian u32 counts in
year/coast/row/column order; 0 is no valid source cell. Because NOAA's
[map service](https://coast.noaa.gov/arcgismc/rest/services/marinecadastre/AISVesselTransitCounts2023/MapServer)
declares 3857, the exporter uses spherical Web Mercator rather than inferring
an ellipsoidal Mercator from the legacy GeoTIFF metadata.

## Gulf of Finland

Fintraffic Digitraffic [open marine AIS](https://www.digitraffic.fi/en/marine-traffic/)
is [CC BY 4.0](https://www.digitraffic.fi/en/terms-of-service/). Positions were
taken from `https://meri.digitraffic.fi/api/ais/v1/locations` at source snapshots
16:24:25 and 16:26:25 UTC on December 19, 2026 and joined by MMSI to
`https://meri.digitraffic.fi/api/ais/v1/vessels`. The reduced
`baltic-capture.json` contains 38 moving cargo/tanker contacts with real
positions in both source snapshots. It retains public name/class and usable
dimensions, position, absolute report time, speed, course and heading; other
fields are discarded. The two snapshots are a brief archive, not a traffic
count. Run `python tools/make_baltic_ais_fixture.py vessels.json first.json
second.json src/providers/fixtures/ocean_ais/baltic-capture.json` to regenerate;
download with gzip enabled and the app's `Digitraffic-User` header.

Live position reports are filtered to fresh commercial Class A contacts.
The Finnish map shows observed fixes from this app session, never projected
course extensions or archived tracks labeled as live. It retains at most 30
minutes and 32 points per contact, with no connection across a gap over
five minutes. Missing or unavailable reports are not evidence of clear water.
