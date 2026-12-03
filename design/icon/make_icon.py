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
                 sats=["#e6b84c", "#3a9cf0", "#4fb39a", "#df5a5e", "#9a6cf0"]),  # v5：蓝偏天蓝、紫偏紫罗兰，色相差 28° → 53°
    # 米白纸张：和内置主题配色一致
    "paper": dict(bg=("#f7f2e8", "#efe7d8"), ring="#2a2930", line="#2a2930", star="#ec9bbd", glow="#ec9bbd",
                  sats=["#f2c84b", "#4f8fd1", "#5fae9e", "#df5a5e", "#8b7cf0"]),
}


# 周围五个点（设备）：（角度，离中心的距离，半径），按铺满 1024 画布的托盘图标给出；角度 0 在右、顺时针。
# 每隔 72° 一个（不会全都避开星芒：总有两个点离星尖只差 9°），这两个点放远一点、小一点，不贴着星尖；
# 大小、远近错开一点，不显得呆板。主图标按 DOTS_SCALE 缩进圆角方块里。
DOTS = [(27, 385, 88), (99, 432, 66), (171, 432, 72), (243, 385, 80), (315, 390, 76)]
DOTS_SCALE = 0.68  # 托盘图标铺满 1024，主图标主体只有 824，还要留边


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
    """按方案画出超采样（N×N）的图标。

    v5：和菜单栏图标统一构图：去掉轨道圈和连线，小圆不描边；星放大（195 → 231）、星心白点放大（16 → 39），
    周围五个点按 DOTS 排布。
    """
    c = SCHEMES[name]
    cx = cy = N / 2
    k = DOTS_SCALE
    img = Image.new("RGBA", (N, N), (0, 0, 0, 0))
    img.paste(gradient(*c["bg"]), (0, 0), body_mask())

    # 中心四角星的光晕（v2：透明度 150 → 120；v5：跟着星放大，190 → 210）
    glow = Image.new("RGBA", (N, N), hex2rgb(c["glow"], 0))  # 透明部分也用光晕色，模糊时不发灰
    ImageDraw.Draw(glow).ellipse([cx - 210 * S, cy - 210 * S, cx + 210 * S, cy + 210 * S], fill=hex2rgb(c["glow"], 120))
    img.alpha_composite(glow.filter(ImageFilter.GaussianBlur(70 * S)))

    # 周围五个点（设备）
    art = Image.new("RGBA", (N, N), (0, 0, 0, 0))
    d = ImageDraw.Draw(art)
    for (ang, dist, r), col in zip(DOTS, c["sats"]):
        t = math.radians(ang)
        dist, r = dist * k, r * k
        x, y = cx + dist * S * math.cos(t), cy + dist * S * math.sin(t)
        d.ellipse([x - r * S, y - r * S, x + r * S, y + r * S], fill=hex2rgb(col))
    img.alpha_composite(art)

    # 中心四角星和星心白点
    star = Image.new("RGBA", (N, N), (0, 0, 0, 0))
    sd = ImageDraw.Draw(star)
    sd.polygon(sparkle(cx, cy, 340 * k * S, p=3.0), fill=hex2rgb(c["star"]))
    hr = 58 * k
    sd.ellipse([cx - hr * S, cy - hr * S, cx + hr * S, cy + hr * S], fill=(255, 255, 255, 240))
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
    """菜单栏 / 托盘用的单色模板图标：中心四角星（带透明小孔）+ 周围五个小圆，纯黑，系统按深浅菜单栏自己上色。

    用法：macOS 上 TrayIconBuilder 配 .icon_as_template(true)；Windows 托盘直接用这个当 16px 图标。
    v2：轨道圈更细（22 → 12），加了连线和卫星小圆。
    v4：菜单栏里只有 18pt（36px）高，v3 的线和小圆在那里不到 1px，看不清，整体放大加粗。
    v5：简化：去掉轨道圈和连线，只留星和五个点；星放大（250 → 340），中心孔放大（22 → 58）。
        五个点的排布见 DOTS（主图标也用它）。
    """
    cx = cy = N / 2
    img = Image.new("RGBA", (N, N), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    black = (0, 0, 0, 255)
    for ang, dist, r in DOTS:
        t = math.radians(ang)
        x, y = cx + dist * S * math.cos(t), cy + dist * S * math.sin(t)
        d.ellipse([x - r * S, y - r * S, x + r * S, y + r * S], fill=black)

    d.polygon(sparkle(cx, cy, 340 * S, p=3.0), fill=black)
    # 中心挖一个透明小圆，对应主图标星心的白点
    hole = Image.new("L", (N, N), 0)
    ImageDraw.Draw(hole).ellipse([cx - 58 * S, cy - 58 * S, cx + 58 * S, cy + 58 * S], fill=255)
    img.putalpha(Image.composite(Image.new("L", (N, N), 0), img.split()[3], hole))
    out = img.resize((1024, 1024), Image.LANCZOS)
    path = OUT / "icon-tray-template.png"
    out.save(path)
    return out


if __name__ == "__main__":
    if sys.argv[1:] == ["tray"]:
        make_tray()
        print("icon-tray-template.png（拷到 app/src-tauri/icons/）")
        sys.exit()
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
