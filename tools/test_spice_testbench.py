"""Tests for the SPICE pin parser, including under `python3 -O`."""

import unittest

from spice_testbench import subckt


class SubcktTests(unittest.TestCase):
    def test_numbered_pin_pairs(self):
        for pins in ("p1 n1", "p1 n1 p2 n2", "p1 n1 p2 n2 p3 n3"):
            with self.subTest(pins=pins):
                nodes = pins.split()
                self.assertEqual(
                    subckt(f"* stamp\n.subckt example {pins}\n.ends\n"),
                    ("example", nodes, len(nodes) // 2),
                )

    def test_incomplete_pin_pair(self):
        # Counting only complete pairs used to skip port 2 with Python -O.
        with self.assertRaises(ValueError):
            subckt(".subckt example p1 n1 p2\n.ends\n")

    def test_invalid_pin_sequences(self):
        for pins in ("", "n1 p1", "p1 n1 p3 n3", "p1 n1 p1 n1"):
            with self.subTest(pins=pins):
                with self.assertRaises(ValueError):
                    subckt(f".subckt example {pins}\n.ends\n")

    def test_missing_header_or_pins(self):
        for cir in (".ends\n", ".subckt example\n.ends\n", ".subckt example\np1 n1\n"):
            with self.subTest(cir=cir):
                with self.assertRaises(ValueError):
                    subckt(cir)
