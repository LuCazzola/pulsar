"""Whether a picture of the client's window (from `xwd`) shows its page: a web view that draws nothing reports no fault.
python3 -I tests/client/look.py <file>"""
import struct
import sys

data = open(sys.argv[1], "rb").read()
head = struct.unpack(">25I", data[:100])
start, width, height, order, line = head[0] + head[19] * 12, head[4], head[5], head[7], head[12]
assert head[11] == 32, f"{head[11]} bits for each point, and this reads 32"


def color(x, y):
    point = data[start + y * line + x * 4:][:4]
    return tuple(point[2::-1] if order == 0 else point[1:])


def near(found, wanted):
    return all(abs(a - b) <= 6 for a, b in zip(found, wanted))


assert (width, height) == (380, 640), f"the window has {width} x {height} points"
for what, at, wanted in (("the ground", (190, 600), (0xDB, 0xE1, 0xF7)), ("the card", (190, 72), (0xFF, 0xFF, 0xFF))):
    assert near(color(*at), wanted), f"{what} has the color {color(*at)} and not {wanted}: the page is not drawn"
assert max(color(190, 40)) < 0x60, f"the head has the color {color(190, 40)}"
letters = sum(max(color(x, y)) < 0x60 for x in range(20, 200) for y in range(78, 100))
assert letters > 100, "there are no letters on the card"
print("the window shows its page")
