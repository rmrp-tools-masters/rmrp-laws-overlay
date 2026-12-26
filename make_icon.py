"""Generates a crisp minimal rounded sapphire-blue icon.ico for RMRP Laws."""
import os
from PIL import Image, ImageDraw, ImageFont

OUT_DIR = os.path.join(os.path.dirname(os.path.abspath(__file__)), "assets")
os.makedirs(OUT_DIR, exist_ok=True)


def render_icon(size=256):
    # Render at 4x for crisp antialiasing
    s = size * 4
    img = Image.new("RGBA", (s, s), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)

    # Outer rounded square background (pleasant deep sapphire blue)
    pad = int(s * 0.05)
    radius = int(s * 0.22)
    d.rounded_rectangle([pad, pad, s - pad, s - pad], radius=radius, fill=(13, 30, 52, 255))

    # Subtle glowing inner border
    d.rounded_rectangle(
        [pad + int(s * 0.025), pad + int(s * 0.025), s - pad - int(s * 0.025), s - pad - int(s * 0.025)],
        radius=int(radius * 0.9),
        outline=(77, 163, 255, 220),
        width=max(4, int(s * 0.022)),
    )

    # Minimal stylized book / law scales emblem (clean geometric lines)
    cx = s // 2
    cy = int(s * 0.44)
    # Minimal open codex pages
    page_w = int(s * 0.27)
    page_h = int(s * 0.33)
    top_y = int(s * 0.20)
    bot_y = top_y + page_h
    gap = int(s * 0.025)

    # Left page
    d.rounded_rectangle(
        [cx - gap - page_w, top_y, cx - gap, bot_y],
        radius=int(s * 0.03),
        fill=(24, 56, 94, 255),
        outline=(86, 172, 255, 255),
        width=max(4, int(s * 0.018)),
    )
    # Right page
    d.rounded_rectangle(
        [cx + gap, top_y, cx + gap + page_w, bot_y],
        radius=int(s * 0.03),
        fill=(24, 56, 94, 255),
        outline=(86, 172, 255, 255),
        width=max(4, int(s * 0.018)),
    )
    # Crisp text lines on pages
    line_c = (210, 232, 255, 240)
    lh = max(4, int(s * 0.026))
    for i in range(3):
        ly = top_y + int(page_h * (0.28 + i * 0.22))
        d.rounded_rectangle([cx - gap - page_w + int(s * 0.055), ly, cx - gap - int(s * 0.055), ly + lh], radius=lh // 2, fill=line_c)
        d.rounded_rectangle([cx + gap + int(s * 0.055), ly, cx + gap + page_w - int(s * 0.055), ly + lh], radius=lh // 2, fill=line_c)

    # Small glowing accent bar under codex
    bar_w = int(s * 0.34)
    bar_y = bot_y + int(s * 0.065)
    bar_h = int(s * 0.05)
    d.rounded_rectangle([cx - bar_w // 2, bar_y, cx + bar_w // 2, bar_y + bar_h], radius=bar_h // 2, fill=(77, 163, 255, 255))

    # Crisp label "РМРП" at bottom (well inside border)
    try:
        font = ImageFont.truetype(r"C:\Windows\Fonts\segoeuib.ttf", int(s * 0.125))
    except Exception:
        font = ImageFont.load_default()
    text = "РМРП"
    bbox = d.textbbox((0, 0), text, font=font)
    tw, th = bbox[2] - bbox[0], bbox[3] - bbox[1]
    d.text((cx - tw // 2, bar_y + bar_h + int(s * 0.03)), text, font=font, fill=(232, 242, 253, 255))

    return img.resize((size, size), Image.LANCZOS)


def main():
    base = render_icon(256)
    ico_path = os.path.join(OUT_DIR, "icon.ico")
    base.save(ico_path, format="ICO", sizes=[(256, 256), (128, 128), (64, 64), (48, 48), (32, 32), (16, 16)])
    png_path = os.path.join(OUT_DIR, "icon.png")
    base.save(png_path, format="PNG")
    print(f"Saved {ico_path} ({os.path.getsize(ico_path)} bytes)")


if __name__ == "__main__":
    main()
