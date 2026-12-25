"""Draws the 20 poses of NoteBro into assets/notebro.

Four colours stand for others: the app replaces them by the accent and its shades
(`tint` in src/brand.rs). Run it from the project folder: python3 scripts/notebro.py
"""

B, F, S, W = "#0A7AFF", "#A9D2FF", "#0862CC", "#FFFFFF"  # body, fold, shade, face

PAGE = (
    f'<path fill="{B}" d="M76 16H147C151 16 154 17 157 18V60L196 99H237C239 102 240 106 240 109V180'
    'C240 213 213 240 180 240H76C43 240 16 213 16 180V76C16 43 43 16 76 16Z"/>'
    f'<path fill="{F}" d="M155 18C160 19 165 21 169 25L231 87C235 91 237 96 238 101H179C166 101 155 90 155 77Z"/>'
)
L, R = 92, 164  # the eyes
Y = 136


def fill(d, c=W):
    return f'<path fill="{c}" d="{d}"/>'


def line(d, w=11, c=W):
    return f'<path fill="none" stroke="{c}" stroke-width="{w}" stroke-linecap="round" stroke-linejoin="round" d="{d}"/>'


def oval(x, y, rx, ry, c=W):
    return f'<ellipse fill="{c}" cx="{x}" cy="{y}" rx="{rx}" ry="{ry}"/>'


def eyes(rx=15, ry=22, dx=0, dy=0):
    return oval(L + dx, Y + dy, rx, ry) + oval(R + dx, Y + dy, rx, ry)


def happy(x):
    return line(f"M{x-17} {Y+7}Q{x} {Y-21} {x+17} {Y+7}")


def shut(x, y=Y):
    return line(f"M{x-17} {y}Q{x} {y+17} {x+17} {y}")


def lid(x, tilt=0):
    """Half shut; `tilt` lowers the inner end (angry) or the outer one (worried)."""
    s = 1 if x == L else -1
    a, b = Y - 8 - s * tilt, Y - 8 + s * tilt
    return fill(f"M{x-17} {a}L{x+17} {b}V{Y+6}A17 17 0 0 1 {x-17} {Y+6}Z")


def star(x, y, r, c=W):
    k = r * 0.22
    return fill(f"M{x} {y-r}Q{x+k} {y-k} {x+r} {y}Q{x+k} {y+k} {x} {y+r}Q{x-k} {y+k} {x-r} {y}Q{x-k} {y-k} {x} {y-r}Z", c)


def heart(x, y, r, c=W):
    return fill(f"M{x} {y+r}C{x-2.2*r} {y-0.2*r} {x-0.9*r} {y-1.5*r} {x} {y-0.45*r}C{x+0.9*r} {y-1.5*r} {x+2.2*r} {y-0.2*r} {x} {y+r}Z", c)


SMILE = fill("M88 178A10 10 0 0 0 79 192C104 219 152 219 177 192A10 10 0 0 0 168 178C148 197 108 197 88 178Z")


def laugh(w=40, h=40, y=174):
    return fill(f"M{128-w} {y}H{128+w}C{128+w} {y+h*1.25} {128-w} {y+h*1.25} {128-w} {y}Z") + oval(128, y + h * 0.7, w * 0.45, h * 0.18, F)


def hand(x, y, c=B):
    return f'<circle fill="{c}" cx="{x}" cy="{y}" r="17"/>'


def drop(x, y, r, c=F):
    return fill(f"M{x} {y-1.7*r}C{x+0.5*r} {y-0.8*r} {x+r} {y-0.3*r} {x+r} {y+0.2*r}A{r} {r} 0 0 1 {x-r} {y+0.2*r}C{x-r} {y-0.3*r} {x-0.5*r} {y-0.8*r} {x} {y-1.7*r}Z", c)


def note(x, y):
    return oval(x, y, 10, 8, B) + line(f"M{x+8} {y}V{y-34}Q{x+22} {y-30} {x+20} {y-16}", 6, B)


def zed(x, y, s):
    return line(f"M{x} {y}H{x+s}L{x} {y+s}H{x+s}", s * 0.3, B)


PENCIL = f'<g transform="rotate(35 214 196)">{fill("M205 128H223V188L214 208L205 188Z", F)}{fill("M205 128H223V140H205Z", S)}{fill("M210.500 200L214 208L217.500 200Z", S)}</g>'
CUP = fill("M178 172H226V200A20 20 0 0 1 206 220H198A20 20 0 0 1 178 200Z", F) + line("M226 182H232A10 10 0 0 1 232 204H224", 7, F) + line("M192 160Q186 150 192 142M208 160Q202 150 208 142", 6, F)
BOOK = fill("M50 186Q92 172 128 190Q164 172 206 186V238Q164 224 128 242Q92 224 50 238Z", F) + line("M128 192V238", 5, S)
RAYS = line("M8 40L-6 26M-2 84L-20 78M248 40L262 26M258 84L276 78", 8, B)

# name: what is behind the page, the face, what is before it, tilt, height, lift
POSES = {
    "idle": ("", eyes() + SMILE, "", 0, 1, 0),
    "wave": ("", eyes() + SMILE, hand(262, 74) + line("M274 40Q290 48 292 66", 7, B), -4, 1, 0),
    "write": ("", eyes(dx=6, dy=6) + line("M100 190Q122 204 146 188"), PENCIL + hand(222, 190, S), 0, 1, 0),
    "read": ("", eyes(ry=17, dy=2), BOOK + hand(48, 214, S) + hand(208, 214, S), 0, 1, 0),
    "think": ("", eyes(dx=8, dy=-10) + line("M112 192H150"), line("M240 -14A19 19 0 1 1 262 6Q258 10 258 18", 11, B) + oval(258, 38, 7, 7, B), 4, 1, 0),
    "cheer": ("", happy(L) + happy(R) + laugh(), hand(-8, 74) + hand(264, 74) + star(-10, 22, 15, B) + star(268, 24, 11, B), 0, 1.02, 14),
    "dance": ("", happy(L) + happy(R) + laugh(30, 32, 176), hand(-10, 92) + hand(262, 176) + note(-8, 44) + note(248, 28), 9, 1, 6),
    "excited": (RAYS, star(L, Y - 2, 27) + star(R, Y - 2, 27) + laugh(), "", 0, 1.03, 18),
    "laugh": ("", happy(L) + happy(R) + laugh(46, 50, 168), "", -5, 0.98, 0),
    "love": ("", heart(L, Y, 21) + heart(R, Y, 21) + SMILE, heart(252, 24, 15, B) + heart(276, 54, 9, B), 3, 1, 0),
    "proud": ("", happy(L) + happy(R) + SMILE, star(-6, 48, 15, B) + star(14, 16, 9, B), -3, 1.03, 0),
    "smug": ("", lid(L) + lid(R) + line("M104 196Q140 204 160 182"), "", 4, 1, 0),
    "wink": ("", oval(L, Y, 15, 22) + happy(R) + SMILE, star(262, 40, 13, B), 4, 1, 0),
    "sip": ("", shut(L) + shut(R) + line("M112 190Q128 202 144 190"), CUP + hand(178, 200, S), 0, 1, 0),
    "nap": ("", shut(L, Y + 4) + shut(R, Y + 4) + oval(128, 196, 11, 9), zed(196, -8, 20) + zed(222, -38, 28), 7, 0.96, 0),
    "sad": ("", lid(L, -6) + lid(R, -6) + line("M98 206Q128 180 158 206") + drop(76, 180, 9), "", -3, 0.97, 0),
    "worried": ("", eyes(12, 18) + line("M74 112L100 104M156 108L180 114", 8) + line("M98 196Q108 184 118 196T138 196T158 196", 10), drop(256, 50, 12), 0, 1, 0),
    "angry": ("", lid(L, 9) + lid(R, 9) + line("M100 206Q128 186 156 206"), line("M236 -2L252 -18M252 14L272 6M220 -14L224 -34", 8, B), 0, 0.98, 0),
    "startled": (RAYS, oval(L, Y - 4, 21, 27) + oval(R, Y - 4, 21, 27) + oval(L, Y - 4, 8, 11, B) + oval(R, Y - 4, 8, 11, B) + oval(128, 200, 13, 17), "", 0, 1.05, 12),
    "dizzy": ("", line(f"M{L-14} {Y-14}L{L+14} {Y+14}M{L+14} {Y-14}L{L-14} {Y+14}M{R-14} {Y-14}L{R+14} {Y+14}M{R+14} {Y-14}L{R-14} {Y+14}") + line("M98 196Q108 184 118 196T138 196T158 196", 10), star(40, -8, 12, B) + star(128, -22, 9, B) + star(214, -8, 12, B), -6, 1, 0),
}

if __name__ == "__main__":
    for name, (behind, face, front, tilt, tall, lift) in POSES.items():
        wide = 1 + (1 - tall) * 0.8
        shadow = 66 - lift
        with open(f"assets/notebro/notebro-{name}.svg", "w", newline="\n") as f:
            f.write(
                '<svg xmlns="http://www.w3.org/2000/svg" viewBox="-20 -54 296 296">'
                f'<ellipse cx="128" cy="230" rx="{shadow}" ry="7" fill="#000" fill-opacity="0.12"/>'
                f'<g transform="translate(128 {222-lift}) rotate({tilt}) scale({0.8*wide:.3f} {0.8*tall:.3f}) translate(-128 -240)">'
                f"{behind}{PAGE}{face}{front}</g></svg>\n"
            )
