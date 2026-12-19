# NOAA/NSIDC Sea Ice Index v4: paired ice maps and extent replay

Source: [NOAA/NSIDC Sea Ice Index v4, G02135](https://nsidc.org/data/g02135/versions/4).

- Concentration cells for May 1, 2023 and September 16 in 2012 and 2023 are preserved from original
  25 km GeoTIFFs. Projection is NSIDC Sea Ice Polar Stereographic North
  (EPSG 3411) and South (EPSG 3412), in meters. Each encoded value 0–1000
  is tenths of one percent. Pole hole, coastline, land and missing status
  are separate categories; below 15% is not a reliable ice concentration.
- The two calendar-year series are the published daily extent (million
  square kilometers) and reported missing-area field for 2012 and 2023.
  Extent is read from the official table, not estimated by counting equal
  projected pixels or inferred from one snapshot. Maps only exist for
  the three labeled snapshot dates, not for every day of the extent replay.
- The optional display reference is calculated from the published raw daily
  records for the same month and day in 1981–2010; use only rows with an
  observed extent and zero reported missing area. Quantiles are nearest-rank
  and the midpoint is the sample median. The usable-year count is preserved.
  This is its own reproducible calendar reference, not the official NSIDC
  smoothed climatology. February 29 has fewer contributing years.

Download the CSVs and GeoTIFFs in the [Sea Ice Index archive][archive], name the
daily tables `N-extent-v4.csv` and `S-extent-v4.csv`, and name the May
1 GeoTIFFs `N-20230501-v4.tif` and `S-20230501-v4.tif`. Name the September
files similarly for each hemisphere and year. Run:

```sh
python3 tools/make_polar_ice_fixture.py INPUTS src/providers/fixtures/polar_ice
python3 tools/make_polar_ice_fixture.py --september-only INPUTS src/providers/fixtures/polar_ice
```

The TIFF pixel values are read as unsigned little-endian 16-bit, before
applying any palette. PICE stores an independently zlib-compressed grid
descriptor and row-major unsigned little-endian values without downsampling.

[archive]: https://nsidc.org/data/seaice_index/data-and-image-archive
