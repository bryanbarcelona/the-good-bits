"""Rebuilds src/cities.tsv from GeoNames' list of cities with over 15,000 people.

GeoNames data is licensed CC BY 4.0, https://www.geonames.org. Run from the
repository root:

    uv run scripts/update_cities.py
"""

from __future__ import annotations

import io
import urllib.request
import zipfile
from pathlib import Path

URL = "https://download.geonames.org/export/dump/cities15000.zip"
OUTPUT = Path(__file__).resolve().parent.parent / "src" / "cities.tsv"


def main() -> None:
    request = urllib.request.Request(URL, headers={"User-Agent": "the-good-bits"})
    with urllib.request.urlopen(request, timeout=120) as response:
        archive = zipfile.ZipFile(io.BytesIO(response.read()))
    rows = archive.read("cities15000.txt").decode("utf-8").splitlines()
    cities = []
    for row in rows:
        fields = row.split("\t")
        name, lat, lon, code, people = fields[1], fields[4], fields[5], fields[7], fields[14]
        # PPLX is a district of a city, which would hide the city's own name.
        if code != "PPLX":
            cities.append((int(people or 0), name, float(lat), float(lon)))
    # Largest first, so the first match within reach is the best known one.
    cities.sort(key=lambda c: (-c[0], c[1]))
    text = "".join(f"{name}\t{lat:.2f}\t{lon:.2f}\n" for _, name, lat, lon in cities)
    OUTPUT.write_text(text, encoding="utf-8", newline="\n")
    print(len(cities), "cities,", OUTPUT.stat().st_size, "bytes")


if __name__ == "__main__":
    main()
