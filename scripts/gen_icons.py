#!/usr/bin/env python3
"""生成「密语 · Cipher」专属图标：圆角深色底 + 渐变 C + 锁孔。
输出 src-tauri/icons/ 全套 PNG / ICO / ICNS，覆盖 Tauri 需要的尺寸。"""
import struct
import sys
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

OUT = Path(__file__).resolve().parent.parent / "src-tauri" / "icons"

SIZE = 1024
ACCENT_TOP = (99, 102, 241)   # #6366F1
ACCENT_BOTTOM = (124, 58, 237)  # #7C3AED
BG = (23, 24, 38)             # 深底 #171826
RADIUS = 220


def lerp(a, b, t):
    return tuple(int(a[i] + (b[i] - a[i]) * t) for i in range(3))


def rounded_rect(draw, box, radius, fill):
    draw.rounded_rectangle(box, radius=radius, fill=fill)


def load_font(size):
    for cand in [
        "C:/Windows/Fonts/arialbd.ttf",
        "C:/Windows/Fonts/arial.ttf",
        "/System/Library/Fonts/Supplemental/Arial Bold.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
    ]:
        try:
            return ImageFont.truetype(cand, size)
        except Exception:
            continue
    return ImageFont.load_default()


def make_master() -> Image.Image:
    img = Image.new("RGBA", (SIZE, SIZE), (0, 0, 0, 0))
    # 渐变背景（垂直）
    for y in range(SIZE):
        t = y / SIZE
        color = lerp(ACCENT_TOP, ACCENT_BOTTOM, t) + (255,)
        row = Image.new("RGBA", (SIZE, 1), color)
        img.paste(row, (0, y))
    # 圆角遮罩
    mask = Image.new("L", (SIZE, SIZE), 0)
    md = ImageDraw.Draw(mask)
    md.rounded_rectangle([0, 0, SIZE - 1, SIZE - 1], radius=RADIUS, fill=255)
    img.putalpha(mask)

    d = ImageDraw.Draw(img)

    # 锁孔：底部缺口 + 圆形锁体（半透明深色），位于下半部
    keyhole_cx, keyhole_cy = SIZE * 0.50, SIZE * 0.585
    body_r = SIZE * 0.145
    shank_w = SIZE * 0.082
    shank_h = SIZE * 0.15
    lock_color = (23, 24, 38, 215)
    d.ellipse(
        [keyhole_cx - body_r, keyhole_cy - body_r, keyhole_cx + body_r, keyhole_cy + body_r],
        fill=lock_color,
    )
    d.rectangle(
        [
            keyhole_cx - shank_w / 2,
            keyhole_cy + body_r * 0.35,
            keyhole_cx + shank_w / 2,
            keyhole_cy + body_r * 0.35 + shank_h,
        ],
        fill=lock_color,
    )

    # 大写 C：以 (50%, 33%) 为中心，用 anchor=mm 精确居中，避开锁孔区
    font = load_font(int(SIZE * 0.40))
    d.text((SIZE * 0.5, SIZE * 0.33), "C", font=font, fill=(255, 255, 255, 255), anchor="mm")
    return img


def save_ico(img: Image.Image, path: Path):
    sizes = [16, 24, 32, 48, 64, 128, 256]
    img.resize((256, 256), Image.LANCZOS).save(path, format="ICO", sizes=[(s, s) for s in sizes])


def save_icns(img: Image.Image, path: Path):
    """写最小 icns 容器（PNG 压缩类型块），macOS 可读。"""
    types = {32: b"ic11", 64: b"ic12", 128: b"ic07", 256: b"ic13", 512: b"ic14", 1024: b"ic10"}
    data = b""
    for size, t in types.items():
        png = img.resize((size, size), Image.LANCZOS)
        raw = png.tobytes("png_raw") if False else None
        import io

        buf = io.BytesIO()
        png.save(buf, format="PNG")
        blob = buf.getvalue()
        data += t + struct.pack(">I", len(blob) + 8) + blob
    header = b"icns" + struct.pack(">I", len(data) + 8)
    path.write_bytes(header + data)


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    master = make_master()
    # Tauri 标准尺寸
    master.resize((32, 32), Image.LANCZOS).save(OUT / "32x32.png")
    master.resize((128, 128), Image.LANCZOS).save(OUT / "128x128.png")
    master.resize((256, 256), Image.LANCZOS).save(OUT / "128x128@2x.png")
    master.resize((512, 512), Image.LANCZOS).save(OUT / "icon.png")
    save_ico(master, OUT / "icon.ico")
    try:
        save_icns(master, OUT / "icon.icns")
    except Exception as e:  # 非 macOS 不阻塞
        print(f"[warn] icns 生成跳过: {e}")
    # Store 系列（Windows 商店用，直接缩放）
    store = {
        "StoreLogo.png": 50,
        "Square30x30Logo.png": 30,
        "Square44x44Logo.png": 44,
        "Square71x71Logo.png": 71,
        "Square89x89Logo.png": 89,
        "Square107x107Logo.png": 107,
        "Square142x142Logo.png": 142,
        "Square150x150Logo.png": 150,
        "Square284x284Logo.png": 284,
        "Square310x310Logo.png": 310,
    }
    for name, size in store.items():
        master.resize((size, size), Image.LANCZOS).save(OUT / name)
    print(f"图标已生成 -> {OUT}")


if __name__ == "__main__":
    main()
