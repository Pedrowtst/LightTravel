# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""The race has to be fair before a score from it means anything."""

import random
import unittest
from collections import Counter

from lightsuit import pairs as P


class Fair(unittest.TestCase):
    def test_no_word_belongs_to_two_pairs(self):
        words = Counter(w.lower() for p in P.POOL for w in p[1:])
        self.assertEqual([w for w, n in words.items() if n > 1], [])

    def test_every_deal_has_exactly_one_answer(self):
        rng, partner = random.Random(1), {}
        for _, a, b in P.POOL:
            partner[a], partner[b] = b, a
        for _ in range(3000):
            question, answer, cards = P.deal_one(rng)
            self.assertEqual((len(cards), len(set(cards))), (24, 24))
            self.assertEqual(cards.count(answer), 1)
            self.assertNotIn(question, cards)
            if question in partner:
                self.assertEqual(partner[question], answer)

    def test_the_answer_can_be_anywhere(self):
        rng, places = random.Random(2), Counter()
        for _ in range(12000):
            _, answer, cards = P.deal_one(rng)
            places[cards.index(answer)] += 1
        self.assertEqual(len(places), 24)
        self.assertLess(max(places.values()) / min(places.values()), 1.4)

    def test_boards_are_complete_pairs(self):
        rng = random.Random(3)
        for _ in range(2000):
            partner, cards = P.deal_board(rng)
            self.assertEqual((len(cards), len(set(cards))), (24, 24))
            self.assertTrue(all(partner[partner[c]] == c != partner[c] for c in cards))

    def test_a_real_game_cannot_be_predicted(self):
        """It draws from the system, so there is no seed to know."""
        self.assertIsInstance(P.Game(False).rng, random.SystemRandom)
        self.assertNotEqual(P.Game(True).cards, P.Game(True).cards)


class Cheating(unittest.TestCase):
    def play(self, board: bool, choose, clicks=6000) -> dict:
        game = P.Game(board, random.Random(4))
        for _ in range(clicks):
            game.shown = game.shown or 1.0
            game.click(choose(game))
        return game.score.report("", 60)

    def test_random_clicks_lose(self):
        rng = random.Random(5)
        full = lambda g: rng.choice([i for i, c in enumerate(g.cards) if c])  # noqa: E731
        for board in (False, True):
            result = self.play(board, full)
            self.assertLess(result["net_per_minute"], 0)
            self.assertLess(result["right"] / (result["right"] + result["wrong"]), 0.12)

    def test_a_fixed_path_loses(self):
        steps = iter(range(10**9))
        path = lambda g: next(i for i in (next(steps) % 24 for _ in range(99)) if g.cards[i])  # noqa: E731
        for board in (False, True):
            self.assertLess(self.play(board, path)["net_per_minute"], 0)

    def test_knowing_wins(self):
        result = self.play(False, lambda g: g.cards.index(g._answer), 100)
        self.assertEqual((result["right"], result["wrong"]), (100, 0))


if __name__ == "__main__":
    unittest.main()
