"""Download individual source files from immutable AOSP Gitiles revisions."""

from __future__ import annotations

import base64
from pathlib import Path
import time
from urllib.error import HTTPError, URLError
from urllib.request import urlopen

REVISIONS = {
    "LatinIME": "127336e9f29d69607eab55982324b210279ae8c5",
    "PinyinIME": "49aebad1c1cfbbcaa9288ffed5161e79e57c3679",
    "OpenWnn": "5067ec8ec5a80ab12218c961f9b083fbccc71b93",
}


def download(project: str, source: str, destination: Path) -> Path:
    """Fetch a file without Git; write only after a complete, decoded response."""
    revision = REVISIONS[project]
    url = (
        f"https://android.googlesource.com/platform/packages/inputmethods/"
        f"{project}/+/{revision}/{source}?format=TEXT"
    )
    for attempt in range(3):
        try:
            with urlopen(url, timeout=60) as response:
                data = base64.b64decode(response.read(), validate=True)
            destination.parent.mkdir(parents=True, exist_ok=True)
            destination.write_bytes(data)
            return destination
        except HTTPError as error:
            if error.code not in (429, 500, 502, 503, 504) or attempt == 2:
                raise
        except (URLError, TimeoutError):
            if attempt == 2:
                raise
        time.sleep(attempt + 1)
    raise RuntimeError(f"Download attempts exhausted: {url}")
