"""Build a local Aidoku list from the release WASM, or check it with --verify."""

import argparse
import json
from io import BytesIO
from pathlib import Path
from zipfile import ZipFile, ZipInfo, ZIP_DEFLATED


ROOT = Path(__file__).resolve().parents[1]
RES = ROOT / "sources/zh.lizimh/res"
WASM = ROOT / "target/wasm32-unknown-unknown/release/lizimh.wasm"
PUBLIC = ROOT / "public"
INDEX = PUBLIC / "index.min.json"
REQUIRED = {
    "get_home", "get_search_manga_list", "get_manga_update", "get_page_list",
    "get_manga_list", "get_image_request", "process_page_image",
    "handle_basic_login", "handle_notification", "handle_deep_link",
}


def check(condition, message):
    if not condition:
        raise ValueError(message)


def take(stream, count):
    data = stream.read(count)
    check(len(data) == count, "Truncated WASM")
    return data


def uint(stream):
    """Unsigned LEB128 u32 as used in WASM section lengths and indexes."""
    value = 0
    for shift in range(0, 35, 7):
        byte = take(stream, 1)[0]
        value |= (byte & 127) << shift
        if byte < 128 and value < 2**32:
            return value
    raise ValueError("Invalid WASM u32")


def validate_exports(data):
    stream = BytesIO(data)
    check(take(stream, 8) == b"\0asm\x01\0\0\0", "Invalid WASM magic/version")
    functions = set()
    seen = False
    while stream.tell() < len(data):
        kind = take(stream, 1)[0]
        section = take(stream, uint(stream))
        if kind != 7:
            continue
        check(not seen, "Duplicate WASM export section")
        seen = True
        exports = BytesIO(section)
        for _ in range(uint(exports)):
            name = take(exports, uint(exports)).decode("utf-8")
            export_kind = take(exports, 1)[0]
            uint(exports)  # index in the corresponding WASM namespace
            if export_kind == 0:
                functions.add(name)
        check(exports.tell() == len(section), "Malformed WASM export section")
    missing = REQUIRED - functions
    check(not missing, f"Missing function exports: {sorted(missing)}")


def source_list(info):
    check(info["id"] == "zh.lizimh", "Unexpected source ID")
    check(type(info["version"]) is int and info["version"] > 0, "Invalid version")
    stem = f'{info["id"]}-v{info["version"]}'
    item = {
        "id": info["id"], "name": info["name"], "version": info["version"],
        "iconURL": f"icons/{stem}.png", "downloadURL": f"sources/{stem}.aix",
        "languages": info["languages"], "contentRating": info["contentRating"],
        "baseURL": info["url"], "minAppVersion": info["minAppVersion"],
    }
    return {"name": "栗子漫画 Aidoku Source", "sources": [item]}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--verify", action="store_true", help="check existing files only")
    args = parser.parse_args()
    payload = {f"Payload/{name}": (RES / name).read_bytes() for name in
               ("source.json", "filters.json", "settings.json", "icon.png")}
    payload["Payload/main.wasm"] = WASM.read_bytes()
    validate_exports(payload["Payload/main.wasm"])
    for name in ("filters", "settings"):
        check(isinstance(json.loads(payload[f"Payload/{name}.json"]), list), name)
    icon = payload["Payload/icon.png"]
    check(icon.startswith(b"\x89PNG\r\n\x1a\n"), "Invalid icon")
    listing = source_list(json.loads(payload["Payload/source.json"])["info"])
    item = listing["sources"][0]
    package = PUBLIC / item["downloadURL"]
    image = PUBLIC / item["iconURL"]
    if not args.verify:
        package.parent.mkdir(parents=True, exist_ok=True)
        image.parent.mkdir(parents=True, exist_ok=True)
        with ZipFile(package, "w") as archive:
            for name, data in payload.items():
                archive.writestr(ZipInfo(name), data, compress_type=ZIP_DEFLATED)
        image.write_bytes(icon)
        INDEX.write_text(json.dumps(listing, ensure_ascii=False, separators=(",", ":")),
                         encoding="utf-8")

    check(json.loads(INDEX.read_bytes()) == listing, "Index metadata or path mismatch")
    check(image.read_bytes() == icon, "Published icon mismatch")
    with ZipFile(package) as archive:
        check(sorted(archive.namelist()) == sorted(payload), "Unexpected ZIP structure")
        for name, data in payload.items():
            check(archive.read(name) == data, f"Package mismatch: {name}")
        info = json.loads(archive.read("Payload/source.json"))["info"]
        check(source_list(info) == listing, "Packaged version or metadata mismatch")
    print(f"OK: {len(payload)} ZIP files, {WASM.stat().st_size} WASM bytes")
    print("Verified WASM function exports:", ", ".join(sorted(REQUIRED)))
    for path in (package, image, INDEX):
        print(f"{path.relative_to(ROOT)}: {path.stat().st_size} bytes")


if __name__ == "__main__":
    main()
