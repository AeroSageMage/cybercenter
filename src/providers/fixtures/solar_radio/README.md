# Wind/WAVES RAD2 solar radio archive

Two 111-minute slices (minute starts inclusive): 2024-05-15 10:15–12:05
UTC and 2024-05-11 01:00–02:50 UTC. Data are from the
[Wind/WAVES RAD2 Level 2 dataset](https://spase-metadata.org/NASA/NumericalData/Wind/WAVES/RAD2/L2/PT16S),
NASA Goddard SPDF/CDAWeb, via the public NASA HDRL HelioCloud mirror.
Acknowledgment: Wind/WAVES Investigation, Karine Issautier (LIRA,
Observatoire de Paris-PSL, CNRS) and Keith Goetz (University of Minnesota),
and NASA Goddard CDAWeb. NASA heliophysics data are CC0 per the dataset
metadata. This is not the interpolated one-minute `WI_H1_WAV` product.

| Original CDF, v01 | SHA-256 |
| --- | --- |
| [wi_l2_wav_rad2_20240515_v01.cdf](https://gov-nasa-hdrl-data1.s3.amazonaws.com/spdf/cdaweb/data/wind/waves/rad2_l2/2024/wi_l2_wav_rad2_20240515_v01.cdf) | `623206178f7c1537eeafff1f30745a731f66e3e52541147b5843f359996fb8e4` |
| [wi_l2_wav_rad2_20240511_v01.cdf](https://gov-nasa-hdrl-data1.s3.amazonaws.com/spdf/cdaweb/data/wind/waves/rad2_l2/2024/wi_l2_wav_rad2_20240511_v01.cdf) | `e98abd504631e9370699b8347262f8ef96a850ed1eb2023e196348c90bbfd32b` |

The exported cell is the median of valid positive `PSD_V2_S` receiver power
values (S antenna, before antenna calibration, in V²/Hz) with quality flag 3
and linear sweep mode 2, on the 256 original nominal 50 kHz-spaced channels.
`TIMING_S` is added to the CDF `Epoch` before assigning each channel's
observation to its UTC minute. The per-cell count refers to these source
observations, not fitted or interpolated points. Cells with no observations
have count zero and are not plotted. No conversion to solar flux is made.

Relative scale: `10 log10(median / BACKGROUND_S)`, where
`BACKGROUND_S` is the file's published daily 1% receiver background for that
channel. Same color limits across captures: 0 to +18 dB relative, or
1e-15 to 1e-11 V²/Hz absolute (logarithmic). Color clips; the readout doesn't.
The [NASA CDAW Type II catalog](https://cdaw.gsfc.nasa.gov/CME_list/radio/waves_type2.html)
is a separate annotation (May 15: 10:37–11:38 UTC; May 11: 01:33–06:29 UTC,
continuing beyond the replay). It uses Wind and STEREO; the receiver view
neither identifies each feature nor validates the full catalog bounds.

May 15 contains 104,016 observations, with all 28,416 minute/channel cells
populated. At 11:15 UTC, 3.625 MHz is 7.593e-14 V²/Hz (+13.3 dB, 3
samples). At 11:23 UTC, the lower 3.225 MHz channel reaches 2.789e-14 V²/Hz.
These are receiver observations, not a fitted drift path. May 11 contains
96,301 observations, with 2,043 missing cells: all channels from 01:07
through 01:13 UTC and some at 01:14.

Recreate with Python, NumPy and cdflib. Place the two CDFs above under their
original filenames. The script checks both archive SHA-256 and CDF checksums:

```sh
python tools/make_solar_radio_fixture.py path/to/raw src/providers/fixtures/solar_radio
```
