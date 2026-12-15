"""Point every download URL in Tauri's latest.json at our own update server.

Usage: rewrite_latest.py latest.json https://sapaku.temuhati.site/update/v0.2.0 > out.json
"""
import json
import sys
from urllib.parse import unquote, urlparse

data = json.load(open(sys.argv[1]))
base = sys.argv[2].rstrip("/")
for p in data.get("platforms", {}).values():
    name = unquote(urlparse(p["url"]).path.rsplit("/", 1)[-1])
    p["url"] = f"{base}/{name}"
json.dump(data, sys.stdout, indent=2)
