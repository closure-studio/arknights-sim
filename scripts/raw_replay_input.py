#!/usr/bin/env python3
"""Convert ArkHook raw task_data into simulator input headers and gate them.

The adapter reads only a raw task record. A golden trace is an oracle for the
recorded resource/header check, never an input source for the simulation.
"""

from __future__ import annotations

import argparse
import base64
import hashlib
import io
import json
import math
import re
import struct
import subprocess
import sys
import zipfile
from pathlib import Path
from typing import Any, Iterable

KNOWN_EXTRA = {"runeList", "isMultipleBattle", "multipleBattleTimes", "battleTimeLimit"}
ID_RE = re.compile(r"^[A-Za-z0-9._-]+$")


def default_favor_table() -> Path:
    return Path(__file__).resolve().parents[2] / "ArkHost/ArknightsGamedataPure/excel/favor_table.json"


def sha256_bytes(value: bytes) -> str:
    return hashlib.sha256(value).hexdigest()


def sha256_json(value: Any) -> str:
    return sha256_bytes(
        json.dumps(value, ensure_ascii=False, separators=(",", ":"), sort_keys=True).encode()
    )


def encode_key(value: str) -> str:
    return value.replace("%", "%0025").replace(" ", "%0020")


def f32_bits(value: Any) -> str:
    number = float(value)
    if number < 0 or number >= 2**31 or not number == number or number in (
        float("inf"),
        float("-inf"),
    ):
        raise ValueError(f"invalid operation timestamp: {value!r}")
    return f"{struct.unpack('<I', struct.pack('<f', number))[0]:08x}"


def decode_journal(replay: Any) -> tuple[dict[str, Any], bytes]:
    if not isinstance(replay, str) or not replay:
        raise ValueError("task_data.replay must be a non-empty base64 string")
    payload = base64.b64decode(replay, validate=True)
    with zipfile.ZipFile(io.BytesIO(payload)) as archive:
        journal = json.loads(archive.read("default_entry"))["journal"]
    if not isinstance(journal, dict):
        raise ValueError("replay journal must be an object")
    return journal, payload


def troop_object(value: Any) -> dict[str, Any]:
    if isinstance(value, str):
        value = json.loads(value)
    if not isinstance(value, dict) or not isinstance(value.get("chars"), dict):
        raise ValueError("task_data.troop must be a complete troop object")
    return value


def default_battle_equip_table() -> Path:
    return (
        Path(__file__).resolve().parents[2]
        / "ArkHost/ArknightsGamedataPure/excel/battle_equip_table.json"
    )


def load_battle_equip_keys(path: Path) -> set[str]:
    value = json.loads(path.read_text(encoding="utf-8"))
    if not isinstance(value, dict):
        raise ValueError(f"{path}: battle_equip_table must be an object")
    return set(value)


def load_favor_frames(path: Path) -> list[dict[str, Any]]:
    value = json.loads(path.read_text(encoding="utf-8"))
    frames = value.get("favorFrames") if isinstance(value, dict) else None
    if not isinstance(frames, list) or not frames:
        raise ValueError(f"{path}: favorFrames must be a non-empty array")
    return frames


def favor_phase(point: Any, frames: list[dict[str, Any]]) -> int:
    value = int(point)
    index = 0
    for index, frame in enumerate(frames):
        if int(frame["level"]) > value:
            index -= 1
            break
    index = max(index, 0)
    return int(frames[index]["data"]["battlePhase"])


def check_extra(extra: Any, journal: dict[str, Any]) -> list[str]:
    if extra is None:
        extra = {}
    if not isinstance(extra, dict):
        return ["extraParams must be an object or null"]
    failures: list[str] = []
    unknown = sorted(set(extra) - KNOWN_EXTRA)
    if unknown:
        failures.append(f"extraParams unknown keys: {','.join(unknown)}")
    if extra.get("runeList") not in (None, [], ""):
        failures.append("non-empty extraParams.runeList is unsupported")
    if journal.get("runeList") not in (None, [], ""):
        failures.append("non-empty journal.runeList is unsupported")
    if extra.get("isMultipleBattle"):
        failures.append("multiple battles are unsupported")
    if extra.get("multipleBattleTimes", 0) not in (None, 0):
        failures.append("extraParams.multipleBattleTimes is unsupported")
    if extra.get("battleTimeLimit") not in (None, 0, ""):
        failures.append("extraParams.battleTimeLimit is unsupported")

    return failures


def member_lines(
    journal: dict[str, Any],
    troop: dict[str, Any],
    favor_frames: list[dict[str, Any]],
    equip_keys: set[str],
) -> tuple[list[str], list[dict[str, Any]]]:
    squad = journal.get("squad")
    if not isinstance(squad, list) or not squad:
        raise ValueError("journal.squad must be a non-empty array")
    lines: list[str] = []
    normalized: list[dict[str, Any]] = []
    for index, raw in enumerate(squad):
        if not isinstance(raw, dict):
            raise ValueError(f"journal.squad[{index}] must be an object")
        try:
            inst_id = int(raw["charInstId"])
            troop_char = troop["chars"][str(inst_id)]
            char_id = troop_char["charId"]
            character = raw.get("tmplId") or char_id
            phase = int(troop_char["evolvePhase"])
            level = int(troop_char["level"])
            favor = favor_phase(troop_char["favorPoint"], favor_frames)
            potential = int(troop_char["potentialRank"])
            skill = int(raw["skillIndex"])
            tmpl = troop_char.get("tmpl")
            form = tmpl.get(character, {}) if isinstance(tmpl, dict) else {}

            form_skills = form.get("skills") if isinstance(form, dict) else None
            skills = form_skills if isinstance(form_skills, list) and form_skills else troop_char.get("skills", [])
            specialization = 0
            if skill >= 0 and skill < len(skills) and isinstance(skills[skill], dict):
                specialization = int(skills[skill].get("specializeLevel", 0))
            skill_level = 0 if skill == -1 else int(troop_char["mainSkillLvl"]) + specialization
            skin = troop_char.get("skin") or form.get("skinId") or raw.get("skinId")
            effective_equip = (
                form.get("currentEquip") if isinstance(form, dict) else None
            ) or troop_char.get("currentEquip")
            equip = raw.get("uniequipId") or (
                effective_equip if effective_equip in equip_keys else None
            ) or None
            equip_level = int(raw.get("uniequipLevel", 0))
            if not raw.get("uniequipId") and equip:
                form_equip = (
                    form.get("equip", {}) if isinstance(form, dict) else {}
                ) or troop_char.get("equip", {})
                equip_level = int(form_equip.get(equip, {}).get("level", 0))
        except (KeyError, TypeError, ValueError) as error:
            raise ValueError(f"invalid journal.squad[{index}]: {error}") from error
        if not isinstance(troop_char, dict) or not isinstance(character, str) or not character:
            raise ValueError(f"journal.squad[{index}] has no effective character")
        if not isinstance(skin, str) or not skin:
            raise ValueError(f"journal.squad[{index}] has no effective skin")
        if not 0 <= inst_id < 2**31:
            raise ValueError(f"journal.squad[{index}].charInstId out of range")
        if skill == -1 and skill_level != 0:
            raise ValueError(f"journal.squad[{index}] has skill -1 with nonzero skill level")
        if skill >= 0 and skill_level <= 0:
            raise ValueError(f"journal.squad[{index}] has a skill with nonpositive skill level")
        if equip and equip_level <= 0:
            raise ValueError(f"journal.squad[{index}] has a module with nonpositive level")
        card = 0x80000000 | inst_id
        fields = [
            str(card),
            encode_key(character),
            str(phase),
            str(level),
            str(favor),
            str(potential),
            str(skill),
            str(skill_level),
        ]
        if equip:
            fields += [encode_key(equip), str(equip_level)]
        fields += [f"skin={encode_key(skin)}"]
        lines.append("member " + " ".join(fields))
        normalized.append(
            {
                "card": card,
                "character": character,
                "phase": phase,
                "level": level,
                "favor": favor,
                "potential": potential,
                "skill": skill,
                "skill_level": skill_level,
                "module": None if not equip else {"id": equip, "level": equip_level},
                "skin": skin,
                "char_inst_id": inst_id,
            }
        )
    return lines, normalized


def operation_lines(journal: dict[str, Any]) -> tuple[list[str], list[dict[str, Any]]]:
    logs = journal.get("logs")
    if not isinstance(logs, list):
        raise ValueError("journal.logs must be an array")
    lines: list[str] = []
    normalized: list[dict[str, Any]] = []
    for index, raw in enumerate(logs):
        if not isinstance(raw, dict) or not isinstance(raw.get("signiture"), dict):
            raise ValueError(f"journal.logs[{index}] must contain signiture")
        try:
            stamp = f32_bits(raw["timestamp"])
            op = int(raw["op"])
            card = int(raw["signiture"]["uniqueId"])
            row = int(raw["pos"]["row"])
            col = int(raw["pos"]["col"])
            direction = int(raw["direction"])
        except (KeyError, TypeError, ValueError) as error:
            raise ValueError(f"invalid journal.logs[{index}]: {error}") from error
        if not 0 <= card < 2**32:
            raise ValueError(f"journal.logs[{index}].signiture.uniqueId out of range")
        lines.append(f"op {stamp} {op} {card} {row} {col} {direction}")
        normalized.append(
            {
                "stamp": stamp,
                "op": op,
                "card": card,
                "row": row,
                "col": col,
                "direction": direction,
            }
        )
    return lines, normalized


def adapt_record(
    record: dict[str, Any],
    resource: str,
    favor_frames: list[dict[str, Any]],
    equip_keys: set[str],
) -> tuple[str, dict[str, Any]]:
    if not isinstance(record, dict) or not isinstance(record.get("task_data"), dict):
        raise ValueError("record must contain task_data")
    task = record["task_data"]
    for key in ("replay", "troop", "extraParams", "timeScale"):
        if key not in task:
            raise ValueError(f"task_data missing {key}")
    scale = task["timeScale"]
    if (
        isinstance(scale, bool)
        or not isinstance(scale, (int, float))
        or not math.isfinite(scale)
        or scale <= 0
    ):
        raise ValueError("task_data.timeScale must be a positive finite number")
    journal, replay_bytes = decode_journal(task["replay"])
    troop = troop_object(task["troop"])
    stage = record.get("stage_id") or journal.get("metadata", {}).get("stageId")
    if not isinstance(stage, str) or not stage:
        raise ValueError("stage_id must be non-empty")
    if journal.get("metadata", {}).get("stageId") != stage:
        raise ValueError("stage_id differs from replay metadata")
    unsupported = check_extra(task["extraParams"], journal)
    members, normalized_members = member_lines(journal, troop, favor_frames, equip_keys)
    operations, normalized_operations = operation_lines(journal)
    seed = int(journal["randomSeed"])
    text = "\n".join(
        [
            f"trace 4 {resource}",
            f"stage {encode_key(stage)}",
            f"run seed={seed}",
            *members,
            *operations,
            "F 0",
            "",
        ]
    )
    metadata = {
        "task_id": record.get("task_id", record.get("id")),
        "stage_id": stage,
        "resource": resource,
        "seed": seed,
        "replay_sha256": sha256_bytes(task["replay"].encode()),
        "replay_archive_sha256": sha256_bytes(replay_bytes),
        "troop_sha256": sha256_bytes(
            task["troop"].encode()
            if isinstance(task["troop"], str)
            else json.dumps(task["troop"], ensure_ascii=False, separators=(",", ":")).encode()
        ),
        "extra_params_sha256": sha256_json(task["extraParams"]),
        "time_scale": task["timeScale"],
        "journal_sha256": sha256_json(journal),
        "favor_table_sha256": sha256_json(favor_frames),
        "members": normalized_members,
        "operations": normalized_operations,
        "unsupported": unsupported,
    }
    return text, metadata


def write_input(
    record: dict[str, Any],
    resource: str,
    output: Path,
    favor_frames: list[dict[str, Any]],
    equip_keys: set[str],
) -> dict[str, Any]:
    text, metadata = adapt_record(record, resource, favor_frames, equip_keys)
    output.parent.mkdir(parents=True, exist_ok=True)
    subprocess.run(["zstd", "-qf", "-o", output], input=text.encode(), check=True)
    metadata["simulator_input"] = str(output)
    metadata["simulator_input_sha256"] = sha256_bytes(output.read_bytes())
    return metadata


def read_header(path: Path) -> dict[str, Any]:
    lines: list[str] = []
    with subprocess.Popen(["zstd", "-dcq", path], stdout=subprocess.PIPE, encoding="utf-8") as process:
        for line in process.stdout:
            if line.startswith("F "):
                break
            lines.append(line.rstrip("\n"))
        else:
            if process.wait():
                raise ValueError(f"{path}: invalid zstd file")
    if len(lines) < 3 or not lines[0].startswith("trace 4 "):
        raise ValueError(f"{path}: invalid trace header")
    header: dict[str, Any] = {
        "resource": lines[0][8:],
        "stage_id": lines[1][6:] if lines[1].startswith("stage ") else None,
        "seed": int(lines[2][9:]) if lines[2].startswith("run seed=") else None,
        "members": [],
        "operations": [],
    }
    if not header["stage_id"] or header["seed"] is None:
        raise ValueError(f"{path}: invalid stage or seed header")
    for line in lines[3:]:
        words = line.split(" ")
        if words[0] == "member":
            if len(words) < 9:
                raise ValueError(f"{path}: malformed member line")
            module = None
            skin = None
            rest = words[9:]
            if rest and not rest[0].startswith("skin="):
                if len(rest) < 2:
                    raise ValueError(f"{path}: malformed module fields")
                module = {"id": rest[0], "level": int(rest[1])}
                rest = rest[2:]
            if rest:
                if len(rest) != 1 or not rest[0].startswith("skin="):
                    raise ValueError(f"{path}: malformed skin field")
                skin = rest[0][5:]
            header["members"].append(
                {
                    "card": int(words[1]),
                    "character": words[2],
                    "phase": int(words[3]),
                    "level": int(words[4]),
                    "favor": int(words[5]),
                    "potential": int(words[6]),
                    "skill": int(words[7]),
                    "skill_level": int(words[8]),
                    "module": module,
                    "skin": skin,
                }
            )
        elif words[0] == "op":
            if len(words) != 7:
                raise ValueError(f"{path}: malformed operation line")
            header["operations"].append(
                {
                    "stamp": words[1],
                    "op": int(words[2]),
                    "card": int(words[3]),
                    "row": int(words[4]),
                    "col": int(words[5]),
                    "direction": int(words[6]),
                }
            )
        else:
            raise ValueError(f"{path}: unexpected header line {line!r}")
    return header


def first_difference(expected: dict[str, Any], actual: dict[str, Any]) -> str | None:
    for field in ("resource", "stage_id", "seed"):
        if expected[field] != actual[field]:
            return f"{field}: golden={expected[field]!r}, simulator={actual[field]!r}"
    for name in ("members", "operations"):
        left, right = expected[name], actual[name]
        if len(left) != len(right):
            return f"{name}.length: golden={len(left)}, simulator={len(right)}"
        for index, (a, b) in enumerate(zip(left, right, strict=True)):
            fields = (
                (
                    "card",
                    "character",
                    "phase",
                    "level",
                    "favor",
                    "potential",
                    "skill",
                    "skill_level",
                    "module",
                    "skin",
                )
                if name == "members"
                else ("stamp", "op", "card", "row", "col", "direction")
            )
            for field in fields:
                if a.get(field) != b.get(field):
                    return f"{name}[{index}].{field}: golden={a.get(field)!r}, simulator={b.get(field)!r}"
    return None


def iter_records(path: Path) -> Iterable[dict[str, Any]]:
    document = json.loads(path.read_text(encoding="utf-8"))
    records = document.get("battle_records") if isinstance(document, dict) else document
    if not isinstance(records, list):
        raise ValueError(f"{path}: expected an array or battle_records array")
    yield from records


def load_by_id(path: Path) -> dict[str, dict[str, Any]]:
    result: dict[str, dict[str, Any]] = {}
    for record in iter_records(path):
        identity = record.get("task_id", record.get("id"))
        if not isinstance(identity, str) or not ID_RE.fullmatch(identity):
            raise ValueError(f"{path}: unsafe task id {identity!r}")
        if identity in result:
            raise ValueError(f"{path}: duplicate task id {identity}")
        result[identity] = record
    return result


def build_manifest(args: argparse.Namespace) -> int:
    original = load_by_id(args.original_records)
    retry = load_by_id(args.retry_records) if args.retry_records else {}
    verification = json.loads(args.verification.read_text()) if args.verification else {"verified": []}
    retry_map = {row["task_id"]: row for row in verification.get("verified", [])}
    args.output.mkdir(parents=True, exist_ok=True)
    favor_frames = load_favor_frames(args.favor_table)
    equip_keys = load_battle_equip_keys(args.battle_equip_table)
    resource: str | None = None
    entries: list[tuple[str, dict[str, Any], Path, str]] = []
    original_without_golden = 0
    for task_id, record in original.items():
        golden = args.golden_dir / f"{task_id}.trace.zst"
        if golden.exists():
            entries.append((task_id, record, golden, "original"))
        else:
            original_without_golden += 1
    for retry_id, row in retry_map.items():
        record = retry.get(retry_id)
        golden = args.retry_golden_dir / f"{retry_id}.trace.zst" if args.retry_golden_dir else None
        if record is None or golden is None or not golden.exists():
            raise ValueError(f"missing retry record or golden trace for {retry_id}")
        canonical = row["original_id"]
        text, metadata = adapt_record(record, "unused", favor_frames, equip_keys)
        if metadata["replay_sha256"] != row["replay_hash"]:
            raise ValueError(f"retry replay hash mismatch for {retry_id}")
        entries = [entry for entry in entries if entry[0] != canonical]
        entries.append((canonical, record, golden, "retry"))
    entries.sort(key=lambda item: item[0])
    if not entries:
        raise ValueError("no golden traces matched the source records")
    rows: list[dict[str, Any]] = []
    for canonical, record, golden, source_kind in entries:
        golden_header = read_header(golden)
        resource = resource or golden_header["resource"]
        if resource != golden_header["resource"]:
            raise ValueError("golden traces contain multiple resource versions")
        input_path = args.output / "inputs" / f"{canonical}.trace.zst"
        metadata = write_input(record, resource, input_path, favor_frames, equip_keys)
        actual_header = read_header(input_path)
        mismatch = first_difference(golden_header, actual_header)
        metadata.update(
            {
                "canonical_id": canonical,
                "record_source": source_kind,
                "record_id": record.get("task_id", record.get("id")),
                "golden_trace": str(golden),
                "golden_trace_sha256": sha256_bytes(golden.read_bytes()),
                "golden_header": golden_header,
                "header_status": "match" if mismatch is None else "input_mismatch",
                "header_first_difference": mismatch,
            }
        )
        rows.append(metadata)
    manifest = args.output / "manifest.jsonl"
    with manifest.open("w", encoding="utf-8") as stream:
        for row in rows:
            stream.write(json.dumps(row, ensure_ascii=False, separators=(",", ":")) + "\n")
    summary = {
        "format": "arknights-sim-raw-replay 1",
        "records": len(rows),
        "original_records": len(original),
        "original_without_golden": original_without_golden,
        "retry_replacements": len(retry_map),
        "header_matches": sum(row["header_status"] == "match" for row in rows),
        "input_mismatches": sum(row["header_status"] != "match" for row in rows),
        "unsupported": sum(bool(row["unsupported"]) for row in rows),
        "resource": resource,
        "manifest_sha256": sha256_bytes(manifest.read_bytes()),
        "source_records": str(args.original_records),
        "retry_records": str(args.retry_records) if args.retry_records else None,
    }
    (args.output / "summary.json").write_text(json.dumps(summary, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(summary, ensure_ascii=False, indent=2))
    return 0 if summary["input_mismatches"] == 0 and summary["unsupported"] == 0 else 1


def convert_one(args: argparse.Namespace) -> int:
    records = load_by_id(args.records) if args.task_id else None
    record = records[args.task_id] if records is not None else next(iter(iter_records(args.records)))
    metadata = write_input(
        record,
        args.resource,
        args.output,
        load_favor_frames(args.favor_table),
        load_battle_equip_keys(args.battle_equip_table),
    )
    print(json.dumps(metadata, ensure_ascii=False, indent=2))
    return 0


def parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)
    convert = sub.add_parser("convert", help="write one simulator input header")
    convert.add_argument("--records", type=Path, required=True)
    convert.add_argument("--task-id")
    convert.add_argument("--resource", required=True)
    convert.add_argument("--output", type=Path, required=True)
    convert.add_argument("--favor-table", type=Path, default=default_favor_table())
    convert.add_argument("--battle-equip-table", type=Path, default=default_battle_equip_table())
    convert.set_defaults(func=convert_one)
    manifest = sub.add_parser("manifest", help="build the canonical raw-input manifest and header gate")
    manifest.add_argument("--original-records", type=Path, required=True)
    manifest.add_argument("--retry-records", type=Path)
    manifest.add_argument("--verification", type=Path)
    manifest.add_argument("--golden-dir", type=Path, required=True)
    manifest.add_argument("--retry-golden-dir", type=Path)
    manifest.add_argument("--output", type=Path, required=True)
    manifest.add_argument("--favor-table", type=Path, default=default_favor_table())
    manifest.add_argument("--battle-equip-table", type=Path, default=default_battle_equip_table())
    manifest.set_defaults(func=build_manifest)

    return parser


if __name__ == "__main__":
    arguments = parser().parse_args()
    try:
        raise SystemExit(arguments.func(arguments))
    except (KeyError, OSError, ValueError, zipfile.BadZipFile, json.JSONDecodeError) as error:
        print(f"raw replay input: {error}", file=sys.stderr)
        raise SystemExit(2)
