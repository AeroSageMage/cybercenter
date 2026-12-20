#!/usr/bin/env python3
"""Export reported EIA-930 observations; Python standard library only."""
import argparse
import csv
from datetime import datetime, timedelta
from pathlib import Path
from zoneinfo import ZoneInfo

ZONES = {"ERCO": "America/Chicago", "CISO": "America/Los_Angeles"}
DATES = {"04/01/2024": "2024-04-01", "04/08/2024": "2024-04-08"}
FUELS = {
    "solar": "Solar",
    "gas": "Natural Gas",
    "wind": "Wind",
    "coal": "Coal",
    "nuclear": "Nuclear",
    "hydro": "Hydropower and Pumped Storage",
    "other": "Other Fuel Sources",
    "petroleum": "All Petroleum Products",
}
TOTALS = {
    "demand": "Demand (MW)",
    "net_generation": "Net Generation (MW)",
    "interchange": "Total Interchange (MW)",
    "unknown": "Net Generation (MW) from Unknown Fuel Sources",
}
TIMESTAMP = "%m/%d/%Y %I:%M:%S %p"
FIELDS = ["ba", "date", "hour_ending", "utc_end", *FUELS, *TOTALS]


def export(source: Path, output: Path) -> None:
    found = {}
    with source.open(encoding="utf-8-sig", newline="") as f:
        for row in csv.DictReader(f):
            ba, local_date = row["Balancing Authority"], row["Data Date"]
            if ba not in ZONES or local_date not in DATES:
                continue
            date, hour = DATES[local_date], int(row["Hour Number"])
            local = datetime.strptime(row["Local Time at End of Hour"], TIMESTAMP)
            expected_local = datetime.fromisoformat(date) + timedelta(hours=hour)
            utc = datetime.strptime(row["UTC Time at End of Hour"], TIMESTAMP)
            expected_utc = local.replace(tzinfo=ZoneInfo(ZONES[ba])).astimezone(ZoneInfo("UTC"))
            if local != expected_local or utc != expected_utc.replace(tzinfo=None):
                raise ValueError(f"unexpected local/UTC hour-ending pair: {ba}, {date}, {hour}")
            key = ba, date, hour
            if key in found or not 1 <= hour <= 24:
                raise ValueError(f"duplicate/out-of-range record: {key}")
            record = dict(ba=ba, date=date, hour_ending=hour, utc_end=utc.strftime("%Y-%m-%dT%H:%MZ"))
            columns = {name: f"Net Generation (MW) from {fuel}" for name, fuel in FUELS.items()} | TOTALS
            for name, col in columns.items():
                field = row[col].strip()
                record[name] = int(field.replace(",", "")) if field else ""
            found[key] = record
    if len(found) != len(ZONES) * len(DATES) * 24:
        raise ValueError(f"found only {len(found)} report hours")
    with output.open("w", encoding="utf-8", newline="") as f:
        writer = csv.DictWriter(f, FIELDS, lineterminator="\n")
        writer.writeheader()
        for key in sorted(found):
            writer.writerow(found[key])


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("source", type=Path)
    p.add_argument("output", type=Path)
    args = p.parse_args()
    export(args.source, args.output)
