"""Download the seven pinned AOSP LatinIME dictionaries without a checkout."""

from pathlib import Path
from tempfile import TemporaryDirectory

from aosp_sources import download


def main() -> None:
    destination = Path(__file__).resolve().parents[1] / "ime-engine/data/latin"
    locales = ("de", "en", "es", "fr", "it", "pt_br", "ru")
    with TemporaryDirectory() as temporary:
        for locale in locales:
            name = f"main_{locale}.dict"
            download("LatinIME", f"java/res/raw/{name}", Path(temporary) / name)
        destination.mkdir(parents=True, exist_ok=True)
        for source in Path(temporary).iterdir():
            (destination / source.name).write_bytes(source.read_bytes())
    print("Downloaded 7 Latin dictionaries")


if __name__ == "__main__":
    main()
