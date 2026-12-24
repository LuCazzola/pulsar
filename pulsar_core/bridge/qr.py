"""A small QR code encoder, standard library only: bytes, error correction level L, versions 1 to 20
(858 bytes at most). It follows ISO/IEC 18004."""

EC_WORDS = [0, 7, 10, 15, 20, 26, 18, 20, 24, 30, 18, 20, 24, 26, 30, 22, 24, 28, 30, 28, 28]  # for each block, by version
BLOCKS = [0, 1, 1, 1, 1, 1, 2, 2, 2, 2, 4, 4, 4, 4, 4, 6, 6, 6, 6, 7, 8]
MOST = len(BLOCKS) - 1
MASKS = [lambda r, c: (r + c) % 2, lambda r, c: r % 2, lambda r, c: c % 3, lambda r, c: (r + c) % 3, lambda r, c: (r // 2 + c // 3) % 2,
         lambda r, c: r * c % 2 + r * c % 3, lambda r, c: (r * c % 2 + r * c % 3) % 2, lambda r, c: ((r + c) % 2 + r * c % 3) % 2]
FINDER = [1, 0, 1, 1, 1, 0, 1]


def modules(version):
    """How many modules hold data and error correction."""
    count = (16 * version + 128) * version + 64
    if version >= 2:
        marks = version // 7 + 2
        count -= (25 * marks - 10) * marks - 55
        if version >= 7:
            count -= 36
    return count


def data_words(version):
    return modules(version) // 8 - EC_WORDS[version] * BLOCKS[version]


def times(a, b):
    """The product in GF(256) with the polynomial 0x11d."""
    out = 0
    for bit in range(7, -1, -1):
        out = (out << 1) ^ ((out >> 7) * 0x11d) ^ ((b >> bit & 1) * a)
    return out


def correction(data, degree):
    """The Reed-Solomon words of one block."""
    divisor, root = [0] * (degree - 1) + [1], 1
    for _ in range(degree):
        divisor = [times(d, root) ^ (divisor[i + 1] if i + 1 < degree else 0) for i, d in enumerate(divisor)]
        root = times(root, 2)
    rest = [0] * degree
    for byte in data:
        factor = byte ^ rest[0]
        rest = [r ^ times(d, factor) for r, d in zip(rest[1:] + [0], divisor)]
    return rest


def words_of(data, version):
    """The code words in their final order."""
    size, wide = data_words(version), 8 if version < 10 else 16
    bits = f"0100{len(data):0{wide}b}" + "".join(f"{b:08b}" for b in data)
    bits += "0" * min(4, size * 8 - len(bits))
    bits += "0" * (-len(bits) % 8)
    words = [int(bits[i:i + 8], 2) for i in range(0, len(bits), 8)]
    words += [0xec if i % 2 == 0 else 0x11 for i in range(size - len(words))]
    count, degree = BLOCKS[version], EC_WORDS[version]
    short, longer, blocks, at = size // count, size % count, [], 0
    for i in range(count):
        length = short + (i >= count - longer)
        blocks.append(words[at:at + length])
        at += length
    checks = [correction(b, degree) for b in blocks]
    return [b[i] for i in range(short + 1) for b in blocks if i < len(b)] + [c[i] for i in range(degree) for c in checks]


def remainder(value, polynomial, degree):
    rest = value << degree
    for bit in range(value.bit_length() + degree - 1, degree - 1, -1):
        if rest >> bit & 1:
            rest ^= polynomial << (bit - degree)
    return value << degree | rest


def marks_at(version):
    """Where the alignment patterns are, on both axes."""
    if version == 1:
        return []
    count, last = version // 7 + 2, version * 4 + 10
    step = (version * 4 + count * 2 + 1) // (count * 2 - 2) * 2
    return [6] + [last - step * i for i in range(count - 2, -1, -1)]


def frame(version):
    """(grid with each fixed pattern, None where data goes)."""
    size = version * 4 + 17
    grid = [[None] * size for _ in range(size)]
    for i in range(size):
        grid[6][i] = grid[i][6] = 1 - i % 2
    for top, left in ((0, 0), (0, size - 7), (size - 7, 0)):
        for r in range(-1, 8):
            for c in range(-1, 8):
                if 0 <= top + r < size and 0 <= left + c < size:
                    grid[top + r][left + c] = int(max(abs(r - 3), abs(c - 3)) not in (2, 4))
    spots = marks_at(version)
    for r in spots:
        for c in spots:
            if (r, c) not in ((6, 6), (6, size - 7), (size - 7, 6)):
                for y in range(-2, 3):
                    for x in range(-2, 3):
                        grid[r + y][c + x] = int(max(abs(y), abs(x)) != 1)
    if version >= 7:
        bits = remainder(version, 0x1f25, 12)
        for i in range(18):
            grid[size - 11 + i % 3][i // 3] = grid[i // 3][size - 11 + i % 3] = bits >> i & 1
    name(grid, 0)  # the place of the format, so that no data goes there
    return grid


def name(grid, mask):
    """Write the format: level L and the mask, twice."""
    size, bits = len(grid), remainder(0b01 << 3 | mask, 0x537, 10) ^ 0x5412
    bit = [bits >> i & 1 for i in range(15)]
    for i, (r, c) in enumerate([(0, 8), (1, 8), (2, 8), (3, 8), (4, 8), (5, 8), (7, 8), (8, 8), (8, 7), (8, 5), (8, 4), (8, 3), (8, 2), (8, 1), (8, 0)]):
        grid[r][c] = bit[i]
    for i in range(8):
        grid[8][size - 1 - i] = bit[i]
    for i in range(8, 15):
        grid[size - 15 + i][8] = bit[i]
    grid[size - 8][8] = 1


def path(grid):
    """The free modules, in the order in which the data goes in."""
    size, up = len(grid), True
    for right in [*range(size - 1, 6, -2), 5, 3, 1]:
        for r in range(size - 1, -1, -1) if up else range(size):
            for c in (right, right - 1):
                if grid[r][c] is None:
                    yield r, c
        up = not up


def penalty(grid):
    """How hard the code is to read, as the standard counts it."""
    size, score = len(grid), 0
    for line in [*grid, *map(list, zip(*grid))]:
        run = 1
        for i in range(1, size + 1):
            if i < size and line[i] == line[i - 1]:
                run += 1
            else:
                score += run - 2 if run >= 5 else 0
                run = 1
        for i in range(size - 6):
            if line[i:i + 7] == FINDER:
                near = [line[max(0, i - 4):i], line[i + 7:i + 11]]
                score += 40 * any(not any(side) for side in near)
    score += 3 * sum(grid[r][c] == grid[r][c + 1] == grid[r + 1][c] == grid[r + 1][c + 1] for r in range(size - 1) for c in range(size - 1))
    dark = sum(map(sum, grid))
    return score + 10 * (abs(dark * 20 - size * size * 10) // (size * size))


def encode(data, mask=None):
    """The rows of the code, 1 for dark, without the quiet zone."""
    version = next((v for v in range(1, MOST + 1) if 4 + (8 if v < 10 else 16) + 8 * len(data) <= 8 * data_words(v)), None)
    if version is None:
        raise ValueError("that is too long for this QR code")
    words, empty = words_of(data, version), frame(version)
    spots = list(path(empty))
    bits = [w >> i & 1 for w in words for i in range(7, -1, -1)]
    bits += [0] * (len(spots) - len(bits))
    best = None
    for n in range(8) if mask is None else [mask]:
        grid = [row[:] for row in empty]
        for (r, c), bit in zip(spots, bits):
            grid[r][c] = bit ^ (MASKS[n](r, c) == 0)
        name(grid, n)
        score = penalty(grid) if mask is None else 0
        if best is None or score < best[0]:
            best = score, grid
    return best[1]


def lines(grid, quiet=4):
    """The code for a terminal: two rows of modules in one line, black on white in any colour scheme."""
    size = len(grid) + 2 * quiet
    full = [[0] * size for _ in range(quiet)] + [[0] * quiet + row + [0] * quiet for row in grid] + [[0] * size for _ in range(quiet + size % 2)]
    colour = {0: 231, 1: 16}  # white and black of the fixed part of the 256 colours, which no theme changes
    return ["".join(f"\x1b[38;5;{colour[a]};48;5;{colour[b]}m▀" for a, b in zip(full[r], full[r + 1])) + "\x1b[0m" for r in range(0, len(full), 2)]
