"""Check that the files used by GNOME Software, Shell and Files agree."""

from __future__ import annotations

import configparser
import sys
import tomllib
import xml.etree.ElementTree as ET
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def section(path: Path, name: str) -> configparser.SectionProxy:
    config = configparser.ConfigParser(interpolation=None)
    config.optionxform = str
    config.read(path, encoding="utf-8")
    return config[name]


def check(app_id: str, version: str, desktop: Path, metainfo: Path) -> None:
    data = ROOT / "data"
    entry = section(desktop, "Desktop Entry")
    service = section(desktop.with_suffix(".service"), "D-BUS Service")
    provider = section(data / f"{app_id}.search-provider.ini", "Shell Search Provider")
    schema = ET.parse(data / f"{app_id}.gschema.xml").find("schema")
    meta = ET.parse(metainfo).getroot()
    cargo = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))

    assert schema is not None and schema.get("id") == app_id, "GSettings schema ID"
    assert meta.findtext("id") == app_id == entry["Icon"], "AppStream ID and desktop icon"
    assert (data / "icons/hicolor/scalable/apps" / f"{app_id}.svg").is_file(), "Missing app icon"
    assert meta.findtext("launchable[@type='desktop-id']") == desktop.name == provider["DesktopId"]
    assert entry.getboolean("DBusActivatable") and provider["BusName"] == service["Name"] == app_id
    assert provider["ObjectPath"] == f"/{app_id.replace('.', '/')}/SearchProvider"
    executable = entry["Exec"].removesuffix(" %U")
    assert entry["Exec"] == f"{executable} %U"
    assert service["Exec"] == f"{executable} --gapplication-service"
    assert version == cargo["workspace"]["package"]["version"], "Cargo and Meson versions differ"
    latest = meta.find("releases/release")
    assert latest is not None and latest.get("version") == version, "Missing AppStream release"

    screenshots = meta.findall("screenshots/screenshot")
    assert any(s.get("type") == "default" for s in screenshots), "Missing default screenshot"
    for shot in screenshots:
        image = shot.findtext("image", "")
        assert image.startswith("https://") and shot.findtext("caption"), image
        assert (data / "screenshots" / Path(image).name).is_file(), image
        assert f"/v{version}/" in image, f"{image} is not from this release"


if __name__ == "__main__":
    check(sys.argv[1], sys.argv[2], Path(sys.argv[3]), Path(sys.argv[4]))
