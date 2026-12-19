# NASA Kepler Q2 transit photometry

Public spacecraft photometry produced by the NASA Kepler mission and obtained
from the Mikulski Archive for Space Telescopes (MAST/STScI):

- [TrES-2 b (KIC 11446443)](https://archive.stsci.edu/pub/kepler/lightcurves/0114/011446443/kplr011446443-2009259160929_llc.fits)
- [Kepler-10 b (KIC 11904151)](https://archive.stsci.edu/pub/kepler/lightcurves/0119/011904151/kplr011904151-2009259160929_llc.fits)

Both are Kepler Q2 long cadence (~29.4 min integrations), Data Release 25.
TIME is BKJD (BJD_TDB − 2,454,833). Orbital periods and reference midpoints
are from matching DR25 KOI solutions in the NASA Exoplanet Archive
([TrES-2 b](https://exoplanetarchive.ipac.caltech.edu/overview/TrES-2%20b),
[Kepler-10 b](https://exoplanetarchive.ipac.caltech.edu/overview/Kepler%2010b)).
The Kepler-10 b epoch is BKJD 131.575. The outline uses approximate transit
duration, planet/star radius ratio and impact parameter from the same archive;
it is a schematic, not an image or an independent fit.

Keep only finite pipeline-corrected PDCSAP_FLUX with SAP_QUALITY zero;
normalize each star by its own Q2 median at least two hours from the
target planet's nominal midpoint. Retain measured cadences within ±4 hours
of each nominal midpoint when at least 10 good cadences survive in that
window. Other sources of variation, including any other planets in the
aperture, are not modeled or removed. Each chart uses 24 non-overlapping
20-minute bins and reports their medians and sample counts. Missing bins are
uncolored and not connected. Plot bounds are fixed per target; actual
selected bin values are shown independently of the drawing bounds.

Regenerate with Python, Astropy and NumPy:
`python tools/make_kepler_transit_fixture.py ./download-directory src/providers/fixtures/transit/kepler-q2.bin`
