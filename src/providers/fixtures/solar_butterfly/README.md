# Solar Butterfly replay: NASA Marshall

The values are from David H. Hathaway's [NASA Marshall Sunspot Database](https://solarscience.msfc.nasa.gov/greenwch.shtml),
using the original [numeric butterfly diagram](https://solarscience.msfc.nasa.gov/greenwch/bflydata.txt).
The archive credits the Royal Greenwich Observatory, USAF Solar Optical Observing
Network, and NOAA. The published derived table already scales reported areas after
1976 by 1.4; no additional adjustment is applied. The Sunspot Database page was
last updated 2017-03-23. This is a historical replay, not a current condition.

There are 1,907 Carrington rotations, numbered 275–2181, each with 50
equal-area bins in sine of heliographic latitude. The index increases from
south to north. That order cross-checks against NASA's [monthly southern series](https://solarscience.msfc.nasa.gov/greenwch/sunspot_area_south.txt)
and [monthly northern series](https://solarscience.msfc.nasa.gov/greenwch/sunspot_area_north.txt):
approximate yearly aggregates independently correlate above 0.998 with their
respective hemisphere. These aggregates are for the orientation check only.
Area units are millionths of a solar hemisphere, not number of spots. A zero
is a zero in this derived archive; the table does not provide bin-level
observation coverage. It does not prove the Sun was spotless at that time.

To reproduce from the repository root:
```sh
curl -fsSL https://solarscience.msfc.nasa.gov/greenwch/bflydata.txt -o bflydata.txt
python3 tools/make_butterfly_fixture.py bflydata.txt src/providers/fixtures/solar_butterfly/solar-butterfly.cbf
```
Original SHA-256: `5c9c2010bcdf014596613c54f912b22ad42d62c8b952e2da38348386cf04b30e`.
Packed SHA-256: `4ba4fecb9d10db099b4fedea7d450c5794c007a015e17b804220f06c3e4def00`.
Only the numeric values were repacked: ASCII magic `CBF1`, little-endian
unsigned 16-bit first rotation / count / bin count, then unsigned 16-bit
values in rotation-major order. NASA's chart artwork is not bundled.
