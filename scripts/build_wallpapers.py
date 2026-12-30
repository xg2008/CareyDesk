"""Build and round-trip the B wallpaper release from verified original exports."""
import argparse
import hashlib
import json
from pathlib import Path
import struct
import subprocess
import tempfile
import zipfile

BUCKETS = ("32x9", "21x9", "16x9", "16x10", "4x3", "9x16")
VIDEO = ("3840x1080", "3440x1440", "3840x2160", "2560x1600", "2560x1920", "1080x1920")
STILL = ("5120x1440", *VIDEO[1:5], "2160x3840")
BLACK = dict(zip(BUCKETS, """3B34D89734B552107B6D3C391B1071831FE031425DEDD64BBFE70A2AC3F510F8
CEA6F2731F291AD72FE3313D7D75A40D51EE60D6035C6905060D9347E5DEDAFA
934047F2317FCCD7EA5A2A379F7F6E71AAF2AFF85B7BD32B50A86F7E0756EA14
6C3EB7CDE54D660A36256A87B890ACD6BB0DC61BE1177012B9356BB72946D71C
90EC6ADAA03C66A468E0921A036C9F964D8049BAF362A6F00482C078D77A04A5
45369D04FBAE7365F50F318D8D87D9C833AA7F4A7B86A662A007DD17D74E0070""".split()))
CORRECTED = {
    "blackgold": "0740388C80492118814B45177E0CF519C15E765905693F468095EAD6CE49F026",
    "whitegold": "077F202CFBA1BD309C4656FD8A7F341FE9ACE2EE45815C00DD2A7A5FEC0053AA",
    "shadow": "113C8B14BC013B0920AEE5DD8F435D23C692D7B47A379C2E51F83CFB2CC5050F",
}


def require(condition, name):
    if not condition:
        raise ValueError(f"Invalid wallpaper input or checksum: {name}")


def digest(data):
    return hashlib.sha256(data).hexdigest()


def encoded(obj):
    return (json.dumps(obj, sort_keys=True, indent=2) + "\n").encode()


def inputs(root):
    assets, marks = {}, {}
    for stem, fixed in CORRECTED.items():
        for live in (True, False):
            kind = "live-b" if live else "outpaint"
            folder = root / f"careydesk-v2.4.0-{kind}-{stem}"
            path = folder / (f"manifest_live_b_{stem}.json" if live else f"manifest_{stem}_ratios.json")
            manifest = json.loads(path.read_text("utf-8-sig"))
            records = manifest["files"].copy()
            if live and stem != "blackgold":
                records.append(manifest["landmarks"])
                sums = {n: h for h, n in (line.split() for line in (folder / "SHA256SUMS.txt").read_text("utf-8-sig").splitlines())}
                require(sums[path.name] == digest(path.read_bytes()).upper(), path)
            files = {a.get("name") or a["file"]: a for a in records}

            def checked(name):
                data = (folder / name).read_bytes()
                actual = digest(data).upper()
                require(actual == files[name]["sha256"].upper() and len(data) == files[name]["bytes"], name)
                if live and stem != "blackgold":
                    require(actual == sums[name], name)
                return data

            if live and stem != "blackgold":
                marks[stem] = json.loads(checked(f"{stem}_landmarks.json"))[stem]
            sizes = list(zip(BUCKETS, VIDEO if live else STILL))
            if not live:
                sizes.append(("9x16", "1080x1920"))
            for bucket, size in sizes:
                ext = "mp4" if live else "png"
                key = f"{stem}_{bucket}"
                name = f"{key}_{size}.{ext}"
                data = checked(name)
                w, h = map(int, size.split("x"))
                if live:
                    if stem == "blackgold":
                        require(digest(data).upper() == BLACK[bucket], name)
                    else:
                        record = files[name]
                        if stem == "whitegold":
                            x, y, width, height = record["source_xywh_in_original_space"]
                        else:
                            x, y, right, bottom = record["source_bounds_xyxy"]
                            width, height = right - x, bottom - y
                        marks[key] = {k: [round((u * 1664 - x) / width, 9), round((v * 936 - y) / height, 9)]
                                      for k, (u, v) in marks[stem].items()}
                    info = json.loads(subprocess.check_output([
                        "ffprobe", "-v", "error", "-show_streams", "-of", "json", str(folder / name)]))
                    stream, = info["streams"]
                    require((stream["codec_name"], stream["width"], stream["height"], stream["avg_frame_rate"],
                             int(stream["nb_frames"]), float(stream["duration"])) == ("h264", w, h, "30/1", 240, 8), name)
                else:
                    require(struct.unpack(">IIBB", data[16:26]) == (w, h, 8, 2), name)
                    if bucket == "16x10":
                        require(digest(data).upper() == fixed, name)
                    if size == "1080x1920":
                        continue
                assets[f"{key}.{ext}"] = data
    for stem in ("whitegold", "shadow"):
        require(marks[stem] == marks[stem + "_16x9"], stem)
    assets["wallpaper-landmarks.json"] = encoded(marks)
    return assets


def build(root, release):
    assets = inputs(root)
    files = {name: {"sha256": digest(data), "bytes": len(data)} for name, data in assets.items()}
    assets["wallpapers-manifest.json"] = encoded({"format": 1, "files": files})
    assets["WALLPAPER_SHA256SUMS.txt"] = "".join(f"{digest(assets[n])}  {n}\n" for n in sorted(assets)).encode()
    release.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=release) as work:
        path = Path(work) / "CareyDesk-wallpapers.zip"
        with zipfile.ZipFile(path, "w") as archive:
            for name in sorted(assets):
                archive.writestr(zipfile.ZipInfo(name), assets[name], zipfile.ZIP_DEFLATED, compresslevel=6)
        size = path.stat().st_size
        require(size <= 500_000_000, f"{size} bytes")
        with zipfile.ZipFile(path) as archive:
            require(archive.namelist() == sorted(assets), path)
            archive.extractall(work)
            for name, data in assets.items():
                require(digest((Path(work) / name).read_bytes()) == digest(data), name)
        sha = digest(path.read_bytes()).upper()
        sums = release / "SHA256SUMS.txt"
        lines = sums.read_text("ascii").splitlines() if sums.exists() else []
        lines = [line for line in lines if not line.endswith("  " + path.name)]
        lines.append(f"{sha}  {path.name}")
        path.replace(release / path.name)
        check = Path(work) / sums.name
        check.write_text("\n".join(lines) + "\n", "ascii")
        check.replace(sums)
        (release / "CareyDesk-wallpapers.zip.bytes").write_text(str(size) + "\n", "ascii")
        print(f"{len(assets)} verified entries, {size} bytes, SHA-256 {sha}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--root", type=Path, default=Path(tempfile.gettempdir()))
    build(parser.parse_args().root, Path(__file__).resolve().parents[1] / "release")
