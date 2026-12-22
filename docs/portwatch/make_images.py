"""Draws banner.png (1280x720) and icon.png (256x256) for the mod's page. Needs Pillow."""
from pathlib import Path
from PIL import Image, ImageDraw, ImageFont

OUT = Path(__file__).parent
S = 3  # drawn larger, then reduced
LAND, SEA, SAND, ROAD, TOWN = "#679474", "#438aa6", "#dfd3b0", "#e2dfd8", "#b0b6bb"
JASON, LUCIA, EDGE = "#27e3ff", "#ffb48c", "#17171f"


def curve(points, n=40):
    """Catmull-Rom through the points."""
    p = [points[0], *points, points[-1]]
    out = []
    for a, b, c, d in zip(p, p[1:], p[2:], p[3:]):
        for i in range(n):
            t = i / n
            out.append(tuple(0.5 * (2 * b[k] + (c[k] - a[k]) * t + (2 * a[k] - 5 * b[k] + 4 * c[k] - d[k]) * t * t
                                    + (3 * b[k] - a[k] - 3 * c[k] + d[k]) * t ** 3) for k in (0, 1)))
    return out + [points[-1]]


def stroke(d, pts, width, colour):
    r = width * S / 2
    q = [(x * S, y * S) for x, y in pts]
    d.line(q, fill=colour, width=int(2 * r), joint="curve")
    for x, y in q:  # round joints
        d.ellipse((x - r, y - r, x + r, y + r), fill=colour)


def route(d, pts, width, colour):
    stroke(d, pts, width * 1.55, EDGE)
    stroke(d, pts, width, colour)


def figure(d, x, y, k, colour, light, hair):
    """Standing on (x, y), 100 * k tall."""
    limbs = [([(-7, -40), (-8, -6)], 13), ([(7, -40), (8, -6)], 13), ([(0, -66), (0, -44)], 25),
             ([(-13, -69), (-22, -42)], 10), ([(13, -69), (22, -42)], 10)]
    if hair:
        limbs.append(([(-8, -94), (-24, -88), (-24, -70)], 9))
    put = lambda pts: [(x + a * k, y + b * k) for a, b in pts]
    r = 17 * k
    d.ellipse([(v) * S for v in (x - r * 1.25, y - r * 1.25, x + r * 1.25, y + r * 1.25)], fill=EDGE)
    d.ellipse([(v) * S for v in (x - r, y - r, x + r, y + r)], fill=colour)
    for extra, c in ((7, EDGE), (0, light)):
        for pts, w in limbs:
            stroke(d, put(pts), (w + extra) * k, c)
        h = (12 + extra / 2) * k
        d.ellipse([v * S for v in (x - h, y - 90 * k - h, x + h, y - 90 * k + h)], fill=c)


def banner():
    im = Image.new("RGB", (1280 * S, 720 * S), LAND)
    d = ImageDraw.Draw(im)
    shore = curve([(-40, 600), (180, 560), (420, 640), (700, 625), (960, 650), (1320, 590)])
    d.polygon([(x * S, y * S) for x, y in shore + [(1320, 760), (-40, 760)]], fill=SEA)
    stroke(d, shore, 26, SAND)
    for box in ((60, 90, 400, 400), (900, 120, 1250, 460)):
        d.rounded_rectangle([v * S for v in box], 90 * S, fill=TOWN)
    left = curve([(-30, 470), (110, 420), (190, 270), (330, 180), (520, 130), (700, 110)])
    right = curve([(700, 110), (880, 150), (1000, 260), (1060, 400), (1180, 480), (1320, 500)])
    low = curve([(110, 420), (330, 500), (640, 530), (900, 510), (1060, 400)])
    for r in (left, right, low):
        stroke(d, r, 24, ROAD)
    route(d, left, 11, LUCIA)
    route(d, low, 11, LUCIA)
    route(d, right, 11, JASON)
    figure(d, 190, 270, 1.75, LUCIA, "#ffd3bd", True)
    figure(d, 1060, 400, 1.75, JASON, "#7cf0ff", False)
    font = lambda name, size: ImageFont.truetype(f"C:/Windows/Fonts/{name}", size * S)
    for text, y, f, w in (("RETRACE", 300, font("ariblk.ttf", 104), 9),
                          ("Your route on the GTA VI map, replayed", 400, font("arialbd.ttf", 31), 5)):
        d.text((640 * S, y * S), text, font=f, fill="white", anchor="mm", stroke_width=w * S, stroke_fill=EDGE)
    im.resize((1280, 720), Image.LANCZOS).save(OUT / "banner.png", optimize=True)


def icon():
    im = Image.new("RGB", (256 * S, 256 * S), LAND)
    d = ImageDraw.Draw(im)
    path = curve([(28, 226), (70, 176), (128, 196), (186, 204), (228, 150)])
    stroke(d, path, 34, ROAD)
    route(d, path[: len(path) // 2], 15, LUCIA)
    route(d, path[len(path) // 2:], 15, JASON)
    figure(d, 128, 196, 1.6, JASON, "#7cf0ff", False)
    im.resize((256, 256), Image.LANCZOS).save(OUT / "icon.png", optimize=True)


banner()
icon()
