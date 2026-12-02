"""星枢 Starpivot 图标生成脚本。

构图：中心一颗四角星（枢），外面一圈轨道，轨道上几颗小星（设备）用细线连向中心，
像一个小星座围着枢纽转。按 macOS 图标规格：1024 画布、824 的圆角方形主体。

用法：python3 make_icon.py [方案]   方案为 night / dawn / paper，不写则全部生成并拼对比图。

生成的 icon-*.png 就是设计稿；app/src-tauri/icons/icon.png 用的是 dawn 方案（512px），
改完配色后刷新 icon.icns 和各尺寸 PNG/ICO：在 app 目录下 `npm install` 后运行
`npx tauri icon ../design/icon/icon-dawn.png -o <临时目录>`（用 1024px 的源图），再把需要的文件拷进
app/src-tauri/icons/；它还会生成 android/、ios/ 两个文件夹，本项目用不到，不要拷。

Windows 的 icon.ico 不用 tauri icon 生成的那份（四周留白太多，任务栏上显得小），
改完配色后另外运行 `python3 make_icon.py windows`，直接覆盖 app/src-tauri/icons/icon.ico。
"""
import math
import sys
from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter

OUT = Path(__file__).parent
S = 4  # 超采样倍数，画完再缩小，边缘更平滑
N = 1024 * S

SCHEMES = {
    # 深夜蓝底：最像"星空"
    "night": dict(bg=("#2c2f4a", "#1b1c2e"), ring="#e9e4f5", line="#e9e4f5", star="#f4a8c8", glow="#f4a8c8",
                  sats=["#ffd36e", "#8fc1ff", "#7fdcc4", "#f27d7d", "#c9b8ff"]),
    # 晨曦渐变：浅色，粉只在中心
    "dawn": dict(bg=("#fdf6ef", "#e9e7f6"), ring="#3a3a55", line="#3a3a55", star="#ec8fb8", glow="#f6b7d2",
                 sats=["#e6b84c", "#5b8def", "#4fb39a", "#df5a5e", "#8b7cf0"]),
    # 米白纸张：和内置主题配色一致
    "paper": dict(bg=("#f7f2e8", "#efe7d8"), ring="#2a2930", line="#2a2930", star="#ec9bbd", glow="#ec9bbd",
                  sats=["#f2c84b", "#4f8fd1", "#5fae9e", "#df5a5e", "#8b7cf0"]),
}


def hex2rgb(h, a=255):
    h = h.lstrip("#")
    return tuple(int(h[i:i + 2], 16) for i in (0, 2, 4)) + (a,)


def sparkle(cx, cy, r, p=3.4, rot=0.0, n=800):
    """尖角四芒星：x = r·cos³ᐟ…（星芒曲线），p 越大腰越细、角越尖。"""
    pts = []
    for i in range(n):
        t = 2 * math.pi * i / n
        x = r * math.copysign(abs(math.cos(t)) ** p, math.cos(t))
        y = r * math.copysign(abs(math.sin(t)) ** p, math.sin(t))
        c, s_ = math.cos(rot), math.sin(rot)
        pts.append((cx + x * c - y * s_, cy + x * s_ + y * c))
    return pts


def body_mask():
    """macOS 风格圆角方形主体。"""
    m = Image.new("L", (N, N), 0)
    pad = 100 * S
    ImageDraw.Draw(m).rounded_rectangle([pad, pad, N - pad, N - pad], radius=185 * S, fill=255)
    return m


def gradient(c1, c2):
    a, b = hex2rgb(c1), hex2rgb(c2)
    g = Image.new("RGBA", (1, 256))
    for y in range(256):
        t = y / 255
        g.putpixel((0, y), tuple(round(a[i] + (b[i] - a[i]) * t) for i in range(4)))
    return g.resize((N, N))


def make(name):
    out = render(name).resize((1024, 1024), Image.LANCZOS)
    path = OUT / f"icon-{name}.png"
    out.save(path)
    return out


# Windows 版：macOS 图标四周有约 10% 的透明留白，放进 Windows 任务栏会比别的图标小一圈。
# Windows 图标的主体应该几乎铺满画布，所以从同一张设计稿把圆角方块裁出来（只留一点边），再放大。
WIN_MARGIN = 26          # 裁切时圆角方块外留的边（1024 坐标），主体约占画布 94%
WIN_SIZES = [16, 20, 24, 32, 40, 48, 64, 256]  # 任务栏、标题栏、资源管理器、Alt+Tab 会用到的尺寸


def make_windows(name="dawn"):
    """生成 Windows 用的 icon.ico（直接写到 app/src-tauri/icons/），以及一张预览图 icon-<方案>-windows.png。"""
    big = render(name)
    a, b = (100 - WIN_MARGIN) * S, (924 + WIN_MARGIN) * S
    full = big.crop((a, a, b, b)).resize((1024, 1024), Image.LANCZOS)
    full.save(OUT / f"icon-{name}-windows.png")
    ico = OUT.parent.parent / "app" / "src-tauri" / "icons" / "icon.ico"
    full.save(ico, format="ICO", sizes=[(s, s) for s in WIN_SIZES])
    return full


def render(name):
    """按方案画出超采样（N×N）的图标。"""
    c = SCHEMES[name]
    cx = cy = N / 2
    img = Image.new("RGBA", (N, N), (0, 0, 0, 0))
    img.paste(gradient(*c["bg"]), (0, 0), body_mask())

    art = Image.new("RGBA", (N, N), (0, 0, 0, 0))
    d = ImageDraw.Draw(art)
    R = 268 * S  # 轨道半径
    # 轨道：一整圈细线（v2：删掉了外面那圈虚线环，小尺寸下它是噪点）
    d.ellipse([cx - R, cy - R, cx + R, cy + R], outline=hex2rgb(c["ring"], 210), width=7 * S)

    # 轨道上的小星（设备），连线指向中心
    angles = [-62, 22, 96, 158, 232]
    sizes = [30, 24, 34, 22, 26]
    for ang, sz, col in zip(angles, sizes, c["sats"]):
        t = math.radians(ang)
        x, y = cx + R * math.cos(t), cy + R * math.sin(t)
        # 连线：从小星到中心星外缘，留出空隙
        gap0, gap1 = (sz + 18) * S, 150 * S
        x0, y0 = x - gap0 * math.cos(t), y - gap0 * math.sin(t)
        x1, y1 = cx + gap1 * math.cos(t), cy + gap1 * math.sin(t)
        d.line([x0, y0, x1, y1], fill=hex2rgb(c["line"], 140), width=5 * S)
        d.ellipse([x - sz * S, y - sz * S, x + sz * S, y + sz * S], fill=hex2rgb(col), outline=hex2rgb(c["ring"]), width=5 * S)

    # 中心四角星的光晕（v2：透明度 150 → 120，星尖不再把粉洇到轨道上）
    glow = Image.new("RGBA", (N, N), hex2rgb(c["glow"], 0))  # 透明部分也用光晕色，模糊时不发灰
    ImageDraw.Draw(glow).ellipse([cx - 190 * S, cy - 190 * S, cx + 190 * S, cy + 190 * S], fill=hex2rgb(c["glow"], 120))
    glow = glow.filter(ImageFilter.GaussianBlur(70 * S))
    img.alpha_composite(glow)
    img.alpha_composite(art)

    # 中心四角星：只要主星（v2：215 → 195，离轨道留出呼吸空间；v3：去掉了斜 45° 的小副星，曲面上的四个小尖角没了）
    star = Image.new("RGBA", (N, N), (0, 0, 0, 0))
    sd = ImageDraw.Draw(star)
    sd.polygon(sparkle(cx, cy, 195 * S, p=3.4), fill=hex2rgb(c["star"]))
    sd.ellipse([cx - 16 * S, cy - 16 * S, cx + 16 * S, cy + 16 * S], fill=(255, 255, 255, 240))
    img.alpha_composite(star)

    # 主体边缘内描一圈极淡的高光，增加质感
    edge = Image.new("RGBA", (N, N), (0, 0, 0, 0))
    pad = 100 * S
    ImageDraw.Draw(edge).rounded_rectangle([pad, pad, N - pad, N - pad], radius=185 * S, outline=(255, 255, 255, 40), width=4 * S)
    # v2：再描一圈很淡的深色边，浅色底在浅色背景上也有边（深色方案上几乎看不见）
    ImageDraw.Draw(edge).rounded_rectangle([pad, pad, N - pad, N - pad], radius=185 * S, outline=(30, 30, 60, 32), width=2 * S)
    img.alpha_composite(edge)
    return img


def make_tray():
    """菜单栏 / 托盘用的单色模板图标：四角星 + 轨道圈 + 连线 + 卫星小圆，纯黑，系统按深浅菜单栏自己上色。

    用法：macOS 上 TrayIconBuilder 配 .icon_as_template(true)；Windows 托盘直接用这个当 16px 图标。
    v2：轨道圈更细（22 → 12），加了连线和卫星小圆；线和圆都比主图标粗一档，不然小尺寸下看不见。
    """
    cx = cy = N / 2
    img = Image.new("RGBA", (N, N), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    black = (0, 0, 0, 255)
    R = 300 * S
    d.ellipse([cx - R, cy - R, cx + R, cy + R], outline=black, width=12 * S)

    # 卫星小圆和连线：角度、大小和主图标一致，线宽加粗到 10*S
    angles = [-62, 22, 96, 158, 232]
    sizes = [30, 24, 34, 22, 26]
    for ang, sz in zip(angles, sizes):
        t = math.radians(ang)
        x, y = cx + R * math.cos(t), cy + R * math.sin(t)
        gap0, gap1 = (sz + 12) * S, 140 * S
        x0, y0 = x - gap0 * math.cos(t), y - gap0 * math.sin(t)
        x1, y1 = cx + gap1 * math.cos(t), cy + gap1 * math.sin(t)
        d.line([x0, y0, x1, y1], fill=black, width=10 * S)
        d.ellipse([x - sz * S, y - sz * S, x + sz * S, y + sz * S], fill=black)

    # 中心四角星：只要主星（v3：去掉了斜 45° 的小副星，曲面上的四个小尖角没了，星星更干净）
    d.polygon(sparkle(cx, cy, 250 * S, p=3.4), fill=black)
    # 中心挖一个透明小圆，星星在深色菜单栏上也有层次
    hole = Image.new("L", (N, N), 0)
    ImageDraw.Draw(hole).ellipse([cx - 22 * S, cy - 22 * S, cx + 22 * S, cy + 22 * S], fill=255)
    img.putalpha(Image.composite(Image.new("L", (N, N), 0), img.split()[3], hole))
    out = img.resize((1024, 1024), Image.LANCZOS)
    path = OUT / "icon-tray-template.png"
    out.save(path)
    return out


if __name__ == "__main__":
    if sys.argv[1:] == ["windows"]:
        make_windows("dawn")
        print("icon-dawn-windows.png, app/src-tauri/icons/icon.ico")
        sys.exit()
    names = sys.argv[1:] or list(SCHEMES)
    imgs = [make(n) for n in names]
    make_tray()
    print("icon-tray-template.png")
    if len(imgs) > 1:
        # 对比图：每个方案一列，上面大图，下面 64/32/16 像素的小图（检查小尺寸是否认得出）
        W = 420
        sheet = Image.new("RGBA", (W * len(imgs), 560), (236, 236, 240, 255))
        for i, im in enumerate(imgs):
            sheet.alpha_composite(im.resize((380, 380), Image.LANCZOS), (i * W + 20, 20))
            x = i * W + 60
            for s in (128, 64, 32, 16):
                sheet.alpha_composite(im.resize((s, s), Image.LANCZOS), (x, 420 + (128 - s) // 2))
                x += s + 24
        sheet.save(OUT / "compare.png")
        print("compare.png")
