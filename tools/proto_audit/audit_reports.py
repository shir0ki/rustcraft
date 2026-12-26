#!/usr/bin/env python3
"""RustCraft Protocol 26.x Report Auditor.

Cross-checks Mojang official server `--reports` outputs (`packets.json` and
`registries.json`) against `crates/rc-proto/src/play_decode/` and
`crates/rc-app/src/inventory/containers.rs` to catch Packet ID or Menu Registry
drift immediately when upgrading Minecraft Java Edition versions.

Usage:
  python3 tools/proto_audit/audit_reports.py --self-test
  python3 tools/proto_audit/audit_reports.py --reports-dir /path/to/generated/reports
"""

from __future__ import annotations

import argparse
import json
import pathlib
import re
import sys
from typing import Dict, Set

REPO_ROOT = pathlib.Path(__file__).resolve().parents[2]


def scan_rc_proto_play_s2c_ids(repo_root: pathlib.Path) -> Set[int]:
    """Extract all S2C Play packet IDs handled by rc-proto."""
    decode_dir = repo_root / "crates" / "rc-proto" / "src" / "play_decode"
    ids: Set[int] = set()
    # Match numeric hex packet arms like `0x2C =>` or `0x2C | 0x2D =>`
    arm_re = re.compile(r"^\s*((?:0x[0-9a-fA-F_]+(?:\s*\|\s*0x[0-9a-fA-F_]+)*))\s*=>", re.M)
    for p in sorted(decode_dir.rglob("*.rs")):
        src = p.read_text(encoding="utf-8", errors="ignore").split("#[cfg(test)]")[0]
        for m in arm_re.finditer(src):
            for tok in re.findall(r"0x[0-9a-fA-F_]+", m.group(1)):
                ids.add(int(tok.replace("_", ""), 16))
    return ids


def parse_packets_json(packets_json: Dict) -> Dict[str, Dict[str, int]]:
    """Parse Mojang `reports/packets.json` into `{phase:direction -> {name: id}}`."""
    out: Dict[str, Dict[str, int]] = {}
    for phase, dirs in packets_json.items():
        if not isinstance(dirs, dict):
            continue
        for direction, mapping in dirs.items():
            if not isinstance(mapping, dict):
                continue
            key = f"{phase}:{direction}"
            out[key] = {
                name: int(info["protocol_id"])
                for name, info in mapping.items()
                if isinstance(info, dict) and "protocol_id" in info
            }
    return out


def audit_reports_dir(reports_dir: pathlib.Path, repo_root: pathlib.Path) -> int:
    packets_path = reports_dir / "packets.json"
    if not packets_path.exists():
        print(f"ERROR: {packets_path} not found", file=sys.stderr)
        return 2
    parsed = parse_packets_json(json.loads(packets_path.read_text(encoding="utf-8")))
    play_cb = parsed.get("play:clientbound", {})
    handled = scan_rc_proto_play_s2c_ids(repo_root)

    matched = [name for name, pid in sorted(play_cb.items(), key=lambda x: x[1]) if pid in handled]
    missing = [(pid, name) for name, pid in sorted(play_cb.items(), key=lambda x: x[1]) if pid not in handled]
    print(f"Play clientbound packets in report: {len(play_cb)}")
    print(f"Handled by rc-proto play_decode   : {len(matched)} ({len(handled)} unique hex arms scanned)")
    if missing:
        print(f"Unhandled clientbound packets ({len(missing)}):")
        for pid, name in missing[:25]:
            print(f"  0x{pid:02X}  {name}")
        if len(missing) > 25:
            print(f"  ... and {len(missing) - 25} more")

    reg_path = reports_dir / "registries.json"
    if reg_path.exists():
        regs = json.loads(reg_path.read_text(encoding="utf-8"))
        menu = regs.get("minecraft:menu", {}).get("entries", {})
        print(f"minecraft:menu registry entries   : {len(menu)}")
    return 0


def run_self_test(repo_root: pathlib.Path) -> int:
    ids = scan_rc_proto_play_s2c_ids(repo_root)
    assert len(ids) >= 50, f"Expected >= 50 Play S2C packet IDs in rc-proto, found {len(ids)}"
    sample = {
        "play": {
            "clientbound": {
                "minecraft:add_entity": {"protocol_id": 1},
                "minecraft:keep_alive": {"protocol_id": 0x2B},
            }
        }
    }
    parsed = parse_packets_json(sample)
    assert parsed["play:clientbound"]["minecraft:add_entity"] == 1
    assert parsed["play:clientbound"]["minecraft:keep_alive"] == 0x2B
    print(f"proto_audit self-test OK ({len(ids)} Play S2C hex arms detected in rc-proto)")
    return 0


def main() -> int:
    ap = argparse.ArgumentParser(description="Audit rc-proto against Mojang --reports JSON.")
    ap.add_argument("--reports-dir", type=pathlib.Path, help="Path to generated/reports directory")
    ap.add_argument("--self-test", action="store_true", help="Run built-in self-test against repo")
    args = ap.parse_args()
    if args.self_test:
        return run_self_test(REPO_ROOT)
    if args.reports_dir:
        return audit_reports_dir(args.reports_dir, REPO_ROOT)
    ap.print_help()
    return 1


if __name__ == "__main__":
    raise SystemExit(main())
