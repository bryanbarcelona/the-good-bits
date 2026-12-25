"""Rebuilds src/catalog.json from the composers' own public track indexes.

Only metadata is read; no music is downloaded. Run from the repository root:

    uv run scripts/update_catalog.py
"""

from __future__ import annotations

import html
import json
import re
import time
import urllib.parse
import urllib.request
from pathlib import Path

AGENT = {"User-Agent": "the-good-bits"}
SCOTT = "https://www.scottbuckley.com.au/library/wp-json/wp/v2/"
KEVIN = "https://incompetech.com/music/royalty-free/"
OUTPUT = Path(__file__).resolve().parent.parent / "src" / "catalog.json"

# First match wins the order; a track may carry several moods.
MOODS = {
    "Travel": r"travel|journey|adventur|explor|road|voyage|wander|world|island",
    "Acoustic": r"acoustic|guitar|ukulele|mandolin|banjo|folk|fiddle",
    "Happy": r"happy|joy|upbeat|cheer|fun\b|playful|bright|bouncy|jolly",
    "Calm": r"calm|peace|gentle|relax|tranquil|serene|soothing|quiet|soft",
    "Uplifting": r"uplift|inspir|hope|triumph|soaring|optimis",
    "Nostalgic": r"nostalg|memor|wistful|bittersweet|sentimental|longing|home",
    "Energetic": r"energ|driving|action|rock|drums|intense|fast",
    "Cinematic": r"cinematic|epic|orchestra|film|trailer|score|heroic",
    "Dark": r"dark|suspens|tension|ominous|horror|eerie|mysteri|somber|sombre",
    "Electronic": r"electronic|synth|ambient|chill|lo-?fi|dance",
}
VARIANTS = re.compile(r"nomelody|no_melody|nolead|pianoonly|_loop|_stem|_alt|_short", re.IGNORECASE)


def read(url: str) -> bytes:
    request = urllib.request.Request(url, headers=AGENT)
    with urllib.request.urlopen(request, timeout=60) as response:
        return response.read()


def pages(path: str) -> list[dict]:
    """Every entry of a paged WordPress listing."""
    found: list[dict] = []
    for page in range(1, 50):
        joiner = "&" if "?" in path else "?"
        batch = json.loads(read(f"{SCOTT}{path}{joiner}per_page=100&page={page}"))
        found += batch
        if len(batch) < 100:
            break
        time.sleep(1)
    return found


def text(markup: str) -> str:
    return " ".join(html.unescape(re.sub(r"<[^>]+>", " ", markup)).split())


def moods(description: str) -> list[str]:
    return [
        name for name, pattern in MOODS.items() if re.search(pattern, description, re.IGNORECASE)
    ]


def plain(name: str) -> str:
    return re.sub(r"[^a-z0-9]", "", name.lower())


def scott_buckley() -> list[dict]:
    sizes = {
        m["source_url"]: m["media_details"]
        for m in pages("media?media_type=audio&_fields=source_url,media_details")
    }
    tracks = []
    for post in pages("posts?_fields=title,link,content"):
        body = post["content"]["rendered"]
        if not re.search(r"Attribution 4\.0", body, re.IGNORECASE):
            continue
        links = re.findall(r'href="(https://[^"?]+/uploads/[^"?]+\.mp3)', body, re.IGNORECASE)
        links = [u for u in dict.fromkeys(links) if not VARIANTS.search(u)]
        if not links:
            continue
        title = html.unescape(post["title"]["rendered"])
        # A page may link to other tracks too: prefer the file named like this one.
        url = next((u for u in links if plain(title) in plain(u)), links[0])
        details = sizes.get(url, {})
        description = f"{title} {text(body).split('Attribution')[0]}"
        tracks.append(
            {
                "title": title,
                "artist": "Scott Buckley",
                "url": url,
                "seconds": int(details.get("length", 0)),
                "moods": moods(description)[:4] or ["Cinematic"],
            }
        )
    return tracks


# Kevin MacLeod labels each track with a "feel"; these are those labels.
FEELS = {
    "Happy": {"Bright", "Bouncy", "Humorous"},
    "Calm": {"Relaxed", "Calming"},
    "Uplifting": {"Uplifting"},
    "Energetic": {"Driving", "Action", "Aggressive", "Intense"},
    "Cinematic": {"Epic"},
    "Groovy": {"Grooving"},
    "Dark": {"Dark", "Eerie", "Unnerving", "Somber", "Suspenseful"},
}
ACOUSTIC = re.compile(
    r"(?<!electric )guitar|ukulele|mandolin|banjo|fiddle|accordion", re.IGNORECASE
)
TRAVEL = re.compile(
    r"\b(travel|journey|road ?trip|voyage|holiday|vacation|island|beach)", re.IGNORECASE
)


def labelled_moods(piece: dict) -> list[str]:
    """Moods from the composer's own labels and instrument list."""
    feels = {f.strip() for f in str(piece.get("feel", "")).split(",")}
    found = [mood for mood, labels in FEELS.items() if feels & labels]
    instruments = str(piece.get("instruments", ""))
    words = f"{piece.get('title', '')} {piece.get('description', '')}"
    if "Dark" not in found and TRAVEL.search(words):
        found.insert(0, "Travel")
    if ACOUSTIC.search(instruments):
        found.append("Acoustic")
    if re.search(r"synth", instruments, re.IGNORECASE):
        found.append("Electronic")
    return found


def clock(value: str) -> int:
    seconds = 0
    for part in value.split(":"):
        seconds = seconds * 60 + int(part or 0)
    return seconds


def kevin_macleod() -> list[dict]:
    tracks = []
    for piece in json.loads(read(f"{KEVIN}pieces.json")):
        name = piece.get("filename", "")
        if not name.lower().endswith(".mp3"):
            continue
        seconds = clock(piece.get("length", "0"))
        # Stings and very long beds are no use under a montage.
        if not 60 <= seconds <= 420:
            continue
        found = labelled_moods(piece)[:4]
        if not found:
            continue
        tracks.append(
            {
                "title": piece["title"].strip(),
                "artist": "Kevin MacLeod",
                "url": f"{KEVIN}mp3-royaltyfree/{urllib.parse.quote(name)}",
                "seconds": seconds,
                "moods": found,
            }
        )
    return tracks


def main() -> None:
    tracks = scott_buckley() + kevin_macleod()
    seen: set[str] = set()
    unique = []
    for track in sorted(tracks, key=lambda t: (t["title"].lower(), t["artist"])):
        ident = f"{plain(track['artist'])}-{plain(track['title'])}"
        if ident in seen:
            continue
        seen.add(ident)
        unique.append({"id": ident, **track})
    OUTPUT.write_text(
        "[\n" + ",\n".join(json.dumps(t, ensure_ascii=True) for t in unique) + "\n]\n",
        encoding="utf-8",
        newline="\n",
    )
    by_artist = {a: sum(t["artist"] == a for t in unique) for a in {t["artist"] for t in unique}}
    by_mood = {m: sum(m in t["moods"] for t in unique) for m in [*MOODS, "Groovy"]}
    print(len(unique), "tracks", by_artist, by_mood)


if __name__ == "__main__":
    main()
