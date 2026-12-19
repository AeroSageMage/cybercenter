# Cassini UVIS ring solar occultation replay

Source: Jarmak, S.G., Becker, T.M., and Colwell, J.E. (2023),
[Saturn Ring System Solar Occultations Observed by Cassini UVIS](https://doi.org/10.17189/1523014),
NASA Planetary Data System Ring-Moon Systems Node. Direct
[table and XML label directory](https://pds-rings.seti.org/pds4/bundles/cassini_uvis_solarocc_beckerjarmak2023/cassini_uvis_solarocc_beckerjarmak2023/data/);
both filenames start with `uvis_euv_2008_111_solar_time_series_ingress`.
This is product version 1.1. Jarmak et al. (2022) describe the reduction
[here](https://doi.org/10.1016/j.icarus.2022.115237).

The replay uses all 1,811 rows of this ingress at the published precision of
six fields. The observation label says 2008-04-20 20:19:52.502 to
20:50:01.502 UTC; the numeric time in each row is **observed midpoint,
TDB seconds from J2000**, not UTC or time at the ring intercept.
The measured radial span is 83,839.116 to 206,102.455 km, with ring opening
angle 7.36°. Inside that inner radius the observation gives no coverage.
The solar diameter projected radially is 260.363–448.885 km; finer sample
spacing does not establish finer physical resolution.

Stored transparency values are background-corrected EUV ratios as defined
by the PDS label, not photometric color or particle density. Normal optical
depth is the separate published value, not one minus transparency. In the
original table some transparency values exceed 1, and some normal depths
are negative. Reported zero transparency is not a missing row and must not
be converted to infinite depth; the source's highest detectable normal depth
is 0.99935. All rows in this replay have note flag 0. The radius profile
does not measure azimuthal structure. Illustrating an annulus with it does
not turn it into a Cassini photograph.

Reproduce the packed data with the original `.tab` and the matching
`.xml` downloaded from the directory above:
```sh
python3 tools/make_saturn_uvis_fixture.py \
    uvis_euv_2008_111_solar_time_series_ingress.tab \
    uvis_euv_2008_111_solar_time_series_ingress.xml \
    src/providers/fixtures/saturn_uvis/2008-111-ingress.cuv
```
The packer checks the pinned source hashes. The computed fixture SHA-256 is
`639f1ffcdc317df801f64170ef1b3b1bfe7920ce568bc7e99f5a2ab40c8cabc1`.
Format: ASCII magic `CUV1`, little-endian u16 row count, followed by each
row as i64 TDB microseconds, u32 radius in meters, u32 projected solar
diameter in meters, i32 transparency x 1000, i32 optical depth x 100000, and
u8 note flag. No photometric assets are bundled or endorsement implied.
