#!/usr/bin/env python3
"""生成浏览器扩展图标（消费 src-tauri/icons/icon-1024.png 单一主图，输出 extension/icons/）。"""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from PIL import Image

OUT = Path(__file__).resolve().parent.parent / "extension" / "icons"
OUT.mkdir(parents=True, exist_ok=True)

master = Image.open(Path(__file__).resolve().parent.parent / "src-tauri" / "icons" / "icon-1024.png")
for size in (16, 48, 128):
    master.resize((size, size), Image.LANCZOS).save(OUT / f"icon{size}.png")
    print(f"icon{size}.png written")
