import copy
import json
import unittest
from pathlib import Path

from check import Check


class ActionChecks(unittest.TestCase):
    def load(self):
        root = Path(__file__).parents[2] / "prefab_data" / "actions"
        return (
            json.loads((root / "effect_index.json").read_text()),
            json.loads((root / "sources.json").read_text()),
        )

    def test_empty_child_list_is_rejected_except_for_equipment_switch(self):
        index, sources = self.load()
        sources = copy.deepcopy(sources)
        sources["effects"]["agoat2_birth_left_01_epoque#34"]["children"] = []
        with self.assertRaisesRegex(SystemExit, "unverified component"):
            Check.action_sources(index, sources, sources["resource"])

        index, sources = self.load()
        sources = copy.deepcopy(sources)
        sources["effects"]["mostma_skill_02_range_epoque#5_equipment_01"]["children"] = []
        Check.action_sources(index, sources, sources["resource"])


if __name__ == "__main__":
    unittest.main()
