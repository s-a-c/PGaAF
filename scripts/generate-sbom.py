#!/usr/bin/env python3
"""Deterministic CycloneDX 1.5 JSON SBOM generator for PGaAF v3 (ADR-087).

Uses only Python stdlib + `cargo metadata --locked --format-version 1`.
Enforces Axiom A8 license isolation: the `headless` partition fails closed if
any resolved package contains `slint` in its name or `GPL-3.0` in its license.
"""

from __future__ import annotations

import argparse
import collections
import datetime
import json
import os
import subprocess
import sys
import uuid
from pathlib import Path

HEADLESS_ROOT_PACKAGES = (
    "pgaaf-bin-cli",
    "pgaaf-bin-gateway",
    "pgaaf-bin-dba-ops",
    "pgaaf-forma",
)
DESKTOP_ROOT_PACKAGES = ("pgaaf-surface-desktop-slint",)
# Fixed project UUIDv5 namespace for deterministic CycloneDX serialNumber generation.
SERIAL_NAMESPACE = uuid.UUID("7f36e3b0-778b-4a9c-9a67-8cb37a9c1831")


def load_cargo_metadata(manifest_path: str, target: str | None) -> dict:
    cmd = ["cargo", "metadata", "--locked", "--format-version", "1", "--manifest-path", manifest_path]
    if target:
        cmd.extend(["--filter-platform", target])
    proc = subprocess.run(cmd, capture_output=True, text=True, check=False)
    if proc.returncode != 0:
        sys.stderr.write(f"error: cargo metadata failed: {proc.stderr}\n")
        raise SystemExit(1)
    return json.loads(proc.stdout)


def resolve_closure(metadata: dict, root_names: tuple[str, ...]) -> tuple[dict[str, dict], dict[str, list[str]]]:
    packages_by_id = {pkg["id"]: pkg for pkg in metadata["packages"]}
    ids_by_name = {pkg["name"]: pkg["id"] for pkg in metadata["packages"]}
    resolve_nodes = {node["id"]: node for node in metadata["resolve"]["nodes"]}

    roots: list[str] = []
    for name in root_names:
        if name not in ids_by_name:
            sys.stderr.write(f"error: root package '{name}' missing from cargo metadata\n")
            raise SystemExit(1)
        roots.append(ids_by_name[name])

    visited: set[str] = set()
    queue: collections.deque[str] = collections.deque(roots)
    deps_map: dict[str, list[str]] = {}

    while queue:
        pkg_id = queue.popleft()
        if pkg_id in visited:
            continue
        visited.add(pkg_id)
        node = resolve_nodes.get(pkg_id)
        if node is None:
            deps_map[pkg_id] = []
            continue
        children = sorted(
            {
                dep["pkg"]
                for dep in node.get("deps", [])
                if dep.get("pkg") in packages_by_id
                and any(dk.get("kind") in (None, "normal", "build") for dk in dep.get("dep_kinds", []))
            }
        )
        deps_map[pkg_id] = children
        for child_id in children:
            if child_id not in visited:
                queue.append(child_id)

    closure_pkgs = {pkg_id: packages_by_id[pkg_id] for pkg_id in visited}
    return closure_pkgs, deps_map


def enforce_headless_license_isolation(closure_pkgs: dict[str, dict]) -> None:
    violations: list[str] = []
    for pkg in sorted(closure_pkgs.values(), key=lambda p: (p["name"], p["version"])):
        name_lower = pkg["name"].lower()
        lic = str(pkg.get("license") or "")
        if "slint" in name_lower:
            violations.append(f"{pkg['name']}@{pkg['version']}: Slint crate in headless partition")
        if "gpl-3.0" in lic.lower():
            violations.append(f"{pkg['name']}@{pkg['version']}: copyleft license '{lic}' in headless partition")
    if violations:
        sys.stderr.write("error: A8 headless license isolation check failed:\n")
        for item in violations:
            sys.stderr.write(f"  - {item}\n")
        raise SystemExit(1)


def package_purl(pkg: dict) -> str:
    return f"pkg:cargo/{pkg['name']}@{pkg['version']}"


def format_timestamp(epoch_seconds: int) -> str:
    return datetime.datetime.fromtimestamp(epoch_seconds, tz=datetime.timezone.utc).strftime(
        "%Y-%m-%dT%H:%M:%SZ"
    )


def build_cyclonedx(partition: str, version: str, epoch_seconds: int, metadata: dict) -> dict:
    root_names = HEADLESS_ROOT_PACKAGES if partition == "headless" else DESKTOP_ROOT_PACKAGES
    closure_pkgs, deps_map = resolve_closure(metadata, root_names)
    if partition == "headless":
        enforce_headless_license_isolation(closure_pkgs)

    sorted_pkgs = sorted(closure_pkgs.values(), key=lambda p: (p["name"], p["version"], p["id"]))
    components: list[dict] = []
    for pkg in sorted_pkgs:
        ref = package_purl(pkg)
        comp: dict = {
            "type": "library",
            "bom-ref": ref,
            "name": pkg["name"],
            "version": pkg["version"],
            "purl": ref,
        }
        if pkg.get("license"):
            comp["licenses"] = [{"expression": pkg["license"]}]
        if pkg.get("description"):
            comp["description"] = " ".join(str(pkg["description"]).split())
        components.append(comp)

    ref_by_id = {pkg["id"]: package_purl(pkg) for pkg in sorted_pkgs}
    dependencies: list[dict] = []
    for pkg in sorted_pkgs:
        child_refs = sorted({ref_by_id[cid] for cid in deps_map.get(pkg["id"], []) if cid in ref_by_id})
        dependencies.append({"ref": package_purl(pkg), "dependsOn": child_refs})

    digest_input = f"{partition}:{version}:" + ",".join(c["bom-ref"] for c in components)
    serial = f"urn:uuid:{uuid.uuid5(SERIAL_NAMESPACE, digest_input)}"
    root_component_name = f"pgaaf-{partition}"
    root_license = "MIT OR Apache-2.0" if partition == "headless" else "GPL-3.0-only OR LicenseRef-Slint-Royalty-free-2.0"

    return {
        "bomFormat": "CycloneDX",
        "specVersion": "1.5",
        "serialNumber": serial,
        "version": 1,
        "metadata": {
            "timestamp": format_timestamp(epoch_seconds),
            "tools": {
                "components": [
                    {
                        "type": "application",
                        "name": "pgaaf-sbom-generator",
                        "version": "1.0.0",
                    }
                ]
            },
            "component": {
                "type": "application",
                "bom-ref": f"pkg:cargo/{root_component_name}@{version}",
                "name": root_component_name,
                "version": version,
                "licenses": [{"expression": root_license}],
            },
        },
        "components": components,
        "dependencies": dependencies,
    }


def write_third_party_notices(path: Path, bom: dict) -> None:
    lines = [
        f"# Third-Party Notices for {bom['metadata']['component']['name']} {bom['metadata']['component']['version']}",
        "",
        "Component | Version | License",
        "--------- | ------- | -------",
    ]
    for comp in bom["components"]:
        lic = comp["licenses"][0]["expression"] if comp.get("licenses") else "UNSPECIFIED"
        lines.append(f"{comp['name']} | {comp['version']} | {lic}")
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text("\n".join(lines) + "\n", encoding="utf-8")


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description="Generate deterministic CycloneDX 1.5 JSON SBOM")
    parser.add_argument("--partition", choices=("headless", "desktop"), required=True)
    parser.add_argument("--version", required=True)
    parser.add_argument("--output", required=True)
    parser.add_argument("--notices-out", default=None)
    parser.add_argument("--target", default=None, help="Rust target triple for --filter-platform")
    parser.add_argument("--manifest-path", default="Cargo.toml")
    parser.add_argument("--source-date-epoch", default=None)
    args = parser.parse_args()

    raw_epoch = args.source_date_epoch if args.source_date_epoch is not None else os.environ.get("SOURCE_DATE_EPOCH", "0")
    try:
        args.source_date_epoch = int(raw_epoch or "0")
    except ValueError:
        parser.error(f"invalid SOURCE_DATE_EPOCH value: '{raw_epoch}'")
    return args


def main() -> int:
    args = parse_args()
    metadata = load_cargo_metadata(args.manifest_path, args.target)
    bom = build_cyclonedx(args.partition, args.version, args.source_date_epoch, metadata)
    out_path = Path(args.output)
    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_text(json.dumps(bom, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    if args.notices_out:
        write_third_party_notices(Path(args.notices_out), bom)
    print(f"generated CycloneDX 1.5 SBOM: {out_path} ({len(bom['components'])} components)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
