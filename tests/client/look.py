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
for what, at, wanted in ((
    ("the ground", (190, 560), (0xDB, 0xE1, 0xF7)),
    ("the card", (190, 98), (0xFF, 0xFF, 0xFF)),
    # `pulsar.py` said that the first repository is active and the second is paused.
    ("the switch that is on", (327, 118), (0xFF, 0xB8, 0x4D)),
    ("the switch that is off", (348, 171), (0x2A, 0x31, 0x60)),
)):
    assert near(color(*at), wanted), f"{what} has the color {color(*at)} and not {wanted}: the page is not drawn"
assert max(color(190, 40)) < 0x60, f"the head has the color {color(190, 40)}"
letters = sum(max(color(x, y)) < 0x60 for x in range(20, 200) for y in range(100, 118))
assert letters > 40, f"{letters} points of letters on the card"
print("the window shows its page")
