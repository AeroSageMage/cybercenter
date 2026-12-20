# NOAA buoy 46026 spectrum replay

Two finite windows of measured variance spectral density from NOAA National
Data Buoy Center station [46026](https://www.ndbc.noaa.gov/station_page.php?station=46026),
off San Francisco. Samples come from the rolling real-time NOAA files,
downloaded and frozen on December 19, 2026. These fixtures are offline
observations, not coastal measurements, navigational advice, or a forecast.

- Wind-wave comparison: December 3 00:00 through December 5 00:00 UTC
  (end exclusive), 94 spectra. At the December 4 01:40 UTC reference the
  peak bin is 0.150 Hz (6.67 s), 5.630 m²/Hz; the separate exact-time NOAA
  summary reports 2.3 m wind waves at 6.7 s and 1.3 m swell at 11.4 s.
- Long-period comparison: December 18 00:00 through December 19 22:00 UTC
  (end exclusive), 91 spectra. At 20:40 UTC on December 19 the peak bin is
  0.058 Hz (17.24 s), 17.800 m²/Hz; the exact-time summary reports 3.3 m
  swell at 17.4 s and 0.4 m wind waves at 3.7 s.

The measured bins have irregular frequency spacing and retain their
centers from 0.033 through 0.485 Hz. A period label is 1 / frequency;
the density is still per Hz. The 46 values in each row are neither wave
heights nor integrals. Zero values are observations, not missing records.
Raw `Sep_Freq` 9.999 is missing, not a usable division. The cutoff is
NOAA's approximate partition. The published wave summary is joined
**only** on the identical UTC timestamp: just 18 and 4 rows align. No
nearest-time matching, inferred components, or renormalization.

`sources.csv` records both URLs and SHA-256 hashes of the frozen originals.
To reproduce from those exact original files:

```sh
python tools/make_wave_spectrum_fixture.py /path/to/originals src/providers/fixtures/wave_spectrum
```

- [NOAA NDBC raw spectrum format](https://www.ndbc.noaa.gov/data_spec.shtml)
- [NOAA NDBC measurements and units](https://www.ndbc.noaa.gov/faq/measdes.shtml)
