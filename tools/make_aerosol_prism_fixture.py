"""Extract unaveraged NASA AERONET V3 direct-sun L2.0 point measurements."""
import csv
import sys
from datetime import time
from decimal import Decimal
from pathlib import Path

SOURCE = (("GSFC", "06:06:2023"), ("Wallops", "06:06:2023"), ("Cape_San_Juan", "22:06:2020"))
BANDS = (440, 500, 675, 870, 1020)
FIELDS = (*[f"AOD_{band}nm" for band in BANDS], "440-870_Angstrom_Exponent")


def extract(directory, target):
    with target.open("w", newline="") as out:
        writer = csv.writer(out, lineterminator="\n")
        writer.writerow(("site", "time_utc", *FIELDS))
        for site, day in SOURCE:
            with (directory / f"{site}.csv").open(newline="") as stream:
                product = [next(stream).rstrip() for _ in range(5)]
                assert product[:3] == [
                    "AERONET Data Download (Version 3 Direct Sun)",
                    "AERONET Version 3",
                    "Version 3: AOD Level 2.0",
                ]
                seen = set()
                rows = [row for row in csv.DictReader(stream) if row["Date(dd:mm:yyyy)"] == day]
                assert rows, (site, day)
                for row in sorted(rows, key=lambda r: time.fromisoformat(r["Time(hh:mm:ss)"])):
                    stamp = row["Time(hh:mm:ss)"]
                    assert row["AERONET_Site"] == site and stamp not in seen
                    seen.add(stamp)
                    values = [row[field] for field in FIELDS]
                    assert all(Decimal(x).is_finite() for x in values)
                    writer.writerow((site, stamp, *["" if Decimal(x) == -999 else x for x in values]))


if __name__ == "__main__":
    extract(Path(sys.argv[1]), Path(sys.argv[2]))
