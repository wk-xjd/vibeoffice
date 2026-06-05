"""Generate VibeOffice app icon — modern rounded square with gradient + document symbol."""
from PIL import Image, ImageDraw, ImageFont
import math

SIZE = 1024
PADDING = 120
CORNER = 220

def draw_rounded_rect(draw, xy, radius, fill):
    x0, y0, x1, y1 = xy
    draw.rectangle([x0 + radius, y0, x1 - radius, y1], fill=fill)
    draw.rectangle([x0, y0 + radius, x1, y1 - radius], fill=fill)
    draw.pieslice([x0, y0, x0 + 2*radius, y0 + 2*radius], 180, 270, fill=fill)
    draw.pieslice([x1 - 2*radius, y0, x1, y0 + 2*radius], 270, 360, fill=fill)
    draw.pieslice([x0, y1 - 2*radius, x0 + 2*radius, y1], 90, 180, fill=fill)
    draw.pieslice([x1 - 2*radius, y1 - 2*radius, x1, y1], 0, 90, fill=fill)

def make_gradient(size):
    img = Image.new('RGBA', (size, size), (0, 0, 0, 0))
    draw = ImageDraw.Draw(img)
    for y in range(size):
        t = y / size
        r = int(59 + (99 - 59) * t)
        g = int(130 + (102 - 130) * t)
        b = int(246 + (241 - 246) * t)
        draw.line([(0, y), (size, y)], fill=(r, g, b, 255))
    return img

img = Image.new('RGBA', (SIZE, SIZE), (0, 0, 0, 0))
grad = make_gradient(SIZE)
mask = Image.new('L', (SIZE, SIZE), 0)
mask_draw = ImageDraw.Draw(mask)
draw_rounded_rect(mask_draw, (0, 0, SIZE, SIZE), CORNER, 255)
img.paste(grad, mask=mask)

draw = ImageDraw.Draw(img)

# Document icon (white page with fold)
doc_x = SIZE // 2 - 140
doc_y = PADDING + 60
doc_w = 280
doc_h = 360
fold = 70

# Page body
page_points = [
    (doc_x, doc_y),
    (doc_x + doc_w - fold, doc_y),
    (doc_x + doc_w, doc_y + fold),
    (doc_x + doc_w, doc_y + doc_h),
    (doc_x, doc_y + doc_h),
]
draw.polygon(page_points, fill=(255, 255, 255, 230))

# Fold triangle
fold_points = [
    (doc_x + doc_w - fold, doc_y),
    (doc_x + doc_w, doc_y + fold),
    (doc_x + doc_w - fold, doc_y + fold),
]
draw.polygon(fold_points, fill=(200, 220, 255, 200))

# Text lines on document
line_y = doc_y + 80
for i, w_ratio in enumerate([0.7, 0.85, 0.6, 0.75, 0.5]):
    lw = int(doc_w * w_ratio * 0.7)
    lx = doc_x + 40
    color = (100, 140, 220, 180) if i == 0 else (160, 180, 210, 150)
    draw.rounded_rectangle(
        [lx, line_y, lx + lw, line_y + 16],
        radius=8, fill=color
    )
    line_y += 40

# "Vibe" text below the document
try:
    font = ImageFont.truetype("/System/Library/Fonts/Helvetica.ttc", 180)
except:
    font = ImageFont.load_default()

text = "Vibe"
bbox = draw.textbbox((0, 0), text, font=font)
tw = bbox[2] - bbox[0]
th = bbox[3] - bbox[1]
tx = (SIZE - tw) // 2
ty = doc_y + doc_h + 30
draw.text((tx, ty), text, fill=(255, 255, 255, 240), font=font)

# Sparkle dots (AI vibes)
sparkle_positions = [(180, 200), (820, 180), (160, 750), (840, 780), (512, 140)]
for sx, sy in sparkle_positions:
    for r in [12, 6]:
        alpha = 180 if r == 12 else 255
        draw.ellipse([sx-r, sy-r, sx+r, sy+r], fill=(255, 255, 255, alpha))

img.save('/Users/kunwang/codespace/vibeoffice/src-tauri/icons/icon.png')
print(f"Generated icon.png ({SIZE}x{SIZE})")
