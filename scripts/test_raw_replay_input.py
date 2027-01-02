import base64
import io
import json
import tempfile
import unittest
import zipfile
from pathlib import Path

from scripts.raw_replay_input import (
    adapt_record,
    first_difference,
    read_header,
    write_input,
)


class RawReplayInputTests(unittest.TestCase):
    def record(self, extra=None):
        journal = {
            "metadata": {"stageId": "main_00-01"},
            "randomSeed": 7,
            "runeList": [],
            "squad": [
                {
                    "charInstId": 1,
                    "tmplId": None,
                    "skinId": "char_test#2",
                    "skillIndex": 0,
                    "skillLvl": 1,
                    "level": 1,
                    "phase": 0,
                    "potentialRank": 0,
                    "favorBattlePhase": 0,
                    "uniequipId": "",
                    "uniequipLevel": 0,
                }
            ],
            "logs": [
                {
                    "timestamp": 1.5,
                    "op": 0,
                    "direction": 2,
                    "pos": {"row": 3, "col": 4},
                    "signiture": {"uniqueId": 0x80000001},
                }
            ],
        }
        replay = io.BytesIO()
        with zipfile.ZipFile(replay, "w") as archive:
            archive.writestr("default_entry", json.dumps({"journal": journal}))
        troop = {
            "chars": {
                "1": {
                    "charId": "char_test",
                    "level": 50,
                    "evolvePhase": 2,
                    "potentialRank": 5,
                    "favorPoint": 25570,
                    "mainSkillLvl": 7,
                    "skin": "char_test@summer#9",
                    "skills": [{"specializeLevel": 2}],
                    "currentEquip": "uniequip_test",
                    "equip": {"uniequip_test": {"level": 3}},
                    "tmpl": None,
                }
            }
        }
        return {
            "task_id": "fixture-1",
            "stage_id": "main_00-01",
            "task_data": {
                "replay": base64.b64encode(replay.getvalue()).decode(),
                "troop": json.dumps(troop, separators=(",", ":")),
                "extraParams": extra if extra is not None else {"runeList": []},
                "timeScale": 20,
            },
        }

    def test_adapter_uses_troop_state_and_journal_operations(self):
        text, metadata = adapt_record(
            self.record(),
            "res-1",
            [{"level": 0, "data": {"battlePhase": 0}}, {"level": 25570, "data": {"battlePhase": 100}}],
            {"uniequip_test"},
        )
        lines = text.splitlines()
        self.assertIn("member 2147483649 char_test 2 50 100 5 0 9 uniequip_test 3 skin=char_test@summer#9", lines)
        self.assertIn("op 3fc00000 0 2147483649 3 4 2", lines)
        self.assertEqual(metadata["unsupported"], [])

    def test_form_skin_is_used_when_the_troop_skin_is_empty(self):
        record = self.record()
        troop = json.loads(record["task_data"]["troop"])
        troop["chars"]["1"] |= {"skin": "", "tmpl": {"char_test": {"skinId": "char_test@form#1"}}}
        record["task_data"]["troop"] = json.dumps(troop)
        text, _ = adapt_record(record, "res-1", [{"level": 0, "data": {"battlePhase": 0}}], set())
        self.assertIn("skin=char_test@form#1", text)

    def test_header_gate_reports_missing_skin(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "input.trace.zst"
            write_input(
                self.record(),
                "res-1",
                path,
                [
                    {"level": 0, "data": {"battlePhase": 0}},
                    {"level": 25570, "data": {"battlePhase": 100}},
                ],
                {"uniequip_test"},
            )
            actual = read_header(path)
            golden = dict(actual, members=[dict(actual["members"][0], skin=None)])
            self.assertEqual(
                first_difference(golden, actual),
                "members[0].skin: golden=None, simulator='char_test@summer#9'",
            )

    def test_nonempty_runes_are_explicitly_unsupported(self):
        _, metadata = adapt_record(
            self.record({"runeList": ["rune"]}),
            "res-1",
            [
                {"level": 0, "data": {"battlePhase": 0}},
                {"level": 25570, "data": {"battlePhase": 100}},
            ],
            {"uniequip_test"},
        )
        self.assertEqual(metadata["unsupported"], ["non-empty extraParams.runeList is unsupported"])

    def test_invalid_time_scale_is_rejected(self):
        record = self.record()
        record["task_data"]["timeScale"] = 0
        with self.assertRaisesRegex(ValueError, "timeScale"):
            adapt_record(
                record,
                "res-1",
                [{"level": 0, "data": {"battlePhase": 0}}],
                {"uniequip_test"},
            )

    def test_battle_time_limit_is_reported_as_unsupported(self):
        _, metadata = adapt_record(
            self.record({"battleTimeLimit": 1}),
            "res-1",
            [{"level": 0, "data": {"battlePhase": 0}}],
            {"uniequip_test"},
        )
        self.assertEqual(metadata["unsupported"], ["extraParams.battleTimeLimit is unsupported"])


if __name__ == "__main__":
    unittest.main()
