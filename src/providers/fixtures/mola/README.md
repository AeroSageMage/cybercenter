# Mars Orbiter Laser Altimeter terrain sections

Source: Smith et al., Mars Global Surveyor MOLA Mission Experiment Gridded
Data Records, NASA Planetary Data System, dataset
MGS-M-MOLA-5-MEGDR-L3-V1.0. See the [MOLA dataset catalog](https://pds-geosciences.wustl.edu/missions/mgs/megdr.html).
The [16 pixels/degree directory](https://pds-geosciences.wustl.edu/mgs/mgs-m-mola-5-megdr-l3-v1/mgsl_300x/meg016/)
contains the elevation and count images and detached labels
(megt90n000eb.img/.lbl and megc90n000eb.img/.lbl). The reducer requires
the original image hashes and projection metadata.

The two unchanged grid excerpts cover the region around [Olympus Mons](https://planetarynames.wr.usgs.gov/Feature/4453)
(12–25° N, 219–233° E) and [Hebes Chasma](https://planetarynames.wr.usgs.gov/Feature/2402)
(4° S–2° N, 280–288° E). Edges are bounds; they are not sample centers.
The body-fixed planetocentric grid uses east-positive longitude and rows
from north to south. The source terrain datum is the modeled areoid, a
reference equipotential, not sea level. Counts are MOLA observations in the
same source cell. For a zero count, the accompanying height is supplied
by interpolation in the source, not discarded, and not a direct observation.
A pixel is a grid cell, not a point survey of a summit.

Run with Python 3; no Python astronomy or GIS packages are required:

```sh
python3 tools/make_mola_terrain.py DIRECTORY_WITH_IMAGES_AND_LABELS src/providers/fixtures/mola
```

MOL1 file structure: 4-byte magic, one-byte pixels per degree, then four
big-endian u16 values (global starting row, starting column, height,
width). Each north-to-south row stores eastward cells as signed big-endian
i16 meters followed by an unsigned big-endian u16 observation count. No
resampling or averaging was performed in the reduction. No NASA/USGS
visuals or trademarks are embedded, and no endorsement is implied.
