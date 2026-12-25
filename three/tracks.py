"""Tracks that hold no music. Each piece of their sound says from which track it is, and from which place in it.

A track is made of pages of 32,768 frames. On every page, the left side is the same row of numbers in a mixed order, so one
number says where on the page it is. The right side is another mixed row, moved up by a step for each page, so left and right
together say which page it is. As a sound it would be noise. Nothing here plays it.
"""

import random
import struct
from array import array

RATE = 48_000
PAGE = 32_768
# Odd, so that no two pages are moved by the same amount.
STEP = 20_021
BACK = pow(STEP, -1, PAGE)
# The level: half of full volume.
LOW = 16_384
FRAME = 8


class Track:
    def __init__(self, name, seconds):
        self.name = name
        self.pages = -(-seconds * RATE // PAGE)
        self.frames = self.pages * PAGE
        # The same name always gives the same numbers.
        order = random.Random(name)
        self._left = order.sample(range(PAGE), PAGE)
        self._right = order.sample(range(PAGE), PAGE)
        self._where = [0] * PAGE
        for at, number in enumerate(self._left):
            self._where[number] = at
        self._sound = None

    def _page(self, page):
        up = page * STEP
        numbers = array("h", bytes(PAGE * 4))
        numbers[0::2] = array("h", [x - LOW for x in self._left])
        numbers[1::2] = array("h", [((x + up) & (PAGE - 1)) - LOW for x in self._right])
        return numbers

    def write_wav(self, path):
        size = self.frames * 4
        with open(path, "wb") as file:
            file.write(b"RIFF" + struct.pack("<I", size + 36) + b"WAVEfmt ")
            file.write(struct.pack("<IHHIIHH", 16, 1, 2, RATE, RATE * 4, 4, 16))
            file.write(b"data" + struct.pack("<I", size))
            for page in range(self.pages):
                file.write(self._page(page).tobytes())

    def sound(self):
        """The whole track as a player sends it: left and right of each frame, as floats of 32 bits."""
        if self._sound is None:
            parts = (array("f", [x / 32_768 for x in self._page(page)]).tobytes() for page in range(self.pages))
            self._sound = b"".join(parts)
        return self._sound

    def place(self, frame):
        """Where in this track a frame of 8 bytes is, or None when it isn't from it."""
        left, right = (x * 32_768 + LOW for x in struct.unpack("<2f", frame))
        if left != int(left) or right != int(right) or not (0 <= left < PAGE and 0 <= right < PAGE):
            return None
        at = self._where[int(left)]
        page = (int(right) - self._right[at]) * BACK % PAGE
        return page * PAGE + at if page < self.pages else None

    def piece(self, sound):
        """The place of the first frame, when all of this sound is from this track, one frame after the other."""
        at = self.place(sound[:FRAME])
        if at is None or self.sound()[at * FRAME : at * FRAME + len(sound)] != bytes(sound):
            return None
        return at
