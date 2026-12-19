# NASA/GSFC eclipse path predictions

Eclipse Predictions by Fred Espenak, NASA's GSFC.

Eclipse map/figure/table/predictions courtesy of Fred Espenak,
NASA/Goddard Space Flight Center, from eclipse.gsfc.nasa.gov.

Source tables, with acknowledgment and model limitations on each page:

* [2027 Feb 06 annular](https://eclipse.gsfc.nasa.gov/SEpath/SEpath2001/SE2027Feb06Apath.html)
* [2027 Aug 02 total](https://eclipse.gsfc.nasa.gov/SEpath/SEpath2001/SE2027Aug02Tpath.html)
* [2024 Apr 08 total](https://eclipse.gsfc.nasa.gov/SEpath/SEpath2001/SE2024Apr08Tpath.html)

The [NASA/GSFC reproduction statement](https://eclipse.gsfc.nasa.gov/SEpubs/copyright.html)
requests the source credit above. Original figures or other images are
not included. No NASA endorsement is implied.

The JSON stores exact published UT time and duration as tenths of seconds,
signed WGS84 coordinates as tenths of arcminutes, width as tenths of a
kilometer, and apparent Moon-to-Sun diameter ratio in thousandths. For timed
path rows there are 120 seconds between samples. Untimed endpoints and
missing limit coordinates remain null. GE (greatest eclipse) and GD
(greatest duration) are independent source rows, neither supplies an
apparent diameter ratio. Ratio is not percent obscured. This data describes
a modeled **central** path, not where a partial eclipse can be seen, an
instantaneous shadow mask, or advice for planning local viewing.

To reproduce using Python 3 only, save the linked source HTML as
`2027Feb06A.html`, `2027Aug02T.html`, and `2024Apr08T.html` in a directory:

```sh
python3 tools/make_eclipse_path.py DIRECTORY src/providers/fixtures/eclipse/paths.json
```

The helper checks source HTML SHA-256 values and refuses a changed table.
