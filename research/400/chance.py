"""How likely is it that `page` found 124 right files against 117 by chance alone?

The input is the totals in the notebook of #400. The counts of each question ended
with their session, so no test that pairs the questions is possible.
"""
import math
import random

FILES, TODAY, PAGE = 161, (114, 120), 124
mean = sum(TODAY) / 2
gain = PAGE - mean

# 1. The spread comes from the two equal runs of `today`: a t test with one degree of freedom.
sd = abs(TODAY[0] - TODAY[1]) / math.sqrt(2)
t = gain / (sd * math.sqrt(1 + 1 / 2))
one = 0.5 - math.atan(t) / math.pi
print(f"spread of today: sd {sd:.2f}, t {t:.2f}, at least +{gain:.0f}: {one:.0%}, either way: {2 * one:.0%}")

# 2. Each file is found or not, alone, with the same chance in all runs.
random.seed(400)
N = 40_000
p = (sum(TODAY) + PAGE) / (3 * FILES)
run = lambda: random.binomialvariate(FILES, p)
gains = [run() - (run() + run()) / 2 for _ in range(N)]
up = sum(g >= gain for g in gains) / N
both = sum(abs(g) >= gain for g in gains) / N
print(f"files alone: p {p:.3f}, at least +{gain:.0f}: {up:.0%}, either way: {both:.0%}")
