"""Renders whispreply.ico (dark rounded tile with five voice bars)."""
from PIL import Image, ImageDraw
S = 1024
im = Image.new("RGBA", (S, S), (0, 0, 0, 0))
d = ImageDraw.Draw(im)
for y in range(S):
    t = y / S
    d.line([(0, y), (S, y)], fill=(int(44 - 22 * t), int(40 - 20 * t), int(54 - 26 * t), 255))
mask = Image.new("L", (S, S), 0)
ImageDraw.Draw(mask).rounded_rectangle((32, 32, S - 32, S - 32), 230, fill=255)
im.putalpha(mask)
d = ImageDraw.Draw(im)
w, gap = 84, 58
x = (S - 5 * w - 4 * gap) // 2
for h, c in zip((210, 430, 620, 360, 180), ("#ffffff", "#ffffff", "#d9c2ff", "#ffffff", "#ffffff")):
    d.rounded_rectangle((x, (S - h) // 2, x + w, (S + h) // 2), w // 2, fill=c)
    x += w + gap
im.resize((256, 256), Image.LANCZOS).save("assets/whispreply.png")
im.save("assets/whispreply.ico", sizes=[(n, n) for n in (16, 20, 24, 32, 40, 48, 64, 128, 256)])
