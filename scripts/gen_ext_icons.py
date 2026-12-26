#!/usr/bin/env python3
"""生成浏览器扩展图标（复用 gen_icons.py 的主图设计，输出 extension/icons/）。"""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from PIL import Image
from gen_icons import make_master

OUT = Path(__file__).resolve().parent.parent / "extension" / "icons"
OUT.mkdir(parents=True, exist_ok=True)

master = make_master()
for size in (16, 48, 128):
    master.resize((size, size), Image.LANCZOS).save(OUT / f"icon{size}.png")
    print(f"icon{size}.png written")
