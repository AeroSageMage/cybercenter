# Perseverance RIMFAX, Jezero, Sol 909 display replay

Source: NASA Planetary Data System Geosciences Node [Mars 2020 RIMFAX
Browse products][browse]. Sol 909, shallow traverse sounding browse, product v1.0.
The horizontal scale is distance traveled along the traverse; the vertical
scale is the two-way delay **as plotted on the topographically shifted browse
image**, not depth below the surface and not unshifted antenna delay.

The included raster is a small display-space derivative, approximately 0–150 m
and 10–290 ns mapped against the marked ticks in the corresponding annotated
PNG. It is not the calibrated numeric product. Each tile stores two four-bit
display values: its central image tone and the RMS of gray-level deviations from
the image midpoint over that tile. These are visualization controls, not
estimates of power, material properties, or layer boundaries. No geology is
drawn over the observations; the curtain merely orients the image.

Rebuild from official files `rimfax_browse_00909.png` and
`rimfax_abrowse_00909.png` in the linked directory:

```sh
python3 tools/make_rimfax_browse_fixture.py rimfax_browse_00909.png \
  rimfax_abrowse_00909.png src/providers/fixtures/rimfax/sol-00909.rf09
```

The script pins both hashes, checks axis registration, and writes RF09 magic,
two little-endian u16 dimensions, and a zlib-compressed row-major byte raster.
[Product label][label] and [data specification][sis] give source provenance.

[browse]: https://pds-geosciences.wustl.edu/m2020/urn-nasa-pds-mars2020_rimfax/browse_radargram/2023/
[label]: https://pds-geosciences.wustl.edu/m2020/urn-nasa-pds-mars2020_rimfax/browse_radargram/2023/rimfax_browse_00909.xml
[sis]: https://pds-geosciences.wustl.edu/m2020/urn-nasa-pds-mars2020_rimfax/document/rimfax_cdr_sis.pdf
