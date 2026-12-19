# ETOPO 2022 submarine canyons

[NOAA National Centers for Environmental Information (NCEI), ETOPO 2022,
15 arc-second surface elevation](https://www.ncei.noaa.gov/products/etopo-global-relief-model).
The widget reads paired fixed subsets of the model's N45W135 and N45W075
surface tiles. The effective coverage combines different source surveys;
this is a gridded relief model, not live depth or a chart for navigation.

| Section | W / E | S / N | Fixture range |
| --- | --- | --- | --- |
| Monterey Canyon | -122.80 / -121.68 | 36.28 / 37.08 | -3378 to +1301 m |
| Hudson Canyon | -74.15 / -71.65 | 38.65 / 40.60 | -2769 to +78 m |

Elevations are rounded meters relative to the EGM2008 geoid (EPSG:3855).
Horizontal coordinates use WGS84 (EPSG:4326). The two regions have different
horizontal scales; linked section profiles use the same true vertical
scale. Only the oblique terrain is vertically exaggerated. Each interactive
cell is the average of intersecting source cells, resampled to 144×112.
The geometric projection and lighting are display treatments, not extra
observations. No relative or local tidal correction is applied.

Run `/usr/bin/python3 tools/make_canyon_fixture.py
src/providers/fixtures/canyon_relief/etopo.bin` (GDAL and NumPy required).
Use `--tiles` to read locally downloaded NOAA GeoTIFFs. The file is `ET01`,
little-endian u16 width and height, then signed little-endian i16 elevations
in region/row/column order (north-up).
